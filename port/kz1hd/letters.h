/*
 * ENHANCEMENT: letters the game's fonts lack, for the translation packs (text_pack.h): Russian, Ukrainian, Bulgarian
 * and Polish. The game draws one byte per letter, and its fonts have ASCII and most of Latin-1 at the same places
 * (158 glyphs, the same ones in all 15 fonts). This header says which byte draws which letter:
 *
 *   kDrawn  letters the port draws into the fonts (letter_glyphs.h, native_ppu/font_letters.cpp), at bytes that draw
 *           nothing in the game, and at five that no language of the game uses: A9 (c), DD, F0, FD, FF
 *   kSame   letters that look like one the fonts have: Cyrillic A is the Latin A
 *   kPlain  signs written with plain ones: typographic quotes, dashes, spaces, the letters of those five bytes
 *
 * AA and B4 draw nothing either but are left free: the European edition's Italian and Dutch subtitles hold them in
 * three lines each, which would show a wrong letter (its archive, 2026-12-31).
 *
 * So the texts of every language of the game, and of a pack in one of its letters, stay as they are, and all packs
 * use one table: another language can be chosen while the game runs. tools/letters.py reads this table for the tools.
 */
#pragma once
#include <stdint.h>
#include <string.h>

struct kz_letter { uint16_t cp; uint8_t byte; };
struct kz_plain { uint16_t cp; const char* text; };   /* never longer than the letter's own UTF-8 */

/* table: drawn */
static const struct kz_letter kDrawn[] = {
    { 0x0411, 0x80 }, { 0x0413, 0x81 }, { 0x0414, 0x82 }, { 0x0416, 0x83 }, { 0x0417, 0x84 }, { 0x0418, 0x85 },
    { 0x0419, 0x86 }, { 0x041B, 0x87 }, { 0x041F, 0x88 }, { 0x0423, 0x89 }, { 0x0424, 0x8A }, { 0x0426, 0x8B },
    { 0x0427, 0x8C }, { 0x0428, 0x8D }, { 0x0429, 0x8E }, { 0x042A, 0x8F }, { 0x042B, 0x90 }, { 0x042C, 0x91 },
    { 0x042D, 0x92 }, { 0x042E, 0x93 }, { 0x042F, 0x94 }, { 0x0431, 0x95 }, { 0x0432, 0x96 }, { 0x0433, 0x97 },
    { 0x0434, 0x98 }, { 0x0436, 0x99 }, { 0x0437, 0x9A }, { 0x0438, 0x9B }, { 0x0439, 0x9C }, { 0x043A, 0x9D },
    { 0x043B, 0x9E }, { 0x043C, 0x9F }, { 0x043D, 0xA2 }, { 0x043F, 0xA3 }, { 0x0442, 0xA4 }, { 0x0444, 0xA5 },
    { 0x0446, 0xA6 }, { 0x0447, 0xA7 }, { 0x0448, 0xA8 }, { 0x0449, 0x7F }, { 0x044A, 0xAC }, { 0x044B, 0xAD },
    { 0x044C, 0xAF }, { 0x044D, 0xB1 }, { 0x044E, 0xB2 }, { 0x044F, 0xB3 },
    { 0x0104, 0xA9 }, { 0x0105, 0xB5 }, { 0x0106, 0xB6 }, { 0x0107, 0xB7 }, { 0x0118, 0xB8 }, { 0x0119, 0xB9 },
    { 0x0141, 0xBC }, { 0x0142, 0xBD }, { 0x0143, 0xBE }, { 0x0144, 0xC6 }, { 0x015A, 0xD0 }, { 0x015B, 0xD7 },
    { 0x0179, 0xDE }, { 0x017A, 0xE6 }, { 0x017B, 0xF7 }, { 0x017C, 0xFE },
    { 0x0404, 0xDD }, { 0x0454, 0xF0 }, { 0x0490, 0xFD }, { 0x0491, 0xFF },
};
/* table: same */
static const struct kz_letter kSame[] = {
    { 0x0401, 0xCB }, { 0x0451, 0xEB }, { 0x0406, 'I' }, { 0x0456, 'i' }, { 0x0407, 0xCF }, { 0x0457, 0xEF },
    { 0x0410, 'A' }, { 0x0412, 'B' }, { 0x0415, 'E' }, { 0x041A, 'K' }, { 0x041C, 'M' }, { 0x041D, 'H' },
    { 0x041E, 'O' }, { 0x0420, 'P' }, { 0x0421, 'C' }, { 0x0422, 'T' }, { 0x0425, 'X' }, { 0x0430, 'a' },
    { 0x0435, 'e' }, { 0x043E, 'o' }, { 0x0440, 'p' }, { 0x0441, 'c' }, { 0x0443, 'y' }, { 0x0445, 'x' },
};
/* table: plain */
static const struct kz_plain kPlain[] = {
    { 0x00A0, " " }, { 0x202F, " " }, { 0x2011, "-" }, { 0x2212, "-" }, { 0x2013, "-" }, { 0x2014, "-" }, { 0x00B7, "-" }, { 0x00B4, "'" }, { 0x00D7, "x" },
    { 0x2018, "'" }, { 0x2019, "'" }, { 0x201A, "'" }, { 0x02BC, "'" }, { 0x201C, "\"" }, { 0x201D, "\"" },
    { 0x201E, "\"" }, { 0x2026, "..." }, { 0x0152, "OE" }, { 0x0153, "oe" }, { 0x00C6, "AE" }, { 0x00E6, "ae" },
    { 0x00AA, "a" }, { 0x00BA, "o" }, { 0x00A9, "c" }, { 0x00DD, "Y" }, { 0x00F0, "d" }, { 0x00FD, "y" }, { 0x00FF, "y" },
};
/* table: end */

