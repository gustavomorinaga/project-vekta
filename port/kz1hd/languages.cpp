/*
 * The three language settings (languages.h) at run time: what the player's copy holds, read from its archive
 * (game_archive.h), and what the hooks ask: the voices' language (native_ppu/voice.cpp, sail.cpp) and the subtitles'
 * text (native_ppu/subtitle.cpp). pcoptions.cpp turns kz1hd_pc.ini into the switches and shows the rows.
 *
 * The game's own Language screen (Options, for this session only) still changes the menus; voices and subtitles chosen
 * here stay.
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

static std::mutex s_lock;

static ga::Archive* archive(void)
{
    static ga::Archive a;
    /* the game runs in the VFS directory (tools/run.sh and play.sh cd there), as for kz1hd_pc.ini */
    static const bool ok = a.open("PS3_GAME/USRDIR/data_ps3.psarc");
    static bool said;
    if (!ok && !said) { said = true; fprintf(stderr, "[kz] languages: data_ps3.psarc cannot be read, the lists show the US edition's\n"); }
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

static std::string chosen(const char* env)
{
    const char* e = getenv(env);
    if (!e || !*e) return "";
    if (kz_language_speech(e)) return e;
    fprintf(stderr, "[kz] languages: %s=%s: this copy has no such voices and subtitles\n", env, e);
    return "";
}
const std::string& kz_voice_language(void) { static const std::string v = chosen("KZ_VOICE_LANGUAGE"); return v; }
const std::string& kz_subtitle_language(void)
{
    /* "as the voices": a level's speech brings its own subtitles, but a movie's come with the menus' language */
    static const std::string s = chosen("KZ_SUBTITLE_LANGUAGE"), v = s.empty() ? kz_voice_language() : s;
    return v;
}
int kz_voice_movie_track(void) { return lang::movie_track(kz_voice_language()); }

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
