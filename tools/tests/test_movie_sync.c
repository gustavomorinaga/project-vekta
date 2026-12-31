/* The movie player's read-ahead and the sound's place on the clock (port/kz1hd/movie_sync.h): a
 * movie laid out like the game's files is played block by block, as the game asks for it. */
#include <assert.h>
#include <stdio.h>
#include "movie_sync.h"

enum { BLOCKS_S = KZ_MOVIE_RATE / KZ_MOVIE_BLOCK };

/* Plays 20 s at fps: `gap` pictures, then the sound that goes with them, over and over, after a
 * first piece of sound. The sound is not asked for between hold0 and hold1 (a stall). Returns the
 * latest the sound was, in blocks, from `from` seconds on. */
static long long play(double fps, int gap, double hold0, double hold1, double from, unsigned* dropped)
{
    size_t pictures = 0, sound = (size_t)(KZ_MOVIE_RATE * 0.216);
    unsigned long long served = 0, read = 0, shown = 0;
    long long worst = 0;
    *dropped = 0;
    for (int b = 0; b < 20 * BLOCKS_S; b++) {
        const double clock = (double)b * KZ_MOVIE_BLOCK / KZ_MOVIE_RATE;
        while (pictures && (double)shown / fps <= clock) { pictures--; shown++; }
        while (kz_movie_read_on(pictures, sound, 1)) {
            pictures++;
            if (++read % (unsigned)gap == 0) sound += (size_t)(gap * KZ_MOVIE_RATE / fps);
            while (pictures && (double)shown / fps <= clock) { pictures--; shown++; }
        }
        if (clock >= hold0 && clock < hold1) continue;
        const size_t drop = kz_movie_drop_blocks(clock, served, sound / KZ_MOVIE_BLOCK);
        sound -= drop * KZ_MOVIE_BLOCK; served += drop; *dropped += (unsigned)drop;
        if (sound >= KZ_MOVIE_BLOCK) { sound -= KZ_MOVIE_BLOCK; served++; }
        const long long late = (long long)b - (long long)served;
        if (clock >= from && late > worst) worst = late;
    }
    return worst;
}

int main(void)
{
    unsigned dropped;
    /* The widest gap of the game's movies, and the opening movie's: never short, nothing dropped. */
    assert(play(29.97, 33, 0, 0, 0, &dropped) <= 0 && dropped == 0);
    assert(play(25.0, 28, 0, 0, 0, &dropped) <= 0 && dropped == 0);
    /* Half a second with no sound asked for: back on the clock at once, by dropping it. */
    assert(play(25.0, 28, 5.0, 5.5, 5.51, &dropped) <= KZ_MOVIE_LATE_BLOCKS && dropped > 80 && dropped < 100);
    /* A little late is left alone: a drop is heard. */
    assert(kz_movie_drop_blocks(1.0, BLOCKS_S - KZ_MOVIE_LATE_BLOCKS, 50) == 0);
    assert(kz_movie_drop_blocks(1.0, BLOCKS_S - 20, 50) > 0);
    assert(kz_movie_drop_blocks(1.0, BLOCKS_S + 4, 50) == 0);   /* ahead */
    assert(kz_movie_drop_blocks(1.0, 0, 7) == 7);               /* no more than there is */
    /* A movie with no sound does not fill the memory with pictures. */
    assert(!kz_movie_read_on(KZ_MOVIE_PICTURES, 0, 0));
    assert(!kz_movie_read_on(KZ_MOVIE_PICTURES_MAX, 0, 1));
    puts("movie sync: ok");
    return 0;
}
