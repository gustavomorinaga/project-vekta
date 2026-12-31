/*
 * The game's String from a native function: a pointer to a counted block {u32 references, u32 hash, u32 length, u32,
 * chars from +0x10} that other objects may share, so a text is never written in place: String::Release func_00014150
 * lets go of the old block and String::FromCStr func_0001479C makes a new one.
 */
#ifndef KZ_GUEST_STRING_H
#define KZ_GUEST_STRING_H
#include "native_ppu.h"
#include <string>

extern "C" PPU_THREAD_LOCAL void (*g_trampoline_fn)(void*);

#define STR_LENGTH 0x08u
#define STR_CHARS 0x10u

/* Tail calls the lifted function left for its caller. */
static inline void guest_finish(ppu_context* ctx)
{
    while (g_trampoline_fn) { void (*t)(void*) = g_trampoline_fn; g_trampoline_fn = 0; t(ctx); }
}

static inline void guest_call(ppu_context* ctx, void (*fn)(ppu_context*), uint32_t r3, uint32_t r4)
{
    ctx->gpr[3] = r3;
    ctx->gpr[4] = r4;
    ctx->lr = KZ_GA(0x000AAE1C);   /* any guest address: the body returns to the host */
    fn(ctx);
    guest_finish(ctx);
}

/* The String at `ea` becomes a new one holding `text`. */
static inline void guest_set_string(ppu_context* ctx, uint32_t ea, const char* text)
{
    const ppu_context saved = *ctx;   /* the calls may change LR, CTR, CR and the volatile registers: put all back */
    const uint32_t n = (uint32_t)strlen(text) + 1u;
    /* a guest frame for the characters: the back chain, the area the callee may save into, the text */
    const uint32_t sp = (uint32_t)saved.gpr[1], frame = (0x80u + n + 15u) & ~15u, chars = sp - frame + 0x80u;
    ctx->gpr[1] = sp - frame;
    vm_write64(sp - frame, sp);
    for (uint32_t i = 0; i < n; i++) vm_write8(chars + i, (uint8_t)text[i]);
    guest_call(ctx, func_00014150, ea, 0);
    guest_call(ctx, func_0001479C, ea, chars);
    *ctx = saved;
}

/* The String at `ea`, at most `max` letters of it. */
static inline std::string guest_string(uint32_t ea, uint32_t max)
{
    const uint32_t rep = vm_read32(ea), len = rep ? vm_read32(rep + STR_LENGTH) : 0;
    std::string s;
    for (uint32_t i = 0; i < len && i < max; i++) s += (char)vm_read8(rep + STR_CHARS + i);
    return s;
}
#endif
