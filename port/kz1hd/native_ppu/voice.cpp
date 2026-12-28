/*
 * ENHANCEMENT: the voices in another language than the menus (../languages.h, voice_language in kz1hd_pc.ini). See
 * native_ppu.h.
 *
 * The game has one language name, the String at +0xCC of the game object (*0x828734), and reads it for the menus'
 * texts and for speech. Speech uses it in two places, and only these two are given the voices' language here:
 *
 * func_0020B7BC(r3 GamePlayInfo, r4 kind, r5 C text, r6 0) GamePlayInfo::QueueLump queues a level's lumps and is the
 * only place that replaces $Language$: "$Language$.Story.Level_1_1", "$Language$.Multiplayer.Conversations",
 * "ISA.3rd.Luger.$Language$" (the shouts in a fight). It gets the text with the name already in it.
 *
 * func_001EFCE4 EntityResource_FindSounds looks an entity's shouts up as "<entity>.<language>", so it must ask for the
 * lumps queued above: the String at +0xCC is the voices' one while it runs.
 *
 * The lumps come with the level, so another language chosen in the pause menu, for the voices or for the menus they
 * follow, is heard from the next load on; until then the second function keeps asking for the loaded one.
 *
 * The movies' sound is chosen in ../sail.cpp; their lump (<language>.Cutscenes) only holds subtitles (subtitle.cpp).
 * KZ_VOICE_LANGUAGE (../languages.cpp; default none): without it, and with the menus as they were when
 * the level loaded, both calls are the lifted code with its own arguments.
 */
#include "native_ppu.h"
#include "../languages.h"
#include "../languages_api.h"
#include <map>
#include <stdio.h>
#include <string>

extern "C" PPU_THREAD_LOCAL void (*g_trampoline_fn)(void*);

#define GAME_OBJECT 0x00828734u
#define GAME_LANGUAGE 0xCCu

/* Room on the guest's stack under the caller's frame: returns its address; the caller restores r1. */
static uint32_t guest_frame(ppu_context* ctx, uint32_t bytes)
{
    const uint32_t sp = (uint32_t)ctx->gpr[1], at = sp - ((0x80u + bytes + 15u) & ~15u);
    ctx->gpr[1] = at;
    vm_write64(at, sp);
    return at + 0x80u;   /* above the back chain and the area a callee may save into */
}

static void put_text(uint32_t ea, const std::string& s)
{
    for (size_t i = 0; i <= s.size(); i++) vm_write8(ea + (uint32_t)i, (uint8_t)s.c_str()[i]);
}

static void finish(ppu_context* ctx) { while (g_trampoline_fn) { void (*t)(void*) = g_trampoline_fn; g_trampoline_fn = 0; t(ctx); } }

/* A String of the game's (up to 63 characters), empty for none. */
static std::string string_at(uint32_t ea)
{
    std::string out;
    const uint32_t rep = vm_read32(ea), n = rep ? vm_read32(rep + 0x08u) : 0;
    for (uint32_t i = 0; i < n && i < 63u; i++) out += (char)vm_read8(rep + 0x10u + i);
    return out;
}
static std::string menus_language(void)
{
    const uint32_t game = vm_read32(GAME_OBJECT);
    return game ? string_at(game + GAME_LANGUAGE) : std::string();
}

void func_0020B7BC(ppu_context* ctx)
{
    char name[256];
    uint32_t n = 0;
    if (ctx->gpr[5]) while (n < sizeof name - 1 && (name[n] = (char)vm_read8((uint32_t)ctx->gpr[5] + n))) n++;
    name[n] = 0;
    const std::string chosen = kz_voice_language(), voice = chosen.empty() ? menus_language() : chosen;
    const std::string lump = n < sizeof name - 1 ? lang::speech_lump(name, voice) : std::string();
    if (!lump.empty()) kz_level_voices_set(voice);   /* the level about to load speaks this one until the next load */
    if (lump.empty() || chosen.empty()) { func_0020B7BC_lifted(ctx); return; }
    static std::string said;
    if (said != voice) { said = voice; fprintf(stderr, "[kz] voices: %s (first lump: %s)\n", voice.c_str(), lump.c_str()); }
    const uint64_t sp = ctx->gpr[1];
    const uint32_t text = guest_frame(ctx, (uint32_t)lump.size() + 1u);
    put_text(text, lump);
    ctx->gpr[5] = text;
    func_0020B7BC_lifted(ctx);
    finish(ctx);
    ctx->gpr[1] = sp;
}

/* A voices' language as a String block of the game's, one per language, never freed. */
static uint32_t voice_block(ppu_context* ctx, const std::string& voice)
{
    static std::map<std::string, uint32_t> blocks;
    uint32_t& block = blocks[voice];
    if (!block) {
        const ppu_context saved = *ctx;   /* the call may change LR, CTR, CR and the volatile registers: put all back */
        const uint32_t at = guest_frame(ctx, 16u + (uint32_t)voice.size() + 1u);
        put_text(at + 16u, voice);
        ctx->gpr[3] = at;
        ctx->gpr[4] = at + 16u;
        ctx->lr = KZ_GA(0x001EFCE4);   /* any guest address: the body returns to the host */
        func_0001479C(ctx);            /* String::FromCStr */
        finish(ctx);
        block = vm_read32(at);
        *ctx = saved;
    }
    return block;
}

void func_001EFCE4(ppu_context* ctx)
{
    const std::string voice = kz_level_voices();
    if (voice.empty() || voice == menus_language()) { func_001EFCE4_lifted(ctx); return; }
    const uint32_t name = vm_read32(GAME_OBJECT) + GAME_LANGUAGE, block = voice_block(ctx, voice), own = vm_read32(name);
    vm_write32(name, block);
    func_001EFCE4_lifted(ctx);
    finish(ctx);
    vm_write32(name, own);
}
