/*
 * The wait for jm_gfx (the skinned models' job list) before the next frame's first palette write. See native/jm.c
 * (kz_skin_sync) and docs/dev/weapon-skin-sync.md.
 *
 * The game's frame (re-kb notes 01, 15, 30): WaitForTick func_0021C0F8, then UpdateAndDraw func_0021AB28. Its
 * simulation (step 9, func_001EE978 -> func_001B81B8 -> Pose_BuildPalette func_0018E29C) writes each model's bone
 * palette in place, into the same buffer every frame. Its draw pushes the first-person weapon's skinning jobs to
 * jm_gfx (func_001A2D98, no wait), and each job DMA-loads its palette (element +0x74) when it starts. The game's
 * only wait for jm_gfx is func_0021E28C's WaitIdle(2) func_00067ADC, at the next frame's draw: after that frame's
 * simulation has rewritten the palette. A job still waiting then skins the weapon with the next frame's pose.
 * ASSUMPTION: on the PS3 it holds by timing (HiPrio has 4 SPUs and jm_post uses at most 3, so a job starts at once;
 * CopyFrame func_001109E8 then holds the PPU ~10 ms for jm_post). KZ_JM_SKIP finishes jm_post at once, so in the
 * port a slow or descheduled worker can leave a job pending into the next simulation.
 *
 * kz_skin_wait, called at the frame's first Pose_BuildPalette (kz_skin_first_palette below), waits until jm_gfx has no skinning job taken and none to take,
 * for at most timeout_us, and counts the frames that started with one left (late) and the ones it gave up on or did
 * not wait for (stale). Font jobs (pushed last, by the HUD) are not waited for: they read no palette. Plain C so that a host test builds it on its own (tools/tests/test_skin_sync.c).
 */
#ifndef KZ_SKIN_SYNC_H
#define KZ_SKIN_SYNC_H
#include <stdint.h>
#include <time.h>
#include <unistd.h>
#if defined(__x86_64__) || defined(__i386__)
#include <immintrin.h>
#define KZ_SKIN_PAUSE() _mm_pause()
#else
#define KZ_SKIN_PAUSE() ((void)0)
#endif

typedef struct {
    unsigned long frames, busy, late, stale;
    uint64_t wait_us_total;
    unsigned wait_us_max;
} kz_skin_stats;

static inline uint32_t kz_skin_r32(const uint8_t* b, uint32_t ea)
{
    const volatile uint8_t* p = b + ea;
    return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3];
}
static inline uint16_t kz_skin_r16(const uint8_t* b, uint32_t ea)
{
    const volatile uint8_t* p = b + ea;
    return (uint16_t)(p[0] << 8 | p[1]);
}
static inline int kz_skin_ok(uint32_t ea, uint32_t n) { return ea >= 0x10000u && (uint64_t)ea + n <= 0xE0000000u; }

/* Whether command t of the list is a job whose descriptor loads the module code at `code` (an 0xA400 entry with
 * the code's address, as jm.c's desc_module reads jm_post's); code 0: any job. jm_gfx runs two modules, skinning
 * (0x29, code 0x5A2080) and font (0x2A, code 0x5A3000; re-kb note 30, 3b and 3c): only skinning reads a palette. */
static inline int kz_skin_job(const uint8_t* b, uint32_t list, uint32_t t, uint32_t code)
{
    if (!kz_skin_ok(list + 8 * t, 8)) return 0;
    const uint32_t c = kz_skin_r32(b, list + 8 * t), ea = kz_skin_r32(b, list + 8 * t + 4), n = (c >> 16) & 0xFF;
    if ((c & 0xFFFF) != 1) return (c & 0xFFFF) != 0 && !code;
    if (!code) return 1;
    if (!kz_skin_ok(ea, n)) return 0;
    for (uint32_t o = 0; o + 8 <= n; o += 8)
        if ((kz_skin_r32(b, ea + o) & 0xFFFF) == 0xA400 && kz_skin_r32(b, ea + o + 4) == code) return 1;
    return 0;
}

/* A hook between kz_skin_busy's two reads, empty in the game; tools/tests/test_skin_sync.c lands a claim there. */
#ifndef KZ_SKIN_BETWEEN_READS
#define KZ_SKIN_BETWEEN_READS() ((void)0)
#endif

/* Whether the job manager at header h has a job of module `code` still to take (from the ticket to the list's zero
 * terminator) or taken (a slot of the queue's line holds its ticket). The header: current queue at +8, list
 * pointers at +0x30, lines of 16 bytes at +0x40 (+2 ticket, +4 six slots). The untaken range is read first: a claim
 * moves the ticket and fills a slot in one commit (the policy module's PUTLLC), so a job claimed between the two
 * reads is still seen in its slot; read the other way round it could be missed in both. Read without the lock:
 * kz_skin_busy_sure confirms an idle answer. */
