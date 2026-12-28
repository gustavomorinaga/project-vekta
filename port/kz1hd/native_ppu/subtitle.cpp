/*
 * ENHANCEMENT: subtitles in another language than the voices (../subtitle_pack.h). See native_ppu.h.
 *
 * The game keeps a spoken line's subtitle and sound in one object, so its one language setting changes both. The
 * line is an AITalkState (0x64 bytes; or its subclasses Immediate, WaitForLine, ProximityKin), read from the
 * lump Custom.<language>.<story part or Cutscenes>: +0x0C its name (String), +0x1C the subtitle (String), +0x24 the
 * sound's name. Speech in the level, the radio and the movies all take their text from +0x1C (HumanoidActor
 * func_00229ED0, RadioChannel::Update func_002A5028, Subtitles_Parse func_002BC770).
 *
 * A radio message is a RadioMessage instead, in the same lumps: its name at +0x0C too, the subtitle at +0x18.
 *
 * func_000AAE1C(r3 object manager, r4 {count, capacity, objects}) registers the objects of one lump after all of them
 * were read (one caller, Core::ReadBody func_000BC77C). Before it runs, the subtitle of each line the pack knows
 * becomes the pack's text. The voices, the timing and everything else stay the game's.
 *
 * A String is a pointer to a counted block {u32 references, u32 hash, u32 length, u32, chars from +0x10} that other
 * objects may share, so the text is never written in place: String::Release func_00014150 lets go of the old block
 * and String::FromCStr func_0001479C makes a new one.
 *
 * KZ_SUBTITLE_LANGUAGE (../languages.cpp; subtitle_language in kz1hd_pc.ini) takes the texts from the player's own
 * archive. KZ_SUBTITLE_PACK=<file> (default none) takes them from a file instead. With neither the game's own
 * subtitles stay, and so does the game's line where the pack has none.
 */
#include "native_ppu.h"
#include "../languages_api.h"
#include "../subtitle_pack.h"
#include <stdio.h>
#include <stdlib.h>
#include <string>

extern "C" PPU_THREAD_LOCAL void (*g_trampoline_fn)(void*);

#define TALK_NAME 0x0Cu
#define TALK_SUBTITLE 0x1Cu
#define RADIO_SUBTITLE 0x18u
#define RADIO_VTABLE 0x00000000u   /* RadioMessage: to be filled in from the EBOOT */
#define STR_LENGTH 0x08u
#define STR_CHARS 0x10u

/* The pack, read once; NULL without one. */
static const struct subtitle_pack* load_pack(void)
{
    static struct subtitle_pack pack;
    const char* path = getenv("KZ_SUBTITLE_PACK");
    std::string rows, from;
    if (path && *path) {
        from = path;
        FILE* f = fopen(path, "rb");
        if (!f) { fprintf(stderr, "[kz] subtitles: cannot open %s, the game's stay\n", path); return NULL; }
        char buf[1 << 14];
        for (size_t n; rows.size() < (16u << 20) && (n = fread(buf, 1, sizeof buf, f)) > 0;) rows.append(buf, n);
        fclose(f);
    } else {
        from = kz_subtitle_language();
        if (from.empty()) return NULL;
        rows = kz_subtitle_rows(from);
    }
    if (!subtitle_pack_parse(&pack, rows.data(), rows.size()) || !pack.count) {
        fprintf(stderr, "[kz] subtitles: no lines in %s, the game's stay\n", from.c_str());
        return NULL;
    }
    fprintf(stderr, "[kz] subtitles: %u lines from %s (%u rows skipped, %u letters the game cannot draw, %u cut)\n",
            pack.count, from.c_str(), pack.bad_lines, pack.bad_letters, pack.cut);
    return &pack;
}

static bool is_talk_state(uint32_t vtable)
{
    return vtable == KZ_GA(0x0055A460u)    /* AITalkState */
        || vtable == KZ_GA(0x0055A4F8u)    /* AITalkStateImmediate */
        || vtable == KZ_GA(0x0055A590u)    /* AITalkStateWaitForLine */
        || vtable == KZ_GA(0x0056DC50u);   /* AITalkStateProximityKin */
}

static void call(ppu_context* ctx, void (*fn)(ppu_context*), uint32_t r3, uint32_t r4)
{
    ctx->gpr[3] = r3;
    ctx->gpr[4] = r4;
    ctx->lr = KZ_GA(0x000AAE1C);   /* any guest address: the body returns to the host */
    fn(ctx);
    while (g_trampoline_fn) { void (*t)(void*) = g_trampoline_fn; g_trampoline_fn = 0; t(ctx); }
}

/* The String at `ea` becomes a new one holding `text`. */
static void set_string(ppu_context* ctx, uint32_t ea, const char* text)
{
    const ppu_context saved = *ctx;   /* the calls may change LR, CTR, CR and the volatile registers: put all back */
    const uint32_t n = (uint32_t)strlen(text) + 1u;
    /* a guest frame for the characters: the back chain, the area the callee may save into, the text */
    const uint32_t sp = (uint32_t)saved.gpr[1], frame = (0x80u + n + 15u) & ~15u, chars = sp - frame + 0x80u;
    ctx->gpr[1] = sp - frame;
    vm_write64(sp - frame, sp);
    for (uint32_t i = 0; i < n; i++) vm_write8(chars + i, (uint8_t)text[i]);
    call(ctx, func_00014150, ea, 0);
    call(ctx, func_0001479C, ea, chars);
    *ctx = saved;
}

static void swap_subtitles(ppu_context* ctx, const struct subtitle_pack* pack)
{
    const uint32_t list = (uint32_t)ctx->gpr[4], count = vm_read32(list), objects = vm_read32(list + 8u);
    uint32_t swapped = 0, kept = 0;
    char first[SUBTITLE_NAME_MAX + 1] = "";
    for (uint32_t i = 0; i < count; i++) {
        const uint32_t obj = vm_read32(objects + i * 4u);
        if (!obj) continue;
        const uint32_t vtable = vm_read32(obj);
        const uint32_t subtitle = is_talk_state(vtable) ? TALK_SUBTITLE : vtable == KZ_GA(RADIO_VTABLE) ? RADIO_SUBTITLE : 0;
        if (!subtitle) continue;
        const uint32_t rep = vm_read32(obj + TALK_NAME), len = vm_read32(rep + STR_LENGTH);
        if (!len || len > SUBTITLE_NAME_MAX) { kept++; continue; }
        char name[SUBTITLE_NAME_MAX + 1];
        for (uint32_t k = 0; k < len; k++) name[k] = (char)vm_read8(rep + STR_CHARS + k);
        name[len] = 0;
        const char* text = subtitle_pack_find(pack, name);
        if (!text) { kept++; continue; }
        set_string(ctx, obj + subtitle, text);
        if (!swapped++) memcpy(first, name, len + 1u);
    }
    if (swapped || kept)
        fprintf(stderr, "[kz] subtitles: %u lines replaced, %u kept (first: %s)\n", swapped, kept, first);
}

void func_000AAE1C(ppu_context* ctx)
{
    static const struct subtitle_pack* const pack = load_pack();
    if (pack) swap_subtitles(ctx, pack);
    func_000AAE1C_lifted(ctx);
}
