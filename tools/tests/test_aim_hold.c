/* port/kz1hd/aim_hold.h against a model of the game's zoom (func_001FF240): the player aims exactly while the button is
 * down and the game allows it, with no flicker, and a scope's zoom stays where it starts. */
#include "aim_hold.h"
#include <stdio.h>

static int fails;
#define EXPECT(c) do { if (!(c)) { fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #c); fails++; } } while (0)

struct game { int state; float factor, start, max; int scope, blocked, body, starts, stops; float walk; };

static void zoom(struct game* g, int now, int before)   /* func_001FF240 */
{
    if (g->blocked || (g->state == 2 && fabsf(g->walk) >= 0.1f)) { g->state = 0; g->factor = 1.0f; return; }
    if (now && !before) {
        if (g->factor == 1.0f) { g->state = g->scope ? 2 : 1; g->factor = g->start; g->starts++; }
        else { g->state = 0; g->factor = 1.0f; g->stops++; }
    } else if (g->state) {
        g->factor += g->state == 1 || now ? 0.5f : 0.0f;
        if (g->factor > g->max) g->factor = g->max;
        if (g->factor < g->start) g->factor = g->start;
    }
    if (!g->body) { g->state = 0; g->factor = 1.0f; }   /* func_001FD9C0 */
}
static void tick(struct game* g, int button)   /* button -1: the tick read none */
{
    zoom(g, aim_press(button < 0 ? AIM_UNREAD : button, g->state, g->factor, g->body, aim_scope_walk(g->scope ? 21 : 2, g->walk != 0.0f, g->walk)), 0);
}
static void ticks(struct game* g, int button, int n) { while (n--) tick(g, button); }

int main(void)
{
    struct game g = { 0, 1.0f, 2.0f, 3.0f, 0, 0, 1, 0, 0, 0 };
    ticks(&g, 0, 5);  EXPECT(!g.state && !g.starts);
    ticks(&g, 1, 1);  EXPECT(g.state == 1);
    ticks(&g, 1, 50); EXPECT(g.state == 1 && g.factor == 3.0f && g.starts == 1 && !g.stops);
    ticks(&g, 0, 1);  EXPECT(!g.state && g.factor == 1.0f);
    ticks(&g, 0, 50); EXPECT(!g.state && g.starts == 1 && g.stops == 1);

    /* a reload or a sprint stops it; still held after, it aims again; let go meanwhile, it does not */
    ticks(&g, 1, 5); g.blocked = 1; ticks(&g, 1, 20); EXPECT(!g.state);
    g.blocked = 0; ticks(&g, 1, 2); EXPECT(g.state == 1);
    g.blocked = 1; ticks(&g, 1, 5); ticks(&g, 0, 5); g.blocked = 0; ticks(&g, 0, 5); EXPECT(!g.state);

    /* ticks that read no buttons (Start, the first one after a pause or a hitch) keep the aim, or keep not aiming */
    ticks(&g, 1, 5); g.stops = 0; ticks(&g, -1, 1); ticks(&g, 1, 5); EXPECT(g.state == 1 && !g.stops);
    ticks(&g, -1, 9); EXPECT(g.state == 1);
    ticks(&g, 0, 2); ticks(&g, -1, 9); EXPECT(!g.state);

    /* out of the first person: no press at all */
    g.starts = 0; g.body = 0; ticks(&g, 1, 20); EXPECT(!g.state && g.starts == 0);
    g.body = 1; ticks(&g, 1, 1); EXPECT(g.state == 1);
    ticks(&g, 0, 2);

    /* walking stops no other weapon's zoom */
    g.walk = 1.0f; ticks(&g, 1, 10); EXPECT(g.state == 1); ticks(&g, 0, 2); g.walk = 0.0f;

    /* a scope opens at its start zoom and stays there while the button is down */
    struct game s = { 0, 1.0f, 2.5f, 9.0f, 1, 0, 1, 0, 0, 0 };
    ticks(&s, 1, 40); EXPECT(s.state == 2 && s.factor == 2.5f && s.starts == 1);
    /* walking closes it and it stays closed, no opening every other tick; standing still while held opens it once */
    s.walk = -1.0f; ticks(&s, 1, 30); EXPECT(!s.state && s.starts == 1);
    s.walk = 0.0f;  ticks(&s, 1, 5);  EXPECT(s.state == 2 && s.starts == 2);
    ticks(&s, 0, 1);  EXPECT(!s.state);
    s.walk = 0.5f; ticks(&s, 1, 30); EXPECT(!s.state && s.starts == 2);   /* pressed while walking */
    ticks(&s, 0, 1); s.walk = 0.0f;

    /* a zoom that starts at 1: let go on its first frame, it still ends */
    struct game o = { 0, 1.0f, 1.0f, 2.0f, 0, 0, 1, 0, 0, 0 };
    ticks(&o, 1, 1);  EXPECT(o.state == 1 && o.factor == 1.0f);
    ticks(&o, 0, 2);  EXPECT(!o.state && o.factor == 1.0f);
    ticks(&o, 1, 20); EXPECT(o.state == 1 && o.factor == 2.0f);

    if (fails) return 1;
    puts("test_aim_hold: ok");
    return 0;
}
