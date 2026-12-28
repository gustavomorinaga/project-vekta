/* languages.cpp's functions; `game` is the game's name of a language ("French"). */
#pragma once
#include <string>

bool kz_language_menus(const char* game);    /* the player's copy has its menu texts */
bool kz_language_speech(const char* game);   /* ... its voices and subtitles */

/* The PC page's choice, at any time; null or empty: the voices as the menus, the subtitles as the voices. */
void kz_voice_language_set(const char* game);
void kz_subtitle_language_set(const char* game);

std::string kz_voice_language(void);         /* chosen; empty: the voices follow the menus */
int kz_voice_movie_track(void);              /* the movies' audio stream for them; 0: the game's choice */
std::string kz_level_voices(void);           /* the voices the level was queued with; empty before the first */
void kz_level_voices_set(const std::string& game);
std::string kz_arriving_subtitles(void);     /* for a lump just loaded; empty: the game's own (languages.h) */
std::string kz_level_subtitles(void);        /* for the level's lines already in memory */

std::string kz_subtitle_rows(const std::string& game);   /* every line's subtitle, as a pack (subtitle_pack.h) */
