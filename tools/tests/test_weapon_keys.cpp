/* port/kz1hd/weapon_keys.h: which weapon 1, 2 and 3 ask for, also in a toggled sprint, and a key map from before 0.9.0 brought to the new
 * defaults without touching what the player changed. */
#include "weapon_keys.h"
#include <cstdio>

static int fails;
#define EXPECT(c) do { if (!(c)) { fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #c); fails++; } } while (0)
static bool has(const std::string& s, const char* t) { return s.find(t) != std::string::npos; }

int main()
{
    /* three weapons, the first in hand */
    EXPECT(weapon_key_index(0, 3, false, 0, 0, 0) == -1);   /* already in hand */
    EXPECT(weapon_key_index(1, 3, false, 0, 0, 0) == 1);
    EXPECT(weapon_key_index(2, 3, false, 0, 0, 0) == 2);
    EXPECT(weapon_key_index(0, 3, false, 2, 0, 0) == 0);
    /* a weapon the player does not carry; a single weapon */
    EXPECT(weapon_key_index(2, 2, false, 0, 0, 0) == -1);
    EXPECT(weapon_key_index(0, 1, false, 0, 0, 0) == -1);
    EXPECT(weapon_key_index(3, 9, false, 0, 0, 0) == -1);
    /* grenades carried: they are weapon 0, and the keys count from the next one */
    EXPECT(weapon_key_index(0, 4, true, 2, 0, 0) == 1);
    EXPECT(weapon_key_index(1, 4, true, 1, 0, 0) == 2);
    EXPECT(weapon_key_index(2, 4, true, 1, 0, 0) == 3);
    EXPECT(weapon_key_index(1, 2, true, 1, 0, 0) == -1);
    EXPECT(weapon_key_index(1, 4, true, 0, 0, 0) == -1);   /* the grenade is in hand */
    /* where Triangle does nothing either */
    EXPECT(weapon_key_index(1, 3, false, 0, 0x4, 0) == -1);
    EXPECT(weapon_key_index(1, 3, false, 0, 0x3, 0) == 1);
    EXPECT(weapon_key_index(1, 3, false, 0, 0, 0x40001000) == -1);

    /* sprint = toggle: the key ends the run, waits for the actor's bit, and changes the weapon once */
    sprint_toggle run = { 1, 0, 0.0f, 0.0f };
    int kept = -1;
    EXPECT(weapon_key_step(&run, &kept, 1, 3, false, 0, 0x4, 0) == -1 && !run.on && kept == 1);
    sprint_change(&run, 0, 0, 1, 0.03f);
    EXPECT(weapon_key_step(&run, &kept, -1, 3, false, 0, 0x4, 0) == -1 && kept == 1);
    sprint_change(&run, 0, 0, 0, 0.03f);
    EXPECT(weapon_key_step(&run, &kept, -1, 3, false, 0, 0, 0) == 1 && kept == -1);
    EXPECT(weapon_key_step(&run, &kept, -1, 3, false, 0, 0, 0) == -1);
    /* the bit stays: dropped after 0.1 s */
    run = { 1, 0, 0.0f, 0.0f };
    weapon_key_step(&run, &kept, 1, 3, false, 0, 0x4, 0);
    for (int n = 0; n < 4; n++) { sprint_change(&run, 0, 0, 1, 0.03f); weapon_key_step(&run, &kept, -1, 3, false, 0, 0x4, 0); }
    EXPECT(kept == -1 && weapon_key_step(&run, &kept, -1, 3, false, 0, 0, 0) == -1);
    /* the bit already off (a jump): at once, and the run ends too */
    run = { 1, 0, 0.0f, 0.0f };
    EXPECT(weapon_key_step(&run, &kept, 2, 3, false, 0, 0, 0) == 2 && !run.on && kept == -1);
    /* a key that changes nothing leaves the run */
    run = { 1, 0, 0.0f, 0.0f };
    EXPECT(weapon_key_step(&run, &kept, 0, 3, false, 0, 0x4, 0) == -1 && run.on && kept == -1);
    /* sprint = hold: refused and not kept, as in the game */
    EXPECT(weapon_key_step(nullptr, &kept, 1, 3, false, 0, 0x4, 0) == -1 && kept == -1);
    EXPECT(weapon_key_step(nullptr, &kept, 1, 3, false, 0, 0, 0) == 1);

    const std::string cross = "CROSS    = E, Space, Return   # action: climb, melee, vault (menus: select)\n";
    const std::string old = "# Killzone HD\nLS_UP    = W            # move\n" + cross +
                            "TRIANGLE = Q            # cycle weapons\nSQUARE   = R\n";
    const std::string now = keys_ini_update(old);
    EXPECT(has(now, "CROSS    = E, Return   # action: climb"));
    EXPECT(!has(now, "Space"));
    EXPECT(has(now, "# cycle weapons\nWEAPON1  = 1 ") && has(now, "WEAPON2  = 2 ") && has(now, "WEAPON3  = 3 "));
    EXPECT(has(now, "third weapon\nSQUARE   = R\n") && has(now, "# Killzone HD\nLS_UP    = W            # move\n"));
    EXPECT(keys_ini_update(now) == now);   /* once */

    /* the player's own choices stay: Space moved elsewhere or added on purpose, numbers in use */
    const std::string own = keys_ini_update("CROSS = F, Space\nL2 = 2, Ctrl\nTRIANGLE = Q\n");
    EXPECT(has(own, "CROSS = F, Space\n") && has(own, "L2 = 2, Ctrl\n"));
    EXPECT(has(own, "WEAPON1  = 1 ") && has(own, "WEAPON2  =   ") && has(own, "WEAPON3  = 3 "));
    /* a comment is no binding; no TRIANGLE line and no last line end: the new lines go last */
    const std::string end = keys_ini_update("# CROSS = E, Space, Return, 1\nL1 = V");
    EXPECT(end.rfind("# CROSS = E, Space, Return, 1\nL1 = V\nWEAPON1  = 1 ", 0) == 0);
    /* turned off by the player */
    EXPECT(keys_ini_update("WEAPON1 =\n" + cross) == "WEAPON1 =\n" + cross);

    if (fails) return 1;
    puts("test_weapon_keys: ok");
    return 0;
}
