/* jm_post's queue as the hang report reads it (port/kz1hd/native/jm_state.h, #246): the list target, the minimum of
 * the ticket and the slots, the command at the ticket and the line's wording, on made-up headers. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "jm_state.h"

static int fails;
#define EXPECT(c) do { if (!(c)) { fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #c); fails++; } } while (0)

#define LO 0x10000u
#define HI 0x40000u
static uint8_t vm[HI];
static void w32(uint32_t ea, uint32_t v) { vm[ea] = v >> 24; vm[ea + 1] = v >> 16; vm[ea + 2] = v >> 8; vm[ea + 3] = v; }
static void w16(uint32_t ea, uint16_t v) { vm[ea] = v >> 8; vm[ea + 1] = (uint8_t)v; }

#define HDR  0x20000u
#define LIST (HDR + 0x80)
#define BAR  0x30000u
/* queue 3; base, ticket; the slots free except those given; n jobs, a barrier on BAR, the end */
static void make(uint16_t base, uint16_t ticket, int jobs, uint16_t bar)
{
    memset(vm, 0, sizeof vm);
    w32(HDR + 8, 3); w32(HDR + 0x30 + 12, LIST);
    const uint32_t row = HDR + 0x70;
    w16(row, base); w16(row + 2, ticket);
    for (int i = 0; i < 6; i++) w16(row + 4 + 2 * i, 0xFFFF);
    for (int i = 0; i < jobs; i++) { w32(LIST + 8 * i, 0x00800001); w32(LIST + 8 * i + 4, 0x31000); }
    w32(LIST + 8 * jobs, 2); w32(LIST + 8 * jobs + 4, BAR);
    w16(BAR, bar);
}

int main(void)
{
    kz_jm_state s; char line[256];

    /* a whole frame taken and finished: ticket at the end, done */
    make(0, 5, 4, 0);
    kz_jm_state_read(vm, LO, HI, HDR, &s);
    EXPECT(s.found && s.q == 3 && s.base == 0 && s.ticket == 5 && s.target == 5 && s.least == 5 && s.list_done);
    EXPECT((s.cmd & 0xFFFF) == 0 && s.bar_count == -1);
    kz_jm_state_line(&s, 0, 0, line, sizeof line);
    EXPECT(!strncmp(line, "jm_post: done;", 14));

    /* the list done but the workload's ready count not drained */
    kz_jm_state_line(&s, 8, 0, line, sizeof line);
    EXPECT(strstr(line, "list done, waiting on SPURS") && strstr(line, "ready 8 contention 0"));

    /* a job in a slot: the least is the slot, not done */
    make(0, 3, 4, 2);
    w16(HDR + 0x70 + 4 + 2 * 3, 2);
    kz_jm_state_read(vm, LO, HI, HDR, &s);
    EXPECT(s.least == 2 && s.target == 5 && !s.list_done && (s.cmd & 0xFFFF) == 1);
    kz_jm_state_line(&s, 8, 0, line, sizeof line);
    EXPECT(strstr(line, "waiting on its list") && strstr(line, "slots -,-,-,2,-,-") && strstr(line, "at the ticket a job"));

    /* at a barrier still counting: what an idle worker cannot pass */
    make(0, 4, 4, 1);
    kz_jm_state_read(vm, LO, HI, HDR, &s);
    EXPECT(!s.list_done && (s.cmd & 0xFFFF) == 2 && s.bar_count == 1);
    kz_jm_state_line(&s, 0, 0, line, sizeof line);
    EXPECT(strstr(line, "a barrier, count 1"));

    /* the ticket fell behind the base (the 144 Hz hang fixed by patch 1013): target counts from the base */
    make(3, 1, 4, 0);
    kz_jm_state_read(vm, LO, HI, HDR, &s);
    EXPECT(s.target == 5 && s.least == 1 && !s.list_done);
    kz_jm_state_line(&s, 0, 0, line, sizeof line);
    EXPECT(strstr(line, "ticket behind the base"));

    /* nothing published (0.9.0 default, native_ppu/post_queue.cpp): an empty list is done */
    make(0, 0, 0, 0);
    w32(LIST, 0); w32(LIST + 4, 0);
    kz_jm_state_read(vm, LO, HI, HDR, &s);
    EXPECT(s.found && s.target == 0 && s.list_done);

    /* no end in the whole capacity: the scan stops */
    make(0, 0, 0, 0);
    for (uint32_t i = 0; i < KZ_JM_LIST_MAX + 4; i++) w32(LIST + 8 * i, 1);
    kz_jm_state_read(vm, LO, HI, HDR, &s);
    EXPECT(s.target == KZ_JM_LIST_MAX);

    /* unreadable: no header, a queue out of range, a list outside memory */
    kz_jm_state_read(vm, LO, HI, 0, &s); EXPECT(!s.found);
    make(0, 0, 1, 0); w32(HDR + 8, 7); kz_jm_state_read(vm, LO, HI, HDR, &s); EXPECT(!s.found);
    make(0, 0, 1, 0); w32(HDR + 0x30 + 12, 0x8); kz_jm_state_read(vm, LO, HI, HDR, &s); EXPECT(!s.found);
    kz_jm_state_line(&s, -1, -1, line, sizeof line);
    EXPECT(!strcmp(line, "jm_post: header or list not readable"));

    /* a short buffer is cut, not overrun */
    make(0, 5, 4, 0); kz_jm_state_read(vm, LO, HI, HDR, &s);
    char small[16]; memset(small, 'x', sizeof small);
    kz_jm_state_line(&s, 0, 0, small, 10);
    EXPECT(small[9] == 0 && small[10] == 'x');

    if (fails) return 1;
    printf("jm_state: target, least, the command at the ticket and the hang line, ok\n");
    return 0;
}
