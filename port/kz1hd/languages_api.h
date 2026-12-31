/* languages.cpp's functions; `game` is the game's name of a language ("French"). */
#pragma once
#include <memory>
#include <string>
#include <vector>

namespace tp { struct Pack; struct Texts; }   /* text_pack.h */

bool kz_language_menus(const char* game);    /* the player's copy has its menu texts */
bool kz_language_speech(const char* game);   /* ... its voices and subtitles */

/* The PC page's choice, at any time; null or empty: the voices as the menus, the subtitles as the voices. */
void kz_voice_language_set(const char* game);
void kz_subtitle_language_set(const char* game);

std::string kz_voice_language(void);         /* chosen; empty: the voices follow the menus */
int kz_voice_movie_track(void);              /* the movies' audio stream for them; 0: the game's choice */
std::string kz_level_voices(void);           /* the voices the level was queued with; empty before the first */
void kz_level_voices_set(const std::string& game);
std::string kz_arriving_subtitles(void);     /* for a lump just loaded, a language or a pack; empty: the game's own (languages.h) */
std::string kz_level_subtitles(void);        /* for the level's lines already in memory */

std::string kz_subtitle_rows(const std::string& game);   /* every line's subtitle, as a pack (subtitle_pack.h) */

/* Translation packs (text_pack.h), "pack:<id>" where a language's name or ini value goes; found once, at the start. */
const std::vector<tp::Pack>& kz_packs(void);
/* The pack the menus use, from now on: its file is read again each time. False, and no pack, for one that is not there. */
bool kz_menu_pack_set(const std::string& ini);
struct kz_menu_pack_texts { const tp::Pack* pack; std::shared_ptr<const tp::Texts> texts; };
kz_menu_pack_texts kz_menu_pack(void);       /* pack is null without one */
unsigned kz_menu_pack_gen(void);             /* moves with every kz_menu_pack_set */
