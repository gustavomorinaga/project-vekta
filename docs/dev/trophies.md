# Trophies: where each one is unlocked

Audit of Killzone HD's 59 trophies (NPWR03819, US EBOOT NPUA80856), 2026-11-26. Every unlock goes through one
engine function and one system call, so the HLE in `libs/network/sceNpTrophy.c` (patches 5001, 5002) sees all of
them. Names below are the engine's own spelling (the strings in the EBOOT), which is what the scripts pass; the
TRP's spelling differs in a few places and is never used for the lookup.

How it was measured: `work/trophy_audit.py` (not in the repository; it reads the player's EBOOT) finds every
`bl 0x1D2518` and the name string handed to the string constructor `0x1479C` before it; the 21 Lua calls come
from the mission scripts in `data_ps3.psarc` (`tools/psarc_ls.py`, `tools/lua4dis.py --src`); grades and the
platinum link from `TROPCONF.SFM`. Disassembly with `llvm-objdump --triple=powerpc64`.

## The engine side

- `TrophySystem` (Lua `gTrophySystem`): `+0x08` state (4 ready, 3 dropped or in error, else pending),
  `+0x14` unlock cache, `+0x28..+0x30` id queue, `+0x4C/+0x54` names queued before the system is ready,
  `+0x58` enabled (1 from the constructor `func_001D1C20`; 0 makes every unlock a no-op).
- `func_001D2518` unlocks by name: 41 call sites, 39 in engine code, 1 the Lua binding (`func_004A0DC8`,
  call at `0x4A0DF8`) and 1 internal: `func_001D2760` replays the names queued before the system was ready, once
  the init thread (`func_001D2D24`) has moved the state to 4.
- `func_001D33D8` resolves a name: a linear search of 59 entries of 20 bytes at `+0x14`, each a hashed string
  object built from the EBOOT's own name table (the 59 names in id order, next to the `TrophySystem` strings),
  compared with `func_0001A350` (hash and length, then the bytes). The match is exact, but both sides are the
  EBOOT's spelling, so `'Supply And Demand'` (script) finds id 38 (`Supply and Demand` in the TRP): seen unlocked
  on the maintainer's machine on 2026-11-11.
- `func_001D2E48`, the unlock thread, is the only caller of `sceNpTrophyUnlockTrophy`. `func_001D296C` sets
  `0x828724` to 1 and aborts the handle; the status callback `func_001D2CE4` then returns -1 for statuses 1 to 4.
- The Lua `SaveDataDisabledTrophies` (`0x4A0E48`) returns 0 and does nothing.

## Timed trophies and the tick rate

Brouhaha (`func_001C04C8`) keeps the times of the last 30 kills and unlocks when the newest minus the oldest is
under 60.0 (float at `0x1C04C4`); 4 X 4 X 4 (`func_001C0620`, Chimera kills only) keeps 4 and compares with 4.0
(`0x1C0618`). Both take the time from `func_002160A0`, the float at `0x130CF24`: the game clock's time in seconds.
Every frame (`func_0021AB28`, at `0x21AB7C`..`0x21AC0C`) adds the frame's ticks x seconds per tick (`+0x54`) x the
time scale (`+0x58`) to the game time (`+0x5C`) and copies it to `0x130CF24`; in play the two are equal in four
guest-memory snapshots (re-kb notes 01 and 06, read 2026-12-11). Only a menu script's frame (`0x270B30`) writes its
own stopwatch there. `KZ_TICK_HZ` (`port/kz1hd/main.cpp`, `kz_tick_rate`) changes the ticks per second
and the seconds per tick together, so a second of game time stays a second and the windows do not change at 60
or 144 Hz. Brouhaha and 4 X 4 X 4 were both unlocked on the maintainer's machine (2026-11-08, 30 Hz clock).

## Chapter 5, "Escape" (id 45)

The only unlock is in `Mission.5.Docks2`: when the player is in the end area, alive, and the squads `HGH34a`,
`HGH35a` and `HGH35b` are dead, the script marks `Escape_Docks` succeeded, sets `gIsFinished`, stops the stream
and then calls `UnlockTrophy('Escape')`. `Escape_Docks` is a primary objective, and the generic end check
(`EndByObjectiveStatus`) only wins the level when every primary objective succeeded, so a normal finish of
Docks2 always passes through that call. Unlike the other chapters, the script does not set `STATUS_WON` itself
before the unlock (the end check does it on the next update). Open: 44 and 46 were unlocked on 2026-11-08 and
2026-11-11, 45 never; no log of a Docks2 finish exists. The likely cause is that Docks2 was not finished in a
normal run (level select or a skip), not the code; to prove: finish Docks2 with `KZ_SCRIPT_LOG=1` and look for
the `Objective Complete - Exit Level` trace and the unlock line.

## The table

Grade: P platinum, G gold, S silver, B bronze. Source: a Lua mission script, or the engine function and the
address after its `bl 0x1D2518`. Seen: unlocked in the maintainer's store on 2026-11-26. Prove: how to get it
for a check (play = play the condition; the chapter trophies by finishing that chapter's last level).

| id | grade | name | source | condition | seen | prove |
|---|---|---|---|---|---|---|
| 0 | P | Platinum | the HLE, with the last of 1..58 | every other trophy | no | the host test |
| 1 | B | Captain | `func_002956E0` 0x295CF0 | the campaign finished on easy | no | play |
| 2 | S | Colonel | `func_002956E0` 0x295CC0 | the campaign finished on normal | no | play |
| 3 | G | General | `func_002956E0` 0x2961B4 | the campaign finished on hard | no | play |
| 4 | B | Toothpick Master | `func_001B4630` 0x1B4E90 | 20 knife kills | yes | play |
| 5 | B | Backstabber | `func_001B4630` 0x1B4F1C | 20 kills with the FSK-7 | no | play |
| 6 | B | Bullheaded | `func_001B4630` 0x1B48DC | 20 headshots with the M4 pistol | no | play |
| 7 | B | Tripletapper | `func_001B4630` 0x1B4D2C | 3 headshots in one Tropov magazine, secondary fire | no | play |
| 8 | B | 3 Birds With One Stone | `func_001C0F54` 0x1C11D4 | 3 kills with one cooked grenade | yes | play |
| 9 | B | One For You And One For You | `func_001B4630` 0x1B4DFC | 2 kills with one M13 double shot | yes | play |
| 10 | B | Disproportionate Force | `func_001B5C48` 0x1B5EA0 | one soldier killed by 3 Hadra rockets | no | play |
| 11 | B | Eco-Warrior | `func_001B4630` 0x1B49A8 | 15 hits without reloading, M66 secondary fire | no | play |
| 12 | B | Call Of The Siren | `func_001B4630` 0x1B4B68 | 25 Siren kills | yes | play |
| 13 | B | Explosive Consequences | `func_001C0F54` 0x1C122C | 5 kills with one M82-G grenade | no | play |
| 14 | S | Scavenger | `func_002E3B30` 0x2E4258 | 10,000 LAR rounds picked up | no | play (long) |
| 15 | S | 4 X 4 X 4 | `func_001C0620` 0x1C0760 | 4 Chimera kills within 4 s | yes | play |
| 16 | B | Right in the Jewels | `func_001B4630` 0x1B4B18 | 20 melee kills with the M224-A3 | no | play |
| 17 | B | Designation: Demolition | `func_001B5C48` 0x1B62B4, `func_001DEF80` 0x1DF104 | 3 towers destroyed with the Dohvat | no | play |
| 18 | B | The Reds Of Their Eyes | `func_001B4630` 0x1B4CD0 | 10 sniper headshots | yes | play |
| 19 | B | 2 For The Price Of 1 | `func_001C0F54` 0x1C1284 | 2 kills with one Pup shot | yes | play |
| 20 | B | Beep Beep Beeeep | `func_001B4630` 0x1B4C80 | 10 kills with the M327's secondary fire | no | play |
| 21 | B | Get out of my comfort zone! | `func_001B5C48` 0x1B5DA0 | a MAW kill within 1 m, surviving it | no | play |
| 22 | B | Artillery Artist | `func_001B4630` 0x1B4D94 | a Siska kill from 100 m or more | no | play |
| 23 | B | Covering Fire | `func_001B4630` 0x1B4C0C | 10 kills on the M224 mounted gun | yes | play |
| 24 | B | Something Borrowed | `func_001B4630` 0x1B4BB8 | 20 kills on the Scylla mounted gun | no | play |
| 25 | B | Short Controlled Bursts | `func_000106D8` 0x10A84 | a level finished above 50 % accuracy | yes | play |
| 26 | B | Economical Soldier | `func_000106D8` 0x10E24 | a level finished above 75 % accuracy | yes | play |
| 27 | S | Nobody Hides From Me | `func_000106D8` 0x10E5C | a level finished above 90 % accuracy | yes | play |
| 28 | B | 1 v 50 | `func_001B4630` 0x1B4868 | 50 kills without dying | yes | play |
| 29 | B | Brouhaha | `func_001C04C8` 0x1C0608 | 30 kills within 60 s | yes | play |
| 30 | B | Burn Baby Burn | `func_002D0158` 0x2D0238 | the first APC destroyed | yes | play |
| 31 | B | Tanks For The Good Times | Lua `Mission.1.Industries` | both tanks destroyed in Industries | yes | play |
| 32 | B | Elite? HA! | `func_001B4630` 0x1B493C | the first 2 Elite killed | yes | play |
| 33 | B | That Got Their Attention | Lua `Mission.6.Firebase` | the missile APCs destroyed | yes | play |
| 34 | B | They're On Our Side Now | Lua `Mission.6.Firebase`, `Mission.9.AlpineValley` | sentry bots turned, as Hakha | yes | play |
| 35 | B | Anti-Air Specialist | Lua `Mission.6.Firebase` | 2 dropships brought down | yes | play |
| 36 | B | Bounty Hunted | Lua `Mission.7.3` | the bounty hunter killed | yes | play |
| 37 | B | Abridged Bridge | Lua `Mission.8.JungleValley` | the bridge brought down | yes | play |
| 38 | B | Supply And Demand | Lua `Mission.8.ForwardLogisticsBase` | the ammo dumps blown up | yes | play |
| 39 | B | Generally Better | Lua `Mission.9.Underground` | Lente and his guards killed | yes | play |
| 40 | B | Orbital Strike | Lua `Mission.11.ControlRoom` | Adams killed by the player with a hand grenade | no | play |
| 41 | B | Helghast Assault | Lua `Mission.1.HQGrounds` | chapter 1 finished | yes | chapter end |
| 42 | B | Vekta Evacuates | Lua `Mission.2.Shaft` | chapter 2 finished | yes | chapter end |
| 43 | B | New Allies | Lua `Mission.3.Park2` | chapter 3 finished | yes | chapter end |
| 44 | B | Strange Company | Lua `Mission.4.Street2` | chapter 4 finished | yes | chapter end |
| 45 | B | Escape | Lua `Mission.5.Docks2` | chapter 5 finished, the last 3 squads dead | no | chapter end (see above) |
| 46 | B | Misty Waters | Lua `Mission.6.Approach` | chapter 6 finished | yes | chapter end |
| 47 | B | Hunting the Traitor | Lua `Mission.7.3` | chapter 7 finished | yes | chapter end |
| 48 | B | Forging a Path | Lua `Mission.8.ForwardLogisticsBase` | chapter 8 finished | yes | chapter end |
| 49 | B | Hidden Pasts | Lua `Mission.9.Underground` | chapter 9 finished | yes | chapter end |
| 50 | B | Onwards And Upwards | Lua `Mission.10.WeatherStation` | chapter 10 finished | yes | chapter end |
| 51 | B | Hope | Lua `Mission.11.ControlRoom` | chapter 11 finished | yes | chapter end |
| 52 | B | Rapid Reaction Force | `func_002956E0` 0x295C84 | chapters 1 to 11 as Templar | no | play |
| 53 | B | Shadow Marshal | `func_002956E0` 0x295BB0 | chapters 3 to 11 as Luger | no | play |
| 54 | B | ISA Regulator | `func_002956E0` 0x295DD8 | chapters 4 to 11 as Rico | no | play |
| 55 | B | Field Operative | `func_002956E0` 0x295D6C | chapters 5 to 11 as Hakha | no | play |
| 56 | B | Helghast Champion | `func_000106D8` 0x10F8C | a Battlefields win as Helghast, AI on hard | no | play (offline bots) |
| 57 | B | ISA Saviour | `func_000106D8` 0x10F40 | a Battlefields win as ISA, AI on hard | no | play (offline bots) |
| 58 | B | Two's Company | `func_000106D8` 0x10DF8 | a Battlefields win in split screen | no | two pads |

33 of 58 seen (not counting the platinum). Engine sites: 39 for 38 trophies (Designation: Demolition has two);
Lua: 21 calls for 20 trophies (They're On Our Side Now has two).

## Where a toast can be drawn (stage 2)

Spike, 2026-11-26, read only (no prototype built); built as the copy, see the next section. In `libs/video/rsx_vulkan_backend.c`,
`vk_present_window_body` records the window's command buffer: the display image (DLSS and FSR 3.1 have already
written it at the end of the scene, `rsx_dlss_evaluate`/`rsx_fsr3_evaluate`), then FSR 1 (EASU + RCAS) into
`s_fsr.out` when it is on, then the clear of the bars and the blit (linear, or nearest from the FSR output) into
`s_vk.sc_images[idx]`. The hook is right after that blit loop and before the `PS3RECOMP_VK_DUMP_PRESENT` read-back
and the barrier to `PRESENT_SRC`: every upscaler path has run, the image is the window's size, it is in
`TRANSFER_DST_OPTIMAL`, and a dumped frame would show the toast too. The game's frame and its HUD are never touched.

Two ways to draw there:

- A copy (`vkCmdCopyBufferToImage` from a host-visible buffer the port fills once per toast): no pipeline, no
  change to the swap chain, cost a copy of the toast's pixels (about 150 KB for 400 x 96) on the frames it shows.
  No blending: the card is opaque, its corners drawn against a fixed dark colour. The swap chain's format is
  usually B8G8R8A8, so the port writes BGRA.
- A blended quad: the swap chain needs `VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT` (it has only `TRANSFER_DST`, plus
  `TRANSFER_SRC` for the dump), a render pass with `LOAD_OP_LOAD`, a framebuffer per swap-chain image rebuilt with
  it, and one textured-quad pipeline. A few hundred lines; a draw of a few thousand pixels.

The copy was the first step. The blend that followed (patch 2098) is neither: a compute pass on buffers, see below.

## The notice (stage 2, 2026-11-26)

Built as the copy above: ps3recomp patch 2097 (`rsx_vulkan_set_overlay`) calls the port once per present on the
presenting thread (the window's own thread, patch 2090) and puts the rects it returns over the window's image after
the blit. Patch 2098 blends them (premultiplied alpha): the pixels under the rects are copied out of the swap chain
image into a host buffer in the overlay's layout, one compute dispatch (`vulkan/rsx_vk_overlay.comp`) blends there,
and they are copied back, so the swap chain needs only `TRANSFER_SRC` (asked whenever the surface allows; without it
the pixels are copied as they are). Patch 3039 (`ps3_audio_set_host_mix`) lets the port add its sound into every mixed block, on the mixing
thread, for the SDL and the WASAPI backends alike.

- `port/kz1hd/trophies.cpp`: the HLE's notice and the count so far (taken on the unlocking thread, so two unlocks
  read between two frames still count 1 and 2) go through the ring to `kz_trophies_pump`, then `kz_notice_add`.
- `port/kz1hd/trophy_notice.cpp`: reads the trophy's TROPnnn.PNG from the player's TRP (`ps3_trophy_icon`,
  stb_image), queues the card (`trophy_notice.h`: at most three on screen, the rest waiting in order; 250 ms in,
  5 s held, 250 ms out; 470 x 96 at 1080 lines, 56 px from the top and right, 14 px apart, scaled by the window's
  height; when a card leaves, the ones below slide up in 200 ms), draws it once per window size on the CPU (Rajdhani
  Bold and Medium built in from `assets/`, stb_truetype) with premultiplied alpha: the panel at 94 to 90 %, the
  border, icon and words solid, the two cut corners clear. No grade stripe (Gustavo, 2026-11-26): the grade shows in
  the hex chip and the grade word. Words in the game's language (PS3_LANG, as the TRP's names: en, fr, es, de, it, nl).
- The sound (`assets/trophy.mp3`, Project Vekta's own, 0.84 s, 48 kHz stereo; ID3 tags removed, decoded PCM
  md5 `a66cf06c0825070e910381f4cb8c1a29` with ffmpeg) is decoded with minimp3 at start and mixed at half
  amplitude (ASSUMPTION: the port does not read the game's own volume settings) when a card appears.
- PC page: "Trophy Notices" and "Trophy Sound" (`trophy_notices`, `trophy_sound` in `kz1hd_pc.ini`, on by default,
  applied at once); the sound row is greyed out while notices are off (`pc_deps.h`).
- A blocked session (debug options, scripted input) gets no notice: the HLE never notifies a blocked unlock.

Checked: `tools/tests/test_trophy_notice.sh` (queue, timing, stacking, scale, the slide up) and
`test_pc_deps.c`. Game run (2026-11-26, Linux, RTX 3070 Ti, window 1920x1080, V-Sync on, 60 fps): fresh profile,
Level 1 through PAD_SCRIPT, two unlocks forced from the level's Lua by a local diagnostic (not committed; it also
lifted the scripted-input block): one card ("Burn Baby Burn", 1 / 59), and two stacked ("Supply and Demand",
2 / 59) in the present dumps; `[trophy] notice shown ... sound played` in the log, and the sound found in the
`AUDIO_WAV` capture of the mix where the card appeared (normalized correlation 0.98). With `trophy_sound=off` the
card shows without the sound, with `trophy_notices=off` neither.

Again on 2026-11-26 after the blend and the slide (same machine and window, Level 1, two unlocks 3 s apart): the
panel lets the frame through and the corners are clear (present dumps); the second card moved from y 166 to 56 in
about 170 ms, ten presents, once the first left (a local log of the placed rows). The PC page (pause menu, window
1920x1080, input from a file): with Trophy Notices Off, Trophy Sound is greyed and the pad steps over it both ways;
On again, it is selectable.

## The Trophies page (stage 3, 2026-11-27)

A page in the pause menu and in the frontend's Extras, made like the PC page (`pcoptions.cpp` injects its Lua into
each of the game's Lua states), text first: the item "Trophies" (the game's language) between PC and Restart in the
pause menu, and above Game Intro in Extras (no level needed: the HLE reads the store and the TRP when the game makes
its context at boot), opens the same page (`KZTRMAKE`, `KZTRFILL`, `KZTRUPDATE`); Back returns to the menu that
opened it. Extras' items are made again by the port (`ScreenExtrasInit`, from the game's own script, with Trophies
added) and Extras opens on Trophies, its topmost visible item.

