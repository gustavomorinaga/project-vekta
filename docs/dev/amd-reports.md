# Reports from AMD graphics cards

What to look at, and what to ask, when a report comes from a Radeon card or an AMD handheld, in this order. The
maintainer has no AMD card: what follows comes from players' logs, from the port's code, or from the page linked beside
it (2026-12-31). Run `python3 tools/triage.py <support package or play.log>` first
([crash-reports.md](crash-reports.md)): it gives the version (step 1), the driver (step 2), the ending (step 4) and a
compile that never returned (step 5) when the log has them.

## 1. Is the build older than the fix?

| What the player sees | Issue | Fixed in |
|---|---|---|
| Large black blocks over the menus and movies when the picture has bars | [#17](https://github.com/gustavomorinaga/project-vekta/issues/17) | 0.4.0 (patch 2053) |
| Movies and menus stutter, menu input is late, play is smooth | [#18](https://github.com/gustavomorinaga/project-vekta/issues/18) | 0.4.0 (patches 2055, 2058) |
| The game closes a few seconds into Level 1 (Windows) | [#129](https://github.com/gustavomorinaga/project-vekta/issues/129) | 0.7.0 (patch 2087) |
| The game closes at the start on a Steam Deck in Desktop Mode | [#209](https://github.com/gustavomorinaga/project-vekta/issues/209) | 0.8.2 (patch 2106) |

If it is older, ask for the newest version before anything else. The same symptom on a newer build is a new problem
until the log ties it to the old one.

## 2. Which driver?

The log has `[RSX vulkan] gpu: ...` and `[RSX vulkan] driver: ... (driver id N, ...)` near its start. The code goes by
[the id](https://docs.vulkan.org/refpages/latest/refpages/source/VkDriverId.html).

| Driver | `driver:` line | Id | Seen in a player's log? |
|---|---|---|---|
| AMD's own (Adrenalin, Windows) | `AMD proprietary driver 26.11.2 (LLPC)`, or `26.10.1 (AMD proprietary shader compiler)` | 1 | yes, both |
| AMDVLK (Linux) | `AMD open-source driver`, then its release and compiler | 2 | no; from [its source](https://github.com/GPUOpen-Drivers/xgl/blob/dev/icd/res/ver.h) |
| RADV (Mesa: Linux, Steam Deck) | `radv Mesa <version>` | 3 | RADV yes (Mesa 26.2, #209); the line's form is from [its source](https://gitlab.freedesktop.org/mesa/mesa/-/blob/main/src/amd/vulkan/radv_physical_device.c) |

- **Write down the whole `driver:` line, not only the Adrenalin number.** AMD ships
  [one driver branch for the RX 5000 and 6000 and another for the RX 7000 and 9000](https://www.igorslab.de/en/amd-separates-driver-functions-by-gpu-generation/):
  in our logs an RX 6600 on 26.10.1 has Vulkan driver 2.0.353, and an RX 9070 XT on the older 26.8.1 has 2.0.395. A
  fault or a fix seen on one branch says nothing about the other.
- The `driver version` of the `gpu:` line (2.0.x) is the Vulkan driver's own number. Windows shows a third one (32.0.x).
- **AMDVLK is [discontinued](https://github.com/GPUOpen-Drivers/AMDVLK/discussions/416)**, but
  [it is the default when RADV is installed too](https://github.com/GPUOpen-Drivers/AMDVLK/blob/dev/README.md): ask for
  a run with `AMD_VULKAN_ICD=RADV` before looking further.
- Under Wine or Proton (`[kz-sys] os:` says so) the driver should be the Linux one; no such AMD log has come yet.

## 3. Which of the PC's GPUs?

Many Ryzen PCs list two: `device 0: AMD Radeon RX 9070 XT (type 2, ...)` and `device 1: AMD Radeon(TM) Graphics (type
1, ...)`. The port takes the first discrete one (type 2) and logs `using device N: ...`. If that is not the card the
player names, start there: `PS3RECOMP_VK_DEVICE=N` forces another.

## 4. How did it end?

| In the log or the support package | What it means | Next |
|---|---|---|
| `[kz-crash]` with `module: amdvlk64.dll+0x...` | a crash inside AMD's Windows driver | the last `building the ... pass` or `pipeline list:` line, and the symbolized copy in `crash/`: `vk_mlaa_build` there is #129. The offset changes with the driver version: do not compare it across versions |
| `[RSX vulkan] device lost in ...`, exit code 78 | the driver gave up on the GPU | the `render:` lines (what was being drawn) and the Windows driver events in the package |
| `GPU has not finished for N s (...)`, no `device lost` | the GPU is still working, or hung | the same `render:` lines, and how long it went on |
| `[kz-hang]`, no GPU line | the game's own threads wait | not an AMD matter by itself: the freeze of #246 is one of these, and came from NVIDIA cards too |

## 5. Anti-aliasing (MLAA), the one place where the code treats AMD differently

- With driver id 1 the port builds the 32-bit form of the MLAA shader, and `the MLAA shader: the 32-bit word form` must
  be in the log. RADV and AMDVLK get the 64-bit form.
- The first build can be slow: 17.4 s on an RX 6600, about 2 s on RX 7900 XTX and 9070 XT cards. Edges are not smoothed
  until `the MLAA pass: built in N ms`. That is not a fault.
- `building the MLAA pass` with no `built` or `failed` after it: the game ended during the compile, as in #129, or the
  player closed it then. The next start on that driver leaves the MLAA out and says `its compile did not return on this
  driver last time`.

## 6. Stutter

1. **`window present mode`.** V-Sync "On" asks for MAILBOX (1). In every log we have from AMD's Windows driver with "On"
   it opened as FIFO (2), so "On" and "FIFO (VRR)" are the same there. Compare "On" with "Off" (0) instead.
2. **`queued=` in the `[kz-stats]` lines** should stay at 0 to 2. Hundreds is #18 come back.
3. **The shader cache.** No `pipeline list: building N pipelines ahead` line, or a small N, is a first run: ask for the
   same level again.
4. **The frame limit against the display's refresh rate** (triage prints a note), and any limit or frame generation set
   in the driver or another program ([measuring.md](measuring.md)).
5. **`flips` against `ticks`.** In one RX 5700 log (#121, Report 10) frames stopped while the game's clock went on. The
   cause is open: a log like it, with its start, is worth asking for.

## 7. Picture faults

Ask for a screenshot, the display mode, the desktop resolution and the Windows scale, and look at `window swapchain
WxH`: #17 needed bars around the picture. Its cause was a missing barrier in the port that other cards forgave, so
before calling a fault AMD's, run the same scene here with `PS3RECOMP_VK_VALIDATION=1` ([testing.md](testing.md)): the
layer reported #17 on an NVIDIA card.

## 8. Tests worth asking for

One at a time, each with its own `play.log`, and only those that tell two causes apart:

| Test | Tells |
|---|---|
| V-Sync "Off" instead of "On" | whether a stutter is in the wait for the display |
| the same level twice | whether it is shaders compiled for the first time |
| Anti-aliasing off | whether running the MLAA pass causes a fault (its shader is still built) |
| `PS3RECOMP_MLAA_BUILD=0` | whether its compile does (the shader is not built) |
| `PS3RECOMP_VK_ROBUST=0` | only for a GPU hang: whether `robustBufferAccess` changes it |
| RADV only: `RADV_DEBUG=hang` | writes [a report of a GPU hang](https://docs.mesa3d.org/drivers/amd/hang-debugging.html) to `~/radv_dumps_*`, which the player should read before sending. [Mesa before 26.2.8 or 26.3.1](https://docs.mesa3d.org/relnotes/26.3.1.html) could crash instead of writing it |

Do not ask a player to set `PS3RECOMP_MLAA_SHADER=64` on Windows: it brings the #129 shader back.

## What we do not know

- AMDVLK, Proton and RADV on a desktop card: no log yet.
- Whether the newer Windows driver branch (LLPC) also fails on the 64-bit shader: nobody has tried.
- Whether `robustBufferAccess` prevents anything on AMD: it did not stop #129, which was a compiler crash.
