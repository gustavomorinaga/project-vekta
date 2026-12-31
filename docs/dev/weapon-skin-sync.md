# The first-person weapon skinned from another frame's pose (2026-12-11)

Reported at 60 fps on a slow processor (a player's Xeon E5-2690 v3 with a GTX 1660 Super; #121's report 5 is
similar), and seen by the maintainer at 144 Hz in the dropship yard of chapter 9, "Hidden Pasts": the first-person
weapon shakes, shows the same pose two frames running while the world moves ("ghosting"), or has parts in different
poses. This page is the cause found in the code and the fix in `port/kz1hd/native/skin_sync.h`.

The player controller's "moving forward" flag (`func_00294178`, controller `+0x24`), which can change every few frames
above 30 ticks a second when the player pushes into a wall, was taken for a second cause in November 2026. It is not
one: it feeds the Speed of the player's own third-person body, which his view does not draw. The first-person arms
take their Speed from the stick (`func_001FA698`). Checked on 2026-12-30 in chapter 9, no window, walking into the
rock face for 14 s with the flag forced off on every other frame: it changed 68 times a second at the 144 limit
(28 at 60), and no bone of the arms or the gun left its path by 1 cm in any frame (2,016 frames at 144, 839 at 60),
as without the forcing. (Bone 1 is left out: it holds the walk clip's forward travel and falls back once a cycle at
every frame rate.) The one way from the flag to the arms is sprinting, which needs it set.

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

At the frame's first call of Pose_BuildPalette `func_0018E29C` (`native_ppu/pose.cpp`, a wrapper around the lifted
body; its callers in re-kb: SkinnedMeshInstance::OnMsgUpdate `0x1A0C14`, Anim_EvaluatePose `0x1B81B8`, `0x1BD380`,
Face_Apply `0x1F4630`), `kz_skin_sync` (`native/jm.c`) waits while `jm_gfx` has an `Anim.Skinning` job (module
`0x29`, its descriptor names the code at `0x5A2080`) taken or still to take. The end of `func_0021C0F8`
(`native_ppu/clock.cpp`, both the normal and the route-replay path) arms the check, and the first palette build
runs it, once a frame: it is the first palette writer, and the skinning jobs overlap the simulation's steps before
it, as on the PS3. `KZ_SKIN_SYNC_AT=tick` runs the check at the end of `func_0021C0F8` instead (the first version of
this fix, before the whole simulation; it cost frame rate when the processor is the limit, see below). Font jobs
(`Gfx.Font`, code `0x5A3000`) read no palette and are not waited for. The wait spins 256 times, then naps (20 us on
Linux; on Windows on jm.c's high-resolution timer, `jm_idle_nap`, as mingw-w64's `usleep(20)` is `Sleep(0)`, a
spin), and gives up after `KZ_SKIN_SYNC_US` microseconds (default 10000, ASSUMPTION: a bound below one 60 Hz frame;
`0` = no wait, the frames are still counted). It reads only the job manager's header when `jm_gfx` is idle.

It polls the header without the line lock, as jm.c's workers do (polling under it starved the other threads). Two
races follow from that, and both are closed:

