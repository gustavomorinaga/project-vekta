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
 * KZ_SUBTITLE_LANGUAGE also takes a translation pack, pack:<id> (text_pack.h).
 */
#include "languages.h"
#include "languages_api.h"
#include "game_archive.h"
#include "text_pack.h"
#include <atomic>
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

/* ---- translation packs (text_pack.h), in the folder the game runs in, beside kz1hd_pc.ini ---- */

const std::vector<tp::Pack>& kz_packs(void)
{
    static const std::vector<tp::Pack> packs = [] {
        std::vector<tp::Pack> v = tp::scan(tp::kFolder);
        for (const tp::Pack& p : v)
            fprintf(stderr, "[kz] translation pack %s: %s, version %s, by %s, over %s\n", p.id.c_str(), p.name.c_str(),
                    p.version.empty() ? "?" : p.version.c_str(), p.authors.empty() ? "?" : p.authors.c_str(), p.game());
        return v;
    }();
    return packs;
}

static bool pack_texts(const tp::Pack& p, tp::Texts& t)
{
    std::string d;
    if (!tp::read_file(std::filesystem::path(tp::kFolder) / p.id / "text.tsv", d)) {
        fprintf(stderr, "[kz] translation pack %s: text.tsv cannot be read\n", p.id.c_str());
        return false;
    }
    t = tp::texts(d);
    return true;
}

static std::mutex s_pack_lock;
static kz_menu_pack_texts s_menu_pack;
static std::atomic<unsigned> s_menu_gen;

bool kz_menu_pack_set(const std::string& ini)
{
    kz_menu_pack_texts now = {};
    if (tp::is_pack(ini)) {
        const tp::Pack* p = tp::find(kz_packs(), ini);
        auto t = std::make_shared<tp::Texts>();
        if (!p) fprintf(stderr, "[kz] %s: no such folder in %s, the menus stay in English\n", ini.c_str(), tp::kFolder);
        else if (pack_texts(*p, *t)) {
            fprintf(stderr, "[kz] menus: %s, %zu menu texts, %zu of the port's pages (%u rows skipped)\n", ini.c_str(),
                    t->menu.size(), t->page.size(), t->skipped);
            now = { p, t };
        }
    }
    std::lock_guard<std::mutex> l(s_pack_lock);
    if (now.pack || s_menu_pack.pack) s_menu_gen++;
    s_menu_pack = now;
    return now.pack != nullptr;
}
kz_menu_pack_texts kz_menu_pack(void) { std::lock_guard<std::mutex> l(s_pack_lock); return s_menu_pack; }
unsigned kz_menu_pack_gen(void) { return s_menu_gen.load(); }

/* The choice, from the switches until the PC page changes it. Its own lock: the movie's worker asks too. */
static std::mutex s_speech_lock;
static std::string checked(const char* game, const char* what)
{
    if (!game || !*game) return "";
    if (tp::is_pack(game) ? tp::find(kz_packs(), game) != nullptr : kz_language_speech(game)) return game;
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
    if (tp::is_pack(game)) {   /* the pack's lines after its language's: the last of a name wins (subtitle_pack.h) */
        const tp::Pack* p = tp::find(kz_packs(), game);
        tp::Texts t;
        if (!p || !pack_texts(*p, t)) return out;
        return kz_subtitle_rows(kz_language_speech(p->game()) ? p->game() : "English") + t.lines;
    }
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
