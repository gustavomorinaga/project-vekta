/*
 * ENHANCEMENT: three language settings (kz1hd_pc.ini) where the game has one: the menus' (language), the voices'
 * (voice_language) and the subtitles' (subtitle_language). Each list offers only what the player's copy holds: the
 * US edition has English, French and Spanish, the European one German, Italian and Dutch too. Header-only and free of
 * the game, so a host test checks it (tools/tests/test_languages.cpp).
 */
#pragma once

#include <string>
#include <vector>

namespace lang {

struct Language {
    const char* ini;    /* the value in the file; for the menus also PS3_LANG */
    const char* game;   /* the name in the game's data: Localized/<game>/, Custom.<game>.* */
    const char* label;  /* in the menu: each in its own words, UTF-8 */
};

/* Order: the menu's. en-gb is a menu setting only (the voices and subtitles of both are Custom.English.*). */
inline constexpr Language kLanguages[] = {
    { "en", "English", "English" },       { "en-gb", "English", "English (UK)" },
    { "fr", "French", "Fran\xC3\xA7" "ais" }, { "es", "Spanish", "Espa\xC3\xB1ol" },
    { "de", "German", "Deutsch" },        { "it", "Italian", "Italiano" },
    { "nl", "Dutch", "Nederlands" },
};

/* The game's name for an ini value, or null for one that is not a language ("system", "menus", "voices", a typo). */
inline const char* game_name(const std::string& ini)
{
    for (const Language& l : kLanguages) if (ini == l.ini) return l.game;
    return nullptr;
}

/* A row of the PC page: the ini values, in the order shown. */
struct Row {
    std::vector<std::string> ini, label;
    int index(const std::string& v) const { for (size_t i = 0; i < ini.size(); i++) if (ini[i] == v) return (int)i; return 0; }
};

/* The row's first entry (`first_ini`, labelled first_label) and the languages has(game name) says are there. A
 * language the file names stays in the list although the copy lacks it, so the page never shows another as chosen. */
template <class Has>
Row row(const char* first_ini, const std::string& first_label, bool menus, const std::string& chosen, Has&& has)
{
    Row r;
    r.ini.push_back(first_ini);
    r.label.push_back(first_label);
    for (const Language& l : kLanguages) {
        const std::string ini = l.ini;
        if (!menus && ini == "en-gb") continue;
        if (!has(l.game) && ini != chosen) continue;
        r.ini.push_back(ini);
        r.label.push_back(menus && ini == "en" ? "English (US)" : l.label);
    }
    return r;
}

}   // namespace lang