- Data: `trophies.cpp` reads the HLE's store (`ps3_trophy_count`, `ps3_trophy_get`; no new guest calls) and
  `trophy_list.h` makes the rows in the TRP's order (by id): the grade word and the name on the left, the unlock day
  (the player's local date, `YYYY-MM-DD`) or "Locked" on the right, and the description. A hidden trophy still locked
  shows only the hidden word. The rows reach each Lua state as `KZTRDATA`, in pieces of at most 4 KB (`lua_run` copies
  its text to the guest's stack), once per state and again after an unlock or when the set's size changes
  (`kz_trophy_gen`, moved by the frame loop).
- `lua_run` has 15 KB between the hook's frame and the callee's stack. The port's menu script outgrew that with this
  page (17,346 bytes): the copy overwrote the hook's frame and the boot hung on a black screen before the menus. The
  script now runs in pieces of whole top-level blocks of at most 12 KB (`tl::lua_blocks`), and `lua_run` refuses (and
  logs) a text that would not fit.
- No trophy set (no `TROPHY.TRP`): the page's title is "TROPHIES" without a count, the list is empty, and the line
  under it says "Trophy set not found: see GETTING-FILES" (in the six languages).
- The menu's text is one byte per letter, Latin-1: the TRP's UTF-8 is converted (a letter beyond Latin-1 becomes
  `?`). Its font has no middle dot, so grade and name are three spaces apart.
- Each row has two cells, as the game's Statistics page (`SetColumn`, `SetAlignedTextItem`): the grade and name
  aligned left, and at the row's right end the unlock day or "Locked" aligned right. Nothing to change, so no arrows,
  and left and right do nothing. Under the list, centred, only the selected trophy's description
  (`GetSelectedItemIndex` in the page's `Update`, which also handles Back). The footer says Up/Down and Back.
- Why not `AddTextItem` (the first try): its cell keeps align -1, so the text's first line takes the parser's default,
  centre (`func_00109538`), inside a box as wide as the unscaled measured text, while the glyphs and the line width
  used for centring are scaled by `1 / ((w / h) * 0.75)` (`func_002CA880`, 0.75 at 16:9; `func_00106598`). A
  left-formatted row therefore started `0.125 * width` right of the list's edge: the longer the row, the further
  right. A cell align of 0 (left) or 2 (right) overrides the line's own (`SetAlignedTextItem`, `func_00261020`;
  0 left, 1 centre, 2 right, -1 the line's). The selected row was also moved by the menu's selection indent
  (`gMenu:SetSelectionIndent`, `menu+0x208`); the page sets it to 0, as Statistics does.
- Columns: `SetColumn(i, x, align, header, s2)` (`func_00260A30`); column i spans from the list's x plus its offset to
  the next column's, the last to the list's right end (`func_002622A8`); the second argument is an offset, not a
  width. The first try at a second column gave the first one no span, and its text wrapped one letter per line (cells
  wrap at their span). Text markup has no tab or fixed x (`<line align=...>` starts a new line), so left and right
  parts of one row need two columns. `Clear` drops the columns too, so the page sets them after it.
- Layout (measured in the game's 1280x720 frame): the list is 20 units right of the game's (`B.B2.item_x + 20`), so
  the names start at x 213, under the page title's 210 (the header's x 64 draws 20 units right of a list's), and its
  bars 20 units further left (`background_x_offset - 20`), still from the screen's edge. It is 40 units narrower than
  the game's (`item_width - 40`), so the day ends at x 1071, as far from the right edge as the names start from the
  left; the day's column is the list's last 100 units. A right cell is made under the `RIGHT` text format: the cell's
  box is placed by the format at the unscaled measured width (`func_002580F0`), so under `LEFT` a longer day ended
  further right ("2026-11-25" 70 px past "Locked"). Cells wrap at their span by that unscaled width, so both cells are
  single-line (`SetTextMultilineAllowed(row, col, FALSE)`, `func_00261334`): "Tanks For The Good Times" wrapped
  though it fitted.
- No count card on the page (the title says "TROPHIES 2 / 59"); notices of new unlocks still show over it.
- Pad and keyboard (through the key map) move as in any list; the mouse is the PC page's (`menu_mouse`: on a list
  longer than its box, the pointer's height picks a row as a scroll bar would).
- Icons (2026-12-18): each row in view has its trophy's picture left of its text, the same `TROPnnn.PNG` the notice
  shows, read from the player's own `TROPHY.TRP` at run time (never shipped). The game's menus cannot draw a picture
  that is not in their own texture sets, so the port draws them on the notice's layer (`trophy_notice.cpp`, the
  overlay of patch 2097, blended by 2098; no new patch): the page's `Update` writes its row count to
  `PC settings.TrophyRows` every frame; the list box in front with that many rows is the page's (`front_box`, the
  mouse's own choice), and its rectangle, item height and scroll (`+0x50..+0x5C`, `+0x128`, `+0xDC`) go to
  `kz_trophy_page_show`. `tn::page_icons` (`trophy_notice.h`) maps the menus' 512 x 450 units to the window as the
  mouse does (`tn::menu_frame`, now shared with `menu_mouse`) and places a square of the row's height less 3 units
  above and below, ending 6 units left of the text, cut at the list's top and bottom. With no `Update` for 200 ms
  (the page closed) nothing is drawn. Each picture is decoded the first time its row is in view, drawn at the
  window's size and kept; the store's changes (`kz_trophy_gen`) make them again. ENHANCEMENT, the port's look: a
  locked trophy's picture is grey at half brightness, and a hidden one still locked shows the empty square (its
  name is hidden too). Under a notice: notices are drawn after the icons.
- A row cut by the list's bottom edge while the list scrolls: the game clips its text a little below the list's
  rectangle (about 4 units on the pause page, 13 in Extras, measured in the shots below), the icon at the rectangle,
  so the icon of that partial row ends before its text: about 13 units (about 30 px at 1080p) in Extras, about 4
  units (about 10 px) on the pause page.
- After Back, the icons can stay over the previous menu for up to 200 ms (`kPageGoneMs`, the gate above); not tested
  either way.
- Each icon's PNG is read from the TRP and decoded on the presenting thread under `s_mu`, up to about 9 rows the
  first time the page is in view; no stall was seen in the logs of the runs below.

Checked: `tools/tests/test_trophy_list.sh` (order, count, words in six languages, hidden, Latin-1, the Lua's
escaping and pieces). Game (2026-11-27, Linux, RTX 3070 Ti, window 1920x1080, Level 1, a store with 2 of 59, input
from a file): the page lists the 59 rows and scrolls to row 40 with the pad, the description follows the selection,
Back returns to the pause menu and the header card goes; a mouse click selects the row under the pointer; with
`PS3_LANG=2` the item, title, words, names and descriptions are French with their accents.

Checked again (2026-11-27, same machine, a temporary VFS with a store of 2 of 59, input from a file): Extras >
Trophies in a 1920x1080 window: the page lists the rows as text, the day and the description centred under the list,
the header card at the top right; 30 rows down and left/right change nothing but the selection; Back returns to
Extras. The pause page (Level Select, headless, the guest's 1280x720 frame): the same rows and lines; Back returns to
the pause menu. Without `TROPDIR` (headless): the title "TROPHIES" and the not-found line, no rows. A headless boot
of the build before the script was split stopped before the save data load; after it, it reaches it.

Checked after the two-column rows (2026-11-27, same machine, headless, the guest's 1280x720 frame, a temporary VFS
with a store of 2 of 59, input from a file): Extras > Trophies and the pause page (Level Select) show every row's
name at x 213 (the title's text at 210), the selected one too, and "Locked" and the days ending together at x 1071 on
the rows themselves; under the list only the description; no count card; 30 rows down, the day of Burn Baby Burn on
its row; left/right change nothing (the pause frame identical before and after); Back returns to Extras and to the
pause menu.

Checked with the icons (2026-12-18, VADER, Linux, KDE Wayland with the game on XWayland, window 1920x1080, V-Sync off,
60 fps limit, a store with 33 of 59; build `b566670c`; the shots are local, they hold game frames,
`work/v090-evidence/2C/QV5/`): `tools/tests/test_trophy_notice.sh` (the menus over the window at 16:9, 21:9, 16:10 and a
widescreen picture; the icons' rows, size, gap, scroll and cuts). Extras > Trophies (run A): the five rows with their
icons, unlocked ones in colour; 6 pad presses down scrolled with the icons on their rows and the top and bottom icons
cut with the list; 58 more reached Two's Company at the bottom; real key events (a uinput keyboard, sent only while the
game's window was the active one): Down and Up moved one row per key, except the first two Downs, which moved the
selection many rows (open: the keylog shows the earlier XTEST keys never reached the key state, so they are not the
cause; likelier but unproven, the pointer's position picked a row when the window became active, as `menu_mouse` selects
by pointer height on long lists; the mouse was not tested on this page), Backspace returned to Extras with no icons
left, Enter opened the page again at its top. Pause page in Level 1 (run B): Escape paused, Down x4 and Enter opened
Trophies; 9 Downs selected "One For You And One For You" (the tenth row); Backspace returned to the pause menu; the PC
page and play showed no icons; the pad (START, d-pad, X, 12 down, O) did the same. Without `TROPDIR` (run C, the log's
`no TROPHY.TRP for NPWR03819`): Extras > Trophies showed the title "TROPHIES", the not-found line and no rows or icons;
Down twice changed nothing; Backspace returned to Extras.

## RecompLauncher's achievements (stage 4, 2026-11-27)

RecompLauncher shows a recomp's achievements with its own toast and keeps them for the player (Recomp Achievements).
The SDK is vendored unchanged in `third_party/rl_achievements` (<https://github.com/elripalda/RecompAchievements> at
faf094ac, 2026-11-11; Recomp Achievements License 1.0, free for games; it bundles rcheevos and cJSON, MIT; the
licences in `licenses/`). For PS3 games trophies are "native" achievements: the port reports trophy ids, and the list
RecompLauncher hosts says what each id is called and is worth (5, 10, 25 or 50 points; the platinum left out, since
finishing the list is the game's "Mastered"). The SDK's `docs/SPEC.md` has the channel and the list's format.

- `port/kz1hd/rl_bridge.cpp`, called once per frame from `kz_trophies_pump` with the ids taken from the ring that
  frame, on the frame loop like every SDK call. Without `RL_SESSION` (the channel RecompLauncher names: a Unix socket
  on Linux, a named pipe on Windows, which the SDK handles), with `KZ_RL_ACH=0`, or built with
  `KZ_RL_ACHIEVEMENTS=OFF` (CMake, on by default), it does nothing.
- On the first frames with `RL_SESSION` it waits for the trophy set and the player's store (`ps3_trophy_ready`,
  ps3recomp patch 5003: the context has its TRP and is registered; at most 60 s, ASSUMPTION: enough for any boot, it
  took about 5 s here). `ps3_trophy_count` alone is not enough: it is nonzero from CreateContext, and the store is
  loaded three guest calls later, at RegisterContext; the first game run connected in between and reported 0 trophies
  earlier (the frame loop turns thousands of times during boot, so a wait in frames was also too short). Then it defines ids 1 to 58 with the TRP's
  names and descriptions in the game's language (`rl_ach_native_define`, before `rl_ach_init`, so they go out as one
  `native_list` right after `hello`; after `init` each define would send the whole list again), with gamerscore 0
  (trophies have none; the hosted list gives the points), and connects (`rl_ach_init("ps3", NULL, NULL)`, no memory
  reader: `hello` says `memory: false`; `rl_ach_set_info("", VERSION)`, so `hello` carries the port's version and no
  catalog id). Then the trophies already in the store go as `native` with `earlier` (the launcher keeps them as
  Casual), and the session's casual reason if any.
- Each new unlock afterwards: `rl_ach_native(id)`. The platinum (id 0), which the HLE notifies after the last of
  1..58, is never sent. A blocked session (the debug options and scripted inputs below) stores and notifies nothing,
  so nothing is reported, and it sends `casual` with the reason `debug` once.
- Save loads: ps3recomp patch 3040 counts the loads that read an existing save (`ps3_savedata_loads`, at "LOAD
  complete" in `savedata_execute_run`, under every List, Fixed and Auto entry; a new profile's load is not counted).
  A frame that sees the count move sends one `save_loaded`. Killzone HD loads its profile once at boot, which reaches
  the launcher right after the connect.
- The launcher's `quiet` (always sent while its achievements are on): `kz_rl_quiet()` is then 1 and
  `kz_trophies_pump` does not hand the unlock to `kz_notice_add`, so neither the card nor its sound shows. The
  Trophies page is unchanged.
- No PC page row: RecompLauncher turns its achievements on and off itself, and the channel exists only when it
  started the game.

Checked: `tools/tests/test_rl_bridge.sh` builds the vendored SDK and passes its own channel test
(`sdk/tests/fake_launcher.py`), then runs the bridge against `tools/tests/rl_launcher.py` (a fake launcher on a Unix
socket; the HLE's host calls faked): `hello` (ps3, no memory, the version), one `native_list` with 1..3 and no
platinum, the earlier unlock, `casual`, one `save_loaded`, the live unlock and no platinum, and `quiet` seen; and
without `RL_SESSION`, and built without the SDK, nothing is sent and the notice stays.

Game (2026-11-27, Linux, RTX 3070 Ti, headless, a temporary VFS with a store of 2 of 59, `RL_SESSION` on a Unix
socket served by a stand-in that records the lines and answers `hello` with `quiet`, no input, 90 s): `hello` (ps3,
no memory, the port's version), one `native_list` of 58 (ids 1 to 58, the TRP's names), `native` 30 and 34 with `earlier`,
one `save_loaded` after the profile's `LOAD complete`, and the log's `[rl] connected ... 58 trophies listed, 2
earlier` and the quiet line. A live unlock in the game was not run: input from a file blocks trophies; the host test
covers that path.

### The hosted list

RecompLauncher hosts the list, and the maintainer writes it in the developer hub (<https://recompstore.com/hub>, PC
recomps, the port, Achievements: the Recomp Achievements list editor, which checks every save against SPEC.md). The
titles and descriptions are Sony's and Guerrilla's text from the TRP, so they stay out of the repository like every
other game file: it keeps only what the port decides, in `tools/release/rl_list_meta.json`. That is the header
(format 1, `project-vekta`, native, ps3, `versions` `>=0.8.0`, no `voids`) and, for each id 1 to 58, its points,
type and bonus. The platinum (id 0) is left out. Points are written per id: bronze 5, silver 10 (2, 14, 15, 27), and
3, the gold, 50. Types: `win` for 1, 2, 3 and 51, `progression` for the chapters 41 to 50; 58 is `bonus`.

To make the list, run `python3 tools/release/rl_list.py`. It reads the player's own TRP (default
`work/vfs/PS3_GAME/TROPDIR/NPWR03819_00/TROPHY.TRP`, or `--trp`), takes the English text from `TROP.SFM` (entities
unescaped, spaces stripped) and writes `work/trophies/recomplauncher-list.json` (or `--out`; `work/` is gitignored).
It refuses a table whose ids are not the TRP's non-platinum trophies, points outside 5/10/25/50, an unknown type or
any other field. Paste the whole file into the hub's editor and save. A change to points or types is a change to the
table, then the list made and pasted again; it reaches players without a release.

Checked: `tools/tests/test_rl_list.py` (a synthetic TRP, no game text). On the US TRP (2026-11-27) the output is
JSON-equal to the list reviewed before (58 entries, 355 points; the same bytes but a final newline).

## Debug options that block trophies

When a debug option that changes what the player can do is on, the port calls `ps3_trophy_set_blocked(1)` and
an unlock is logged (`blocked by debug option`) and not stored: `KZ_UNLOCK_LEVELS` (every level open in the
level select), `KZ_DEBUG_MENU` (the pause menu's God Mode and Victory Status), `KZ_DEBUG_GOD`, `KZ_DEBUG_GIVE`
(weapons) and `KZ_POKE` (memory writes). Runs driven by a control script block too, since the input is not the
player's: `PAD_SCRIPT`, `PAD_FILE`, `PAD_STICK`, `PAD_STICK_FILE`, `PAD_SWEEP`, `PAD_AUTOPRESS`, `PAD_VIRTUAL_FILE`,
`PAD_MOUSE_FAKE`, `PAD_MOUSE_POS`, `PAD_MOUSE_POS_FILE` (cellPad's test inputs) and `KZ_ROUTE_PLAY` (a recorded
route played back). A switch counts as on when it is set and not empty (`kz_switch_on`), the same rule the code
that turns `KZ_DEBUG_MENU` and `KZ_UNLOCK_LEVELS` on uses, so an empty value neither turns the feature on nor
blocks (before 0.8.2 it turned the feature on and still stored trophies). Add any new such switch to
`kz_blocking_switches` in `port/kz1hd/debug_switches.h` and to this list (`tools/tests/test_debug_switches.sh`).
