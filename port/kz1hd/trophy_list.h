// The Trophies page's data (docs/dev/trophies.md, stage 3): the 59 rows in the TRP's order, their words in the game's
// language, and the Lua that hands them to the page (pcoptions.cpp). ENHANCEMENT: the PS3 game has no such page (the
// console's system software listed the trophies). Header-only and free of the game, so a host test checks it
// (tools/tests/test_trophy_list.cpp).
#pragma once

#include <atomic>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

#include "ui_text_table.h"

#define UI_NAME(s) s   // a text of ui_text.tsv looked up later: tools/ui_text.py looks for it

namespace tl {

// The grades as sceNpTrophy numbers them (SCE_NP_TROPHY_GRADE_*), so this header needs none of the HLE's.
enum { kPlatinum = 1, kGold = 2, kSilver = 3, kBronze = 4 };

// The words the notice and the page show, in the language the game is told (PS3_LANG, a CELL_SYSUTIL_LANG_* number
// or its code, as sceNpTrophy picks the TRP's names), English for the others. They are rows of ui_text.tsv like the
// PC page's texts, UTF-8.
struct Words {
    const char *trophy, *trophies, *grade[4];   // grade: bronze, silver, gold, platinum
    const char *locked, *hidden, *page;   // page: the menus' item
    const char* missing;   // the page without a trophy set (no TROPHY.TRP; docs/GETTING-FILES.md)
};

// The Words with each text as get(English text) gives it.
template <class Get>
Words make_words(Get&& get)
{
    return { get(UI_NAME("TROPHY")), get(UI_NAME("TROPHIES")),
             { get(UI_NAME("BRONZE")), get(UI_NAME("SILVER")), get(UI_NAME("GOLD")), get(UI_NAME("PLATINUM")) },
             get(UI_NAME("Locked")), get(UI_NAME("Hidden trophy")), get(UI_NAME("Trophies")),
             get(UI_NAME("Trophy set not found: see GETTING-FILES")) };
}

// The text in column c of ui_text.tsv, UTF-8; the English one for an empty cell or a text without a row.
inline const char* ui_cell(const char* en, int c)
{
    for (const auto& row : kUiText)
        if (!std::strcmp(row[0], en)) return row[c] && *row[c] ? row[c] : row[0];
    return en;
}

// The table's column for PS3_LANG's form ("fr", "FR", "2"); 0, English, for one it lacks or none.
inline int ui_column(const char* lang)
{
    static const char* const codes[] = { "ja", "en", "fr", "es", "de", "it", "nl", "pt", "ru", "ko", "zh-t", "zh-s",
                                         "fi", "sv", "da", "no", "pl", "pt-br", "en-gb", "tr" };   // CELL_SYSUTIL_LANG_*
    if (!lang || !*lang) return 0;
    char* end = nullptr;
    const long n = std::strtol(lang, &end, 10);
    if (end && !*end) lang = n >= 0 && n < (long)(sizeof codes / sizeof *codes) ? codes[n] : "";
    for (int c = 1; c < kUiCols; c++) {
        const char *a = lang, *b = kUiCodes[c];
        while (*a && *b && (*a >= 'A' && *a <= 'Z' ? *a + 32 : *a) == *b) { a++; b++; }
        if (!*a && !*b) return c;
    }
    return 0;
}

inline const Words& words_for(const char* lang)
{
    static const std::vector<Words> all = [] {
        std::vector<Words> v;
        for (int c = 0; c < kUiCols; c++) v.push_back(make_words([c](const char* en) { return ui_cell(en, c); }));
        return v;
    }();
    return all[(size_t)ui_column(lang)];
}

// The language chosen while the game runs (a string that stays, null until then), over PS3_LANG; and over both the
// words of a translation pack (text_pack.h; never freed, the notice's thread may still hold them).
inline std::atomic<const char*> g_lang{ nullptr };
inline std::atomic<const Words*> g_pack_words{ nullptr };
inline const Words& words()
{
    if (const Words* p = g_pack_words.load()) return *p;
    const char* l = g_lang.load();
    return words_for(l ? l : std::getenv("PS3_LANG"));
}

inline int grade_index(int g) { return g == kPlatinum ? 3 : g == kGold ? 2 : g == kSilver ? 1 : 0; }

// One trophy as the page needs it (the HLE's ps3_trophy_def, copied by the caller).
struct Def {
    int id, grade;
    bool hidden, unlocked;
    uint64_t timestamp;   // UNIX seconds, 0 = locked
    std::string name, detail;
};

struct Row {
    std::string label;    // "BRONZE   Burn Baby Burn"
    std::string value;    // the unlock date, or "Locked"
    std::string detail;   // the description (the hidden word for a hidden one still locked)
};

struct Page {
    int got = 0, total = 0;
    std::vector<Row> rows;   // in the TRP's order (by id)
};

// date(t) writes the unlock day for UNIX seconds t (the port passes the local day; the test UTC)
template <class DateFn>
Page build(const std::vector<Def>& defs, const Words& w, DateFn&& date)
{
    Page p;
    p.total = (int)defs.size();
    for (const Def& d : defs) {
        p.got += d.unlocked;
        Row r;
        const bool masked = d.hidden && !d.unlocked;
        // three spaces between grade and name: the menu's font has no middle dot (it showed nothing)
        r.label = std::string(w.grade[grade_index(d.grade)]) + "   " + (masked ? w.hidden : d.name);
        r.value = d.unlocked && d.timestamp ? date(d.timestamp) : d.unlocked ? std::string("-") : std::string(w.locked);
        r.detail = masked ? std::string() : d.detail;
        p.rows.push_back(r);
    }
    return p;
}

// The game's menu text is one byte per letter, Latin-1 (UTF-8's two bytes showed as two letters): the TRP's UTF-8
// and these words converted, a letter beyond Latin-1 as '?'.
inline std::string latin1(const std::string& s)
{
    std::string o;
    for (size_t i = 0; i < s.size();) {
        const unsigned char c = (unsigned char)s[i];
        unsigned cp = c, n = 0;
        if (c >= 0xF0) cp = c & 7, n = 3;
        else if (c >= 0xE0) cp = c & 15, n = 2;
        else if (c >= 0xC0) cp = c & 31, n = 1;
        else if (c >= 0x80) n = 0, cp = '?';   // a stray continuation byte
        i++;
        for (; n && i < s.size() && ((unsigned char)s[i] & 0xC0) == 0x80; n--, i++) cp = cp << 6 | (s[i] & 63);
        o += n || cp > 0xFF ? '?' : (char)cp;
    }
    return o;
}

// A Lua string literal between single quotes, of text already in Latin-1; lua_str takes UTF-8.
inline std::string lua_quote(const std::string& s)
{
    std::string o = "'";
    for (char c : s) {
        if (c == '\\' || c == '\'') { o += '\\'; o += c; }
        else if (c == '\n') o += "\\n";
        else if (c == '\r') {}
        else o += c;
    }
    return o + "'";
}
inline std::string lua_str(const std::string& s) { return lua_quote(latin1(s)); }

// The Lua that hands the page to a state: KZTRDATA = { n, got, page, title, [i] = { l, v, d } }, in pieces of at most
// max_bytes (the port runs each from a hook, on the guest's stack). The page's own script (pcoptions.cpp) reads it.
// With no trophy set (no rows) the title has no count and KZTRDATA.missing says why, in place of "0 / 0".
inline std::vector<std::string> lua_chunks(const Page& p, const Words& w, size_t max_bytes)
{
    std::vector<std::string> out;
    std::string cur = "KZTRDATA = { n = " + std::to_string(p.rows.size()) + ", got = " + std::to_string(p.got) + ", page = " + lua_str(w.page) +
                      (p.total ? ", title = " + lua_str(std::string(w.trophies) + "  " + std::to_string(p.got) + " / " +
                                                        std::to_string(p.total))
                               : ", title = " + lua_str(w.trophies) + ", missing = " + lua_str(w.missing)) + " }\n";
    for (size_t i = 0; i < p.rows.size(); i++) {
        const Row& r = p.rows[i];
        const std::string line = "KZTRDATA[" + std::to_string(i + 1) + "] = { l = " + lua_str(r.label) +
                                 ", v = " + lua_str(r.value) + ", d = " + lua_str(r.detail) + " }\n";
        if (cur.size() + line.size() > max_bytes) { out.push_back(cur); cur.clear(); }
        cur += line;
    }
    out.push_back(cur);
    return out;
}

// The port's menu script (pcoptions.cpp, kz_lua) in pieces of whole top-level blocks (each starts "if " at a line's
// start) of at most max_bytes, a longer block alone: lua_run copies its text into the 15 KB between the hook's frame
// and the callee's stack, and the script outgrew that (17 KB copied over the hook's frame and hung the boot).
inline std::vector<std::string> lua_blocks(const std::string& src, size_t max_bytes)
{
    std::vector<std::string> out;
    for (size_t a = 0; a < src.size();) {
        size_t b = src.size();
        if (b - a > max_bytes) {
            const size_t cut = src.rfind("\nif ", a + max_bytes - 1);   // the piece ends with that line break
            b = cut != std::string::npos && cut + 1 > a ? cut + 1 : src.find("\nif ", a + 1);
            b = b == std::string::npos ? src.size() : b + (src[b] == '\n');
        }
        out.push_back(src.substr(a, b - a));
        a = b;
    }
    return out;
}

}  // namespace tl
