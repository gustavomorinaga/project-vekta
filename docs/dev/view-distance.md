# View distance: what limits it, and what an option would need

A study for a possible option, 2026-12-31. No version has it. The facts come from reading the game's code and from
memory snapshots of two levels; what has not been tried in the game says so.

## What limits how far the player sees

1. **The camera's far plane.** Each frame `GameSystem::CameraToView` (`0x21A058`) asks `RenderZoneManager::Query`
   (`0x105AC8`) for the render zone that holds the camera and writes its value to the camera (`+0x6C`). Outside every
   zone it is 80.0. Levels place several `RenderZone` objects, with a priority and a distance over which one blends
   into the next.
2. **The fog.** When a zone's fog is on, the far plane is cut to the fog's end. So the fog hides the cut, and the two
   have to move together.
3. **Zones and portals.** A campaign level is divided into zones joined by portals. The renderer starts in the
   camera's zone and goes through at most 20 portals, narrowing the view at each. A zone behind no open portal is not
   drawn, whatever the far plane. The Battlefields map in the snapshot has no zones: only the far plane limits it.
4. **The level itself.** Nothing exists past the geometry the level ships. The far scenery is part of the sky scene,
   drawn first with its own camera (far plane 2000).

| Snapshot | Render zones | Far plane | Fog |
|---|---|---|---|
| a Battlefields map | 1 | 65 | 10 to 65 |
| a campaign level | 7 | 70 to 180, 150 at the camera | on |

The fields of `RenderZone`: `Far plane` `+0x120`, `Fog.Enabled` `+0x124`, `Start` `+0x128`, `End` `+0x12C`,
`Start density` `+0x130`, `End density` `+0x134`, `Color` `+0x138`, `Fade distance` `+0x13C`, `Priority` `+0x140`.

## Where an option would act

`RenderZoneManager::Query` is the one place. Its five callers are the camera, the remote views, the frame's fog, the
sky's fog and the choice of colour filter, so a wrapper that multiplies the far plane and the fog's start and end in
its result moves them all together. The zones themselves stay as the level made them, and at 100 % the wrapper leaves
the result alone.

## What can go wrong

- **The sky and the fog's colour meet at the fog's end.** With the fog farther away, geometry that used to be fully
  fogged stands out against the sky, with whatever hard edges and missing backs it has.
- **Open edges.** Level geometry was only finished as far as it could be seen.
- **Pop-in moves, it does not go away.** Models, grass and fades follow the distance scale, not the far plane, so the
  option needs Detail Distance raised with it.
- **Cost.** More draws on the main thread, which is where the port is slowest.
- **Gameplay.** Seeing enemies before the fog lets go of them changes the game, and the AI's own sight does not follow
  the picture. That makes it an opt-in `ENHANCEMENT:`, and one to leave out of the presets.

## Recommendation

Do not ship it as a plain slider yet. First a test switch over `0x105AC8` (off by default), then one look at every
level at 150 % and 200 % with Detail Distance at the same value. If most levels hold up, offer it up to the largest
value that does, marked experimental; if only some do, a table of per-level limits is needed, which is the larger part
of the work. Estimate: half a day for the switch and its test, two days for the levels.

Not checked: how many levels show open edges, and the frame-time cost. The European edition has both functions, at
`0x105A78` and `0x21A008` (`tools/edition_map.py eu`).
