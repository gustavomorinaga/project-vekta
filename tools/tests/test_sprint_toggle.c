/* port/kz1hd/sprint_toggle.h against a model of the game's sprint (func_002919C8, func_00291FA8, func_001FA698): one
 * press keeps the player running until the game or the player ends it, and only a new press starts it again. */
#include "sprint_toggle.h"
#include <stdio.h>

static int fails;
#define EXPECT(c) do { if (!(c)) { fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #c); fails++; } } while (0)

struct game { struct sprint_toggle t; int button, moving, stance, blocked, other, unread, hz; float forward, stamina; int run; };

static void tick(struct game* g)
{
    const int read = g->moving && !g->unread && g->stamina > 0.0f;
    struct sprint_seen s = { read ? g->button : SPRINT_UNREAD, g->moving, g->stance, g->run, g->other, g->forward, g->stamina,
                             1.0f / (float)g->hz };
    const int byte = sprint_step(&g->t, s);
    g->other = 0;
    g->run = byte && g->moving && g->stance == 4 && g->forward >= 0.0f && !g->blocked;
    g->stamina += (g->run ? -25.0f : 10.0f) / (float)g->hz;
    if (g->stamina > 100.0f) g->stamina = 100.0f;
    if (g->stamina < 0.0f) g->stamina = 0.0f;
}
static void ticks(struct game* g, int n) { while (n--) tick(g); }
static void press(struct game* g, int n) { g->button = 1; ticks(g, n); g->button = 0; ticks(g, 1); }

/* The weapon-change button held `held` ticks in a toggled run, as func_00291FA8 reads it (+0xEA, +0xEB): how often the
 * game changes the weapon. The actor's bit 0x4 follows the sprint byte `late` ticks later (func_00229ED0). */
static int weapon_change(int hz, int held, int late, int toggle)
{
    struct sprint_toggle t = { toggle, 0, 0.0f, 0.0f };
    int ea = 0, eb = 0, changes = 0, bytes[4] = { 1, 1, 1, 1 };
    for (int n = 0; n < hz; n++) {
        const int bit = bytes[late];
        eb = ea; ea = n >= 2 && n < 2 + held;
        if (!ea && eb && !bit) changes++;
        const int other = ea && !eb;
        if (toggle && sprint_change(&t, ea, eb, bit, 1.0f / (float)hz)) ea = 1;
        struct sprint_seen s = { 0, 1, 4, bit, other, 1.0f, 100.0f, 1.0f / (float)hz };
        const int byte = toggle ? sprint_step(&t, s) : 1;   /* Hold: the button stays down */
        for (int i = 3; i > 0; i--) bytes[i] = bytes[i - 1];
        bytes[0] = byte;
    }
    EXPECT(t.on == 0);
    return changes;
}

static void check(int hz)
{
    const struct game walk = { { 0, 0, 0.0f, 0.0f }, 0, 1, 4, 0, 0, 0, hz, 1.0f, 100.0f, 0 };
    struct game g = walk;
    ticks(&g, hz);     EXPECT(!g.run);
    press(&g, 1);      EXPECT(g.run);              /* a press of one tick */
    ticks(&g, hz);     EXPECT(g.run);
    press(&g, hz / 5); EXPECT(!g.run);             /* the next one ends it, however long it is */
    ticks(&g, hz);     EXPECT(!g.run);

    g = walk; press(&g, hz); EXPECT(g.run);        /* a long first press does not end it */

    /* standing still, going backward, crouching: over, and it stays over */
    g = walk; press(&g, 2); g.moving = 0;     ticks(&g, 1); EXPECT(!g.run); g.moving = 1;     ticks(&g, hz); EXPECT(!g.run);
    g = walk; press(&g, 2); g.forward = -1;   ticks(&g, 1); EXPECT(!g.run); g.forward = 1;    ticks(&g, hz); EXPECT(!g.run);
    g = walk; press(&g, 2); g.stance = 2;     ticks(&g, 1); EXPECT(!g.run); g.stance = 4;     ticks(&g, hz); EXPECT(!g.run);
    press(&g, 2); EXPECT(g.run);

    /* fire, reload, grenade, aim, weapon change: that very tick */
    g = walk; press(&g, 2); g.other = 1; ticks(&g, 1); EXPECT(!g.run); ticks(&g, hz); EXPECT(!g.run);

    /* a weapon change happens once, after a tap of one tick too, however late the bit goes off; Hold refuses it */
    for (int late = 0; late < 3; late++)
        for (int held = 1; held < hz / 2; held++) {
            EXPECT(weapon_change(hz, held, late, 1) == 1);
            EXPECT(weapon_change(hz, held, late, 0) == 0);
        }

    /* the game's bit goes off on steps and jumps: 0.4 s changes nothing, 0.6 s ends it */
    g = walk; press(&g, 2); g.blocked = 1; ticks(&g, hz * 2 / 5); g.blocked = 0; ticks(&g, 1); EXPECT(g.run);
    g.blocked = 1; ticks(&g, hz * 3 / 5); g.blocked = 0; ticks(&g, hz); EXPECT(!g.run);

    /* exhausted: it ends, also with the button still down, and a press under 30 does nothing */
    g = walk; press(&g, 2); ticks(&g, 5 * hz); EXPECT(!g.run && g.stamina < 30.0f);
    press(&g, 2); EXPECT(!g.run); ticks(&g, 5 * hz); EXPECT(!g.run && g.stamina > 30.0f);
    press(&g, 2); EXPECT(g.run);
    g = walk; g.button = 1; ticks(&g, 12 * hz); EXPECT(!g.run && g.stamina > 60.0f);
    ticks(&g, hz); EXPECT(!g.run); g.button = 0; ticks(&g, 1); press(&g, 2); EXPECT(g.run);

    /* ticks that do not read the button (Start) keep it as it was */
    g = walk; g.button = 1; ticks(&g, 2); g.unread = 1; ticks(&g, 3); g.unread = 0; ticks(&g, 3); EXPECT(g.run);

    /* the button down first, then walking: a press, as in the game */
    g = walk; g.moving = 0; g.button = 1; ticks(&g, hz); EXPECT(!g.run); g.moving = 1; ticks(&g, 1); EXPECT(g.run);
}

int main(void)
{
    check(30); check(60); check(144);
    if (fails) return 1;
    puts("test_sprint_toggle: ok");
    return 0;
}
