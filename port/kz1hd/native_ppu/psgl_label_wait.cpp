/*
 * PSGL's label wait (func_00355334) on the GCM user handler's thread: the label first, so the wait
 * writes nothing into the render thread's command buffer.
 *
 * At the end of each frame the render thread (func_001109E8) writes GCM_SET_USER_COMMAND (method
 * 0xEB00) and right after it the fence that the user handler waits on. The handler, func_00111078
 * -> func_00110E74 -> func_00321518, runs on the graphics interrupt thread (cellGcmHleSetIsrThread,
 * stubs.cpp) and calls the label wait with that fence. When the walker has read the 0xEB00 but not
 * yet the fence, the label is short of it, and the wait writes its invalidate at `current` and
 * publishes put while the render thread goes on writing at the same `current`: PSGL guards the
 * context with no lock (func_0031D668 and func_0031D66C, its lock pair, are empty). The two writers
 * lose each other's packets and leave words nobody wrote below put, and the publish can show the
 * walker words not yet written: the split-screen FIFO corruption (broken HUD, pause menu and menus
 * after a resync; Windows, 2026-11). KZ_CTX_WATCH (a diagnostic) caught the handler's invalidate
 * overwritten by the render thread's packets in two runs out of two.
 *
 * On a host thread of the runtime's own (label_wait.h), this waits for the label before the lifted
 * wait runs, for up to 20 ms: the render thread publishes the fence with its next flush (its own
 * label waits, a block hand-out, the flip), the walker then writes the label, and the lifted wait
 * finds it reached and returns at once. If 20 ms pass first, the lifted wait runs as it did before
 * (counted, and printed the first times). The render thread's own waits are not touched.
 * KZ_USER_HANDLER_WAIT=0 turns this off.
 */
#include "native_ppu.h"
#include "label_wait.h"
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <thread>

namespace {

constexpr uint64_t kLimitUs = 20000;

bool enabled()
{
    static const bool v = !(getenv("KZ_USER_HANDLER_WAIT") && !atoi(getenv("KZ_USER_HANDLER_WAIT")));
    return v;
}

std::atomic<uint64_t> s_waits{0}, s_late{0}, s_max_us{0};

uint32_t read_label(void* u)
{
    return vm_read32(*static_cast<const uint32_t*>(u));
}
uint64_t now_us(void*)
{
    return (uint64_t)std::chrono::duration_cast<std::chrono::microseconds>(
               std::chrono::steady_clock::now().time_since_epoch()).count();
}
void pause_for(void*, uint32_t us)
{
    if (!us) std::this_thread::yield();
    else std::this_thread::sleep_for(std::chrono::microseconds(us));
}

void at_quit()
{
    const uint64_t n = s_waits.load();
    if (!n) return;
    fprintf(stderr, "[kz] user handler: waited for its label %llu times before PSGL's wait (longest %.2f ms),"
                    " PSGL's own wait ran after 20 ms %llu times\n",
            (unsigned long long)n, s_max_us.load() / 1e3, (unsigned long long)s_late.load());
}

}  // namespace

/* Before func_00355334's lifted body: the label wait above, on a host thread of the runtime's own. */
void kz_user_handler_label_wait(ppu_context* ctx)
{
    if (!kz_label_wait_applies(ctx->thread_id) || !enabled()) return;
    /* func_00355334's own reads: want = fence[+4]; the label at *(*(TOC - 0x78F0) + 0x10) + 0xC00. */
    const uint32_t fence = (uint32_t)ctx->gpr[3], toc = (uint32_t)ctx->gpr[2];
    const uint32_t want = vm_read32(fence + 4u);
    uint32_t label = vm_read32(vm_read32(toc - 0x78F0u) + 0x10u) + 0xC00u;
    if (kz_label_reached(vm_read32(label), want)) return;
    static std::atomic<int> registered{0};
    if (!registered.exchange(1)) kz_native_at_quit(at_quit);
    const kz_label_wait_io io = { read_label, now_us, pause_for, &label };
    uint64_t us = 0;
    const int ok = kz_label_wait(&io, want, kLimitUs, &us);
    s_waits.fetch_add(1, std::memory_order_relaxed);
    uint64_t m = s_max_us.load(std::memory_order_relaxed);
    while (us > m && !s_max_us.compare_exchange_weak(m, us)) {}
    if (ok) return;
    const uint64_t n = s_late.fetch_add(1) + 1;
    if (n <= 8 || !(n & (n - 1)))
        fprintf(stderr, "[kz] user handler: its label (0x%08X) is still short of 0x%08X after 20 ms; PSGL's own"
                        " wait runs (%llu times so far)\n",
                vm_read32(label), want, (unsigned long long)n);
}

void func_00355334(ppu_context* ctx)
{
    kz_user_handler_label_wait(ctx);
    func_00355334_lifted(ctx);
}
