/* The wait for jm_gfx before the next frame's simulation (port/kz1hd/native/skin_sync.h), on a fake guest memory:
 * 1. kz_skin_busy reads the job manager's header as the game lays it out (queue 3: list pointer at +0x3C, line at
 *    +0x70): idle with every slot free and the terminator at the ticket, busy with a skinning job in a slot or
 *    untaken; a font job (another module's code in its descriptor) left alone does not count.
 * 2. The race of the weapon's skinning job against the next frame's palette write (Pose_BuildPalette 0x18E29C): a
 *    thread plays the job (takes a slot, starts 5 ms late, reads the palette, frees the slot); the main thread plays
 *    the next frame (kz_skin_wait, then writes the next palette). The job must have read this frame's palette, and
 *    the frame counts as late, not stale. With no wait (as before) the main thread writes first and this fails.
 * 3. A job that never ends: the wait gives up after its timeout and counts the frame stale.
 * 4. A claim (ticket moved, slot filled, one commit) landing between kz_skin_busy's two reads is still seen; and a
 *    commit read half-way (the new ticket, the old slots) is confirmed busy under the line lock.
 * 5. The check runs once a frame, at its first palette build, not at its start (KZ_SKIN_SYNC_AT=tick: at its start). */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static void (*between)(void);   /* run once between kz_skin_busy's two reads */
#define KZ_SKIN_BETWEEN_READS() do { if (between) { void (*f_)(void) = between; between = NULL; f_(); } } while (0)
#include "skin_sync.h"

static int fails;
#define CHECK(c, what) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", what); fails++; } else printf("ok   %s\n", what); } while (0)

#define MEM 0x30000u
#define HDR 0x10000u
#define LIST 0x11000u
#define PAL 0x12000u
#define SKIN_DESC 0x20000u
#define FONT_DESC 0x20100u
#define SKIN 0x005A2080u   /* the code addresses the descriptors name (re-kb note 30) */
#define FONT 0x005A3000u
#define CMD 0x00400001u    /* a type-1 job command with a 0x40-byte descriptor */
static uint8_t* mem;

static void w32(uint32_t ea, uint32_t v) { for (int i = 0; i < 4; i++) __atomic_store_n(&mem[ea + i], (uint8_t)(v >> (24 - 8 * i)), __ATOMIC_SEQ_CST); }
/* both bytes in one store, as the job manager's commit is: a slot read half-way (0xFF01) names a ticket past mem */
static void w16(uint32_t ea, uint16_t v) { __atomic_store_n((uint16_t*)&mem[ea], __builtin_bswap16(v), __ATOMIC_SEQ_CST); }
#define ROW (HDR + 0x40 + 16 * 3)

/* jm_gfx after a frame: queue 3, one skinning job taken and done, the terminator at ticket 1, every slot free. */
static void idle_header(void)
{
    memset(mem, 0, MEM);
    w32(SKIN_DESC + 0x10, 0xA400); w32(SKIN_DESC + 0x14, SKIN);   /* set 0: the module's code */
    w32(FONT_DESC + 0x08, 0xA400); w32(FONT_DESC + 0x0C, FONT);
    w32(HDR + 8, 3);
    w32(HDR + 0x3C, LIST);
    w32(LIST, CMD); w32(LIST + 4, SKIN_DESC);
    w32(LIST + 8, 0);                                /* the terminator */
    w16(ROW, 1); w16(ROW + 2, 1);
    for (int i = 0; i < 6; i++) w16(ROW + 4 + 2 * i, 0xFFFF);
}

static volatile uint32_t seen;
static void* skin_job(void* arg)
{
    const int finish = arg != NULL;
    struct timespec d = {0, 5 * 1000 * 1000};
    nanosleep(&d, NULL);   /* the job starts late, as on a slow or descheduled worker */
    seen = kz_skin_r32(mem, PAL);   /* its DMA of the palette */
    if (finish) w16(ROW + 4 + 2 * 2, 0xFFFF);   /* frees its slot */
    return NULL;
}

/* A worker claims ticket 1: the ticket moves to 2 and slot 2 takes 1. */
static void claim(void) { w16(ROW + 2, 2); w16(ROW + 4 + 2 * 2, 1); }
static int locks;
static void lock_finish_commit(void) { if (!locks++) w16(ROW + 4 + 2 * 2, 1); }   /* the commit in flight completes (once) */
static void unlock_none(void) {}

