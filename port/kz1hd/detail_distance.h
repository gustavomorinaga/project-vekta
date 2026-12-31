/* ENHANCEMENT: Detail Distance (detail_distance in kz1hd_pc.ini, 100 by default: the game's). How far away the
 * game keeps its detailed models, grass, decals and small objects before it takes a simpler one or fades them out.
 *
 * GameSystem::CameraToView (0x21A058) gives the rasterizer one distance scale for each view:
 *     *(gs + 0x20) x tan(*0x82872C / 2) / tan(camera fov / 2)
 * and every level-of-detail pick, grass, decal and fade distance reads that one float. The level build
 * (GameSystem::BuildLevel) sets gs + 0x20 to 1.0 for one view and 0.4 for two, so a larger value is more detail
 * farther away. The port multiplies what the game put there; at 100 it never writes.
 *
 * Plain C: tools/tests/test_detail_distance.c. */
#ifndef KZ_DETAIL_DISTANCE_H
#define KZ_DETAIL_DISTANCE_H

#define KZ_GAME_SYSTEM   0x00828734u   /* gGameSystem */
#define KZ_DETAIL_OFFSET 0x20u

/* base: what the game last put there; ours: what the port last wrote over it; gs: whose field it was */
struct detail_distance { unsigned gs; float base, ours; };

/* One frame: now is the field's value in the game system gs. Returns the value it should have (now: leave it). A
 * value that is not the port's is a new one of the game's (a level was built). */
static inline float detail_distance_step(struct detail_distance* d, unsigned gs, float now, int pct)
{
    if (gs != d->gs || now != d->ours) {
        d->gs = gs; d->base = now; d->ours = now;
    }
    if (!(d->base > 0.0f && d->base <= 1.0f)) return now;   /* not a scale the game sets: not in a level yet */
    d->ours = pct == 100 ? d->base : d->base * (float)pct / 100.0f;
    return d->ours;
}

#endif
