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
 *
 * A language chosen on the PC page during a level: when the menu closes (func_00270FB4) the lines in memory are found
 * by their class (ObjectManager::CollectByClass func_000ABFA0) and rewritten the same way. A line reads its text when
 * it starts, so the next one shows it; the one on the screen ends as it began.
 */
#include "native_ppu.h"
#include "../languages_api.h"
#include "../subtitle_pack.h"
#include <stdio.h>
#include <stdlib.h>
#include <map>
#include <mutex>
#include <string>

extern "C" PPU_THREAD_LOCAL void (*g_trampoline_fn)(void*);

#define TALK_NAME 0x0Cu
#define TALK_SUBTITLE 0x1Cu
#define RADIO_SUBTITLE 0x18u
#define RADIO_VTABLE KZ_GA(0x0056AB70u)   /* RadioMessage, which has no subclass */
#define OBJECT_MANAGER 0x0130CF20u   /* gObjectManager */
#define TALK_CLASS 0x013119CCu       /* AITalkState's RTTI */
#define RADIO_CLASS 0x0131E910u      /* RadioMessage's */
#define STR_LENGTH 0x08u
#define STR_CHARS 0x10u

/* The pack of a language (or of the file `path`), read once each and kept; NULL without one. */
static const struct subtitle_pack* pack_of(const std::string& from, bool file)
{
    static std::mutex lock;
    static std::map<std::string, const struct subtitle_pack*> packs;
    std::lock_guard<std::mutex> l(lock);
    const auto known = packs.find(from);
    if (known != packs.end()) return known->second;
    const struct subtitle_pack*& kept = packs[from];
    kept = NULL;
    std::string rows;
    if (file) {
        FILE* f = fopen(from.c_str(), "rb");
        if (!f) { fprintf(stderr, "[kz] subtitles: cannot open %s, the game's stay\n", from.c_str()); return NULL; }
        char buf[1 << 14];
        for (size_t n; rows.size() < (16u << 20) && (n = fread(buf, 1, sizeof buf, f)) > 0;) rows.append(buf, n);
        fclose(f);
    } else {
        rows = kz_subtitle_rows(from);
    }
    struct subtitle_pack* pack = new subtitle_pack();
    if (!subtitle_pack_parse(pack, rows.data(), rows.size()) || !pack->count) {
        fprintf(stderr, "[kz] subtitles: no lines in %s, the game's stay\n", from.c_str());
        subtitle_pack_free(pack);
        delete pack;
        return NULL;
    }
    fprintf(stderr, "[kz] subtitles: %u lines from %s (%u rows skipped, %u letters the game cannot draw, %u cut)\n",
            pack->count, from.c_str(), pack->bad_lines, pack->bad_letters, pack->cut);
    return kept = pack;
}
static const char* pack_file(void) { static const char* const p = getenv("KZ_SUBTITLE_PACK"); return p && *p ? p : NULL; }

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

static void swap_subtitles(ppu_context* ctx, uint32_t list, const struct subtitle_pack* pack)
{
    const uint32_t count = vm_read32(list), objects = vm_read32(list + 8u);
    uint32_t swapped = 0, kept = 0;
    char first[SUBTITLE_NAME_MAX + 1] = "";
    for (uint32_t i = 0; i < count; i++) {
        const uint32_t obj = vm_read32(objects + i * 4u);
        if (!obj) continue;
        const uint32_t vtable = vm_read32(obj);
        const uint32_t subtitle = is_talk_state(vtable) ? TALK_SUBTITLE : vtable == RADIO_VTABLE ? RADIO_SUBTITLE : 0;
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

/* The language of the level's lines in memory, as far as they were read or rewritten here. */
static std::mutex s_applied_lock;
static std::string s_applied;

void func_000AAE1C(ppu_context* ctx)
{
    const std::string want = kz_arriving_subtitles();
    const struct subtitle_pack* const pack = pack_file() ? pack_of(pack_file(), true) : want.empty() ? NULL : pack_of(want, false);
    if (pack) swap_subtitles(ctx, (uint32_t)ctx->gpr[4], pack);
    { std::lock_guard<std::mutex> l(s_applied_lock); s_applied = kz_level_subtitles(); }
    func_000AAE1C_lifted(ctx);
}

/* The level's lines in the language chosen while the menu was open. The menu has its own object manager, so this runs
 * once the level's is back. The objects are asked for anew each time: a list kept here would outlive them. */
static void rewrite_level(ppu_context* ctx)
{
    if (pack_file()) return;
    const std::string want = kz_level_subtitles();
    {
        std::lock_guard<std::mutex> l(s_applied_lock);
        if (want.empty() || want == s_applied) return;
        s_applied = want;
    }
    const uint32_t manager = vm_read32(OBJECT_MANAGER);
    const struct subtitle_pack* const pack = manager ? pack_of(want, false) : NULL;
    if (!pack) return;
    static const uint32_t classes[] = { TALK_CLASS, RADIO_CLASS };
    const ppu_context saved = *ctx;
    /* a list of the game's, { count, room, objects }: made once, so only its objects' room is ever allocated */
    static uint32_t list;
    if (!list) {
        ctx->gpr[1] = saved.gpr[1] - 0x80u;
        vm_write64((uint32_t)ctx->gpr[1], saved.gpr[1]);
        call(ctx, func_00063C8C, 16u, 0);
        list = (uint32_t)ctx->gpr[3];
        *ctx = saved;
        if (!list) return;
        for (uint32_t i = 0; i < 16u; i += 4u) vm_write32(list + i, 0);
    }
    for (const uint32_t cls : classes) {
        vm_write32(list, 0);
        ctx->gpr[1] = saved.gpr[1] - 0x80u;
        vm_write64((uint32_t)ctx->gpr[1], saved.gpr[1]);
        ctx->gpr[5] = list;
        call(ctx, func_000ABFA0, manager, cls);   /* ObjectManager::CollectByClass, subclasses too */
        *ctx = saved;
        swap_subtitles(ctx, list, pack);
    }
    vm_write32(list, 0);
}

/* func_00270FB4: a menu closes (the pause menu, the front end): the level's texts and objects are put back, in the
 * language the menus have now. */
void func_00270FB4(ppu_context* ctx)
{
    func_00270FB4_lifted(ctx);
    while (g_trampoline_fn) { void (*t)(void*) = g_trampoline_fn; g_trampoline_fn = 0; t(ctx); }
    rewrite_level(ctx);
}