- A worker claims a job in one commit (the policy module's PUTLLC): the ticket moves on and a slot takes the job.
  The wait reads the untaken range (ticket to terminator) first and the slots second, so a claim between the two
  reads is still seen in its slot.
- A commit copies the line byte by byte under the lock, so a read can see the new ticket with the old slots. An idle
  answer is therefore read once more under `spu_lockline_lock` before the wait ends (at most two lock takes a frame).

The host test covers both (a claim landing between the reads, a commit read half-way).

Counters, on the `[kz-stats]` line (`KZ_STATS=1`, which the route tools set), since the start:
`skin busy=` frames that started with any `jm_gfx` job left, `late=` with a skinning job left, `stale=` frames
simulated before those finished (the wait gave up, or was off), `wait=` the time waited, `maxwait=` the longest wait.
With `KZ_SKIN_SYNC_US=0` the same build counts the frames that were at risk: `stale` equals `late` there. A late
skinning job may still load its palette before step 9, so `stale` is an upper bound on the frames drawn with the
wrong pose, not an exact count. It is a loose one: a taken job has usually loaded its palette already, and with the
wait off most frames count as stale on 4 threads at 131 fps too, where no shaking is reported. So the fall of `stale`
shows that the wait holds, not that fewer frames were drawn with the wrong pose; that needs the real event (a stamp
of each palette write against the job's palette DMA) or a frame dump, neither done yet.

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
  87; on 4 threads 131.6 against 123.2 (-6 %). For the cost at a 60 fps limit, see the paced runs below.
- At FOV 87 the route desyncs from the recording (the AI sees another view), so only its own pair is compared.
- Almost every frame starts with skinning left, on 4 threads too: the HiPrio worker rarely finishes the weapon's
  jobs before the next frame starts. The average wait is 1 ms on 4 threads and about 2.8 ms on 2 E-cores.

### Paced at 60 fps (2026-12-11, the same machine, build with the read order and lock fixes)

`KZ_ROUTE_PACE=1` holds each replayed frame until its recorded time (60 Hz), in the frame clock before the skinning
wait, as a 60 fps limit holds the game for its tick. Same route, `taskset -c 12-13`, alternating runs:

| FOV | wait | fps | 1 % low | late | stale | waited (s) | longest wait (ms) | gap (ms) |
|---|---|---|---|---|---|---|---|---|
| 120 | off | 59.6 | 20.2 | 7,590 | 7,590 | 0 | 0 | 27 |
| 120 | on | 59.6 | 19.6 | 8,291 | 23 | 23.9 | 10.7 | 27 |
| 87 | on | 59.6 | 21.9 | 6,072 | 8 | 18.2 | 10.1 | 21 |
| 87 | off | 59.6 | 22.0 | 4,062 | 4,062 | 0 | 0 | 22 |
| 120 | on | 59.6 | 19.7 | 8,690 | 18 | 25.2 | 11.0 | 27 |

The uncapped replay reaches only 62.5 fps there, so this is the limited CPU with little slack, the reporter's case.
The average frame rate does not move (230.7 s for 13,745 frames in every run); the 1 % low moves by 0.1 to 0.6 fps,
within the spread of the two FOV 120 "on" runs. The waits (about 1.7 ms a frame) come out of the pace's sleep.

### Against the release, and the wait moved to the first palette build (2026-12-11)

The tables above wait at the end of `func_0021C0F8`. Measured against the branch's base (47262ff, built the same
way) on the same machine, paced, `taskset -c 12-13` (E-cores, at most 3.6 GHz), alternating runs:

- 60 Hz route, 3 pairs at FOV 120 and 3 at FOV 87: the same 59.6 fps and 230.7 s in every run; the 1 % low (the
  replay's own, from presents) differs by 0.0 fps at FOV 120 and +0.3 fps (95 % interval -0.4 to +1.1) at FOV 87.
  Stale frames with the wait: 19 to 23 at FOV 120, 7 or 8 at FOV 87; the same build counting only: 7,552 and 4,265.
- 144 Hz route (`patio9-082-144rb.route`, 24,755 frames; two E-cores cannot reach 144, so this is the case where the
  processor is the limit), 2 pairs at FOV 120: the base 68.2 and 66.4 fps, the wait at the tick 62.4 and 64.1
  (-6 %, the same sign in both pairs). That cost is the overlap lost: the wait averaged 2.1 ms a frame, of which
  about 1.4 ms became frame time.

So the wait moved to the frame's first palette build. One build with the wrapper, `KZ_SKIN_SYNC_AT=tick` against the
default, alternating:

| route | wait at | fps | 1 % low | late | stale | waited (s) |
|---|---|---|---|---|---|---|
| 144 Hz | tick | 64.3 | 23.2 | 17,695 | 15 | 49.6 |
| 144 Hz | first palette | 65.5 | 24.4 | 7,200 | 3 | 12.6 |
| 144 Hz | tick | 55.5 | 20.9 | 19,602 | 30 | 69.4 |
| 144 Hz | first palette | 66.7 | 24.7 | 8,004 | 1 | 13.9 |
| 144 Hz | tick | 63.3 | 24.2 | 18,276 | 10 | 51.8 |
| 144 Hz | first palette | 67.1 | 24.7 | 7,238 | 2 | 12.8 |
| 60 Hz, FOV 120 | tick | 59.6 | 19.9 | 8,994 | 15 | 26.9 |
| 60 Hz, FOV 120 | first palette | 59.6 | 20.0 | 2,258 | 7 | 5.2 |
| 60 Hz, FOV 120 | tick | 59.6 | 19.5 | 8,737 | 19 | 25.3 |
| 60 Hz, FOV 120 | first palette | 59.6 | 20.0 | 2,307 | 3 | 5.4 |

At the first palette build the skinning has usually finished: about a quarter as many late frames and a fifth of
the time waited, and at 144 Hz the frame rate (66.4 fps on average) is back within the base's two runs (66.4 and
68.2). The stale frames left are, as before, waits that reached the 10 ms bound.

The final build at the 60 Hz route, FOV 87: the wait at the tick 59.6 fps, 1 % low 21.9, late 5,135, stale 5; at
the first palette build 59.6 fps, 1 % low 22.4, late 1,359, stale 1; counting only at the first palette build
(`KZ_SKIN_SYNC_US=0`) 1,251 stale. So of the 4,265 frames that started with skinning left there, only about 1,300
still had it at the first palette write: the count at the tick overstated the frames at risk about threefold.

Not done: a look at the frames themselves (a frame dump of a stale frame, or a stamp of each palette write against
the job's palette DMA), a run on the reporter's machine with the game's own limit, and any run of the Windows build
(its nap is jm.c's timer, which wakes about 0.5 ms late there; the cost on Windows is not known). The 144 Hz route
desyncs from its recording (about 10,000 position differences in most runs, of both builds), so its runs compare
the load, not an identical scene.

Open questions:

- FlushStreaming `func_0021BDF8` runs inside `func_0021C0F8`, before the wait. If streaming can free a mesh or
  skeleton that a pending skinning job still reads, the wait comes too late for that; not checked in re-kb.
- Why the HiPrio jobs end so late (on 4 threads about 78 % of frames start with skinning left) is not known; the
  wait may hide a worker wake-up delay that is the real problem.
- Whether anything other than Pose_BuildPalette writes a palette buffer (`element+0x74`) in the simulation: not
  checked in re-kb. A frame with no palette build before its draw leaves the check armed, so the next build, maybe
  in that frame's draw, waits for that frame's own jobs: a cost, not a wrong pose.

## The 144 Hz shake in the yard, measured again on ps3recomp v0.20.0 (2026-12-20)

Plan item CO7. Machine NITRO (i7-13620H, RTX 4050 Laptop, driver 595.112.7.0, Linux, on AC, headless,
`taskset -c 0-3`), branch base 28b481c (ps3recomp v0.20.0, #253; the wait above, #228). Paced replays
(`KZ_ROUTE_PACE=1`) of the yard routes `patio9-082-144rb` and `patio9-082-60rb` from their profiles, level 9 with
`KZ_UNLOCK_LEVELS=1`, the clock at the route's rate, FOV 120 and weapon FOV 120 (the routes' ini).

The measure: `KZ_FPW_LOG=<file>` (`native_ppu/fp_camera.cpp`, a wrapper of the camera step `func_001FD9C0`) logs
each frame, after the view `fp+0x1E0` and the arms' draw matrix `fp+0xA0` are built, where the arms' bones are in the
view's own frame (the place on the screen before the projection), with the game clock's ticks of the frame, the
view's shake amplitude `fp+0x2D4`, the weapon lag `fp+0x2A8/+0x2AC` and the sway; `KZ_FPW_BONES=<file>` adds every
bone a frame in binary. The log's last columns are the camera bone in the body's frame (`fp+0x220`) and what the
player is doing; `tools/fpw_bob.py` reads the camera's bob from them, by weapon and movement. `tools/fpw_steps.py` gives the step, the jerk (second difference) and the share of frame pairs
whose steps differ more than 3 times. The camera bone comes out at the view's origin to 1e-5 in every frame, which
checks the matrices' reading.

| run | route | fps | skinning late / stale | root step (median) | jerk / step | uneven pairs |
|---|---|---|---|---|---|---|
| 144, wait on | 144rb, 24,755 frames | 126.6 | 24 / 0 | 0.0026 | 0.029 | 1.8 % |
| 144, lag and sway off (`fp+0x16C` = 0, an experiment) | 144rb | 126.6 | 22 / 0 | 0.0026 | | |
| 144, wait off (`KZ_SKIN_SYNC_US=0`) | 144rb | 126.7 | 36 / 36 | | | |
| 60, wait on | 60rb, 13,745 frames | 59.6 | 2 / 0 | 0.0060 | 0.149 | 4.7 % |

What it shows:

- **The skinning race of this page is nearly gone on the new base.** With the wait off, 36 of 24,755 frames at 144
  started their simulation with a skinning job left (on 2026-12-11, before ps3recomp v0.20.0 changed the SPURS
  scheduling, about 10,000 of 13,745 did in uncapped replays of the 60 Hz route on the same 4 threads); with the wait
  on 24 were late and none stale, waiting 7 ms in all.
- **The arms' bones move as smoothly at 144 as at 60.** Per frame the step follows the frame's ticks (median 0.0025
  for a 1-tick frame, 0.0048 for a 2-tick one), so a frame that takes more ticks moves the weapon further. That
  explains the F12 captures of 2026-11-12 (0.20 then 0.04 units): a captured frame runs slow and takes several ticks.
  Around a local line fit over 1/30 s of game time the gun's bones (21, 50, 56) leave a residual of 0.0011 to 0.0013
  (rms) at 144 and 0.0018 to 0.0019 at 60: no extra high-frequency motion at 144.
- **Not the lag or the sway.** With both off the gun bones' residual is the same within 6 % (rms; its median falls
  from 0.0004 to 0.0003). Their filters are per frame (re-kb
  note 31 section 5.1) but feed the weapon's aim variables smoothly here.
- **Not the view shake.** The shake `fp+0x2D4` (a fresh random offset of the view, not of the weapon, every frame
  while it is on: re-kb notes 09 and 31) stayed 0 in every frame of both yard routes and of the Level 1 combat route
  `fase1-082` (15,305 frames). At 144 it would jitter 4.8 times as often as on the PS3, but it does not run here.
- The body's 15 Hz pose and its two heading turns a frame do not reach the view or the weapon while the player is
  alive (the view is a bone of the arms, evaluated every frame, and both matrices are built after both turns and the
  move): read in the EBOOT, not measured.

Not found: what the maintainer saw. The replay does not reproduce a shake in this measure on NITRO, and it looks at the
palette the PPU built, not at the vertices the skinning jobs wrote or at the frames on the screen. Next steps: the same
log on the reporters' machines (#121, reports 11 and 15: fast processors at 144 and high FOV), and a frame-level
check (the weapon's place in dumped frames, `SHOTS=`) in the yard at 144.

## The micro-stutter below the limit, and the finer clock (2026-12-23)

Machine VADER, Windows, the build of `KZ_FPW_LOG` above on release/v0.9.0 (9f03dc1), played by hand in the yard of
"Hidden Pasts", turning with the mouse. The maintainer saw no shake there, but a micro-stutter of the weapon in the
first condition only:

| limit | fps | jerk / step | seen |
|---|---|---|---|
| 144 | about 100 | 0.64 | micro-stutter |
| 144 (render scale 50) | about 142 | 0.033 | smooth |
| 60 | 60 | 0.22 | smooth |

The field of view (87 against 110) made no difference. The game clock ran at the limit, one tick a frame there, and
`func_0021C0F8` gives a frame the whole ticks that passed: at about 100 fps a 10 ms frame got 1 tick or 2, 6.9 or
13.9 ms of game time. The weapon moves by game time and the mouse turns the view by its counts, so the distance
between the two swung. That the shaking players report in #121 has the same origin is a hypothesis.

The fix (`pc_clock_hz`, `port/kz1hd/pc_rates.h`): from the 120 limit up the clock runs at the largest multiple of the
limit within 1000 Hz (144: 864, six ticks a frame) and the wait before `func_0021C0F8` (`native_ppu/clock.cpp`) holds
a frame until the next whole group, which starts at the same millisecond as the limit's own tick. The lifted function,
the tick constants (`tick_rate.h`) and the tick cap are used as they were for the Unlimited limit, a 1000 Hz clock
since 0.8.0; the game's logic already ran with steps of 5 to 15 of those ticks there.

- Limit held: the same frames, the same time steps (`tools/tests/test_tick_fine.c`, simulated, all four limits).
- 144 limit at about 100 fps, simulated: the time step is 0.53 ms off the real frame on average and 0.94 at most;
  with one tick a frame 3.42 and 4.09.
- 30, 60 and Unlimited: not changed. Below 100 a flip is shown on the 60 Hz cadence, a whole number of ticks apart.
- `KZ_TICK_FINE=0`: one tick a frame, as before. A `KZ_TICK_HZ` other than the limit's clock also counts one a frame.
- A route recorded at one of these limits now says `H tick_hz 864` (or 960, 990); the 144 Hz routes still replay with
  `KZ_TICK_HZ=144`, which the route tools set from the file.

Not done: a run in the game. To check there: the three conditions above with `KZ_TICK_FINE=0` and with the default,
`KZ_FPW_LOG` on, and the frame rate at a held 144.

## The camera's bob, measured (2026-12-31)

Level 1, Linux, 60 fps, the starting rifle, scripted sticks (forward and back on uneven ground), read by
`tools/fpw_bob.py`. Half of the 5th to 95th percentile range, in game units, of the camera bone in the body's frame:

| Movement | Seconds | x | y | z | Strongest frequency of z | Turn |
|---|---|---|---|---|---|---|
| Standing still | 42.1 | 0.000 | 0.000 | 0.001 | | 0.8 degrees |
| Walk | 6.3 | 0.003 | 0.006 | 0.004 | 2.3 Hz | 0.0 degrees |
| Run | 8.7 | 0.029 | 0.069 | 0.044 | 2.1 Hz | 0.5 degrees |
| Sprint | 1.3 | 0.040 | 0.073 | 0.080 | 2.7 Hz | 1.2 degrees |
| Crouched walk | 6.8 | 0.029 | 0.045 | 0.027 | 1.4 Hz | 0.5 degrees |

The bob is a movement of the camera's place far more than of its direction. The sprint row is one short stretch, and
only one weapon was measured. A crouched stretch counted as still is left out: it held the change of pose.
