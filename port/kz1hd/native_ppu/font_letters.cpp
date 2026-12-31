/*
 * ENHANCEMENT: Polish and Cyrillic letters in the game's fonts, for the translation packs (../letters.h). See
 * native_ppu.h.
 *
 * The game's texts are drawn with 15 fonts of the EBOOT's data. func_00050540(r3 font) readies one, once, at the
 * start (its one caller is func_00050D84): it makes a texture of the font's size and copies the picture into it. The
 * font: +0x04 u16 width, +0x06 u16 height, +0x08 -> the picture, a byte per pixel, +0x0C the texture (0 before),
 * +0x30 the 256 glyph records. The letters are drawn into a copy of the picture here first (../letter_glyphs.h), the
 * records and the size follow it, and the game's own code uploads it. The copy is freed again: the game reads the
 * picture only there.
 *
 * Only with a translation pack in the folder; without one the fonts are the game's, byte for byte.
 * KZ_FONT_LETTERS=0 (default 1) leaves them alone with a pack too: those letters then draw nothing.
 */
#include "guest_string.h"
#include "../languages_api.h"
#include "../letter_fonts.h"
#include "../letter_glyphs.h"
#include "../text_pack.h"
#include <stdio.h>
#include <stdlib.h>

#define FONT_WIDTH 0x04u
#define FONT_HEIGHT 0x06u
#define FONT_PICTURE 0x08u
#define FONT_TEXTURE 0x0Cu
#define FONT_GLYPHS 0x30u

static const std::vector<stbtt_fontinfo>& letter_fonts(void)
{
    static const std::vector<stbtt_fontinfo> fonts = [] {
        std::vector<stbtt_fontinfo> v;
        for (const unsigned char* d : kz_letter_fonts) {
            stbtt_fontinfo f;
            if (stbtt_InitFont(&f, d, 0)) v.push_back(f);
        }
        return v;
    }();
    return fonts;
}

void func_00050540(ppu_context* ctx)
{
    static const bool on = [] { const char* e = getenv("KZ_FONT_LETTERS"); return !(e && *e == '0') && !kz_packs().empty(); }();
    const uint32_t font = (uint32_t)ctx->gpr[3], picture = on ? vm_read32(font + FONT_PICTURE) : 0;
    if (!picture || vm_read32(font + FONT_TEXTURE)) { func_00050540_lifted(ctx); return; }

    lg::Font f;
    f.w = vm_read16(font + FONT_WIDTH);
    f.h = vm_read16(font + FONT_HEIGHT);
    f.px.assign(vm_base + picture, vm_base + picture + (size_t)f.w * f.h);
    memcpy(f.rec, vm_base + font + FONT_GLYPHS, sizeof f.rec);
    lg::Style style;
    uint32_t copy = 0;
    if (lg::add(f, letter_fonts(), &style)) {
        const ppu_context saved = *ctx;
        guest_call(ctx, func_00063C8C, (uint32_t)f.px.size(), 0);
        copy = (uint32_t)ctx->gpr[3];
        *ctx = saved;
    }
    static int said, failed;
    if (!copy) {
        if (!failed++) fprintf(stderr, "[kz] fonts: the letters for the translation packs could not be added to 0x%08x\n", font);
        func_00050540_lifted(ctx);
        return;
    }
    memcpy(vm_base + copy, f.px.data(), f.px.size());
    memcpy(vm_base + font + FONT_GLYPHS, f.rec, sizeof f.rec);
    vm_write16(font + FONT_HEIGHT, (uint16_t)f.h);
    vm_write32(font + FONT_PICTURE, copy);
    func_00050540_lifted(ctx);
    guest_finish(ctx);
    vm_write32(font + FONT_PICTURE, picture);
    const ppu_context saved = *ctx;
    guest_call(ctx, func_00063190, copy, 0);
    *ctx = saved;
    if (!said++) fprintf(stderr, "[kz] fonts: Polish and Cyrillic letters added for the translation packs (the first: %dx%d, weight %d, ink %.2f)\n",
                         f.w, f.h, style.weight, style.ink);
}
