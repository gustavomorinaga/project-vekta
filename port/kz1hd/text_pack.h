/*
 * ENHANCEMENT: translation packs: a folder translations/<id>/ beside kz1hd_pc.ini with pack.ini (what it is) and
 * text.tsv (the texts). The PC page lists each pack with the game's own languages, for the menus and the subtitles.
 * A pack only replaces text; what it lacks stays in the language it is based on. docs/TRANSLATING.md is the
 * translators' guide, tools/translation.py makes and checks one. Header-only and free of the game, so a host test
 * checks it (tools/tests/test_text_pack.cpp).
 *
 * pack.ini, UTF-8, "key = value" per line ([sections], # and ; lines are skipped):
 *   name = Português (Brasil)   as the menu shows it
 *   code = pt-br                its column of ui_text.tsv, for the PC page's texts the pack lacks (default: the id)
 *   base = en                   the game's language under it: en, en-gb, fr, es, de, it, nl
 *   authors, version            for the log
 *
 * text.tsv, UTF-8, a row per text: the name, a tab, the text. Empty texts, empty lines and # lines are skipped, the
 * last row of a name wins. The name says what the text is:
 *   11_Sanchez_1          the subtitle of that spoken line (subtitle_pack.h)
 *   $PauseMenu.Resume     the menu text Resume of the game's table PauseMenu, as the menu scripts write it
 *   @Display Mode         a text of the port's own pages, by its English (ui_text.tsv)
 *   trophy.07.name        the name of trophy 7; trophy.07.detail its description
 */
#pragma once

#include "languages.h"
#include "trophy_list.h"   /* latin1, Words */
#include <algorithm>
#include <cstdio>
#include <filesystem>
#include <map>
#include <string>
#include <vector>

