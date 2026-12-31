/*
 * ENHANCEMENT: three language settings (kz1hd_pc.ini) where the game has one: the menus' (language), the voices'
 * (voice_language) and the subtitles' (subtitle_language). Each list offers only what the player's copy holds: the
 * US edition has English, French and Spanish, the European one German, Italian and Dutch too. Header-only and free of
 * the game, so a host test checks it (tools/tests/test_languages.cpp).
 */
#pragma once

#include <cstring>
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

/* The audio stream of a story movie (stream 0 is the picture) for the game's name of a language; 0 for none. The
 * movies are the same files in both editions; the Dutch hear English. The game picks the same ones for its opening
 * movie in the European edition with the menus in each of the six (tools/tests/ingame_language_aim.py, 2026-12-30). */
inline int movie_track(const std::string& game)
{
    static const struct { const char* game; int track; } t[] = { { "English", 1 }, { "Dutch", 1 }, { "French", 2 },
                                                                 { "Italian", 3 }, { "German", 4 }, { "Spanish", 5 } };
    for (const auto& e : t) if (game == e.game) return e.track;
    return 0;
}

/* $Language$ in a lump's name as the scripts write it ("$Language$.Story.Level_1_1"), replaced with the voices'
 * language; empty when the name has none and the game's own text stands. */
inline std::string speech_lump(const char* name, const std::string& game)
{
    static const char key[] = "$Language$";
    const char* at = name ? std::strstr(name, key) : nullptr;
    return at && !game.empty() ? std::string(name, (size_t)(at - name)) + game + (at + sizeof key - 1) : std::string();
}

/* The game's name for the language the console is set to (CELL_SYSUTIL_LANG_*), as func_00068BC4 takes it: English
 * for one the game lacks. The caller checks that the copy has it. */
inline const char* system_name(int id)
{
    return id == 2 ? "French" : id == 3 ? "Spanish" : id == 4 ? "German" : id == 5 ? "Italian" : id == 6 ? "Dutch" : "English";
}

/* What is chosen and what the level in memory speaks, all as the game's names. A level's voices are loaded with it,
 * so a voice chosen in the pause menu waits for the next load, and until then the subtitles and the shouts that
 * follow the voices follow the loaded ones. */
struct Speech {
    std::string voice, subtitle;   /* chosen; empty: as the menus, as the voices */
    std::string level;             /* the voices of the lumps queued last; empty before the first */
    /* the language to put into a lump that arrives now (empty: leave it): a level's own speaks the chosen voices, a
     * movie's comes with the menus' texts and is heard in the chosen voices */
    const std::string& arriving() const { return subtitle.empty() ? voice : subtitle; }
    /* the language the level's subtitles should be in */
    const std::string& in_level() const { return subtitle.empty() ? level : subtitle; }
};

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
