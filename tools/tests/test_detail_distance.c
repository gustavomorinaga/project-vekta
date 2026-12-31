/* detail_distance.h: the game's scale times the option's, back to the game's at 100, and a new level's taken anew. */
#include <stdio.h>
#include "detail_distance.h"
static int fails;
#define EXPECT(c) do { if (!(c)) { fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)
int main(void)
{
    struct detail_distance d = { 0, 0, 0 };
    float v = 1.0f;
    for (int i = 0; i < 100; i++) { v = detail_distance_step(&d, 0x1000, v, 100); EXPECT(v == 1.0f); }   /* default */
    for (int i = 0; i < 100; i++) { v = detail_distance_step(&d, 0x1000, v, 200); EXPECT(v == 2.0f); }   /* not 4, 8.. */
    v = detail_distance_step(&d, 0x1000, v, 300); EXPECT(v == 3.0f);
    v = detail_distance_step(&d, 0x1000, v, 100); EXPECT(v == 1.0f);
    v = detail_distance_step(&d, 0x1000, v, 200);
    v = 0.4f;                                          /* a split-screen level built: its own scale kept */
    v = detail_distance_step(&d, 0x1000, v, 200); EXPECT(v == 0.8f);
    v = detail_distance_step(&d, 0x1000, v, 100); EXPECT(v == 0.4f);
    v = detail_distance_step(&d, 0x1000, v, 150);
    v = 1.0f; v = detail_distance_step(&d, 0x1000, v, 150); EXPECT(v == 1.5f);
    EXPECT(detail_distance_step(&d, 0x2000, 1.0f, 150) == 1.5f);   /* another game system */
    EXPECT(detail_distance_step(&d, 0x2000, 0.0f, 300) == 0.0f);   /* not set yet, or not a scale: left alone */
    EXPECT(detail_distance_step(&d, 0x2000, 5e9f, 300) == 5e9f);
    if (fails) return 1;
    puts("test_detail_distance: ok");
    return 0;
}
