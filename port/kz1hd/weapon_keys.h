/*
 * ENHANCEMENT: the number keys take a weapon in hand (WEAPON1, WEAPON2, WEAPON3 in kz1hd_keys.ini; 1, 2 and 3 by
 * default). The PS3 game only cycles, with Triangle.
 *
 * From the US EBOOT (2026-12-28). The player's controller tick, func_00291FA8, leaves the index of the wanted weapon
 * in the controller at +0x58, and the actor's tick, func_001B4F40, takes that weapon in hand (its class's +0x174,
 * func_001B3140). A press of Triangle writes the next index there (0x002930EC to 0x00293208), unless
 *   - the actor carries at most one weapon (+0x194 the count, +0x19C the weapons, +0x1AC the one in hand);
 *   - the hand grenade is in hand: once carried it is weapon 0 (func_001B2178: its type is 0xD, HandGrenade), and
 *     Triangle goes round the others without it;
 *   - bit 0x4 of the actor's +0x248 is set;
 *   - something the actor uses (+0x45C) gives the index itself (0x002928A4).
 * The number keys write the same index under the same conditions. The order is Triangle's. With sprint = toggle a key
 * ends the player's run and waits for that bit (sprint_toggle.h).
 * Header-only so a host test can check it (tools/tests/test_weapon_keys.cpp).
 */
#ifndef KZ_WEAPON_KEYS_H
#define KZ_WEAPON_KEYS_H
#include <cctype>
#include <cstdint>
#include <cstring>
#include <string>
#include <vector>
#include "sprint_toggle.h"

/* The index to ask for, for key `slot` (0 to 2); -1 when the press does nothing. */
static inline int weapon_key_index(int slot, int count, bool grenade, int in_hand, uint32_t flags, uint32_t used)
{
    if (slot < 0 || slot > 2 || count <= 1 || used || (flags & 0x4)) return -1;
    if (grenade && in_hand == 0) return -1;
    const int i = slot + (grenade ? 1 : 0);
    return i < count && i != in_hand ? i : -1;
}

/* One tick: `slot` the key pressed on it (-1 none), `run` the player's toggled run (null with sprint = hold), `kept` the
 * key that waits (-1 none). A key that would change the weapon ends the run. */
static inline int weapon_key_step(sprint_toggle* run, int* kept, int slot, int count, bool grenade, int in_hand,
                                  uint32_t flags, uint32_t used)
{
    if (slot >= 0) {
        *kept = -1;
        if (run && run->on && weapon_key_index(slot, count, grenade, in_hand, flags & ~0x4u, used) >= 0) {
            run->on = 0;
            run->change = SPRINT_CHANGE_WAIT;
            *kept = slot;
        }
    } else slot = *kept;
    const int i = weapon_key_index(slot, count, grenade, in_hand, flags, used);
    if (i >= 0 || !run || run->change <= 0.0f) *kept = -1;
    return i;
}

#define KZ_WEAPON_KEY_LINES \
    "WEAPON1  = 1            # first weapon carried (nothing after the = turns it off)\n" \
    "WEAPON2  = 2            # second weapon\n" \
    "WEAPON3  = 3            # third weapon\n"

/* "KEY" of "KEY = value  # comment", upper case ("" = not a setting), and its inputs. */
static inline std::string keys_ini_line(const std::string& line, std::vector<std::string>* inputs)
{
    const std::string s = line.substr(0, line.find('#'));
    const size_t eq = s.find('=');
    auto trim = [](const std::string& v) {
        const size_t a = v.find_first_not_of(" \t\r\n"), z = v.find_last_not_of(" \t\r\n");
        std::string o = a == std::string::npos ? "" : v.substr(a, z - a + 1);
        for (char& c : o) c = (char)toupper((unsigned char)c);
        return o;
    };
    inputs->clear();
    if (eq == std::string::npos) return {};
    for (size_t i = eq + 1; i <= s.size();) {
        size_t j = s.find(',', i);
        if (j == std::string::npos) j = s.size();
        const std::string v = trim(s.substr(i, j - i));
        if (!v.empty()) inputs->push_back(v);
        i = j + 1;
    }
    return trim(s.substr(0, eq));
}

/* A key map written before 0.9.0 (no WEAPON line in it), brought to the new defaults: Space leaves the action where
 * that line still has the old default's inputs, and the WEAPON lines come after TRIANGLE's, empty for a number the
 * player already uses. Everything else stays as it is. A map with a WEAPON line comes back unchanged. */
static inline std::string keys_ini_update(const std::string& old)
{
    std::vector<std::string> lines, in;
    for (size_t i = 0; i < old.size();) {
        size_t j = old.find('\n', i);
        if (j == std::string::npos) j = old.size();
        lines.push_back(old.substr(i, j - i));
        i = j + 1;
    }
    bool used[3] = { false, false, false };
    size_t after = lines.size();
    for (size_t n = 0; n < lines.size(); n++) {
        const std::string t = keys_ini_line(lines[n], &in);
        if (t.rfind("WEAPON", 0) == 0) return old;
        if (t.empty()) continue;
        if (t == "TRIANGLE") after = n + 1;
        if (t == "CROSS" && in == std::vector<std::string>{ "E", "SPACE", "RETURN" }) {
            const size_t a = lines[n].find(','), b = lines[n].find(',', a + 1);
            lines[n].erase(a, b - a);
        }
        for (const std::string& k : in)
            if (k.size() == 1 && k[0] >= '1' && k[0] <= '3') used[k[0] - '1'] = true;
    }
    std::string add = KZ_WEAPON_KEY_LINES;
    for (int k = 0; k < 3; k++)
        if (used[k]) add[add.find("= " + std::to_string(k + 1)) + 2] = ' ';
    std::string out;
    for (size_t n = 0; n <= lines.size(); n++) {
        if (n == after) out += add;
        if (n < lines.size()) out += lines[n] + "\n";
    }
    return out;
}
#endif
