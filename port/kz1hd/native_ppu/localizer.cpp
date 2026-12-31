/*
 * ENHANCEMENT: menu texts from a translation pack (../text_pack.h; language = pack:<id> in kz1hd_pc.ini). See
 * native_ppu.h.
 *
 * The menus, objectives, tutorials and notices name their texts ("$PauseMenu.Resume"). Localizer::LoadSimpleText
 * func_001A8C4C(r3 localizer, r4 -> String, the table's name) reads Localized/<language>/<table>/SimpleText.dat into a
 * hash table: localizer +0x14 its entries {u32 hash, bit 31 = used; String key; String text}, +0x1C their number less
 * one. It returns 1 when the file was read. Afterwards each text the pack has takes the place of the one just read, so
 * a text the pack lacks stays in the language the pack is based on. One the game could not show (tp::fits: other
 * values to fill in, an open "<") is left out too.
 *
 * The game reads a table when a menu or a level asks for it. When the language changes, KZLocalizer::SetLanguageName
 * func_00242D90 (the one at game +0xC4) reads all of them again, but only for another language than the one it has; a
 * pack and its base are one language to it. kz_menu_texts_reload empties the name first (+0x08), so it always does.
 */
#include "guest_string.h"
#include "../languages_api.h"
#include "../text_pack.h"
#include <stdio.h>
#include <atomic>

#define LOCALIZER_ENTRIES 0x14u
#define LOCALIZER_MASK 0x1Cu
#define ENTRY_SIZE 12u
#define GAME_POINTER 0x00828734u
#define GAME_LOCALIZER 0xC4u
#define LOCALIZER_LANGUAGE 0x08u

void func_001A8C4C(ppu_context* ctx)
{
    const uint32_t localizer = (uint32_t)ctx->gpr[3], table_ea = (uint32_t)ctx->gpr[4];
    const kz_menu_pack_texts pack = kz_menu_pack();
    const std::string table = pack.pack ? guest_string(table_ea, 64) : std::string();   /* before the call: r4 is volatile */
    func_001A8C4C_lifted(ctx);
    guest_finish(ctx);
    if (!pack.pack || !(uint32_t)ctx->gpr[3]) return;
    const uint32_t entries = vm_read32(localizer + LOCALIZER_ENTRIES), mask = vm_read32(localizer + LOCALIZER_MASK);
    if (!entries || mask >= 65536u) return;   /* the largest table has 889 texts */
    unsigned replaced = 0, left = 0;
    for (uint32_t i = 0; i <= mask; i++) {
        const uint32_t e = entries + i * ENTRY_SIZE;
        if (!(vm_read32(e) >> 31)) continue;
        const std::string* text = pack.texts->menu_text(table, guest_string(e + 4u, 128));
        if (!text) continue;
        if (!tp::fits(guest_string(e + 8u, 4096), *text)) { left++; continue; }
        guest_set_string(ctx, e + 8u, text->c_str());
        replaced++;
    }
    fprintf(stderr, "[kz] menus: %s: %u texts from %s", table.c_str(), replaced, pack.pack->id.c_str());
    if (left) fprintf(stderr, ", %u left out (their %% codes or < > differ from the game's)", left);
    fputc('\n', stderr);
}

static std::atomic<unsigned> s_loaded;   /* the pack generation the level's tables were last read with */

/* Every text table in memory, read again in `language` (the game's name), with the pack chosen now. */
void kz_menu_texts_reload(ppu_context* ctx, const char* language)
{
    const uint32_t game = vm_read32(GAME_POINTER);
    if (!game) return;
    const uint32_t localizer = game + GAME_LOCALIZER, n = (uint32_t)strlen(language) + 1u;
    const ppu_context saved = *ctx;
    const uint32_t sp = (uint32_t)saved.gpr[1] - 0x100u;   /* a frame with room for the name (at most 10 letters) */
    if (n > 0x60u) return;
    vm_write64(sp, saved.gpr[1]);
    ctx->gpr[1] = sp;
    for (uint32_t i = 0; i < n; i++) vm_write8(sp + 0x80u + i, (uint8_t)language[i]);
    guest_set_string(ctx, localizer + LOCALIZER_LANGUAGE, "");
    guest_call(ctx, func_00242D90, localizer, sp + 0x80u);
    *ctx = saved;
}

/* A menu closed (subtitle.cpp, func_00270FB4) and the level's own tables are back, read before the menu opened: with
 * another pack since then they are read again. */
void kz_menu_texts_after_menu(ppu_context* ctx)
{
    const unsigned gen = kz_menu_pack_gen();
    const uint32_t game = vm_read32(GAME_POINTER);
    if (s_loaded.exchange(gen) == gen || !game) return;
    const std::string language = guest_string(game + GAME_LOCALIZER + LOCALIZER_LANGUAGE, 32);
    if (!language.empty()) kz_menu_texts_reload(ctx, language.c_str());
}