int main(void)
{
    mem = calloc(1, MEM);
    if (!mem) return 1;

    idle_header();
    CHECK(!kz_skin_busy(mem, HDR, SKIN) && !kz_skin_busy(mem, HDR, 0), "idle: every slot free, terminator at the ticket");
    CHECK(!kz_skin_busy(mem, 0, SKIN), "no header yet: idle");
    w16(ROW + 4 + 2 * 4, 0);
    CHECK(kz_skin_busy(mem, HDR, SKIN), "busy: a slot holds the skinning job's ticket 0");
    idle_header();
    w32(LIST + 8, CMD); w32(LIST + 12, SKIN_DESC);
    CHECK(kz_skin_busy(mem, HDR, SKIN), "busy: an untaken skinning job at the ticket");
    idle_header();
    w32(LIST + 8, CMD); w32(LIST + 12, FONT_DESC);
    w32(LIST + 16, CMD); w32(LIST + 20, SKIN_DESC);
    CHECK(kz_skin_busy(mem, HDR, SKIN), "busy: an untaken skinning job behind a font job");
    idle_header();
    w32(LIST + 8, CMD); w32(LIST + 12, FONT_DESC);
    CHECK(!kz_skin_busy(mem, HDR, SKIN) && kz_skin_busy(mem, HDR, 0), "a font job alone: busy, not skinning");
    w16(ROW + 4 + 2 * 3, 1);
    CHECK(!kz_skin_busy(mem, HDR, SKIN), "a font job in a slot: not skinning");
    idle_header();
    w32(HDR + 8, 4);
    CHECK(!kz_skin_busy(mem, HDR, SKIN), "no current queue: idle");

    /* 2: frame N pushed a job (ticket 1 taken by SPU 2); frame N+1 starts. */
    idle_header();
    w32(PAL, 100);   /* palette N */
    w32(LIST + 8, CMD); w32(LIST + 12, SKIN_DESC);
    w16(ROW, 2); w16(ROW + 2, 2); w16(ROW + 4 + 2 * 2, 1);
    kz_skin_stats st; memset(&st, 0, sizeof st);
    pthread_t t; pthread_create(&t, NULL, skin_job, (void*)1);
    kz_skin_wait(mem, HDR, SKIN, 1000000, &st, NULL, NULL, NULL);
    w32(PAL, 101);   /* frame N+1's simulation: palette N+1 */
    pthread_join(t, NULL);
    printf("     job read palette %u, late=%lu stale=%lu wait=%uus\n", seen, st.late, st.stale, st.wait_us_max);
    CHECK(seen == 100, "the late job read its own frame's palette");
    CHECK(st.frames == 1 && st.busy == 1 && st.late == 1 && st.stale == 0, "counted late, not stale");
    CHECK(st.wait_us_max >= 4000 && st.wait_us_total >= 4000, "it waited for the job");

    kz_skin_wait(mem, HDR, SKIN, 1000000, &st, NULL, NULL, NULL);
    CHECK(st.frames == 2 && st.busy == 1 && st.late == 1, "an idle frame is not counted");

    /* a font job left: counted busy, not waited for */
    idle_header();
    w32(LIST + 8, CMD); w32(LIST + 12, FONT_DESC);
    memset(&st, 0, sizeof st);
    kz_skin_wait(mem, HDR, SKIN, 1000000, &st, NULL, NULL, NULL);
    CHECK(st.busy == 1 && st.late == 0 && st.stale == 0 && st.wait_us_total == 0, "a font job left: busy, no wait");

    /* 3: the job never frees its slot. */
    idle_header();
    w16(ROW + 4 + 2 * 1, 0);
    memset(&st, 0, sizeof st);
    struct timespec a; clock_gettime(CLOCK_MONOTONIC, &a);
    kz_skin_wait(mem, HDR, SKIN, 3000, &st, NULL, NULL, NULL);
    const long us = kz_skin_us_since(&a);
    CHECK(st.late == 1 && st.stale == 1, "a job that never ends: stale after the timeout");
    CHECK(us >= 3000 && us < 500000, "the timeout bounds the wait");

    /* the wait off (KZ_SKIN_SYNC_US=0): counted stale at once */
    memset(&st, 0, sizeof st);
    kz_skin_wait(mem, HDR, SKIN, 0, &st, NULL, NULL, NULL);
    CHECK(st.late == 1 && st.stale == 1 && st.wait_us_max == 0, "wait off: counted, not waited");

    /* 4: an untaken skinning job at ticket 1, claimed between the two reads */
    idle_header();
    w32(LIST + 8, CMD); w32(LIST + 12, SKIN_DESC);
    w16(ROW + 2, 1);
    between = claim;
    CHECK(kz_skin_busy(mem, HDR, SKIN), "a claim between the two reads: still busy");
    between = NULL;   /* not run when the untaken job is seen first */
    /* the same claim read half-way: the new ticket, the old (free) slots */
    idle_header();
    w32(LIST + 8, CMD); w32(LIST + 12, SKIN_DESC);
    w16(ROW + 2, 2);
    locks = 0;
    CHECK(!kz_skin_busy(mem, HDR, SKIN), "a half-written commit reads idle without the lock");
    CHECK(kz_skin_busy_sure(mem, HDR, SKIN, lock_finish_commit, unlock_none) && locks == 1, "confirmed busy under the lock");
    idle_header();
    locks = 1;   /* no commit in flight */
    CHECK(!kz_skin_busy_sure(mem, HDR, SKIN, lock_finish_commit, unlock_none) && locks == 2, "idle confirmed once under the lock");
    memset(&st, 0, sizeof st);
    w16(ROW + 2, 2); w32(LIST + 8, CMD); w32(LIST + 12, SKIN_DESC); w16(ROW + 4 + 2 * 2, 0xFFFF);
    locks = 0;
    pthread_create(&t, NULL, skin_job, (void*)1);
    kz_skin_wait(mem, HDR, SKIN, 1000000, &st, lock_finish_commit, unlock_none, NULL);
    pthread_join(t, NULL);
    CHECK(st.late == 1 && st.stale == 0 && st.wait_us_max >= 4000, "the wait holds for a job only the lock shows");

    /* 5: where the check runs: by default not at the frame's start but once, at its first palette build */
    int armed = 0;
    CHECK(!kz_skin_first_palette(&armed), "no frame started: no check");
    CHECK(!kz_skin_frame_start(&armed, 0), "frame start: no check there");
    CHECK(kz_skin_first_palette(&armed), "first palette build of the frame: check");
    CHECK(!kz_skin_first_palette(&armed) && !kz_skin_first_palette(&armed), "later palette builds: no check");
    CHECK(kz_skin_frame_start(&armed, 1) && !kz_skin_first_palette(&armed), "KZ_SKIN_SYNC_AT=tick: at the frame's start only");

    free(mem);
    if (fails) { fprintf(stderr, "%d check(s) failed\n", fails); return 1; }
    printf("all skin sync checks passed\n");
    return 0;
}
