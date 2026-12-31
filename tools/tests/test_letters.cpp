/* The letters the port adds to the game's fonts (port/kz1hd/letters.h, letter_glyphs.h): the table, UTF-8 to the
 * game's bytes, and the glyphs drawn into a font made here in the game's layout from one of our own files. No game
 * data. With the path of a decrypted EBOOT.elf of the US edition as argument it also tries the game's 15 fonts and
 * says how near the drawn letters come. */
#include "letter_glyphs.h"
#include <cstdio>
#include <cstring>
#include <fstream>
#include <iterator>
#include <set>
#include <string>

static int fails;
static void check(bool ok, const char* what) { if (!ok) { fails++; std::printf("FAIL: %s\n", what); } }

static std::string enc(const std::string& s, uint32_t* bad = nullptr)
{
    std::string o(s.size(), 0);
    o.resize(kz_letters_encode(s.data(), s.size(), o.data(), bad));
    return o;
}
static std::vector<unsigned char> file(const std::string& p)
{
    std::ifstream f(p, std::ios::binary);
    return { std::istreambuf_iterator<char>(f), {} };
}

/* A font in the game's layout: ASCII and Latin-1 as `t` draws them, 256 wide. */
static lg::Font made(const stbtt_fontinfo& t, float cap)
{
    lg::Font f;
    f.w = f.h = 256;
    f.px.assign(256 * 256, 0);
    int x0, y0, x1, y1;
    stbtt_GetCodepointBox(&t, 'H', &x0, &y0, &x1, &y1);
    const float s = cap / (float)y1;
    int u = 0, v = 0, high = 0;
    for (int c = 0x20; c < 0x7F; c++) {
        const lg::Glyph g = lg::draw(t, c, s * 0.9f, s);
        int a, l;
        stbtt_GetCodepointHMetrics(&t, c, &a, &l);
        lg::Record r{};
        r.adv = (int16_t)std::lround(a * s * 0.9f * 128);
        if (g.w) {
            if (u + g.w > f.w) { u = 0; v += high; high = 0; }
            for (int y = 0; y < g.h; y++) std::copy_n(g.px.data() + y * g.w, g.w, f.px.data() + (v + y) * f.w + u);
            r.u0 = (uint16_t)u; r.v0 = (uint16_t)v; r.u1 = (uint16_t)(u + g.w); r.v1 = (uint16_t)(v + g.h);
            r.x = (int16_t)(g.x * 128 + 300); r.y = (int16_t)((20 + g.y) * 128 + 40);   /* as the game's, right of the middle and between rows */
            u += g.w; high = std::max(high, g.h);
        }
        r.kern_first = 'A'; r.kern_count = 3; r.kern = 7;
        lg::write(f.rec + c * lg::kRecord, r);
    }
    return f;
}

static void eboot(const char* path, const std::vector<stbtt_fontinfo>& fonts)
{
    const std::vector<unsigned char> d = file(path);
    auto be = [&](size_t o, int n) { uint64_t v = 0; while (n--) v = v << 8 | d.at(o++); return v; };
    auto off = [&](uint64_t a) {
        for (unsigned i = 0; i < be(56, 2); i++) {
            const size_t p = be(32, 8) + i * 56;
            if (be(p, 4) == 1 && a >= be(p + 16, 8) && a < be(p + 16, 8) + be(p + 32, 8)) return (size_t)(be(p + 8, 8) + a - be(p + 16, 8));
        }
        return (size_t)0;
    };
    for (const uint32_t a : { 0x7B6850u, 0x7CF830u, 0x5FD060u, 0x612660u, 0x637C60u, 0x65D250u, 0x682850u, 0x6A7E50u, 0x6CD450u,
                              0x712A50u, 0x738070u, 0x74D670u, 0x762C70u, 0x778270u, 0x79D870u }) {
        const size_t o = off(a);
        lg::Font f;
        f.w = (int)be(o + 4, 2); f.h = (int)be(o + 6, 2);
        const size_t p = off(be(o + 8, 4));
        f.px.assign(d.begin() + (long)p, d.begin() + (long)(p + (size_t)f.w * f.h));
        std::copy_n(d.begin() + (long)o + 0x30, sizeof f.rec, f.rec);
        for (const kz_letter& l : kDrawn) {   /* the bytes are free, but for the five */
            const lg::Record r = f.at(l.byte);
            if (r.u1 > r.u0 && !(l.byte == 0xA9 || l.byte == 0xDD || l.byte == 0xF0 || l.byte == 0xFD || l.byte == 0xFF)) check(false, "a byte the game draws");
        }
        const int h = f.h;
        lg::Style s;
        check(lg::add(f, fonts, &s), "a font of the game takes the letters");
        std::printf("0x%06x %dx%d -> %d, weight %d, width x%.2f, ink %.2f, baseline %.2f, shift %.2f\n", a, f.w, h, f.h, s.weight, (double)(s.sx / s.sy), s.ink, s.base / 128.0, s.shift / 128.0);
        check(s.ink > 0.8 && s.ink < 1.2, "the letters are as heavy as the game's");
    }
}

