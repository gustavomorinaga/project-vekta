/* languages.cpp's functions; `game` is the game's name of a language ("French"). */
#pragma once
#include <string>

bool kz_language_menus(const char* game);    /* the player's copy has its menu texts */
bool kz_language_speech(const char* game);   /* ... its voices and subtitles */
const std::string& kz_voice_language(void);      /* empty: the voices follow the menus */
const std::string& kz_subtitle_language(void);   /* empty: the subtitles follow the voices */
std::string kz_subtitle_rows(const std::string& game);   /* every line's subtitle, as a pack (subtitle_pack.h) */
