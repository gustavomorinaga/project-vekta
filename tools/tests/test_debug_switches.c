/* port/kz1hd/debug_switches.h: a switch is on when set and not empty, and the trophy block uses the same rule as the
 * code that turns the feature on (an empty KZ_DEBUG_MENU or KZ_UNLOCK_LEVELS once turned the feature on and left
 * trophies stored). */
#include <stdio.h>
#include <string.h>
#include "debug_switches.h"

static int fails;
#define EXPECT(c) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", #c); fails++; } } while (0)

static const char* s_name;
static const char* s_value;
static const char* fake_env(const char* n) { return s_name && !strcmp(n, s_name) ? s_value : NULL; }

int main(void)
{
    EXPECT(kz_switch_on("1"));
    EXPECT(kz_switch_on("0"));   /* on: blocks (only KZ_DEBUG_GOD reads "0" as off, a stricter check) */
    EXPECT(!kz_switch_on(""));
    EXPECT(!kz_switch_on(NULL));

    s_name = NULL;
    EXPECT(kz_blocking_switch(fake_env) == NULL);
    for (size_t i = 0; i < sizeof kz_blocking_switches / sizeof kz_blocking_switches[0]; i++) {
        s_name = kz_blocking_switches[i];
        s_value = "";
        EXPECT(kz_blocking_switch(fake_env) == NULL);   /* empty: neither the feature nor the block */
        s_value = "1";
        const char* why = kz_blocking_switch(fake_env);
        EXPECT(why && !strcmp(why, s_name));
    }
    s_name = "KZ_PRESENT_MODE"; s_value = "1";   /* not a debug switch */
    EXPECT(kz_blocking_switch(fake_env) == NULL);
    if (fails) return 1;
    puts("test_debug_switches: ok");
    return 0;
}
