// The Cheats page's cheats (cheats.h).
#include "ppu_recomp.h"
#include "cheats.h"
#include "debug_god.h"
#include "debug_switches.h"
#include "edition.h"
#include "rl_bridge.h"
#include "sceNpTrophy.h"   // ps3_trophy_set_blocked (patch 5002)

#include <atomic>
#include <cstdio>
#include <cstdlib>

extern "C" void ppu_register_function(uint64_t addr, void (*fn)(ppu_context*));

namespace {

std::atomic<unsigned> s_on;      // a bit per KZ_CHEAT_*
std::atomic<bool> s_used;        // a cheat has been on this session
struct { uint32_t actor; unsigned ticks; } s_life;   // player 1's
std::atomic<unsigned> s_gen;

bool guest_ok(uint32_t a) { return a >= 0x10000u && a < 0xF0000000u; }

void used(const char* what)
{
    if (s_used.exchange(true)) return;
    ps3_trophy_set_blocked(1);
    std::fprintf(stderr, "[cheats] %s: no trophy is stored until the game is started again\n", what);
}

// IsLevelUnlocked's script binding (an indirect call): every level with the cheat or KZ_UNLOCK_LEVELS=1.
void level_unlocked(ppu_context* ctx)
{
    static const bool all = kz_switch_on(getenv("KZ_UNLOCK_LEVELS"));
    if (all || kz_cheat_get(KZ_CHEAT_LEVELS)) { ctx->gpr[3] = 1; return; }
    func_00298578(ctx);
}

// GamePlayInfo::UpdatePlayerProfiles's script binding, the level's end: the save sees four weapons at most.
void update_profiles(ppu_context* ctx)
{
    const uint32_t actor = s_life.actor, at = actor + 0x194;
    const int carried = guest_ok(actor) ? (int)vm_read32(at) : 0, keep = kz_saved_weapons(carried);
    if (keep == carried) { func_0020D1A4(ctx); return; }
    vm_write32(at, (uint32_t)keep);
    func_0020D1A4(ctx);
    if (vm_read32(at) == (uint32_t)keep) vm_write32(at, (uint32_t)carried);
    std::fprintf(stderr, "[cheats] level end: %d of %d weapons saved\n", keep, carried);
}

}  // namespace

extern "C" int kz_cheat_get(int cheat) { return s_on.load() >> cheat & 1u; }

extern "C" void kz_cheat_set(int cheat, int on)
{
    static const char* const name[KZ_CHEAT_COUNT] = { "infinite health", "infinite ammo", "infinite grenades", "all weapons", "all levels" };
    if (on) { s_on |= 1u << cheat; used(name[cheat]); }
    else s_on &= ~(1u << cheat);
    if (cheat == KZ_CHEAT_WEAPONS && on) s_gen++;
}

extern "C" int kz_cheats_campaign(void)
{
    const uint32_t gs = vm_read32(DEBUG_GOD_SETTINGS);
    if (!guest_ok(gs)) return 0;
    const uint32_t gpi = vm_read32(gs + 0x78);
    return guest_ok(gpi) && vm_read32(gpi + 0x1BC) == 0 && vm_read32(gpi + 0x1B8) == 0;
}

extern "C" void kz_cheats_register(void)
{
    ppu_register_function(KZ_GA(0x00298578), level_unlocked);
    ppu_register_function(KZ_GA(0x0020D1A4), update_profiles);
}

extern "C" void kz_cheats_frame(void)
{
    // the game's own cheats, typed on the pad or set on the page
    if (!s_used) {
        uint8_t b[5];
        for (int i = 0; i < 5; i++) b[i] = vm_read8(KZ_CHEAT_BYTES + i);
        if (kz_cheat_bytes(b)) used("one of the game's own cheats");
    }
    static bool told;
    if (s_used && !told) { told = true; kz_rl_set_casual("cheats"); }
    // God mode's flag is put back only where this set it: KZ_DEBUG_GOD and the Debug Options use it too
    static bool god;
    const bool want = kz_cheat_get(KZ_CHEAT_HEALTH) && kz_cheats_campaign();
    if (want || god)
        if (const uint32_t f = debug_god_flag(vm_read32(DEBUG_GOD_SETTINGS))) { vm_write8(f, want); god = want; }
}

extern "C" void kz_cheats_tick(unsigned index, uint32_t actor)
{
    if (index != 0) return;
    if (actor != s_life.actor) s_life = { actor, 0 };
    // ASSUMPTION: 60 ticks are past the level script's own loadout, which starts from no weapons
    if (s_life.ticks < 60 && ++s_life.ticks == 60) s_gen++;
    const unsigned on = s_on;
    if (!(on & (1u << KZ_CHEAT_AMMO | 1u << KZ_CHEAT_GRENADES)) || !guest_ok(actor) || !kz_cheats_campaign()) return;
    const uint32_t list = vm_read32(actor + 0x19C), n = vm_read32(actor + 0x194);
    if (!guest_ok(list) || n > 64) return;
    for (uint32_t i = 0; i < n; i++) {
        const uint32_t w = vm_read32(list + 4 * i);
        if (!guest_ok(w)) continue;
        const uint32_t fns = vm_read32(w + 0x18), count = vm_read32(w + 0x10);
        for (uint32_t k = 0; k < count && k < 2 && guest_ok(fns); k++) {
            const uint32_t f = vm_read32(fns + 4 * k);
            if (!guest_ok(f)) continue;
            const uint32_t res = vm_read32(f + 8), clip = vm_read32(f + 0xEC);
            if (!guest_ok(res) || !guest_ok(clip)) continue;
            const kz_ammo a = { (int)vm_read32(res + 0x14), vm_read8(res + 0x3C), k ? vm_read8(res + 0x6C) : 0,
                                (int)vm_read32(res + 0x54), (int)(vm_read32(f + 0xE0) & 1u), (int)vm_read32(clip) };
            const int fill = kz_cheat_clip(&a, on);
            if (fill >= 0) vm_write32(clip, (uint32_t)fill);
        }
    }
}

extern "C" unsigned kz_cheats_weapons_gen(void)
{
    return kz_cheat_get(KZ_CHEAT_WEAPONS) && s_life.ticks >= 60 && kz_cheats_campaign() ? s_gen.load() : 0;
}
