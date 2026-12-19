/* jm_post's queue as the PPU judges it, for the hang report (#246). Plain C over a byte image of guest memory, so a
 * host test can include it alone (tools/tests/test_jm_state.c).
 *
 * The header (docs/dev/wws-jm-post.md, re-kb note 30): u32 +0x08 = the queue in use q (3 in the game), the list's EA
 * at +0x30 + 4 * q, the state line at +0x40 + 16 * q = u16 base, u16 ticket (the next command to take), 6 u16 slots
 * (0xFFFF free). A command is 8 bytes, its low u16 the type: 0 end, 1 job, 2 barrier (passes when the u16 at its EA
 * is 0). JobPort::WaitIdle (0x679F8, through IsListDone 0x3A952C) loops until target = base + the commands from
 * list[base] up to a type 0 is reached by the minimum of the ticket and the six slots, and then also until the SPURS
 * workload's ready count and contention are 0. In 0.8.2 the main thread looped there for good at Unlimited fps,
 * holding the PostChain mutex the vblank callback needs (#246); which half of the test failed was not in the report.
 * This line says it. */
#ifndef KZ_JM_STATE_H
#define KZ_JM_STATE_H
#include <stdint.h>
#include <stdio.h>

#define KZ_JM_LIST_MAX 2048u   /* jm_post's list capacity; a scan stops there */

typedef struct {
    int      found;            /* the header and its list could be read */
    uint32_t q, list;
    uint16_t base, ticket, slot[6], least;   /* least: the minimum of the ticket and the slots */
    uint32_t target;           /* base + the commands up to the end; KZ_JM_LIST_MAX + base when none ends it */
    uint32_t cmd, ea;          /* the command at the ticket */
    int      bar_count;        /* its barrier's count when cmd is a barrier, else -1 */
    int      list_done;        /* least >= target */
} kz_jm_state;

static inline uint32_t kz_jm_be32(const uint8_t* p) { return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3]; }
static inline uint16_t kz_jm_be16(const uint8_t* p) { return (uint16_t)(p[0] << 8 | p[1]); }

/* vm: guest memory; [lo, hi): the addresses that may be read. */
static inline void kz_jm_state_read(const uint8_t* vm, uint32_t lo, uint32_t hi, uint32_t hdr, kz_jm_state* s)
{
#define KZ_JM_OK(ea, n) ((ea) >= lo && (uint64_t)(ea) + (n) <= hi)
    *s = (kz_jm_state){ 0 };
    s->bar_count = -1;
    if (!hdr || !KZ_JM_OK(hdr, 0x80)) return;
    s->q = kz_jm_be32(vm + hdr + 8);
    if (s->q >= 4) return;
    const uint32_t row = hdr + 0x40 + 16 * s->q;
    s->list = kz_jm_be32(vm + hdr + 0x30 + 4 * s->q);
    s->base = kz_jm_be16(vm + row); s->ticket = kz_jm_be16(vm + row + 2);
    s->least = s->ticket;
    for (int i = 0; i < 6; i++) {
        s->slot[i] = kz_jm_be16(vm + row + 4 + 2 * i);
        if (s->slot[i] < s->least) s->least = s->slot[i];
    }
    if (!KZ_JM_OK(s->list, 8)) return;
    s->found = 1;
    uint32_t n = 0;
    while (n < KZ_JM_LIST_MAX && KZ_JM_OK(s->list + 8u * (s->base + n), 8) && (kz_jm_be32(vm + s->list + 8u * (s->base + n)) & 0xFFFF))
        n++;
    s->target = s->base + n;
    s->list_done = s->least >= s->target;
    if (KZ_JM_OK(s->list + 8u * s->ticket, 8)) {
        s->cmd = kz_jm_be32(vm + s->list + 8u * s->ticket);
        s->ea = kz_jm_be32(vm + s->list + 8u * s->ticket + 4);
        if ((s->cmd & 0xFFFF) == 2 && KZ_JM_OK(s->ea, 2)) s->bar_count = kz_jm_be16(vm + s->ea);
    }
#undef KZ_JM_OK
}

/* One line, no newline: "jm_post: list done|waiting ..., queue q base B ticket T slots ..., target N, at the ticket
 * <what>, ready R contention C". ready and contention: the SPURS bytes, or -1 when not known. */
static inline int kz_jm_state_line(const kz_jm_state* s, int ready, int contention, char* buf, unsigned cap)
{
    if (!s->found) return snprintf(buf, cap, "jm_post: header or list not readable");
    char slots[64]; unsigned p = 0;
    for (int i = 0; i < 6 && p < sizeof slots; i++) {
        const int w = s->slot[i] == 0xFFFF ? snprintf(slots + p, sizeof slots - p, "%s-", i ? "," : "")
                                           : snprintf(slots + p, sizeof slots - p, "%s%u", i ? "," : "", s->slot[i]);
        if (w > 0) p += (unsigned)w;
    }
    const uint32_t t = s->cmd & 0xFFFF;
    char at[64];
    if (t == 0) snprintf(at, sizeof at, "the end");
    else if (t == 1) snprintf(at, sizeof at, "a job");
    else if (t == 2) snprintf(at, sizeof at, "a barrier, count %d", s->bar_count);
    else snprintf(at, sizeof at, "command %08X", (unsigned)s->cmd);
    const char* why = !s->list_done ? (s->ticket < s->base ? "waiting, ticket behind the base" : "waiting on its list")
                    : (ready > 0 || contention > 0) ? "list done, waiting on SPURS" : "done";
    return snprintf(buf, cap, "jm_post: %s; queue %u base %u ticket %u slots %s target %u; at the ticket %s; ready %d contention %d",
                    why, (unsigned)s->q, s->base, s->ticket, slots, (unsigned)s->target, at, ready, contention);
}
#endif
