/*
 * The wait the GCM user handler does before PSGL's label wait (native_ppu/psgl_label_wait.cpp).
 *
 * PSGL's label wait, func_00355334(fence), returns at once when the back-end label has reached the
 * value the fence wrote (fence +4; the label is read at the context's label area +0xC00, and the
 * compare wraps). Otherwise it writes an invalidate (0x1710, then 0x1714 three times) into the
 * command buffer, publishes put (func_00317444) and polls the label every 30 us. Killzone HD's GCM
 * user handler (func_00111078 -> func_00110E74 -> func_00321518) calls it from the graphics
 * interrupt thread, on the render thread's own context, and no lock guards that context. On that
 * thread the port waits for the label first, so the lifted wait finds it reached and writes
 * nothing. Plain C so that a host test can build it on its own (tools/tests/test_label_wait.c).
 */
#ifndef KZ_LABEL_WAIT_H
#define KZ_LABEL_WAIT_H
#include <stdint.h>

/* func_00355334's test: (s32)(label - want) >= 0. */
static inline int kz_label_reached(uint32_t label, uint32_t want)
{
    return (int32_t)(label - want) >= 0;
}

/* Guest threads have ids from 1 (main); a callback run on a host thread of the runtime's own (the
 * graphics interrupt thread among them) has 0x7FFF0000 or more (ppu_guest_call). */
static inline int kz_label_wait_applies(uint64_t thread_id)
{
    return thread_id >= 0x7FFF0000u;
}

/* How long to wait between two reads of the label, after elapsed_us: 0 yields (the render thread
 * publishes its commands every millisecond or so, and the label is written as soon as the
 * walker reads the fence), then 100 us sleeps. */
static inline uint32_t kz_label_wait_pause_us(uint64_t elapsed_us)
{
    return elapsed_us < 2000u ? 0u : 100u;
}

typedef struct kz_label_wait_io {
    uint32_t (*read_label)(void* u);
    uint64_t (*now_us)(void* u);
    void (*pause)(void* u, uint32_t us);   /* 0: yield */
    void* u;
} kz_label_wait_io;

/* Waits until the label reaches want or limit_us has passed. 1 when it was reached, 0 when the
 * time ran out; *waited_us gets the time spent either way. */
static inline int kz_label_wait(const kz_label_wait_io* io, uint32_t want, uint64_t limit_us, uint64_t* waited_us)
{
    const uint64_t t0 = io->now_us(io->u);
    for (;;) {
        const int ok = kz_label_reached(io->read_label(io->u), want);
        const uint64_t el = io->now_us(io->u) - t0;
        if (ok || el >= limit_us) {
            if (waited_us) *waited_us = el;
            return ok;
        }
        io->pause(io->u, kz_label_wait_pause_us(el));
    }
}
#endif
