/* The three language settings' rows (port/kz1hd/languages.h) and the PC page's texts (ui_text.h). */
#include "languages.h"
#include "ui_text.h"
#include <cstdio>

static int fails;
static std::string join(const std::vector<std::string>& v) { std::string s; for (auto& x : v) s += (s.empty() ? "" : ";") + x; return s; }
static void is(const char* what, const std::string& got, const std::string& want)
{
    if (got != want) { fprintf(stderr, "FAIL: %s = \"%s\", want \"%s\"\n", what, got.c_str(), want.c_str()); fails++; }
    else printf("ok   %s\n", what);
}

int main()
{
    const auto us = [](const char* g) { const std::string s = g; return s == "English" || s == "French" || s == "Spanish"; };
    const auto eu = [](const char*) { return true; };
    lang::Row m = lang::row("system", "System", true, "system", us), v = lang::row("menus", "Same", false, "menus", us);
    is("US menus", join(m.ini), "system;en;en-gb;fr;es");
    is("US menu labels", join(m.label), "System;English (US);English (UK);Fran\xC3\xA7" "ais;Espa\xC3\xB1ol");
    is("US voices", join(v.ini), "menus;en;fr;es");
    is("US voice labels", join(v.label), "Same;English;Fran\xC3\xA7" "ais;Espa\xC3\xB1ol");
    is("EU voices", join(lang::row("menus", "Same", false, "menus", eu).ini), "menus;en;fr;es;de;it;nl");
    is("a chosen language the copy lacks stays", join(lang::row("menus", "Same", false, "de", us).ini), "menus;en;fr;es;de");
    is("index", std::to_string(m.index("fr")) + std::to_string(m.index("system")) + std::to_string(m.index("xx")), "300");
    is("game's name", lang::game_name("nl") ? lang::game_name("nl") : "", "Dutch");
    is("not a language", lang::game_name("menus") || lang::game_name("") || lang::game_name("FR") ? "a name" : "none", "none");

    is("the movies' streams", std::to_string(lang::movie_track("English")) + std::to_string(lang::movie_track("French")) +
       std::to_string(lang::movie_track("Italian")) + std::to_string(lang::movie_track("German")) +
       std::to_string(lang::movie_track("Spanish")) + std::to_string(lang::movie_track("Dutch")) +
       std::to_string(lang::movie_track("")), "1234510");
    is("a level's speech", lang::speech_lump("$Language$.Story.Level_1_1", "French"), "French.Story.Level_1_1");
    is("the shouts", lang::speech_lump("ISA.3rd.Luger.$Language$", "English"), "ISA.3rd.Luger.English");
    is("a lump without a language", lang::speech_lump("Level.1.Trenches", "French"), "");
    is("no voices chosen", lang::speech_lump("$Language$.Story.Level_1_1", ""), "");

    lang::Speech sp;
    is("nothing chosen: lumps stay", sp.arriving(), "");
    sp.level = "English";   /* loaded with the menus in English */
    is("... and so do the level's lines", sp.in_level(), "English");
    sp.subtitle = "French";
    is("subtitles chosen in the pause menu", sp.arriving() + sp.in_level(), "FrenchFrench");
    sp.subtitle = ""; sp.voice = "Spanish";
    is("voices chosen in the pause menu: the next movie", sp.arriving(), "Spanish");
    is("... the level's lines stay with the voices heard", sp.in_level(), "English");
    is("the console's language", std::string(lang::system_name(2)) + lang::system_name(18) + lang::system_name(17), "FrenchEnglishEnglish");

    const auto en = ui::column(0);
    is("an English text", ui::text("Display Mode", en), "Display Mode");
    is("a text without a row", ui::text("English (UK)", en), "English (UK)");
    is("for the script: Latin-1, escaped", ui::text("Fran\xC3\xA7" "ais d'ici", en), "Fran\xE7" "ais d\\'ici");
    is("a list", ui::list("Window;Borderless;Fullscreen", en), "Window;Borderless;Fullscreen");
    is("another column", ui::list("Locked;Trophies", ui::column(tl::ui_column("fr"))), "Verrouill\xE9;Troph\xE9" "es");
    is("an empty cell", ui::text("Display Mode", ui::column(tl::ui_column("fr"))), "Display Mode");
    is("no code, an unknown one, English (UK)", std::to_string(tl::ui_column(nullptr)) + std::to_string(tl::ui_column("xx")) +
       std::to_string(tl::ui_column("en-gb")), "000");
    for (int c = 0; c < kUiCols; c++) is("a column by its code", std::to_string(tl::ui_column(kUiCodes[c])), std::to_string(c));
    if (!fails) puts("languages: all good");
    return fails != 0;
}
