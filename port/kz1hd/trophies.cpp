// Trophies on the port's side (docs/dev/trophies.md). The HLE (sceNpTrophy.c, patch 5002) calls on_notice on the
// game's unlock thread (func_001D2E48) for each new unlock; the notice and the count so far are copied into a fixed
// ring under a mutex, with no allocation on that thread, and kz_trophies_pump takes it on the frame loop and hands
// it to the notice (trophy_notice.cpp) and to RecompLauncher (rl_bridge.cpp).
#include "debug_switches.h"
#include "languages_api.h"
#include "text_pack.h"
#include "rl_bridge.h"
#include "trophies.h"
#include "trophy_list.h"

#include <atomic>
#include <cstdio>
#include <ctime>
#include <cstdlib>
#include <deque>
#include <mutex>

#include "sceNpTrophy.h"

namespace {

struct Notice {
    int id, grade, have, total;   // have: unlocked with this one (the store's count when it was told)
    bool hidden;
    char name[SCE_NP_TROPHY_NAME_MAX_SIZE];
};

// shortcut: 16 notices; more unlocks than that between two frames drop the oldest (the store keeps them all)
constexpr unsigned kRing = 16;
Notice s_ring[kRing];
unsigned s_head, s_count;   // s_head: the oldest
std::mutex s_lock;
std::atomic<unsigned> s_gen;   // kz_trophy_gen

void on_notice(const ps3_trophy_notice* n, void*)
{
    // counted here, on the unlocking thread: the store has this unlock and not yet the next one
    // (the HLE calls this with its lock released)
    const int total = ps3_trophy_count();
    int have = 0;
    ps3_trophy_def def;
    for (int id = 0; id < total; id++) have += ps3_trophy_get(id, &def) == 0 && def.unlocked;
    std::lock_guard<std::mutex> g(s_lock);
    if (s_count == kRing) { s_head = (s_head + 1) % kRing; s_count--; }
    Notice& d = s_ring[(s_head + s_count++) % kRing];
    d.id = n->id;
    d.grade = n->grade;
    d.have = have;
    d.total = total;
    d.hidden = n->hidden != 0;
    std::snprintf(d.name, sizeof d.name, "%s", n->name ? n->name : "");
}

const char* grade_name(int g)
{
    return g == SCE_NP_TROPHY_GRADE_PLATINUM ? "platinum" : g == SCE_NP_TROPHY_GRADE_GOLD ? "gold"
         : g == SCE_NP_TROPHY_GRADE_SILVER ? "silver" : g == SCE_NP_TROPHY_GRADE_BRONZE ? "bronze" : "?";
}

// The menus' translation pack, taken when it is chosen: its words for good (tl::words' readers keep no lock), its names
// asked for by id.
void take_pack(void)
{
    const kz_menu_pack_texts p = kz_menu_pack();
    if (!p.pack) { tl::g_pack_words = nullptr; return; }
    // shortcut: a few hundred bytes kept for each time a pack is chosen
    static std::deque<std::string>* const kept = new std::deque<std::string>;
    tl::g_pack_words = new tl::Words(tl::make_words([&](const char* en) {
        kept->push_back(tp::page_text(*p.pack, *p.texts, en));
        return kept->back().c_str();
    }));
}

const char* env(const char* name) { return std::getenv(name); }

}  // namespace

extern "C" void kz_trophies_register(void)
{
    ps3_trophy_set_notify(on_notice, nullptr);
    kz_notice_init();
    take_pack();
    if (const char* why = kz_blocking_switch(env)) {
        ps3_trophy_set_blocked(1);
        kz_rl_set_casual("debug");
        std::fprintf(stderr, "[trophy] %s is set: trophies are not stored this session\n", why);
    }
}

extern "C" void kz_trophies_pump(void)
{
    Notice got[kRing];
    unsigned n = 0;
    {
        std::lock_guard<std::mutex> g(s_lock);
        for (; s_count; s_count--, s_head = (s_head + 1) % kRing) got[n++] = s_ring[s_head];
    }
    // the set's size too (the frame loop, never a guest call that may hold the HLE's store): the HLE reads the TRP when
    // the game makes its context, so a state that got the page before that gets it again
    static int s_count = -1;
    const int count = ps3_trophy_count();
    if (n || count != s_count) { s_count = count; s_gen++; }
    int ids[kRing];
    for (unsigned i = 0; i < n; i++) ids[i] = got[i].id;
    kz_rl_frame(ids, n);
    const kz_menu_pack_texts pack = n ? kz_menu_pack() : kz_menu_pack_texts{};
    for (unsigned i = 0; i < n; i++) {
        std::fprintf(stderr, "[trophy] unlocked %d %s (%s)\n", got[i].id, got[i].name, grade_name(got[i].grade));
        const std::string* name = pack.pack ? pack.texts->trophy(got[i].id, "name") : nullptr;
        // RecompLauncher shows its own toast (its "quiet"): no card and no sound of ours
        if (!kz_rl_quiet()) kz_notice_add(got[i].id, got[i].grade, name ? name->c_str() : got[i].name, got[i].have, got[i].total);
    }
}

extern "C" unsigned kz_trophy_gen(void) { return s_gen.load(); }

// The names, the notice and the page in another language from now on: PS3_LANG's form, a string that stays.
void kz_trophy_language(const char* code)
{
    tl::g_lang = code;
    take_pack();
    ps3_trophy_set_language(code);   // patch 5004
    s_gen++;                         // the page is sent to the menus again
}

std::vector<std::string> kz_trophy_page_lua(size_t max_bytes)
{
    std::vector<tl::Def> defs;
    const int total = ps3_trophy_count();
    ps3_trophy_def d;
    const kz_menu_pack_texts pack = kz_menu_pack();
    for (int id = 0; id < total; id++) {
        if (ps3_trophy_get(id, &d) != 0) continue;
        const std::string* name = pack.pack ? pack.texts->trophy(id, "name") : nullptr;
        const std::string* detail = pack.pack ? pack.texts->trophy(id, "detail") : nullptr;
        defs.push_back({ d.id, d.grade, d.hidden != 0, d.unlocked != 0, d.timestamp, name ? *name : d.name, detail ? *detail : d.detail });
    }
    const tl::Words& w = tl::words();
    const tl::Page p = tl::build(defs, w, [](uint64_t t) {   // the player's own day
        const time_t tt = (time_t)t;
        char b[16] = "-";
        if (const std::tm* lt = std::localtime(&tt)) std::strftime(b, sizeof b, "%Y-%m-%d", lt);
        return std::string(b);
    });
    return tl::lua_chunks(p, w, max_bytes);
}