namespace tp {

inline constexpr char kFolder[] = "translations";
inline constexpr char kPrefix[] = "pack:";            /* before the id in kz1hd_pc.ini and in Speech */
inline constexpr size_t kMenuTextMax = 2047;          /* the game's longest is 1,114 letters */
inline constexpr size_t kFileMax = 8u << 20;

inline bool is_pack(const std::string& v) { return v.compare(0, sizeof kPrefix - 1, kPrefix) == 0; }

/* A folder name that is also safe in kz1hd_pc.ini: letters, digits, - _ and dots inside. */
inline bool valid_id(const std::string& id)
{
    if (id.empty() || id.size() > 40 || id[0] == '.' || id.back() == '.') return false;
    return std::all_of(id.begin(), id.end(), [](char c) {
        return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-' || c == '_' || c == '.'; });
}

inline std::string trim(const std::string& s)
{
    const size_t a = s.find_first_not_of(" \t\r"), b = s.find_last_not_of(" \t\r");
    return a == std::string::npos ? std::string() : s.substr(a, b - a + 1);
}

inline std::string lower(std::string s)
{
    for (char& c : s) if (c >= 'A' && c <= 'Z') c = (char)(c + 32);
    return s;
}

/* What the menu's own markup and lists use; a text of the PC page with one would break the row. */
inline bool page_text_ok(const std::string& s)
{
    return !s.empty() && s.find_first_of(";|$<>") == std::string::npos &&
           std::none_of(s.begin(), s.end(), [](char c) { return (unsigned char)c < ' '; });
}

struct Pack {
    std::string id, name, code, base = "en", authors, version;
    std::string ini() const { return kPrefix + id; }
    const char* game() const { return lang::game_name(base); }   /* the game's name of the base, never null */
    /* for the menu, UTF-8: the id for a name it cannot show */
    std::string label() const { return page_text_ok(name) && tl::latin1(name).find('?') == std::string::npos ? name : id; }
};

/* The lines of a UTF-8 file, without a byte order mark and line ends. */
template <class Fn>
void each_line(const std::string& d, Fn&& fn)
{
    for (size_t a = d.compare(0, 3, "\xEF\xBB\xBF") ? 0 : 3; a < d.size();) {
        size_t b = d.find('\n', a);
        if (b == std::string::npos) b = d.size();
        size_t e = b;
        while (e > a && d[e - 1] == '\r') e--;
        fn(d.substr(a, e - a));
        a = b + 1;
    }
}

inline Pack manifest(const std::string& id, const std::string& text)
{
    Pack p;
    p.id = id;
    each_line(text, [&](const std::string& line) {
        const size_t eq = line.find('=');
        const std::string key = lower(trim(line.substr(0, eq)));
        if (eq == std::string::npos || key.empty() || key[0] == '#' || key[0] == ';' || key[0] == '[') return;
        const std::string v = trim(line.substr(eq + 1));
        if (key == "name") p.name = v;
        else if (key == "code") p.code = lower(v);
        else if (key == "base") p.base = lower(v);
        else if (key == "authors") p.authors = v;
        else if (key == "version") p.version = v;
    });
    if (p.name.empty()) p.name = id;
    if (p.code.empty()) p.code = lower(id);
    if (!lang::game_name(p.base)) p.base = "en";
    return p;
}

/* The texts of a pack, by what they replace. */
struct Texts {
    std::string lines;                          /* the spoken lines, as subtitle_pack.h reads them (UTF-8) */
    unsigned line_count = 0;
    std::map<std::string, std::string> menu;    /* "pausemenu.resume" (the case does not matter): the game's bytes */
    std::map<std::string, std::string> page;    /* "Display Mode" or "trophy.07.name": UTF-8 */
    unsigned skipped = 0;                       /* rows that are no text, or that the menu would misread */

    const std::string* menu_text(const std::string& table, const std::string& key) const { return in(menu, lower(table + "." + key)); }
    const std::string* page_text(const std::string& en) const { return in(page, en); }
    const std::string* trophy(int id, const char* what) const
    {
        char k[32];
        std::snprintf(k, sizeof k, "trophy.%02d.%s", id, what);
        return in(page, k);
    }
private:
    static const std::string* in(const std::map<std::string, std::string>& m, const std::string& k)
    {
        const auto i = m.find(k);
        return i == m.end() ? nullptr : &i->second;
    }
};

inline Texts texts(const std::string& tsv)
{
    Texts t;
    each_line(tsv, [&](const std::string& line) {
        if (line.empty() || line[0] == '#') return;
        const size_t tab = line.find('\t');
        if (!tab || tab == std::string::npos) { t.skipped++; return; }
        const std::string name = line.substr(0, tab), text = line.substr(tab + 1);
        if (trim(text).empty()) return;
        const bool one_cell = text.find('\t') == std::string::npos;
        if (name[0] == '$') {
            const std::string v = tl::latin1(text);
            if (!one_cell || name.find('.') == std::string::npos || v.size() > kMenuTextMax) t.skipped++;
            else t.menu[lower(name.substr(1))] = v;
        } else if (name[0] == '@') {
            if (page_text_ok(text)) t.page[name.substr(1)] = text; else t.skipped++;
        } else if (!lower(name).compare(0, 7, "trophy.")) {
            if (one_cell) t.page[lower(name)] = text; else t.skipped++;
        } else {
            t.lines += name + '\t' + text + '\n';
            t.line_count++;
        }
    });
    return t;
}

/* The text of pack p for a text of the port's pages, UTF-8: the pack's, else ui_text.tsv's, else the English. */
inline const char* page_text(const Pack& p, const Texts& t, const char* en)
{
    const std::string* s = t.page_text(en);
    return s ? s->c_str() : tl::ui_cell(en, tl::ui_column(p.code.c_str()));
}

/* What a program fills into a text: "%s", "%i", "%%", in order. A text that asks for others than the game's own would
 * make the game read values that are not there. */
inline std::string formats(const std::string& s)
{
    std::string out;
    for (size_t i = 0; i + 1 < s.size(); i++) {
        if (s[i] != '%') continue;
        size_t e = i + 1;
        while (e < s.size() && ((s[e] >= '0' && s[e] <= '9') || s[e] == '.' || s[e] == '-' || s[e] == '+' || s[e] == '#')) e++;
        if (e < s.size() && ((s[e] >= 'a' && s[e] <= 'z') || (s[e] >= 'A' && s[e] <= 'Z') || s[e] == '%')) {
            out += s.substr(i, e - i + 1) + ' ';
            i = e;
        }
    }
    return out;
}

/* Whether the game can show `text` where it had `original`: the same values filled in, and every "<" closed. */
inline bool fits(const std::string& original, const std::string& text)
{
    int open = 0;
    for (const char c : text) {
        if (c == '<' && open++) return false;
        if (c == '>' && open) open = 0;
    }
    return !open && formats(original) == formats(text);
}

inline bool read_file(const std::filesystem::path& p, std::string& out)
{
#ifdef _WIN32
    FILE* f = _wfopen(p.c_str(), L"rb");
#else
    FILE* f = std::fopen(p.c_str(), "rb");
#endif
    out.clear();
    if (!f) return false;
    char buf[1 << 14];
    for (size_t n; (n = std::fread(buf, 1, sizeof buf, f)) > 0 && out.size() < kFileMax;) out.append(buf, n);
    std::fclose(f);
    return out.size() < kFileMax;
}

/* The packs in a folder, by id: each folder in it with a pack.ini and a text.tsv. */
inline std::vector<Pack> scan(const std::filesystem::path& dir)
{
    std::vector<Pack> v;
    std::error_code ec;
    for (std::filesystem::directory_iterator i(dir, ec), end; !ec && i != end; i.increment(ec)) {
        std::string id, d;
        const std::filesystem::path name = i->path().filename();
        for (const auto c : name.native()) id += (unsigned long)c < 0x80 ? (char)c : '?';
        std::error_code e2;
        if (!valid_id(id) || !std::filesystem::is_regular_file(i->path() / "text.tsv", e2) || !read_file(i->path() / "pack.ini", d)) continue;
        v.push_back(manifest(id, d));
    }
    std::sort(v.begin(), v.end(), [](const Pack& a, const Pack& b) { return a.id < b.id; });
    return v;
}

inline const Pack* find(const std::vector<Pack>& v, const std::string& ini)
{
    for (const Pack& p : v) if (p.ini() == ini) return &p;
    return nullptr;
}

/* The packs after a row's languages. One the file names stays in the row although its folder is gone, as a language
 * the copy lacks does (lang::row). */
inline void add_to_row(lang::Row& r, const std::vector<Pack>& packs, const std::string& chosen)
{
    for (const Pack& p : packs) { r.ini.push_back(p.ini()); r.label.push_back(p.label()); }
    if (is_pack(chosen) && !find(packs, chosen)) { r.ini.push_back(chosen); r.label.push_back(chosen.substr(sizeof kPrefix - 1)); }
}

}   // namespace tp