static inline int kz_skin_busy(const uint8_t* b, uint32_t h, uint32_t code)
{
    if (!h) return 0;
    const uint32_t q = kz_skin_r32(b, h + 8);
    if (q >= 4) return 0;
    const uint32_t row = h + 0x40 + 16 * q, list = kz_skin_r32(b, h + 0x30 + 4 * q);
    for (uint32_t t = kz_skin_r16(b, row + 2); t < 0x10000 && kz_skin_ok(list + 8 * t, 8); t++) {
        if (!(kz_skin_r32(b, list + 8 * t) & 0xFFFF)) break;
        if (kz_skin_job(b, list, t, code)) return 1;
    }
    KZ_SKIN_BETWEEN_READS();
    for (int i = 0; i < 6; i++) {
        const uint16_t s = kz_skin_r16(b, row + 4 + 2 * i);
        if (s != 0xFFFF && kz_skin_job(b, list, s, code)) return 1;
    }
    return 0;
}

/* kz_skin_busy with an idle answer confirmed once under the line lock (lock NULL: not confirmed). A commit copies
 * the line byte by byte under that lock, so a read without it can see the new ticket with the old slots and answer
 * idle. A wrong busy only waits one more poll, so it is not confirmed; nor is the lock taken on every poll (jm.c:
 * polling under it starved the other threads). */
static inline int kz_skin_busy_sure(const uint8_t* b, uint32_t h, uint32_t code, void (*lock)(void), void (*unlock)(void))
{
    if (kz_skin_busy(b, h, code)) return 1;
    if (!lock) return 0;
    lock();
    const int r = kz_skin_busy(b, h, code);
    unlock();
    return r;
}

static inline long kz_skin_us_since(const struct timespec* a)
{
    struct timespec n; clock_gettime(CLOCK_MONOTONIC, &n);
    return (n.tv_sec - a->tv_sec) * 1000000L + (n.tv_nsec - a->tv_nsec) / 1000;
}

/* One frame's check: 256 spins, then naps, until no skinning job is left or timeout_us (0: no wait, counted
 * only). nap NULL: usleep(20). On Windows mingw-w64's usleep is Sleep(us / 1000), so usleep(20) is Sleep(0), no
 * nap: jm.c passes its high-resolution timer there (jm_idle_nap). lock and unlock: the line lock, for
 * kz_skin_busy_sure. busy counts frames with any jm_gfx job left (font jobs too), late those with a skinning job
 * left, stale those simulated before it ended (the wait gave up or was off). */
static inline void kz_skin_wait(const uint8_t* b, uint32_t h, uint32_t code, long timeout_us, kz_skin_stats* st,
                                void (*lock)(void), void (*unlock)(void), void (*nap)(void))
{
    st->frames++;
    if (!kz_skin_busy_sure(b, h, 0, lock, unlock)) return;
    st->busy++;
    if (!kz_skin_busy_sure(b, h, code, lock, unlock)) return;
    st->late++;
    if (timeout_us <= 0) { st->stale++; return; }
    struct timespec a; clock_gettime(CLOCK_MONOTONIC, &a);
    for (unsigned n = 0; kz_skin_busy_sure(b, h, code, lock, unlock); n++) {
        if (n < 256) { KZ_SKIN_PAUSE(); continue; }
        if (kz_skin_us_since(&a) >= timeout_us) { st->stale++; break; }
        if (nap) nap(); else usleep(20);
    }
    const long us = kz_skin_us_since(&a);
    st->wait_us_total += (uint64_t)us;
    if ((unsigned long)us > st->wait_us_max) st->wait_us_max = (unsigned)us;
}

/* Where the frame's check runs. at_tick: at the frame's start (the end of func_0021C0F8), before the whole
 * simulation. Otherwise at the frame's first Pose_BuildPalette func_0018E29C, the first palette writer: the
 * skinning jobs then overlap the simulation's steps before it, as on the PS3. kz_skin_frame_start arms the check
 * and answers whether to run it now; kz_skin_first_palette answers it once per armed frame. */
static inline int kz_skin_frame_start(int* armed, int at_tick)
{
    if (at_tick) return 1;
    __atomic_store_n(armed, 1, __ATOMIC_RELEASE);
    return 0;
}
static inline int kz_skin_first_palette(int* armed) { return __atomic_exchange_n(armed, 0, __ATOMIC_ACQ_REL); }

#endif