int main(int argc, char** argv)
{
    const std::string assets = argv[1];
    if (assets == "list") {   /* every letter of the first plane it can draw, for the comparison with tools/letters.py */
        char b[4];
        for (uint32_t c = 0x80; c < 0x10000u; c++) if (kz_letter_bytes(c, b)) std::printf("%x\n", c);
        return 0;
    }
    /* the table */
    std::set<int> bytes, cps;
    for (const kz_letter& l : kDrawn) {
        bytes.insert(l.byte); cps.insert(l.cp);
        check(l.byte >= 0x7F && l.byte != 0xAA && l.byte != 0xB4 && !kz_letter_kept(l.byte), "a drawn letter takes no byte of a letter that stays");
    }
    check(bytes.size() == std::size(kDrawn), "each byte once");
    for (const kz_letter& l : kSame) cps.insert(l.cp);
    check(cps.size() == std::size(kDrawn) + std::size(kSame), "each letter once");
    for (int c = 0x410; c < 0x450; c++) check(cps.count(c), "all of the Russian alphabet");
    for (const kz_plain& p : kPlain) check(std::strlen(p.text) <= (p.cp < 0x800 ? 2u : 3u), "a plain text is never longer than the letter");

    uint32_t bad = 0;
    check(enc("Abc \xC3\xA9\xC3\xA3\xC3\x91 \xC2\xBF\xC2\xAB\xC2\xBB", &bad) == "Abc \xE9\xE3\xD1 \xBF\xAB\xBB" && !bad, "the game's own languages stay Latin-1");
    check(enc("\xD0\x9C\xD0\xB8\xD1\x80 \xE2\x80\x94 \xD1\x91\xD0\xB6", &bad) == "M\x9Bp - \xEB\x99" && !bad, "Russian");
    check(enc("\xC5\xBB\xC3\xB3\xC5\x82w \xE2\x80\x9E" "a\xE2\x80\x9D\xE2\x80\xA6", &bad) == "\xF7\xF3\xBDw \"a\"..." && !bad, "Polish");
    check(enc("\xD0\x87\xD2\x91\xD1\x94", &bad) == "\xCF\xFF\xF0" && !bad, "Ukrainian");
    check(enc("zo\xC2\xB4n \xD1\x89", &bad) == "zo'n \x7F" && !bad, "an accent alone, and the letter at 7F");
    check(enc("\xE6\x97\xA5\xF0\x9F\x98\x80\xC4\x9F", &bad) == "???" && bad == 3, "letters it cannot draw");
    bad = 0;
    check(enc("a\x80\xC3", &bad) == "a??" && bad == 2, "broken UTF-8");
    check(enc("\xC1\x81\xC2\x85", &bad) == "??", "an overlong and a control letter");

    /* the glyphs */
    std::vector<std::vector<unsigned char>> data;
    std::vector<stbtt_fontinfo> fonts;
    for (const char* w : { "Regular", "Semibold", "Bold", "Heavy", "Black" }) {
        data.push_back(file(assets + "/Letters-" + w + ".ttf"));
        stbtt_fontinfo t;
        if (data.back().empty() || !stbtt_InitFont(&t, data.back().data(), 0)) { check(false, "the font opens"); return 1; }
        for (const int c : cps) check(stbtt_FindGlyphIndex(&t, c), "the font has every letter");
        fonts.push_back(t);
    }
    for (int w = 0; w < 5; w++) {
        const lg::Font was = made(fonts[(size_t)w], 22);
        lg::Font f = was;
        lg::Style s;
        check(lg::add(f, fonts, &s), "the letters are added");
        check(s.weight == w, "the weight is found");
        check(std::fabs(s.ink - 1) < 0.03 && std::fabs(s.sx / s.sy - 0.9) < 0.02 && s.base == 20 * 128 + 40 && std::abs(s.shift - 300) <= 13, "size, width, baseline and place");
        check(f.w == was.w && !(f.h & (f.h - 1)) && f.px.size() == (size_t)f.w * f.h, "the picture grew to a power of two");
        bool same = true;
        for (int c = 0; c < 256; c++) {
            const lg::Record a = was.at((unsigned)c), b = f.at((unsigned)c);
            if (bytes.count(c)) {
                check(b.u1 > b.u0 && b.u1 <= f.w && b.v1 > b.v0 && b.v1 <= f.h && b.adv > 0 && !b.kern_count, "a drawn letter's record");
                double sum = 0;
                for (int y = b.v0; y < b.v1; y++) for (int x = b.u0; x < b.u1; x++) sum += f.px[(size_t)y * f.w + x];
                check(sum > 0, "a drawn letter has ink");
            } else same = same && !std::memcmp(was.rec + c * lg::kRecord, f.rec + c * lg::kRecord, lg::kRecord) && a.adv == b.adv;
        }
        int row = 0;
        for (int c = 0; c < 256; c++) row = std::max(row, (int)was.at((unsigned)c).v1);
        check(same && std::equal(was.px.begin(), was.px.begin() + (long)row * was.w, f.px.begin()), "the font's own letters did not change");
        const lg::Record ya = f.at(0x94), H = f.at('H');   /* the last Russian letter, as high as the H */
        check(std::abs((ya.v1 - ya.v0) - (H.v1 - H.v0)) <= 1 && std::abs(ya.y - H.y) <= 128, "on the line and as high as its capitals");
    }
    lg::Font none;
    check(!lg::add(none, fonts), "an empty font is left alone");
    lg::Font odd = made(fonts[0], 22);
    lg::Record r = odd.at('H'); r.v1 = 9999; lg::write(odd.rec + 'H' * lg::kRecord, r);
    check(!lg::add(odd, fonts), "a record outside the picture is refused");
    if (argc > 2) eboot(argv[2], fonts);
    std::printf(fails ? "%d failed\n" : "letters: ok\n", fails);
    return fails != 0;
}