/* The Latin-1 letters the fonts have beyond ASCII, less the five that kDrawn takes. */
static inline int kz_letter_kept(uint32_t cp)
{
    if (cp < 0xC0) return cp == 0xA1 || cp == 0xAB || cp == 0xAE || cp == 0xB0 || cp == 0xBB || cp == 0xBF;
    return cp <= 0xFE && cp != 0xC6 && cp != 0xD0 && cp != 0xD7 && cp != 0xDD && cp != 0xDE && cp != 0xE6 && cp != 0xF0 &&
           cp != 0xF7 && cp != 0xFD && cp != 0xFE;
}

/* Writes what draws the letter cp to out (at most 3 bytes, no end mark) and returns how many; 0 for a letter that
 * cannot be drawn. */
static inline unsigned kz_letter_bytes(uint32_t cp, char* out)
{
    if (cp < 0x80 || kz_letter_kept(cp)) { *out = (char)cp; return 1; }
    for (size_t i = 0; i < sizeof kDrawn / sizeof *kDrawn; i++) if (kDrawn[i].cp == cp) { *out = (char)kDrawn[i].byte; return 1; }
    for (size_t i = 0; i < sizeof kSame / sizeof *kSame; i++) if (kSame[i].cp == cp) { *out = (char)kSame[i].byte; return 1; }
    for (size_t i = 0; i < sizeof kPlain / sizeof *kPlain; i++) {
        if (kPlain[i].cp != cp) continue;
        const unsigned n = (unsigned)strlen(kPlain[i].text);
        memcpy(out, kPlain[i].text, n);
        return n;
    }
    return 0;
}

/* UTF-8 to the game's bytes, from in (n bytes) to out, which may be in: the result is never longer. A letter that
 * cannot be drawn, and a broken one, becomes "?" and is counted in bad. Returns the length; no end mark is written. */
static inline size_t kz_letters_encode(const char* in, size_t n, char* out, uint32_t* bad)
{
    size_t o = 0;
    for (size_t i = 0; i < n;) {
        const unsigned char c = (unsigned char)in[i++];
        if (c < 0x80) { out[o++] = (char)c; continue; }
        unsigned more = c < 0xC0 ? 0 : c < 0xE0 ? 1 : c < 0xF0 ? 2 : 3;
        uint32_t cp = more ? c & (0x3Fu >> more) : 0;
        const int stray = !more;
        while (more && i < n && ((unsigned char)in[i] & 0xC0) == 0x80) { cp = cp << 6 | ((unsigned char)in[i++] & 0x3Fu); more--; }
        char b[4];
        const unsigned len = stray || more || cp < 0x80 ? 0 : kz_letter_bytes(cp, b);
        if (len) { memcpy(out + o, b, len); o += len; }
        else { out[o++] = '?'; if (bad) ++*bad; }
    }
    return o;
}
