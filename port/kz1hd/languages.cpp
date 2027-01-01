/*
 * The three language settings (languages.h) at run time: what the player's copy holds, read from its archive
 * (game_archive.h), and what the hooks ask: the voices' language (native_ppu/voice.cpp, sail.cpp) and the subtitles'
 * text (native_ppu/subtitle.cpp). pcoptions.cpp turns kz1hd_pc.ini into the switches and shows the rows.
 *
 * The game's own Language screen (Options, for this session only) still changes the menus; voices and subtitles chosen
 * here stay.
 *
 * The PC page changes all three while the game runs: the menus at once (pcoptions.cpp, SetLanguageName), the subtitles
 * when the menu closes (native_ppu/subtitle.cpp), the voices at the next level load and the next movie.
 *
 * KZ_VOICE_LANGUAGE, KZ_SUBTITLE_LANGUAGE (default none): the game's name of the language (English, French, Spanish,
 * German, Italian, Dutch); none, or one the copy lacks: the voices follow the menus, the subtitles follow the voices.
 */
#include "languages.h"
#include "languages_api.h"
#include "game_archive.h"
#include <cstdio>
#include <cstdlib>
#include <mutex>

extern "C" const char* ppu_vfs_root;   /* the folder that holds PS3_GAME (main.cpp) */

static std::mutex s_lock;

static ga::Archive* archive(void)
{
    static ga::Archive a;
    /* not the working folder: an install of the Windows setup runs the game from the saves' (launch.py data_dir) */
    static const std::string path = std::string(ppu_vfs_root) + "/PS3_GAME/USRDIR/data_ps3.psarc";
    static const bool ok = a.open(path.c_str());
    static bool said;
    if (!ok && !said) { said = true; fprintf(stderr, "[kz] languages: %s cannot be read: no subtitles of another language, the lists show the US edition's\n", path.c_str()); }
    return ok ? &a : nullptr;
}

static bool has(const std::string& prefix, const char* game)
{
    std::lock_guard<std::mutex> l(s_lock);
    ga::Archive* a = archive();
    if (a) return !a->list(prefix).empty();
    const std::string g = game;
    return g == "English" || g == "French" || g == "Spanish";
}

bool kz_language_menus(const char* game) { return has(std::string("Localized/") + game + "/", game); }
bool kz_language_speech(const char* game) { return has(std::string("LocalCache.PS3/Lumps/Custom.") + game + ".", game); }

/* The choice, from the switches until the PC page changes it. Its own lock: the movie's worker asks too. */
static std::mutex s_speech_lock;
static std::string checked(const char* game, const char* what)
{
    if (!game || !*game) return "";
    if (kz_language_speech(game)) return game;
    fprintf(stderr, "[kz] languages: %s=%s: this copy has no such voices and subtitles\n", what, game);
    return "";
}
static lang::Speech& speech(void)
{
    static lang::Speech s = { checked(getenv("KZ_VOICE_LANGUAGE"), "KZ_VOICE_LANGUAGE"),
                              checked(getenv("KZ_SUBTITLE_LANGUAGE"), "KZ_SUBTITLE_LANGUAGE"), "" };
    return s;
}
#define WITH_SPEECH std::lock_guard<std::mutex> l(s_speech_lock); lang::Speech& s = speech()

std::string kz_voice_language(void) { WITH_SPEECH; return s.voice; }
int kz_voice_movie_track(void) { WITH_SPEECH; return lang::movie_track(s.voice); }
std::string kz_arriving_subtitles(void) { WITH_SPEECH; return s.arriving(); }
std::string kz_level_subtitles(void) { WITH_SPEECH; return s.in_level(); }
std::string kz_level_voices(void) { WITH_SPEECH; return s.level; }
void kz_level_voices_set(const std::string& game) { WITH_SPEECH; s.level = game; }
void kz_voice_language_set(const char* game)
{
    const std::string v = checked(game, "voice_language");
    WITH_SPEECH;
    s.voice = v;
}
void kz_subtitle_language_set(const char* game)
{
    const std::string v = checked(game, "subtitle_language");
    WITH_SPEECH;
    s.subtitle = v;
}

std::string kz_subtitle_rows(const std::string& game)
{
    std::string out, d;
    std::lock_guard<std::mutex> l(s_lock);
    ga::Archive* a = archive();
    if (!a) return out;
    auto utf8 = [&](const std::string& s) {   /* a pack is UTF-8 (subtitle_pack.h) */
        for (const char ch : s) {
            const unsigned char c = (unsigned char)ch;
            if (c >= 0x80) { out += (char)(0xC0 | c >> 6); out += (char)(0x80 | (c & 0x3F)); }
            else out += c < ' ' ? ' ' : ch;
        }
    };
    for (const std::string& n : a->list("LocalCache.PS3/Lumps/Custom." + game + ".")) {
        if (n.size() < 5 || n.compare(n.size() - 5, 5, ".core")) continue;
        if (!a->read(n, d) || !ga::core_lines(d, [&](const std::string& name, const std::string& text) {
                utf8(name); out += '\t'; utf8(text); out += '\n'; }))
            fprintf(stderr, "[kz] languages: %s cannot be read whole\n", n.c_str());
    }
    return out;
}
