# Release benchmarks

Each release measured against the one before it, on the same machines and scenes. How the tools work is in
[perf-bench.md](perf-bench.md) and [measuring.md](measuring.md); the running notes are in
[performance.md](performance.md).

How to read the tables: the two versions run alternately, in pairs, and the difference is the mean of the paired
differences (new minus old) with its 95 % interval (Student's t). **When the interval holds zero, the entry says "no
measurable difference"**, whatever the means look like. "1 % low" is 1000 divided by the mean of the slowest 1 % of the
frame times, in fps. Numbers compare only within one table: the machines, scenes and CPU limits differ.

## v0.9.0 against v0.8.2, 2026-12-29

v0.8.2 is the published release (tag `v0.8.2`, 92cf27b). v0.9.0 was measured at commit
66a9745; the release (tag `v0.9.0`, 7295ee7) has the same game code.
US edition, PS3 styles, V-Sync off, warm shader cache, the same `kz1hd_pc.ini` on both sides.

In short:

- **Windows:** v0.9.0 used less CPU in the three scenes (4.5 to 24.6 % less). In Level 1 with the limit at 144 it
  also ran 5.3 % faster on average, with a 9.2 % higher 1 % low.
- **Linux, game held to 4 CPU threads:** about 5 % more fps on the two 144 Hz routes. No measurable fps difference on
  the two 60 Hz routes; on one of them v0.9.0 used 5.2 % more CPU per frame, which is inconclusive because the replays
  took different paths.
- **Did not improve measurably:** the longest frame and the 0.1 % low.
- **Not shown here:** that v0.9.0 cures the freezes players reported on v0.8.2. Neither version froze in our runs.

### Windows desktop

i7-11700K **capped at 4.0 GHz**, RTX 3070 Ti, driver 596.21, Windows 11, a 1920x1080 window, 100 % render scale, 144 Hz
screen. Five pairs per scene, 60 s measured per run with PresentMon 2.6.1 after a discarded warm-up run per version.
30 measured runs, none excluded or repeated. CPU is the whole process, as a percentage of one core.

**Level 1, limit 60**

| | v0.8.2 | v0.9.0 | Difference [95 %] |
|---|---|---|---|
| Average fps | 59.88 | 59.93 | +0.04 [+0.01, +0.08], at the limit in both |
| 1 % low, fps | 53.69 | 57.23 | +3.54 [+1.50, +5.59] |
| 0.1 % low, fps | 41.22 | 46.38 | no measurable difference |
| p99 frame time, ms | 17.07 | 16.96 | -0.11 [-0.19, -0.04] |
| CPU, % of a core | 342.7 | 258.4 | **-84.3 [-88.3, -80.3], 24.6 % less** |
| GPU use, % | 38.7 | 39.0 | no measurable difference |

**Level 1, limit 144** (neither version reaches the limit)

| | v0.8.2 | v0.9.0 | Difference [95 %] |
|---|---|---|---|
| Average fps | 102.43 | 107.89 | **+5.46 [+2.61, +8.31], 5.3 % more** |
| 1 % low, fps | 48.03 | 52.46 | **+4.42 [+2.51, +6.34], 9.2 % more** |
| 0.1 % low, fps | 34.96 | 39.28 | no measurable difference |
| p99 frame time, ms | 18.61 | 17.19 | -1.42 [-2.14, -0.70] |
| CPU, % of a core | 368.0 | 351.4 | -16.6 [-18.7, -14.5], 4.5 % less |
| GPU use, % | 61.7 | 63.9 | +2.2 [+0.2, +4.3] |

**Start of chapter 9 (Alpine Valley), limit 144**

| | v0.8.2 | v0.9.0 | Difference [95 %] |
|---|---|---|---|
| Average fps | 136.38 | 137.52 | no measurable difference |
| 1 % low, fps | 52.31 | 54.15 | no measurable difference |
| 0.1 % low, fps | 38.96 | 39.84 | no measurable difference |
| p99 frame time, ms | 16.89 | 16.05 | no measurable difference |
| CPU, % of a core | 342.6 | 299.4 | **-43.2 [-54.0, -32.3], 12.6 % less** |
| GPU use, % | 73.1 | 73.5 | no measurable difference |

Limits of these runs:

- The scenes are live, not replays: a script turns the player and walks 8 s forward and 8 s back, in God mode, so the
  fight is not the same twice.
- The longest frame per run was 19.95 to 40.26 ms (v0.9.0) and 23.63 to 37.30 ms (v0.8.2) at limit 60, and 24.92 to
  58.46 ms and 32.77 to 46.21 ms at limit 144; no measurable difference in any scene. Every frame over 28 ms, in both
  versions, falls on one 16.36 s cycle that runs on across separate game processes, so its source is on that PC and
  not in the game. It was not found. The longest frame and the 0.1 % low therefore say little about either version.
- Level 2 at Unlimited, three runs of 10 minutes per version: no freeze in either, so it is no evidence of a fix. All
  six ended with the player against the same wall, which makes it a weak test.

### Linux laptop

i7-13620H, RTX 4050 Laptop 6 GB, 1920x1080 borderless. **The game was held to CPU threads 0 to 3** to keep the laptop
from overheating, so these are not the frame rates of the whole machine. Both versions were built with the same
compiler. Recorded routes, replayed as fast as the machine allows at the route's game clock
([perf-bench.md](perf-bench.md)). CPU is all threads, per frame. Differences are in fps, or in ms per frame for the CPU.

| Route | Pairs | fps | 1 % low, fps | CPU per frame, ms |
|---|---|---|---|---|
| `fase1-082` (Level 1, 144 Hz) | 5 | 101.3 to 106.3: **+5.06 [+2.20, +7.92], 5.0 % more** | 50.6 to 56.6: **+5.96 [+0.68, +11.24], 11.8 % more** | 23.67 to 22.93: -0.74 [-1.43, -0.05], 3.1 % less |
| `fase1-082-60rb` (Level 1, 60 Hz) | 4 | 84.1 and 86.0: no measurable difference | 46.4 and 47.3: no measurable difference | 27.98 to 29.43: +1.45 [+0.36, +2.54], 5.2 % more, inconclusive (see below) |
| `patio9-082-144rb` (chapter 9 yard, 144 Hz) | 3 | 134.5 to 141.1: **+6.63 [+2.61, +10.65], 4.9 % more** | 80.6 and 80.9: no measurable difference | 16.81 to 16.14: -0.67 [-1.00, -0.34], 4.0 % less |
| `patio9-082-60rb` (chapter 9 yard, 60 Hz) | 4 | 121.1 and 126.5: no measurable difference | 63.6 and 62.9: no measurable difference | 16.90 and 16.41: no measurable difference |

The 0.1 % low and the longest frame show no measurable difference on any route.

Limits of these runs:

- **Replays fork.** Two accepted replays of a route can part ways late in it ([perf-bench.md](perf-bench.md)), and then
  the two sides did not play exactly the same scene. Both sides had the same outcome and position differences in only
  5 of the 16 pairs. This applies to the gains too.
- **The higher CPU use on `fase1-082-60rb` is inconclusive** for that reason: the two v0.9.0 runs that strayed furthest
  from the route used about 30.1 ms per frame, the two others 28.7 and 28.8 ms, against 27.6 to 28.2 ms for v0.8.2. The
  only pair on the same path differs by +0.66 ms (2.3 %).
- Five runs of 40 were rejected by the route registry (one on `fase1-082-60rb`, three on `patio9-082-144rb`, one on
  `patio9-082-60rb`; two v0.8.2, three v0.9.0), and their pairs are left out. With them in, the fps difference stays
  positive on all four routes.
- The first pair of `fase1-082` has a slow v0.8.2 run (97.0 fps, against 101.8 to 102.8 in the other four). Without that
  pair the gain is +4.05 fps [+3.25, +4.85] and +4.13 [+2.11, +6.14] in the 1 % low. This check was made after seeing the
  data; the table keeps the pair.
- Ten runs were stopped by the 90 C heat limit and repeated: six on `patio9-082-144rb`, four on `patio9-082-60rb`.

An earlier set with all the CPU threads was stopped by heat too often to finish. It is not in these tables.

Per-run numbers: [benchmarks/v0.9.0-windows.csv](benchmarks/v0.9.0-windows.csv) and
[benchmarks/v0.9.0-linux.csv](benchmarks/v0.9.0-linux.csv), rejected runs included and marked (`accepted`). In the
Windows file the run's name ends in its version (`082`, `090`); in the Linux file side A is v0.8.2 and B is v0.9.0. Frame
times are in ms.

### Split screen, stability only

The same laptop and the same 4 CPU threads, but headless at 1280x720: Canyon Crossing with two local players, limit
144, five pairs of about 5.5 minutes per run. **Neither version froze, crashed or had to resynchronise the graphics
command stream in its five runs**, so this shows no difference. It says nothing about the freeze fixed for #199
either, which did not happen on v0.8.2 here. Frame rates were not compared.
