# The first-person weapon skinned from another frame's pose (2026-12-11)

Reported at 60 fps on a slow processor (a player's Xeon E5-2690 v3 with a GTX 1660 Super; #121's report 5 is
similar), and seen by the maintainer at 144 Hz in the dropship yard of chapter 9, "Hidden Pasts": the first-person
weapon shakes, shows the same pose two frames running while the world moves ("ghosting"), or has parts in different
poses. This page is the cause found in the code and the fix in `port/kz1hd/native/skin_sync.h`. The other cause, at
more than 30 ticks a second (the player controller's forward/backward flag), is a separate branch
(`fix/weapon-shake-144`, `move_vel.h`) and is not part of this fix.

## How a frame gets the wrong pose

From the EBOOT (re-kb notes 01, 15, 20 and 30; addresses of the US EBOOT):

1. Each frame of the main loop runs WaitForTick `func_0021C0F8`, then UpdateAndDraw `func_0021AB28`.
2. The simulation's step 9 (`func_001EE978` -> `func_001B81B8` -> Pose_BuildPalette `func_0018E29C`) writes each
   skinned model's bone palette in place: the same buffer every frame, re-allocated only when the bone count
   changes.
3. The draw starts with `func_0021E28C`: WaitIdle(`jm_gfx`) `func_00067ADC(2, 100)` for the previous frame's jobs,
   then jm_post's 624 jobs, then the previous frame's flip.
4. Pass 1 draws the first-person weapon (`func_001F7F10` -> `func_001BDAB4` -> `func_001A2D98`): 21 skinning jobs
   pushed to `jm_gfx` (workload 2, HiPrio), with no wait. Each job loads its palette (`element+0x74`) when it
   starts.
5. CopyFrame `func_001109E8` waits for jm_post, not for `jm_gfx`.

The game's only wait for `jm_gfx` is step 3 of the next frame, after that frame's simulation has rewritten the
palette. A job that starts after the next simulation's step 9 skins the weapon with the next frame's pose. The RSX
side is safe: each job releases a self-JUMP hole (`func_003174B0`) in the command buffer after its output, so the
GPU never reads vertices before the job wrote them. It reads vertices made from the wrong palette.

ASSUMPTION: on the PS3 this holds by timing. HiPrio has 4 SPUs and jm_post uses at most 3, so a skinning job starts
at once; and CopyFrame holds the PPU for about 10 ms of SPU post work before the next frame. The port finishes
jm_post at once (`KZ_JM_SKIP`, default), so that hold is gone, and the HiPrio worker thread can still have skinning
jobs pending when the next simulation starts.

## Two defects in the old sync (removed)

`native/jm.c` had a wait for this, `KZ_JM_GFX_SYNC_US`, off by default, which "never waited":

- It ran when the last job of a jm_post list was taken, and tested "the next command is the terminator". Each group
  of jm_post jobs ends with a barrier (type 2; 663 commands a frame = 624 jobs + 39 barriers), so the test was never
  true.
- Even when reached, it ran right after `func_0021E28C` had emptied `jm_gfx`, and before pass 1 pushed the weapon's
  jobs: `jm_gfx` was idle there by construction.

The old workaround `KZ_JM_SKIP_US=50` worked through its hold alone (624 x 50 us of serial hold a frame).

## The fix

At the end of `func_0021C0F8` (`native_ppu/clock.cpp`, already native; both the normal and the route-replay path),
`kz_skin_sync` (`native/jm.c`) waits while `jm_gfx` has an `Anim.Skinning` job (module `0x29`, its descriptor names
the code at `0x5A2080`) taken or still to take. It is the last point before any palette writer. Font jobs
(`Gfx.Font`, code `0x5A3000`) read no palette and are not waited for. The wait spins 256 times, then naps 20 us, and
gives up after `KZ_SKIN_SYNC_US` microseconds (default 10000, ASSUMPTION: a bound below one 60 Hz frame; `0` = no
wait, the frames are still counted). It reads only the job manager's header when `jm_gfx` is idle.

Counters, on the `[kz-stats]` line (`KZ_STATS=1`, which the route tools set), since the start:
`skin busy=` frames that started with any `jm_gfx` job left, `late=` with a skinning job left, `stale=` frames
simulated before those finished (the wait gave up, or was off), `wait=` the time waited, `maxwait=` the longest wait.
With `KZ_SKIN_SYNC_US=0` the same build counts the frames that were at risk: `stale` equals `late` there. A late
skinning job may still load its palette before step 9, so `stale` is an upper bound on the frames drawn with the
wrong pose, not an exact count.

Host test: `tools/tests/test_skin_sync.c` (a job that starts 5 ms late must read its own frame's palette).

## Measured (2026-12-11, NITRO: i7-13620H, the laptop on AC, headless)

The yard route `patio9-082-60rb.route` (chapter 9, 60 Hz clock, rebased), 13,745 frames, replayed uncapped (a
replay does not wait for the tick), one build, `KZ_SKIN_SYNC_US=0` (off) against the default (on), in alternating
runs. "2 E-cores" is `taskset -c 12-13`, the limited processor; "4 threads" is `taskset -c 0-3` (two P-cores).

| CPU, FOV | wait | fps | late | stale | waited (s) | longest wait (ms) |
|---|---|---|---|---|---|---|
| 2 E-cores, 120 | off | 62.4 | 9,629 | 9,629 | 0 | 0 |
| 2 E-cores, 120 | on | 59.9 | 9,018 | 30 | 25.1 | 10.9 |
| 2 E-cores, 120 | off | 62.6 | 9,751 | 9,751 | 0 | 0 |
| 2 E-cores, 120 | on | 58.9 | 9,379 | 20 | 25.7 | 10.8 |
| 2 E-cores, 87 | off | 69.9 | 10,446 | 10,446 | 0 | 0 |
| 2 E-cores, 87 | on | 68.3 | 9,939 | 12 | 22.7 | 10.4 |
| 4 threads, 120 | off | 131.6 | 10,674 | 10,674 | 0 | 0 |
| 4 threads, 120 | on | 121.5 | 10,697 | 2 | 10.8 | 10.1 |
| 4 threads, 120 | on | 124.8 | 10,819 | 2 | 10.6 | 10.0 |
| 4 threads, 120 | off | 131.5 | 9,801 | 9,801 | 0 | 0 |

Every run replayed with 0 position differences, except the FOV 87 pair (13,263 each, the same desync in both).
The counts are from the last `[kz-stats]` line of each run, so they stop up to 2 s before the replay's end.

- The wait removes all but a few stale frames: the rest are waits that reached the 10 ms bound.
- It costs frame rate in these uncapped replays, where the next frame starts at once and nothing hides the wait:
  on 2 E-cores 62.5 against 59.4 fps (-5 %) at FOV 120 and 69.9 against 68.3 (-2 %) at FOV
  87; on 4 threads 131.6 against 123.2 (-6 %). A game capped at 60 fps waits for the tick first, and the skinning wait then runs inside that slack;
  that case was not measured (a replay cannot be capped).
- At FOV 87 the route desyncs from the recording (the AI sees another view), so only its own pair is compared.
- Almost every frame starts with skinning left, on 4 threads too: the HiPrio worker rarely finishes the weapon's
  jobs before the next frame starts. The average wait is 1 ms on 4 threads and about 2.8 ms on 2 E-cores.

Not done: a look at the frames themselves (a frame dump of a stale frame), a run with a real limit at 60 fps on a slow
machine, and the 144 Hz route.

Next step if the cost matters: wait later, just before the first Pose_BuildPalette of the frame (`func_0018E29C`,
called from `func_001A0C14`, `func_001B81B8`, `func_001BD380`, `func_001F4630`), which gives the skinning the first
eight simulation steps; that needs a native wrapper and a new lift.
