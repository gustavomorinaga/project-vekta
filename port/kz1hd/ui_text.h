/*
 * ENHANCEMENT: the port's own menu texts (the PC page) in the menus' language. ui_text.tsv holds them: a row per text,
 * the first column the English one the code names (U("Display Mode")), a column per language with its kz1hd_pc.ini
 * code; an empty cell shows the English. tools/ui_text.py writes ui_text_table.h from it and checks that the code and
 * the table name the same texts. A new language is a new column. Host test: tools/tests/test_ui_text.cpp.
 */
#pragma once

#include "trophy_list.h"   /* latin1 */
#include "ui_text_table.h"
#include <cstdlib>
#include <cstring>
#include <string>

#define UI_NAME(s) s   /* a text of the table translated later: tools/ui_text.py looks for it */

namespace ui {

/* The table's column for PS3_LANG's code ("fr"); 0, English, for one it lacks or none. */
inline int column(const char* code)
{
    for (int c = 1; code && c < kUiCols; c++) if (!std::strcmp(code, kUiCodes[c])) return c;
    return 0;
}

/* The text in column c, as the bytes to go between a Lua string's single quotes (Latin-1, escaped). */
inline std::string text(const char* en, int c)
{
    const char* t = en;
    for (const auto& row : kUiText)
        if (!std::strcmp(row[0], en)) { if (row[c] && *row[c]) t = row[c]; break; }
    const std::string q = tl::lua_str(t);
    return q.substr(1, q.size() - 2);
}

/* A row's values, "Window;Borderless;Fullscreen", each in column c. */
inline std::string list(const char* en, int c)
{
    std::string out;
    for (const char* p = en;; p++) {
        const char* end = std::strchr(p, ';');
        out += text(std::string(p, end ? (size_t)(end - p) : std::strlen(p)).c_str(), c);
        if (!end) return out;
        out += ';';
        p = end;
    }
}

}   // namespace ui
