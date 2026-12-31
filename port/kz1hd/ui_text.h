/*
 * ENHANCEMENT: the port's own menu texts (the PC page) in the menus' language. ui_text.tsv holds them: a row per text,
 * the first column the English one the code names (U("Display Mode")), a column per language with its kz1hd_pc.ini
 * code; an empty cell shows the English. tools/ui_text.py writes ui_text_table.h from it and checks that the code and
 * the table name the same texts. A new language is a new column; a translation pack may bring its own texts instead
 * (text_pack.h). Host test: tools/tests/test_languages.cpp.
 */
#pragma once

#include "trophy_list.h"   /* the table, latin1, UI_NAME */
#include <cstring>
#include <string>

namespace ui {

/* A text as the bytes to go between a Lua string's single quotes (Latin-1, escaped); get(English text) says which. */
template <class Get>
std::string text(const char* en, Get&& get)
{
    const std::string q = tl::lua_str(get(en));
    return q.substr(1, q.size() - 2);
}
inline auto column(int c) { return [c](const char* en) { return tl::ui_cell(en, c); }; }

/* A row's values, "Window;Borderless;Fullscreen", each translated. */
template <class Get>
std::string list(const char* en, Get&& get)
{
    std::string out;
    for (const char* p = en;; p++) {
        const char* end = std::strchr(p, ';');
        out += text(std::string(p, end ? (size_t)(end - p) : std::strlen(p)).c_str(), get);
        if (!end) return out;
        out += ';';
        p = end;
    }
}

}   // namespace ui
