/* How far the movie player reads ahead, and what it does when the sound falls behind (sail.cpp).
 *
 * The game asks for one block of 256 frames per cellAudio block played, so the sound can never
 * catch up by itself: whatever is missing once stays missing until the movie ends (#322: the
 * opening movie's sound came 0.3 s late). Two things keep it on the movie's clock:
 *  - the reader goes on for sound even with many pictures waiting. The files put up to 33
 *    pictures between two pieces of sound (counted in all 28 movies, 2026-12-30);
 *  - sound that is late all the same (a stall, a sound device that stopped) is dropped.
 * Pure functions for tools/tests/test_movie_sync.c. */
#ifndef KZ_MOVIE_SYNC_H
#define KZ_MOVIE_SYNC_H

#include <stddef.h>

#define KZ_MOVIE_RATE        48000
#define KZ_MOVIE_BLOCK       256
#define KZ_MOVIE_PICTURES    4                     /* decoded pictures to keep ready */
#define KZ_MOVIE_PICTURES_MAX 41                   /* 33 and a quarter of a second more (3.6 MB each) */
#define KZ_MOVIE_SOUND       (KZ_MOVIE_RATE / 4)   /* sound to keep ready, in frames */
#define KZ_MOVIE_LATE_BLOCKS 8                     /* 43 ms: later than this is dropped */

/* Read more of the file? pictures and sound (in frames): decoded and waiting. */
static inline int kz_movie_read_on(size_t pictures, size_t sound, int has_sound)
{
    if (pictures < KZ_MOVIE_PICTURES) return 1;
    return has_sound && sound < KZ_MOVIE_SOUND && pictures < KZ_MOVIE_PICTURES_MAX;
}

/* Blocks to drop before the next one is given out: clock is the movie's time in seconds, served
 * the blocks given out or dropped since it started, waiting the whole blocks decoded. */
static inline size_t kz_movie_drop_blocks(double clock, unsigned long long served, size_t waiting)
{
    const long long late = (long long)(clock * KZ_MOVIE_RATE / KZ_MOVIE_BLOCK) - (long long)served;
    if (late <= KZ_MOVIE_LATE_BLOCKS) return 0;
    return (size_t)late < waiting ? (size_t)late : waiting;
}

#endif
