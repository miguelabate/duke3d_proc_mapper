# Verification log

Sources consulted for milestone 1. Nothing in this list was taken from memory.
Paths are relative to `vendor-ref/eduke32/` unless noted.

Local check, 2026-11-27: a throwaway C program included
`source/build/include/buildtypes.h` with `UNTRACKED_STRUCTS__` defined (so
`StructTracker` is the raw type) and printed `sizeof` / `offsetof`. Sizes were
40 / 32 / 44. Offsets matched the tables below. That program is not part of
the build.

## Reference checkout

The checkout these sources were read from is `vendor-ref/eduke32`. It is
git-ignored and is never committed; there is no submodule entry. Recreate it
with `scripts/init-vendor-ref.sh`.

| What | Value |
|---|---|
| Upstream | `https://voidpoint.io/terminx/eduke32.git` |
| Pinned commit | `0baaeaab4d4169e6842a45002298b4458aff49a0` |
| Script | `scripts/init-vendor-ref.sh` |
| Local check, 2026-12-01 | `git -C vendor-ref/eduke32 rev-parse HEAD` returned the pinned SHA above |

Line numbers and paths in this file refer to that commit, not to a floating
upstream branch. Do not commit anything under `vendor-ref/`: the script
manages that ignored directory and leaves untracked local files alone.

## Map version, header, endianness, limits

| What | Source | Conclusion |
|---|---|---|
| Version word is a little-endian `i32`, and 7 is a supported binary version | `source/build/src/engine.cpp` `engineLoadBoard` (around line 11131) and `saveboard` (around line 11714) | Write `7` as four little-endian bytes. Reject any other version on read and write. |
| Header after the version: start x, y, z (`i32`), angle (`i16`), start sector (`i16`) | `enginePrepareLoadBoard` (around line 10845) and `saveboard` (around line 11716). Same order in `source/build/doc/buildinf.txt` "MAP FORMAT" | 20-byte header. Angle is not masked on read, so a round-trip stays byte-identical. The engine masks with 2047 on load (`*daang = B_LITTLE16(*daang) & 2047`). Generated maps store a canonical angle. |
| Counts are little-endian `u16` / `int16`, then the arrays | `engineLoadBoard` around lines 11192, 11232, 11269; `saveboard` around lines 11722, 11769, 11812 | Order is sectors, walls, sprites. A count of 0 writes no elements. |
| Sector / wall / sprite sizes | `buildtypes.h` comments "40 bytes", "32 bytes", "44 bytes"; confirmed with `sizeof` | 40, 32, 44. Tests assert the serialized lengths. |
| Classic limits | `source/build/include/build.h` `MAXSECTORSV7` 1024, `MAXWALLSV7` 8192, `MAXSPRITESV7` 4096. Loader rejects `(unsigned)count >= MAX + 1` (`MYMAXSECTORS` and the checks around lines 11194, 11234, 11271) | Fail when a count exceeds 1024 / 8192 / 4096. The maximum itself is legal. |
| Trailing bytes | `engineLoadBoard` around line 11277 warns and ignores bytes after the sprite array. The next save drops them | Reader ignores a trailing suffix. Writer does not emit one. |
| Little-endian | `B_LITTLE32` / `B_LITTLE16` on every multi-byte field in the load and save loops | Manual `to_le_bytes` / `from_le_bytes`. 8-bit fields are raw. |

## Sector field offsets (`usectortypev7`)

From `offsetof` against `buildtypes.h`.

| Offset | Field | Type |
|---|---|---|
| 0 | wallptr | i16 |
| 2 | wallnum | i16 |
| 4 | ceilingz | i32 |
| 8 | floorz | i32 |
| 12 | ceilingstat | u16 |
| 14 | floorstat | u16 |
| 16 | ceilingpicnum | i16 |
| 18 | ceilingheinum | i16 |
| 20 | ceilingshade | i8 |
| 21 | ceilingpal | u8 |
| 22 | ceilingxpanning | u8 |
| 23 | ceilingypanning | u8 |
| 24 | floorpicnum | i16 |
| 26 | floorheinum | i16 |
| 28 | floorshade | i8 |
| 29 | floorpal | u8 |
| 30 | floorxpanning | u8 |
| 31 | floorypanning | u8 |
| 32 | visibility | u8 |
| 33 | fogpal | u8 (Ken's notes call this `filler`; EDuke32 names it `fogpal`) |
| 34 | lotag | i16 |
| 36 | hitag | i16 |
| 38 | extra | i16 |

`ceilingstat` / `floorstat` bit meanings are the comment above `sectortypev7` in `buildtypes.h`. The room leaves both at 0 (not parallax, not sloped, not flipped).

## Wall field offsets (`uwalltypev7`)

| Offset | Field | Type |
|---|---|---|
| 0 | x | i32 |
| 4 | y | i32 |
| 8 | point2 | i16 |
| 10 | nextwall | i16 |
| 12 | nextsector | i16 |
| 14 | cstat | u16 |
| 16 | picnum | i16 |
| 18 | overpicnum | i16 |
| 20 | shade | i8 |
| 21 | pal | u8 |
| 22 | xrepeat | u8 |
| 23 | yrepeat | u8 |
| 24 | xpanning | u8 |
| 25 | ypanning | u8 |
| 26 | lotag | i16 |
| 28 | hitag | i16 |
| 30 | extra | i16 |

`cstat` bits: `buildtypes.h` enum, `CSTAT_WALL_BLOCK` = 1, `CSTAT_WALL_BLOCK_HITSCAN` = 1 << 6. The room sets both so the player and hitscan stop at the walls.

`nextwall` / `nextsector` of -1 means no neighbor. `buildinf.txt`: "Index to wall on other side of wall (-1 if there is no sector)". Mapster32's corruption check (`source/duke3d/src/m32common.cpp`) flags a wall that sets one and not the other (`(ns^nw)<0`).

## Sprite field offsets (`uspritetypev7`)

| Offset | Field | Type |
|---|---|---|
| 0 | x | i32 |
| 4 | y | i32 |
| 8 | z | i32 |
| 12 | cstat | u16 |
| 14 | picnum | i16 |
| 16 | shade | i8 |
| 17 | pal | u8 |
| 18 | clipdist | u8 |
| 19 | blend | u8 (Ken's notes call this `filler`) |
| 20 | xrepeat | u8 |
| 21 | yrepeat | u8 |
| 22 | xoffset | i8 |
| 23 | yoffset | i8 |
| 24 | sectnum | i16 |
| 26 | statnum | i16 |
| 28 | ang | i16 |
| 30 | owner | i16 |
| 32 | xvel | i16 |
| 34 | yvel | i16 |
| 36 | zvel | i16 |
| 38 | lotag | i16 |
| 40 | hitag | i16 |
| 42 | extra | i16 |

The milestone 1 room has zero sprites. The reader and writer still round-trip this struct so a later fixture map can.

`MAXTILES` is 30720 (`build.h`). `check_sprite` removes a sprite whose picnum is outside `0..MAXTILES`. The validator applies the same range to sector and wall picnums.

`MAXSTATUS` is 1024 (`build.h`). Not used yet: the room has no sprites.

## Z scale

| Source | What it says |
|---|---|
| `buildinf.txt` | "Z coordinates are all shifted up 4" |
| SPEC.md section 3 | "z is stored scaled (z = world height x 16)" |
| `source/build/src/build.cpp` around line 7446 | A new sector is `ceilingz = -(32<<8)`, `floorz = (32<<8)` |
| `build.cpp` around line 10735 | Status bar "Pixel height" is `(floorz-ceilingz)>>8` |
| `source/duke3d/src/player.h` | `PHEIGHT (38<<8)` |
| `source/duke3d/src/premap.cpp` `P_ResetOffsets` | `floorzoffset = 40 << 8`, `spritezoffset = 38 << 8` |
| `source/duke3d/src/player.cpp` around line 5409 | `pos.z < floorZ - floorzoffset` is falling |

The code that loads the map and moves the player uses `<< 8` (256 stored units per editor pixel), not `<< 4`. The room uses `<< 8`. The conflict is recorded in `docs/decisions.md`.

One tile of x/y is 1024 units. `buildinf.txt` ("1024=largest grid size") and the editor grid print `2048>>grid` (`build.cpp`, grid 1 is 1024).

Editor grid extent defaults and the hard cap: `editorgridextent` default 131072, clamped to at least 65536, `BXY_MAX` 524288 (`build.h`, `source/build/src/config.cpp`). The room sits at ±4096, inside all of those.

## Winding

| Source | Conclusion |
|---|---|
| `source/build/include/editor.h` | `CLOCKDIR_CW = 0` is the outer loop, `CLOCKDIR_CCW = 1` is the inner loop |
| `source/build/src/build.cpp` `clockdir` (around line 9051) | Direction is taken from the leftmost point's turn. `tempint < 0` is clockwise |
| `source/duke3d/src/m32common.cpp` `determine_outer_loop` | A sector must contain exactly one clockwise loop |
| SPEC.md section 4 | Clockwise in Build screen coordinates (+X right, +Y down). Test with a signed-area check |

`geometry::clockdir` follows Mapster32. `signed_area` is the shoelace cross-check; on a convex rectangle it agrees (positive area means clockwise when +Y is down).

`inside()` (`engine.cpp` around line 12442) returns 1 for a point exactly on a wall point. `point_in_polygon` treats the boundary as inside.

## Player start

| Source | Conclusion |
|---|---|
| `source/duke3d/src/premap.cpp` around line 1980 | `engineLoadBoard` writes the header into `g_player[0].ps->pos`, the angle, and `cursectnum` |
| Same file, around line 1999 | A start sector outside `0..numsectors` is "bad player start point" and the level is refused |
| Same file, `G_ResetAllPlayers` around line 1605 | If `cursectnum >= 0`, the game inserts an `APLAYER` sprite at the header position (`STAT_PLAYER` is 10, `actors.h`) |
| `source/duke3d/src/names.h` line 407 | `#define APLAYER 1405` — not placed in the file. Multiplayer starts are a v1 non-goal |

The room's start z is `floorz - (40<<8)`, Duke's standing camera. With the editor's default floor at `+(32<<8)`, that is `-8` pixels (`-2048` stored). Ceiling is `-(32<<8)`, so the camera is 24 pixels below the ceiling. Duke's crush check uses `ceilingz + (18<<8)` (`player.cpp` around line 4939), which is 18 pixels of clearance. 24 is above that.

## Editor defaults used by the room

| Value | Source |
|---|---|
| New sector ceiling/floor `±(32<<8)` | `build.cpp` around line 7446 |
| New sector `extra = -1`, other fields memset 0 | same block, `Bmemset` then `extra = -1` |
| New wall `yrepeat = 8`, `extra = -1`, other fields 0 including `overpicnum` | `build.cpp` `copy_some_wall_members`, `nullwall` memset then `yrepeat = 8`, `extra = -1` |
| `xrepeat = clamp(mulscale10(length, yrepeat), 1, 255)` | `build.cpp` `fixrepeats`. `mulscale10` is `(a*b)>>10` |
| Visibility 0 means do not scale `globvis` | `engine.cpp` around line 2817: the scale runs only when `visibility != 0` |
| lotag and hitag 0 | No sector effect. Not a guessed lotag; the room uses no effect |

`overpicnum` 0 is the editor's zero-initialized masked-wall texture. The room's walls are not masked (`cstat` bit 4 clear), so the engine does not display it. It is not a stand-in for a texture still to be chosen. The displayed surfaces use `BRICK`.

## Fixture tile numbers

Only `names.h` names. Line numbers are from
`vendor-ref/eduke32/source/duke3d/src/names.h`.

| Name | picnum | Line | Used for | Why this one |
|---|---|---|---|---|
| `BRICK` | 626 | 207 (`#define BRICK 626`) | wall, floor, and ceiling | Named texture. A search of `source/duke3d/src/*.cpp` found no floor-damage or breakable-wall handler for it. |

Rejected as floor textures, from the same `names.h` and from `player.cpp` `P_CheckFloorDamage` / `premap.cpp` (pistol is taken away on these floors):

| Name | picnum | Line | Why not |
|---|---|---|---|
| `FLOORSLIME` | 200 | 115 | Damaging floor (`FLOORSLIME__` in `P_CheckFloorDamage`) |
| `FLOORPLASMA` | 1082 | 323 | Damaging floor |
| `HURTRAIL` | 859 | 250 | Damaging floor |

`W_TECHWALL1` (293, line 134) and `W_TECHWALL2` (297, line 135) are named wall tiles, but `sector.cpp` breaks them when shot and `premap.cpp` adds them to the animated-wall list. They were not used.

Appearance of tile 626 is not verified. That is a human check (`docs/needs-human-check.md`).

## Commands confirmed for the playtest

| Flag | Source |
|---|---|
| `eduke32 -g [file.grp]` | `source/duke3d/src/cmdline.cpp` `G_ShowParameterHelp` and the `-g` / `-grp` handler around line 238 |
| `eduke32 -map [file.map]` | same file, help text and the `-map` handler around line 411 |
| `mapster32 -g [file.grp]` | `source/duke3d/src/astub.cpp` `G_ShowParameterHelp` around line 7972 |
| `mapster32 <file.map>` | `astub.cpp` around line 8345: a bare `.map` argument calls `B_SetBoardFileName` |

## Milestone 2: portals, splits, step height

Sources consulted 2026-11-28, still under `vendor-ref/eduke32/`. Nothing here was taken from memory.

### What a red wall is

| What | Source | Conclusion |
|---|---|---|
| A red wall is `nextwall >= 0` and `nextsector >= 0` | `source/build/include/build.h` `redwallp` (around line 1462): "Is `<wal>` a red wall ... `.nextsector >= 0 iff .nextwall >= 0`" | Both fields set, or both -1. The milestone 1 pairing check already enforces that. |
| Reversed endpoints | `source/duke3d/src/m32common.cpp` `walls_are_consistent` (around line 663): `wall[w2]` is `POINT2(w1)` and the other way around | The portal partner must start where the first wall ends. |
| 2D color | `source/build/src/2d.cpp` `editorDraw2dWall` (around line 882). `nextwall < 0` uses `editorcolors[15]`. A two-sided wall with bit 0 clear uses `editorcolors[4]`. Bit 0 set uses `editorcolors[5]`. Differing bit 0 on the two sides uses `editorcolors[2]`. | Openings must have bit 0 clear on both sides, or Mapster32 will not draw the classic red. |
| Palette of those indices | `source/build/src/engine.cpp` `vgapal16` (around line 1552). Stored as B, G, R. Index 4 is `0,0,170` (red). Index 5 is `170,0,170` (magenta). Index 15 is `255,255,255` (white). | `editorcolors[4]` is red, `[5]` is magenta, `[15]` is white. |

### Walking through a portal

| What | Source | Conclusion |
|---|---|---|
| A two-sided wall blocks movement when bit 0 is set | `source/build/src/clip.cpp` `clipmove` (around line 1626): `nextsector < 0 \|\| (cstat & dawalclipmask)` clips. Otherwise `cliptestsector` decides. | An opening leaves bit 0 clear. `cstat` 0 is also the editor's new-wall default. |
| Movement mask | `source/build/include/build.h` `CLIPMASK0` is `((1L)<<16)+1`. `clip.cpp` takes the low 16 bits as the wall mask | Bit 0. Same bit as `CSTAT_WALL_BLOCK`. |
| Hitscan mask | `CLIPMASK1` is `((256L)<<16)+64`. `clip.cpp` hitscan (around line 3010) uses that wall mask | Bit 6 (`CSTAT_WALL_BLOCK_HITSCAN`). An opening leaves it clear so a shot is not stopped by an invisible doorway. |
| Masked / see-through | `buildtypes.h` `CSTAT_WALL_MASKED = 1<<4`. `buildinf.txt` cstat bit 4: "masking wall" | Do not set it. A masked wall draws `overpicnum` with holes. The milestone 2 doorway is an unmasked opening: the next sector shows through, which is not a mask. |
| Player radius | `source/duke3d/src/premap.cpp` `P_ResetExtents`: `clipdist = 164` | The doorway is 2 tiles (2048 units). 2048 is wider than 164 on both sides, so the opening is not narrower than the player. |

### Wall splitting

| What | Source | Conclusion |
|---|---|---|
| Inserting a point splits one wall into two | `source/build/src/build.cpp` `do_insertpoint` (around line 9110): `wallnum++`, copy the wall, old `point2` becomes the new wall, new wall gets the inserted x/y | Two insertions on one wall produce three segments in `point2` order: the original start, the first new point, the second new point, then the original end. That is left, portal, right. |
| `xrepeat` follows length | `fixrepeats` (around line 9368): `clamp(mulscale10(wallength, yrepeat), 1, 255)` | Same formula as milestone 1. Split pieces are shorter, so their `xrepeat` is smaller (24 / 16 / 24 for the 3+2+3 tile split, 32 for the 4-tile corridor). |
| `wallength` | `source/build/src/engine.cpp` `wallength` (around line 14280): integer hypotenuse | On an axis-aligned wall that is `|dx| + |dy|`. |

### Step height

| What | Source | Conclusion |
|---|---|---|
| Standing auto-step | `premap.cpp` `P_ResetExtents`: `autostep = 20 << 8`, `autostep_sbw = 4 << 8` | 20 editor pixels walking, 4 while crouching. |
| What `clipmove` is given | `player.cpp` around line 5774: `clipmove(..., clipdist, (4L<<8), stepHeight, CLIPMASK0)`. `stepHeight` is `autostep` or `autostep_sbw` (around line 5062) | Floor tolerance is the auto-step. Ceiling tolerance passed here is 4 pixels. |
| When a step clips | `source/build/include/clip.h` `CLIPCURBHEIGHT (1<<8)`. `clip.cpp` `cliptestsector` (around line 851): a floor step clips when the next floor is more than one pixel higher and `posz >= nextFloor - (flordist - 1)` | A step of 0 does not clip. The three sectors use the same editor heights, so the step is 0, inside the 20-pixel walk-up. |
| Jump | `player.cpp` around line 5572: while jumping, `vel.z` is reduced by `sintable[...] / 12` until `jumping_counter` passes 1280 | Not a single stored height. Not used as a limit. Recorded so it is not invented later. |

The z scale is unchanged (`<< 8`). See the milestone 1 section and `docs/decisions.md`.

## Milestone 3: coordinate bound, no new tiles

Sources consulted 2026-11-28, still under `vendor-ref/eduke32/`. Nothing here was taken from memory. No new picnum, lotag, or hitag was introduced. Surfaces are still `BRICK` (626). Openings still use `cstat` 0. Corridor width is still 2 tiles, the doorway checked against `clipdist` 164 in the milestone 2 section.

| What | Source | Conclusion |
|---|---|---|
| Hard x/y cap | `source/build/include/build.h` `BXY_MAX` 524288, comment "max x/y val (= max editorgridextent in Mapster32)" | The engine's hard cap. Generated maps do not use this range. |
| Editor grid default and floor | `source/build/src/config.cpp` `loadsetup`: `editorgridextent = 131072`, then `clamp(tmp, 65536, BXY_MAX)` | A map inside ±65536 fits the editor grid even when the extent is at its minimum. |
| Grid loop is inclusive | `source/build/src/2d.cpp` `for (i=-editorgridextent; i<=editorgridextent; ...)` | 65536 itself is a legal coordinate when the extent is 65536. The generator allows it and rejects anything past it. |
| SPEC.md section 3 | "Coordinate range: about +/-65536 in x/y" | The bound the generator enforces. Recorded as a policy in `docs/decisions.md`, not as an engine reject of larger files. |

The loader does not reject a coordinate outside ±65536. The check in `engine.cpp` around line 1869 that mentions `BXY_MAX` is a draw-time border test on a cross product, not a map-load limit. Generated layouts stay inside the smaller documented bound so Mapster32 can show them without an `editorgridextent` change.

## Milestone 4: nuke button exit

Sources consulted 2026-11-28, still under `vendor-ref/eduke32/`. Nothing here was taken from memory. The only new picnum is `NUKEBUTTON`. Surfaces are still `BRICK` (626).

### What ends a level

| What | Source | Conclusion |
|---|---|---|
| Picnum | `source/duke3d/src/names.h` line 96: `#define NUKEBUTTON 142`. Same value in `dnames.h` (`NUKEBUTTON__ = 142`) | The exit sprite is picnum 142. |
| Use key finds it | `source/duke3d/src/player.cpp` around line 3389: `BUTTON(gamefunc_Open)` sets `SK_OPEN`. `source/duke3d/src/sector.cpp` `P_CheckSectors` around line 3326 runs the use path on that bit, and calls `neartag` with tagsearch `1` and range 1280 (around line 3386) | The player must be aiming at the sprite, within 1280 Build units. tagsearch bit 0 searches lotag only. |
| `neartag` ignores lotag 0 | `source/build/src/engine.cpp` `neartag` around line 13047: a sprite is considered only when `(tagsearch & 1) && spr->lotag` (or hitag, which tagsearch 1 does not ask for) | The button's lotag must be non-zero or Open does nothing. |
| Pal 0 ends the level; pal != 0 is a secret warp | `sector.cpp` around line 3499: `ud.secretlevel = (buttonpalette = pal) ? lotag : 0`. `player.cpp` `P_DoFist` around line 4783: if `buttonpalette` is set, warp to `secretlevel - 1`; otherwise `P_EndLevel` | A normal exit has `pal = 0`. Lotag is then not a level number. |
| Arming also needs a wall with `overpicnum` 0 | `sector.cpp` around line 3483: `P_FindWall` (hitscan, `CLIPMASK0`), then `wallNum >= 0 && wall[wallNum].overpicnum == 0` | The wall the player is facing must have `overpicnum` 0. Our solid walls already do (editor default). `CLIPMASK0` is `((1L)<<16)+1` (`build.h`): sprite mask bit 0, wall mask bit 0. The button must not set `CSTAT_SPRITE_BLOCK`, or the hitscan stops on the sprite and `wallNum` is -1. |
| Spawn moves it to `STAT_MISC` | `source/duke3d/src/game.cpp` `A_Spawn` around line 1647: `case NUKEBUTTON__` calls `changespritestat(..., STAT_MISC)`. `STAT_MISC` is 5 (`actors.h`). `G_SpawnAllSprites` (`premap.cpp` around line 1283) calls `A_Spawn` for every sprite with `statnum < MAXSTATUS` | The file does not have to store statnum 5. Shipping maps store 0. `MAXSTATUS` is 1024 (`build.h`). |
| Animation then ends the level | `actors.cpp` `G_MoveMisc` around line 5768: once `t_data[0]` is set, the picnum walks 142, 143, 144, 145 and sets `fist_incs`. `P_DoFist` calls `P_EndLevel` when `fist_incs > 42` and `buttonpalette` is 0 | No extra sprite is required. `t_data` is runtime actor state, not a map field. |
| Sector lotag 65535 also ends the level | `sector.cpp` `P_CheckSectors` around line 3299: `(uint16_t)lotag == UINT16_MAX` calls `P_EndLevel`. 65534 is a delayed exit. 32767 is a secret room, not an exit | Not used. The milestone asks for the nuke button. Recorded so it is not invented later as the exit. |

### What the shipping maps actually store

Parsed from the user's `DUKE3D.GRP` (not committed) on 2026-11-28. A normal exit (pal 0) is overwhelmingly:

| Field | Value | Why |
|---|---|---|
| picnum | 142 | `NUKEBUTTON` |
| cstat | 80 | bit 4 (`CSTAT_SPRITE_ALIGNMENT_WALL`) + bit 6 (`CSTAT_SPRITE_ONE_SIDED`). A few maps use 16 (wall-aligned, two-sided). 80 is the common one. Bit 0 is clear |
| pal | 0 | normal exit, not a secret warp. Secret buttons use a non-zero pal (often 14) and a lotag that is a level number |
| lotag | -1 | non-zero, so `neartag` finds it. A few pal-0 buttons use 32767 instead. -1 is the common normal-exit value. E1L1's button is this |
| hitag | 0 | not read by the exit path |
| statnum | 0 | editor `insertsprite` default; the game moves it to `STAT_MISC` |
| clipdist | 32 | `insert_sprite_common` in `build.cpp` |
| xrepeat, yrepeat | 16 is most common; 24 is used (E2L9, E3L2, E3L4, E4L2, E4L4, E4L6) | see the height note below |
| owner, extra | -1, -1 | editor defaults |
| shade, offsets, velocities | 0 | editor defaults. Shade varies in real maps; 0 is used |
| position | on a wall, centered, about 8 pixels above the floor | E1L1 sector 111: floorz -54272, button z -56320, difference 2048 = 8 pixels. E1L3 is the same 8 pixels. Distance to the wall is 0 or 1 |

`cstat` bits are the enum in `source/build/include/buildtypes.h`: `CSTAT_SPRITE_BLOCK = 1`, `CSTAT_SPRITE_ALIGNMENT_WALL = 1<<4`, `CSTAT_SPRITE_ONE_SIDED = 1<<6`.

### Why yrepeat is 24, not 16, in our rooms

`spriteheightofsptr` (`engine.cpp` around line 12585) is `(tilesiz[picnum].y * yrepeat) << 2`, plus a y-center shift if `cstat` bit 7 is set. Tile 142 in `TILES000.ART` (inside the GRP, not committed) is 113 by 93, and its `picanm` is 0, so there is no y offset and bit 7 is clear. The sprite's z is the bottom. The hit box runs from `z - height` up to `z`.

Our sectors are the editor default, floor `+(32<<8)`, ceiling `-(32<<8)`. Duke stands at `floor - (40<<8)` = -2048. `neartag` tries that z, then `z + ZOFFSET3` (`8<<8`, `actors.h`) and `z + ZOFFSET2` (`16<<8`). Those three rays are at -2048, 0, and 2048.

A 16-repeat button 8 pixels above the floor has height `(93*16)<<2` = 5952. Its top is at `6144 - 5952` = 192, which is below all three rays. Open would miss it. A 24-repeat button has height `(93*24)<<2` = 8928. Its top is at `6144 - 8928` = -2784, which is above the eye ray and still below the ceiling (-8192). All three rays hit. 24 is a repeat the shipping maps use; it is not a guessed tile number.

The button sits 1 Build unit in front of the wall, not on the segment. Official maps sit at distance 0 or 1. Mapster32's `correct_ornamented_sprite` (`build.cpp` around line 2285) places a wall-aligned ornament at the hitscan point, then if `inside()` is not 1, nudges it one unit along the inward normal (`x -= ksgn(dy)`, `y += ksgn(dx)`). `inside()` (`engine.cpp` around line 12442) returns 1 immediately only for a wall *vertex* (`EXACTLY_ON_WALL_POINT`). A midpoint on a horizontal edge of a rectangular sector is not inside, so the 1-unit nudge is required there to keep `sectnum` valid. Distance 0 would sit on the segment; the validator still rejects that (a point on the wall is the wall itself), and a sprite on the wall line can z-fight. 1 unit matches the editor nudge, stays inside the sector, and is visually flush. An earlier 128-unit inset (an eighth of a tile) floated in front of the wall (Mike's playtest of `m4_seed1.map`, 2026-11-29). `P_FindWall` still hits the wall behind the button: the sprite does not set `CSTAT_SPRITE_BLOCK`. `neartag`'s range is 1280 and Duke's `clipdist` is 164, so Open still reaches it. The 8-pixel z and yrepeat 24 are unchanged; they are about the standing use-ray, not the xy inset. Recorded in `docs/decisions.md`.

## Milestone 5: catalog names and the name-table format

Sources consulted 2026-11-29, still under `vendor-ref/eduke32/`. Nothing here was taken from memory. The loader does not place these sprites. The shipped catalog records them so a strict load has something real to resolve. Appearance, tiers, and shareware are not verified; `reviewed = false` and `shareware = "unknown"` say that. See `docs/decisions.md` and `docs/needs-human-check.md`.

### `names.h` line format

`source/duke3d/src/names.h` in the pinned checkout:

- A leading `/* ... */` block comment (lines 2–20).
- Blank lines.
- `//` comments (line 785: `// These tile positions are reserved!`).
- `#define NAME <decimal>` lines. Every define is an ASCII identifier and a decimal integer. There is no hex, no expression, no `#include`, and no other preprocessor directive. The largest number in the file is 6143 (`RESERVEDSLOT12`), which is below `MAXTILES`.

The parser accepts that shape, plus a trailing `//` on a define line (ordinary for the shape, not present on the pinned defines). It rejects hex, extra tokens, and other `#` lines. Recorded in `docs/decisions.md`.

An older retail/World Tour `names.h` can be smaller than the pinned checkout: the local user files checked on 2026-12-27 (kept under `/tmp`, never copied into the repo) had 748 `#define` lines versus 772 here, while their CON files defined extra actor tile numbers (for example `ONFIRE` 5152 in `DEFS.CON`) that names.h did not name. This is why `init-catalog` treats CON `define` names as actor tile names when no names.h name owns the picnum; the engine's actor header tile slot is a label resolved through the CON define table (the same `CON_ACTOR`/`CON_USERACTOR` path cited above). Design recorded in `docs/decisions.md`; tests use synthetic snippets, not those local files.

### Tile range

`MAXTILES` is 30720 (`source/build/include/build.h` line 94). Confirmed again; not a new constant. A catalog picnum must be in `0..30720`. Tile 0 is in range. The loader does not treat it as a TODO sentinel.

Sector shade is an `i8` (offsets 20 and 28 in the sector table above). `shade_range` values that do not fit in `-128..=127` are rejected.

### Catalog picnums

Line numbers are `source/duke3d/src/names.h`. The same numbers are cached in `catalogs/names.resolved.toml`.

| Name | picnum | Line | Catalog role | Why this classification |
|---|---|---|---|---|
| `BRICK` | 626 | 207 | theme wall, floor, ceiling, and door stand-in | Already the milestone 1 fixture. The door field uses it so the shipped catalog does not introduce an unverified door tile. |
| `LIZTROOP` | 1680 | 428 | enemy, draft tier 1 | `game.cpp` `A_Spawn` (around line 2033) treats it as an actor: skill filter, `max_actors_killed`, `STAT_ZOMBIEACTOR` / `STAT_ACTOR`. |
| `PIGCOP` | 2000 | 455 | enemy, draft tier 2 | Same spawn case, around line 2036. |
| `LIZMAN` | 2120 | 460 | enemy, draft tier 3 | Same spawn case, around line 2037. |
| `SHOTGUNAMMO` | 49 | 57 | pickup, ammo | Mapster32 item counter `astub.cpp` around line 1069: `"Shot     =", SHOTGUNAMMO` under "Ammo Count". |
| `SHOTGUNSPRITE` | 28 | 42 | pickup, weapon | `astub.cpp` around line 1055: `"Shotgun  =", SHOTGUNSPRITE` under "Weapon Count". |
| `COLA` | 51 | 58 | pickup, health | `astub.cpp` around line 1032: `"10%health=", COLA`. |
| `SHIELD` | 54 | 61 | pickup, armor | `astub.cpp` around line 1036: `"Shields  =", SHIELD`. `gameexec.cpp` `GET_SHIELD` adds shield amount. |
| `ACCESSCARD` | 60 | 66 | pickup, key, color blue | `gameexec.cpp` `VM_AddInventory` `GET_ACCESS` (around line 1032) grants access from the sprite palette. See the palette table below. |
| `STEROIDS` | 55 | 62 | pickup, powerup | `astub.cpp` around line 1042: `"Steroids =", STEROIDS` under "Inventory". The schema has no inventory kind; `powerup` is the slot used. Draft, `reviewed = false`. |
| `TREE1` | 908 | 262 | decor, group `fixture`, blocking | `game.cpp` `A_Spawn` around line 2306: `case TREE1__` sets `cstat = 257` and `STAT_STANDABLE`. |

`cstat` 257 is `CSTAT_SPRITE_BLOCK` (1) plus `CSTAT_SPRITE_BLOCK_HITSCAN` (`1<<8`, `buildtypes.h`). Bit 0 blocks movement (`CLIPMASK0`'s sprite mask is that bit). `blocking = true` on `TREE1` comes from that, not from a guess.

Tiers, weights, clearance, and `room_types` in the shipped catalog are not in this table. They are drafts. `game.cpp` around line 2089 sets `clipdist = 80` on these actors (except the boss/shark branch). That value was not copied into `clearance`: the catalog field is a generator spacing hint in Build x/y units, and the clipdist scale was not re-derived here. `reviewed = false` covers it.

### Key palette (not applied to maps yet)

| `key_color` | sprite / switch `pal` | `got_access` bit | Quote |
|---|---|---|---|
| blue | 0 | 0 (`|= 1`) | `QUOTE_NEED_BLUE_KEY` |
| red | 21 | 1 (`|= 2`) | `QUOTE_NEED_RED_KEY` |
| yellow | 23 | 2 (`|= 4`) | `QUOTE_NEED_YELLOW_KEY` |

`sector.cpp` `P_ActivateSwitch` around line 1318: `key_switchpal = { 0, 21, 23 }` next to those three quotes, in that order. `gameexec.cpp` `VM_AddInventory` around line 1033 sets the matching bit from `vm.pSprite->pal`. The shipped key is blue (pal 0), which is also the editor's zero palette. Milestone 8 owns writing the palette onto a sprite.

### Skill filter, not applied

`game.cpp` `A_Spawn` around line 2103 hides an actor when `pSprite->lotag > ud.player_skill`. That is the engine's skill filter. The catalog's `min_difficulty` is not written into `lotag` in this milestone, and the mapping from `--difficulty` 1–5 onto `ud.player_skill` is not decided here. Recorded so it is not invented as a picnum or a lotag.

## Milestone 6: `init-catalog` names, CON, and patterns

Sources consulted 2026-11-30, still under `vendor-ref/eduke32/`. Nothing here was taken from memory. No new picnum, lotag, or hitag was introduced on the generate path. The draft catalog's tile numbers are the ones `names.h` or a harvested map already contained.

`GAME.CON` / `DEFS.CON` / `USER.CON` are not in this checkout. Actor syntax was taken from the parser, not from a CON file we do not have. Tests use synthetic snippets.

### `names.h` line format

Confirmed again, same file as milestone 5: `#define NAME <decimal>`, blank lines, `//` comments, a leading `/* */` block. No hex, no expressions, no other preprocessor directive. 772 defines, no duplicate picnums (checked by listing the file, not by guessing). The parser from milestone 5 is reused.

### CON `actor` / `useractor`

| What | Source | Conclusion |
|---|---|---|
| Keywords | `source/duke3d/src/gamedef.cpp` `vm_keywords[]` (the table that starts around line 149). `hash_add(&h_keywords, ...)` around line 6636. Copied to `data/con-keywords.txt`. | `actor`, `useractor`, `strength`, `enda`, `define`, `#define`, `include` are keywords. `hash_find` (`source/build/src/hash.cpp`) compares with `Bstrcmp`, so the engine match is case-sensitive on the lowercase spellings. This tool accepts either case. Recorded in `docs/decisions.md`. |
| Header shape | `gamedef.cpp` `CON_ACTOR` / `CON_USERACTOR` around line 3195. `C_GetKeyword() != -1` ends the header. Slot 0 is a define (`C_GetNextValue(LABEL_DEFINE)`). | `useractor <type> <tile> [strength] ...` and `actor <tile> [strength] ...`. The first header value that resolves is strength. |
| Strength meaning | `game.cpp` around line 4151: `[0]=strength`. `CON_STRENGTH` around line 3450 reads one define. | A `strength` command in the body overrides the positional number when the value is a decimal or a `define`. |
| Enemy bits | `actors.h` `uactortypes_t`: `notenemy`, `enemy`, `enemystayput` (0, 1, 2). `gamedef.cpp` around line 3236 warns that the type must be 0, 1, 2 or those with 4 added. Around line 3265: bit 0 sets `SFLAG_BADGUY`, bit 1 sets `SFLAG_BADGUY` and `SFLAG_BADGUYSTAYPUT`, bit 2 of the low check is invalid (`j & 3 == 3`), and `j > 6` is invalid. | Types 1, 2, 5, 6 are enemies. 0 and 4 are not. 3 and 7 are errors. The three names are accepted because that warning names them. A `define` of the same name wins. `enemy+4` is not evaluated. |
| Classic `actor` | The same case sets the badguy flags only when `tw == CON_USERACTOR`. | `actor` is not an enemy signal. |
| `eventloadactor` | Same case, then `continue` before the flag assignment (around line 3254). | Parsed only far enough to skip the header. Not an enemy. |
| `define` | `CON_DEFINE` around line 2876. A conflicting redefinition warns and keeps the old value. | Decimal or another define. Expressions are rejected. First value wins. Across all `--con` files the definitions are one pool: the first occurrence in `--con` order wins, resolution is repeated globally so chains and references may cross files in any order, and cycles are errors naming file and line (`docs/decisions.md`). |
| Actor tile token | The header reads the tile as a define value (`C_GetNextValue(LABEL_DEFINE)` in the same `CON_ACTOR`/`CON_USERACTOR` case). | `init-catalog` accepts a names.h name, a CON define name, or a decimal picnum. A CON define name whose picnum has no names.h name becomes the catalog tile name and is cached in `names.resolved.toml` with `con:<file>:<line>` provenance (`docs/decisions.md`). This is tool policy for catalogs, not an invented engine picnum. |
| Strings and comments | Quote skip around line 6052: a `"` ends at the next `"`, no backslash escape. | `//` and `/* */` are skipped. A quoted word is not an actor. |
| Includes | `include`, `#include`, `includedefault`, `includeoptional` are keywords. | Not followed. The warning names the path so the user can pass `--con`. All passed files share one define pool. |

`A_InitEnemyFlags` in `game.cpp` (around line 6125) hardcodes a Duke enemy list. That list is not used. The spec says CON is the signal, and copying that array into the catalog would classify names the user's CON did not mark.

### Patterns checked against `names.h`

Each row is a pattern in `data/name-patterns.toml`. "Matches" is every name in the pinned `names.h` that the pattern hits after `exclude`. Classification sources are cited. A name not in this table is unclassified on purpose.

| Pattern | Matches after exclude | Why this class | Why the exclude or the tight match |
|---|---|---|---|
| contains `AMMO`, exclude `AMMOBOX` | `FREEZEAMMO`, `AMMO`, `BATTERYAMMO`, `DEVISTATORAMMO`, `RPGAMMO`, `GROWAMMO`, `CRYSTALAMMO`, `HBOMBAMMO`, `AMMOLOTS`, `SHOTGUNAMMO`, `FLAMETHROWERAMMO` | Ammo. `astub.cpp` around line 1068 lists the counter names. `game.cpp` `A_Spawn` around line 2211 fallthrough includes them, including `AMMOLOTS` and `FLAMETHROWERAMMO`. | `AMMOBOX` (31) is drawn as a HUD box in `sbar.cpp` around line 750, not spawned as a pickup. |
| contains `HEALTH`, exclude `HEALTHBOX` | `ATOMICHEALTH` | Health. `astub.cpp` "Atom" and the same `A_Spawn` group. | `HEALTHBOX` is the HUD box (`sbar.cpp` around line 740). |
| exact `COLA`, `FIRSTAID`, `SIXPAK` | those three | Health. `astub.cpp` around line 1032 and the same spawn group. | contains `COLA` also hits `COLAMACHINE` and `COLAMACHINEBROKE` (names.h lines 354–355), which are not in that spawn group. contains `AID` also hits `FIRSTAID_ICON`. |
| contains `ARMOR` | none in the pinned file | Armor, if a later `names.h` uses the substring. | The spec's example substring is not in this file. Recorded so it is not invented as a picnum. |
| exact `SHIELD` | `SHIELD` | Armor. `astub.cpp` "Shields" and the spawn group. | No `ARMOR` name to hang it on. |
| exact `ACCESSCARD`, `key_color = blue` | `ACCESSCARD` | Key. `gameexec.cpp` `GET_ACCESS` and the palette table in the milestone 5 section (pal 0 is blue). | contains `ACCESS` also hits `ACCESSSWITCH`, `ACCESSSWITCH2`, `ACCESS_ICON`, `HANDHOLDINGACCESS`. Those are not the key pickup. |
| suffix `SPRITE`, exclude `FANSPRITE`, `LIZTROOPDSPRITE`, `OCTADEADSPRITE`, `PIGCOPDEADSPRITE`, `LIZMANDEADSPRITE`, `PLUTOPAKSPRITE` | `FIRSTGUNSPRITE`, `CHAINGUNSPRITE`, `RPGSPRITE`, `FREEZESPRITE`, `SHRINKERSPRITE`, `TRIPBOMBSPRITE`, `SHOTGUNSPRITE`, `DEVISTATORSPRITE`, `FLAMETHROWERSPRITE` | Weapon. `astub.cpp` weapon count around line 1054, and the spawn group. `FLAMETHROWERSPRITE` is in that group behind the World Tour check. | The excluded names end in `SPRITE` and are not weapon pickups. `FANSPRITE` is decor (below). |
| exact `HEAVYHBOMB` | `HEAVYHBOMB` | Weapon. `astub.cpp` "Pipe Bomb". `game.cpp` `A_Spawn` around line 2160. | Does not match the `SPRITE` suffix. |
| exact `STEROIDS`, `AIRTANK`, `JETPACK`, `HEATSENSOR`, `BOOTS`, `HOLODUKE` | those six | Powerup. `astub.cpp` inventory around line 1042. Same spawn group. `APLAYER` is in that inventory list and is not a pickup (multiplayer start, a v1 non-goal). | contains `JETPACK` also hits `LIZTROOPJETPACK` and `JETPACK_ICON`. The other names have `_ICON` HUD tiles. |
| contains `TREE` | `TREE1`, `TREE2` | Decor, blocking. `game.cpp` `A_Spawn` around line 2306 sets `cstat = 257`. | No other `TREE` name. |
| contains `CHAIR`, exclude `BROKENCHAIR` | `CHAIR1`, `CHAIR2`, `CHAIR3` | Decor, blocking. Same function around line 2553, `cstat \|= 257`. | `BROKENCHAIR` is assigned in `sector.cpp` around line 2361 when a chair breaks. It is not in that `cstat` list, so it is a separate row with `blocking = false`. |
| contains `BOTTLE` | `BOTTLE1`–`BOTTLE8`, `BOTTLE10`–`BOTTLE19` | Decor, blocking. Same `cstat \|= 257` group. `BOTTLE9` is not in `names.h`. | Every `BOTTLE` name in the file is in that case list. |
| contains `BARREL`, exclude `GUNPOWDERBARREL`, `EXPLODINGBARREL2` | `NUKEBARREL`, `NUKEBARRELDENTED`, `NUKEBARRELLEAKED`, `EXPLODINGBARREL`, `FIREBARREL` | Decor, not blocking. `A_Spawn` around line 2352 sets `clipdist` and falls. It does not set `cstat` 257. | `GUNPOWDERBARREL` is only a `names.h` define. `EXPLODINGBARREL2` is only in `dnames.cpp`. Neither has a spawn case found in `source/duke3d/src/*.cpp`. |
| prefix `CANWITHSOMETHING` | `CANWITHSOMETHING` and `2`/`3`/`4` | Decor, not blocking. Same barrel fallthrough. | contains `CAN` also hits `CANNON` and `MUSICANDSFX`. |
| exact `RUBBERCAN`, `WOODENHORSE`, `FIREVASE`, `HORSEONSIDE` | those names | Decor, not blocking. Same fallthrough. | Not a shared substring that stays inside the set. |
| exact `TIRE`, `CONE`, `BOX`, `TOILET`, `STALL`, `FANSPRITE` | those names | Decor, blocking. `TIRE`/`CONE`/`BOX` are the `cstat = 257` group with `TREE`. `TOILET`/`STALL` set `cstat \|= 257` around line 2344. `FANSPRITE` is in the `cstat \|= 257` group around line 2611. | Exact, so `STALLBROKE` and `TOILETWATER` stay unclassified. They were not in the cited case lists. |

## Milestone 7: enemy, pickup, and decor population

Sources consulted 2026-12-21, still under `vendor-ref/eduke32/`. Nothing here
was taken from memory or the web. No new picnum is hardcoded: every placed
sprite's picnum comes from the loaded catalog, whose names resolve through
`names.h` / `names.resolved.toml`. The values below are sprite fields, cstat
bits, skill rules, and limits.

### Skill filtering

| What | Source | Conclusion |
|---|---|---|
| Map sprites are spawned at level start | `source/duke3d/src/premap.cpp` `G_SpawnAllSprites` around line 1278: every slot with `statnum < MAXSTATUS` calls `A_Spawn(-1, i)` | A map-file sprite is processed by `A_Spawn`; its file `statnum` is 0 (default). |
| Skill check | `source/duke3d/src/game.cpp` `A_Spawn` around line 2103: `if ((pSprite->lotag > ud.player_skill) || ud.monsters_off == 1)` | The field is `lotag`. A map actor whose `lotag` is greater than the player's skill is hidden (`xrepeat = yrepeat = 0`, moved to `STAT_MISC`). |
| What `ud.player_skill` holds | `source/duke3d/src/menus.cpp` lines 2860 and 3927: `ud.m_player_skill = M_SKILL.currentEntry+1`. `source/duke3d/src/global.cpp` line 37 has four stock names: Piece Of Cake, Let's Rock, Come Get Some, Damn I'm Good. `source/duke3d/src/cmdline.cpp` line 165 defaults to 2 | Stock selectable values are 1..=4. `lotag` 1 is visible from skill 1 up; `lotag` 4 only at the hardest stock skill; `lotag` 5 would be hidden at every stock skill. |
| Editor skill display agrees | `source/duke3d/src/astub.cpp` lines 987–990 count `lotag <= 1..4` for Skill 1..4; lines 10707–10709 hide when `skill != 4 && lotag > skill + 1` | The editor's skill cycle is 0..=3 plus 4 = all levels, mapping to the same `lotag` thresholds 1..4. |
| What we write | `crates/mapgen/src/populate.rs` `enemy_sprite` | `lotag = min_difficulty.min(4)`. The catalog's `min_difficulty` 1..=5 is generator skill threshold; 5 is capped at 4 so it still appears at the hardest stock skill. If a CON defines a fifth skill, this mapping can be revisited. Recorded in `docs/decisions.md`. |

### Enemy sprite initialization

| What | Source | Value / behavior |
|---|---|---|
| Enemy cases | `game.cpp` `A_Spawn` lines 2033, 2036, 2037 (LIZTROOP, PIGCOP, LIZMAN) | These are the normal enemies in the shipped catalog. |
| Normal enemy repeat/clipdist | `game.cpp` lines 2084–2090: non-boss, non-SHARK branch sets `xrepeat = yrepeat = 40; clipdist = 80` | Map files store `xrepeat = yrepeat = 40`, `clipdist = 80`. Bosses set 80/164 or 40/80 (lines 2065–2082); SHARK sets 60/40 (lines 2091–2094) at runtime anyway. |
| Enemy blocking bits | `game.cpp` line 2121: `pSprite->cstat |= 257`; `buildtypes.h` lines 113 and 120: `CSTAT_SPRITE_BLOCK = 1`, `CSTAT_SPRITE_BLOCK_HITSCAN = 1 << 8` | Writing `cstat = 257` (bits 0 and 8) matches the runtime result and the map field. |
| Enemy z / falling | `game.cpp` line 1470 clears `actor[newSprite]` (`floorzoffset = 0`); line 1483 copies `sector[sectnum].floorz`; line 2111 calls `A_Fall`. `gameexec.cpp` `A_Fall` lines 553–592 sets `z = floorz - AC_FZOFFSET`; `actors.h` line 37 defines `AC_FZOFFSET(t) = ((actor[t].floorzoffset + 1) << 8)` | A map sprite placed at `z = floor_z` settles one editor pixel above the floor at runtime (256 stored units). `z = floor_z` is inside the sector span and allowed by the validator (SPEC.md section 4). |
| Enemy palette | `game.cpp` lines 2045–2058 sets `pal = 22` for pal-0 LIZTROOP family, shuffled at runtime | Map files keep `pal = 0`, the editor default; runtime chooses the palette. |
| Runtime statnum | `game.cpp` line 2135 moves a visible map enemy to `STAT_ZOMBIEACTOR`; `actors.h` line 51 | Map file stores `statnum = 0` (`STAT_DEFAULT`), like the exit button. |
| Other file fields | `build.cpp` `insert_sprite_common` lines 2399–2420 | `shade = 0`, `pal = 0`, `ang = 1536`, `owner = -1`, `lotag` = skill threshold above, `hitag = 0`, `extra = -1`, `blend = 0`, `xoffset = yoffset = 0`, velocities 0. `A_Spawn` overwrites `owner` and statnum at runtime (lines 1481, 2135). |

### Pickup sprite initialization

| What | Source | Value / behavior |
|---|---|---|
| Pickup cases | `game.cpp` lines 2217–2301 (weapons, ammo, health, armor, powerups, `ACCESSCARD`) | All pickup kinds share the `ACCESSCARD__` tail branch. |
| Map-file spawn branch | `game.cpp` lines 2257–2261: when `spriteNum < 0`, `owner = newSprite; cstat = 0` | Map pickup `cstat` is 0. |
| Skill filter | `game.cpp` line 2263 tests `lotag > ud.player_skill` | Pickups are written with `lotag = 0`; catalog pickups are not skill-gated. |
| Repeat | `game.cpp` lines 2285–2287: AMMO is 16, every other pickup here is 32 | Map pickups store `xrepeat = yrepeat = 32` (generic schema; AMMO would be overridden to 16 at spawn anyway). |
| Shade | `game.cpp` line 2290: `pSprite->shade = -17` | Map pickup `shade = -17`. |
| Statnum / floor | `game.cpp` lines 2296–2299: map pickups go to `STAT_ZOMBIEACTOR` and call `A_Fall`; `actors.h` line 51; `A_Fall` as above | Map file stores `statnum = 0` and `z = floor_z`; the engine settles it 1 pixel above the floor. |
| Other file fields | `insert_sprite_common` lines 2399–2420 | `pal = 0`, `clipdist = 32`, `ang = 1536`, `owner = -1`, `hitag = 0`, `extra = -1`, `blend = 0`. Keys (`kind = "key"`) are not placed until milestone 8. |

### Decor initialization and blocking bits

| What | Source | Value / behavior |
|---|---|---|
| TREE1 (shipped blocking decor) | `game.cpp` `A_Spawn` lines 2306–2314: `pSprite->cstat = 257; sprite[newSprite].extra = 1; changespritestat(..., STAT_STANDABLE)` | Blocking decor gets `cstat = 257` = `CSTAT_SPRITE_BLOCK` (bit 0) | `CSTAT_SPRITE_BLOCK_HITSCAN` (bit 8 = 256) from `buildtypes.h` lines 113 and 120. |
| Non-blocking decor | `build.cpp` line 90 `defaultspritecstat = 0` and line 2408 `sprite[i].cstat = defaultspritecstat`; `A_Spawn` does not set cstat for every decor branch | Catalog `blocking = false` is written as `cstat = 0`. Some engine decor cases do set `cstat = 257` at spawn (for example barrels fall through to the EGG case at lines 2374–2386); catalog `blocking` is a reviewed data flag, not an engine fact derived here. |
| TREE1 repeat/clipdist/shade | `A_Spawn` lines 2306–2314 do not change them | `insert_sprite_common` defaults apply: `xrepeat = yrepeat = 64`, `clipdist = 32`, `shade = 0`, `pal = 0`, `ang = 1536`, `owner = -1`, `lotag = hitag = 0`, `extra = -1`, `statnum = 0`. `A_Spawn` sets `extra = 1` and `STAT_STANDABLE` at runtime. |
| Decor z | `A_Spawn` TREE1 branch does not call `A_Fall` | Map `z = floor_z` stays on the floor; validator allows floor-level sprites. |
| Map statnum semantics | `game.cpp` line 1470 etc.; `premap.cpp` lines 1278–1291 spawn loop only looks at `statnum < MAXSTATUS` | Written `statnum = 0`. |

### Limits

| What | Source | Conclusion |
|---|---|---|
| Classic v7 limits | `source/build/include/build.h` lines 52–54: `MAXSECTORSV7 1024`, `MAXWALLSV7 8192`, `MAXSPRITESV7 4096`; line 98: `MAXSTATUS 1024` | `MAX_SPRITES` is the hard map sprite cap; `MAXSTATUS` bounds the statnum value (`statnum < MAXSTATUS`, or the sprite is not spawned). |
| Map save version check | `source/build/src/engine.cpp` line 11650: returns 8 (new format) when `Numsprites > MAXSPRITESV7`; loader rejects counts `>= MAX + 1` (around lines 11192, 11232, 11269, recorded in milestone 1) | Population stops before adding a 4097th sprite; the exit already occupies one slot. |
| Illegal sprite fields on load | `engine.cpp` `check_sprite` lines 11071–11101 removes sprites with `statnum >= MAXSTATUS`, `picnum >= MAXTILES`, and repairs/removes an illegal `sectnum` | Validator checks picnum/statnum/sectnum for every sprite. |
| Runtime spawn cap | `game.cpp` `A_InsertSprite` lines 1362–1368: if `insertsprite` returns `>= MAXSPRITES`, logs "Too many sprites spawned." and `fatal_exit` | Do not exceed `MAX_SPRITES`. |
| No separate per-level actor count cap found | A search of `vendor-ref/eduke32/source/duke3d/src` and `source/build` for actor limits found `max_actors_killed` only as a status counter (`player.h`, incremented in `game.cpp` lines 2124/2188/3546, displayed in `screens.cpp`), not a spawn cap; `MAXSTATUS` is the status-list count, not a per-map sprite count | Placement uses the `MAX_SPRITES` cap and writes `statnum = 0`. The conservative per-room budgets in `rooms.toml` / defaults are the practical population budget. |

## Milestone 8: heights, decor fit, ART, themes, doors, keys, secrets

Sources consulted 2026-12-21, still under `vendor-ref/eduke32/` (no web
search). The engine numbers are the source of truth; generator policy choices
are recorded in `docs/decisions.md`.

### Player height, steps, and ceiling clearance

| What | Source | Conclusion |
|---|---|---|
| Standing player height | `source/duke3d/src/player.h` line 43: `PHEIGHT (38<<8)`; `premap.cpp` line 664 `spritezoffset = 38<<8` | Duke is 38 editor pixels tall. After the M8 playtest the default room height is 256 pixels and the minimum walkable clearance is `192<<8` (SPEC.md 11.8). |
| Camera / standing offset | `premap.cpp` line 660 `floorzoffset = 40<<8` | Player start z is sector floor minus 40 editor pixels. With the post-playtest default floor `+128<<8`, start z is `+88<<8`. |
| Standing auto-step | `premap.cpp` lines 681-682: `autostep = 20<<8`, `autostep_sbw = 4<<8`; `player.cpp` lines 5062-5065 choose `stepHeight` | Walk-up limit is 20 editor pixels (4 crouched). Generated floor variation stays within a conservative 16-pixel policy cap (actual adjacent steps at most 8 pixels). |
| What movement passes to clip | `player.cpp` lines 5772-5775: `clipmove(..., clipdist, (4<<8), stepHeight, CLIPMASK0)` | Ceiling tolerance passed to the clipper is 4 editor pixels. |
| Curb/ceiling clip test | `source/build/include/clip.h` line 20 `CLIPCURBHEIGHT (1<<8)`; `source/build/src/clip.cpp` lines 851-860 | Floor/ceiling steps of 1 stored pixel or less do not clip; our 192+ pixel sector clearances keep the player well inside the opening. |
| Jump motion | `player.cpp` lines 5572-5574 reduce `vel.z` by `sintable[...] / 12` while `jumping_counter` advances | Not a single stored jump height; not used as a generation limit (recorded here so it is not invented). |
| Crush/ceiling guard | `player.cpp` lines 4939-4940: `ceilingz + (18<<8)` | 18-pixel minimum crush check; our 192-pixel minimum clearance is far above it. |

### Sprite world height and ceiling fit

| What | Source | Conclusion |
|---|---|---|
| Sprite height formula | `source/build/src/engine.cpp` lines 12585-12603 `spriteheightofsptr`; line 12590: `hei = (tilesiz[picnum].y*yrepeat)<<2`; line 12600 subtracts `picanm[picnum].yofs*yrepeat<<2` when `alsotileyofs` is set | Rendered height in stored z-units is `tile_height * yrepeat * 4`; the per-tile y offset shifts the top up by `yofs * yrepeat * 4`. With the editor default `yrepeat = 64`, one ART pixel contributes 256 stored z-units (one editor pixel). |
| Vertical centering bit | `engine.cpp` lines 12594-12595: `if (spr->cstat&128) zofs = hei>>1`; draw setup lines 5389-5396 spans `z - hei` to `z` when clear, or `z - hei/2` to `z + hei/2` when set | Floor-anchored decor (`cstat & 128 == 0`, `z = floorz`) has rendered top `z - tile_height * yrepeat * 4` (minus any `picanm.yofs` shift). Centered sprites have top `z - height/2`. The validator checks the height and centering forms; the 4 px margin covers `TREE1`'s verified 1 px `yofs`. |
| Decor fit rule | SPEC.md section 7 / 11.8 | Require `rendered_height + (4<<8) <= floor_z - ceiling_z`. The 4-pixel margin is generator policy; unfit entries are skipped, never rescaled. |
| Omitted `tile_height` fallback | SPEC.md section 11.8; local ART facts below | Conservative 512 ART-pixel default (max observed `tilesiz.y` in local `TILES*.ART`); catalog loader still warns. Unknown-height decor cannot fit the 320 px max generated room, so it is skipped instead of clipping. `TREE1` has verified `tile_height = 127`. |

### Build ART v1 header (`init-catalog --art`)

| What | Source | Conclusion |
|---|---|---|
| Basic v1 layout | `source/build/doc/buildinf.txt` lines 25-68: `artversion`, `numtiles`, `localtilestart`, `localtileend`, `tilesizx[]`, `tilesizy[]`, `picanm[]` | Little-endian `i32` header fields followed by `i16` x sizes, `i16` y sizes, and `u32` picanm entries. |
| EDuke32 reader | `source/build/src/tiles.cpp` lines 302-345 `artReadHeader`: version `1` at 305/322; optional `"BUIL"` + `"DRAT"` signature at 307-320; `numtiles_dummy` at 329-330; `tilestart`/`tileend` at 332-333; range check against `MAXUSERTILES` at 335-340; count computed from range at 342 | Parser accepts plain v1 and the 8-byte `BUILDRAT` prefix, ignores the stored numtiles, rejects ranges outside `0..MAXUSERTILES`. |
| Manifest arrays | `tiles.cpp` lines 396-429 `artReadManifest`: x array at 398-400, y array at 401, per-tile `picanm` at 405-424; `tilex * tiley == 0` skipped at 410/415-416 | Parser reads the x and y `i16` arrays plus the required `picanm` bytes, skips zero-width/zero-height slots, and records `tilesiz[picnum].y` as `tile_height`. Pixel data is not needed. |
| Tile table limits | `source/build/include/build.h` lines 94-95: `MAXTILES 30720`, `MAXUSERTILES (MAXTILES-256)` | `MAX_USER_TILES` is 30464 in `crates/mapgen/src/art.rs`. |
| Buffer variant | `tiles.cpp` lines 347-368 `artReadHeaderFromBuffer`: no magic, version at offset 0, `tilestart` at 8, `tileend` at 12 | Confirms the 16-byte plain header offsets used by our parser and tests. |

### Doors (`ST_20_CEILING_DOOR`)

| What | Source | Conclusion |
|---|---|---|
| Ceiling-door sector lotag | `source/duke3d/src/game.h` line 546: `ST_20_CEILING_DOOR = 20`; `package/sdk/m32help.hlp` line 379: `20 : Ceiling Door` | Generated door sectors use lotag 20. `sector.cpp` line 596 masks off bits 14-15 when dispatching, so the lock bit coexists with 20. |
| Closed/open convention | `source/duke3d/src/premap.cpp` lines 1332-1341: `s.extra = 256`; for ST_20/ST_22, if `floorz > ceilingz` set lotag bit 15 | A closed ST_20 door has `ceilingz == floorz` (floorz > ceilingz is false). The file stores `ceiling_z == floor_z`; door speed `extra` is reset to 256 at load. |
| Opening/closing behavior | `source/duke3d/src/sector.cpp` lines 859-891: without bit 15, ceiling animates to `nextsectorneighborz(..., ceilingz, -1, -1)`; with bit 15 it animates back to `floorz` (or SE_9 target); bit 15 toggles | Opening raises the ceiling to the neighboring ceiling (engine.cpp `nextsectorneighborz` lines 12648-12682). Clicking use toggles it. |
| Use interaction | `sector.cpp` `isanearoperator` lines 199-217 includes ST_20; `P_CheckSectors` lines 3598-3608 operates a near ST sector with use unless locked or an ACTIVATOR/MASTERSWITCH is present | Basic ST_20 doors need no companion sprite; the `ACTIVATOR`/`MASTERSWITCH` check is only a guard when one exists. |
| Lock bit blocks direct use | `sector.cpp` lines 3431-3432 and 3598: if `sector.lotag & 16384`, use is refused | Locked doors rely on `ACTIVATORLOCKED` (below), not a separate lock lotag field. |
| Door face texture | `source/build/src/engine.cpp` lines 4710-4715 (`setup_globals_wall1(wal, wal->picnum)` for upper wall) and lines 4823-4828 (lower wall); `DOORTILE1` 152 at `names.h:100`, `CheckDoorTile` at `sector.cpp:148-176` | When the door sector is closed (`ceilingz == floorz`), the portal wall's `picnum` fills the opening. Door faces and the door-sector jamb walls now use `DOORTILE1` (152) by default, or the theme `door_tile` when distinct; normal walls keep their wall tile. |
| Portal cstat | Milestone 2 section above (`clip.cpp`; `buildtypes.h`) | Door portal walls keep `cstat` 0; solid side walls use the blocking bits. |

### Thin `ST_20` door sectors (M8 playtest, 2026-12-22)

Stock measurement (a local `DUKE3D.GRP`, E1L1–E1L6, read-only in `/tmp`, never copied or committed): of the 83 four-wall lotag-20 door sectors, depth is 32 (22), 45 (3), 60 (1), 64 (22), 91 (7), 128 (12), 181 (4), 192 (1), 256 (8), 272 (1), 896 (1), 1024 (1) Build units. Median/mode 64, hence `DOOR_DEPTH_UNITS = 64` (`docs/decisions.md`). The sector keeps its 2-tile (2048-unit) width, so Duke's `clipdist` 164 still fits the open doorway.

| What | Source | Conclusion |
|---|---|---|
| Ceiling door opening with a thin sector | `source/duke3d/src/sector.cpp:859-891` `ST_20_CEILING_DOOR`: without bit 15 it finds the neighboring ceiling with `nextsectorneighborz(sectNum, ceilingz, -1, -1)` and calls `SetAnimation` on `ceilingz`; bit 15 toggles and returns it to `floorz` (or an SE_9 target) | The door raises its ceiling to the neighboring sector's ceiling. The branch reads lotag, ceilingz/floorz, extra, and neighbor ceilings, never wall spacing or sector depth. |
| Neighbor search on a thin door | `source/build/src/engine.cpp:12648-12682` `nextsectorneighborz` scans the sector's own wall loop for `nextsector` and compares neighbor ceiling z; `premap.cpp:1332-1341` only sets `extra = 256` and the closed/open bit | A 64-unit door is still a four-wall sector with two reciprocal portal walls, so `nextsectorneighborz` finds the same neighbors as a 1-tile door. The door's own depth does not enter the calculation. |
| Other `ST_20` handling | `source/duke3d/src/actors.cpp:6403` (`dukeValidateSectorPlaysSound` switch lists `ST_20_CEILING_DOOR`), `actors.cpp:7265-7284` (`SE_10_DOOR_AUTO_CLOSE` activates an idle `ST_20` ceiling animation) | Both paths key only on lotag and the ceiling animation; no sector-depth or width condition is checked. |
| Open passage | `sector.cpp:859-891` raises `ceilingz` above `floorz` by the neighbor ceiling target; `clip.cpp` passes/clips by wall `cstat` and floor/ceiling z, not sector thickness | When open, the thin door sector is passable exactly like a deeper door; the two portal walls keep `cstat` 0. No source found in `sector.cpp`/`actors.cpp` where depth affects door behavior. |

### Keys, keycards, and locked doors

| What | Source | Conclusion |
|---|---|---|
| Engine picnums | `source/duke3d/src/names.h` lines 24 `ACTIVATOR 2`, 26 `ACTIVATORLOCKED 4`, 66 `ACCESSCARD 60`, 90 `ACCESSSWITCH 130`, 113 `ACCESSSWITCH2 170` | Verified structural constants in `crates/mapgen/src/fixture.rs`. Catalog pickups still supply the key sprite choice/palette. |
| Keycard palettes | `source/duke3d/src/gameexec.cpp` lines 1032-1039 `GET_ACCESS`: pal 0 sets `got_access |= 1` (blue), 21 sets bit 2 (red), 23 sets bit 4 (yellow) | Key pickup and matching switch use pal 0 / 21 / 23 (`KeyColor::palette`). |
| Access switch pal check | `source/duke3d/src/sector.cpp` lines 1215-1217 `ACCESSSWITCH_CASES`; 1276-1302 read sprite or wall `lotag` and `pal`; 1315-1342 `key_switchpal[3] = {0,21,23}` checks `got_access`, sets `access_incs`, and stores `access_spritenum`/`access_wallnum` | A matching `ACCESSSWITCH` sprite with the key palette sets the access animation when the key is held; otherwise it refuses and quotes. The generator places one wall-aligned sprite, not a wall texture. |
| Locked door companion | `source/duke3d/src/game.cpp` lines 2835-2841 `A_Spawn`: ACTIVATORLOCKED gets `cstat = 32768`, `STAT_ACTIVATOR`, and ORs `16384` into its sector lotag | Place one invisible `ACTIVATORLOCKED` inside each locked door sector; the map stores lotag 20 and the runtime adds the lock bit. |
| Unlocking | `source/duke3d/src/sector.cpp` lines 1117-1130 `G_OperateActivators`: for ACTIVATORLOCKED with matching sprite lotag, toggles `sector lotag ^= 16384` and quotes LOCKED/UNLOCKED | The switch's `lotag` links to the activator sprite's `lotag`; after unlock, use on the ST_20 door opens it. Generator tags start at 256 to avoid skill-filter sprite lotags 1-4. |
| Key pickup identification | `gameexec.cpp` GET_ACCESS reads `sprite.pal`; catalog pickups `kind = "key"` carry `key_color` -> palette | `pickup_sprite` writes the colour palette on key sprites; random pickup rolls skip key entries; keys are placed explicitly in key rooms. |

### Secret rooms

| What | Source | Conclusion |
|---|---|---|
| Secret sector lotag | `source/duke3d/src/sector.cpp` lines 3293-3297 `P_CheckSectors`: `case 32767` clears lotag, quotes `QUOTE_FOUND_SECRET`, increments `secret_rooms` | Tag the secret room sector with lotag `32767` (`ST_SECRET_ROOM`). |
| Secret count at load | `source/duke3d/src/premap.cpp` lines 1357-1360: `if (s.lotag == 32767) p0.max_secret_rooms++` | One tagged sector counts as one secret room. |
| Editor help/display | `source/duke3d/src/astub.cpp` line 678 `case 32767: return "SECRET AREA"`; lines 979-980 count sectors with lotag 32767; `m32help.hlp` line 391 `32767 : Secret Room` | Confirmed editor convention. |
| Secret door/passage | Search of `source/duke3d/src/*.cpp` found no separate secret-door sprite/lotag in this checkout; credit is triggered by entering a sector with lotag 32767 | Generated secret rooms are regular connected sectors tagged 32767. We do not invent a masked secret-door tile; see `docs/decisions.md`. |

### Sector shade and visibility

| What | Source | Conclusion |
|---|---|---|
| Shade field range | `buildtypes.h` `sectortypev7` fields `ceilingshade`/`floorshade` are `i8` (offset table above); catalog loader validates `shade_range` endpoints in `-128..=127` and ordered | Per-sector shade is drawn from the theme's `shade_range` and written to ceiling/floor/wall shade. |
| Visibility semantics | `source/build/src/engine.cpp` line 2817 and lines 4190-4191: `if (sec->visibility != 0) globvis = mulscale4(globvis, (uint8_t)(sec->visibility+16))` | 0 means use global visibility. Non-zero values scale `globvis`; the generator draws 0..=16 as a gentle ambience policy range. |
| Visibility field range | `astub.cpp` line 4516 allows 0..255 (editor byte field) | `u8` map field; our 0..=16 stays well inside the legal range. |

### Validator exceptions introduced in milestone 8 (narrow, not weakened)

- A sector with door lotag low byte 20 may have `ceiling_z == floor_z` (closed
  ST_20 door). Other sectors still require `ceiling_z < floor_z`, and a door
  with `ceiling_z > floor_z` still fails (`sector.cpp` 859-891; `premap.cpp`
  1332-1341).
- An `ACTIVATORLOCKED`/`ACTIVATOR` companion sprite inside a closed ST_20 door
  sector may sit at `z == floor_z == ceiling_z`; it is the invisible structural
  companion required by `game.cpp` 2835-2841. All other sprites still require
  `ceiling_z < z <= floor_z`.
- Ceiling-clearance validation uses the catalog's decor `tile_height` (shared
  fallback 512) and `spriteheightofsptr` (`engine.cpp` 12590) plus the
  `cstat & 128` center offset (12594-12595); the CLI generation path supplies
  this context including the fallback. The 4 px placement margin covers
  `TREE1`'s verified 1 px `picanm.yofs` (engine.cpp 5389/12600).

## Milestone 8 playtest fixes (2026-12-22)

Sources consulted in `vendor-ref/eduke32/` (no web search). Local ART/map
observations were read from a local `DUKE3D.GRP`
by extracting files to `/tmp` for inspection only; no game asset is committed
or added to the repository.

### Local ART facts used for decor heights and door/switch tiles

Parsed the ART v1 headers/manifests from `TILES000..019.ART` inside the local
`DUKE3D.GRP` on 2026-12-22 (same format as `artReadManifest`,
`source/build/src/tiles.cpp:396-429`). Values observed:

| Tile | Name | Size (`tilesiz`) | `picanm` disk | Relevant note |
|---|---|---|---|---|
| 908 | `TREE1` (`names.h:262`) | 118x127 | `0x00000100` | `yofs = 1` (byte 1; `tiles.cpp:392`), `xofs = 0` |
| 910 | `TREE2` (`names.h:263`) | 113x128 | `0x8004ff00` | not shipped in the fixture catalog |
| 130 | `ACCESSSWITCH` (`names.h:90`) | 64x32 | `0x00000000` | 32 px tall at `yrepeat` 64 |
| 152 | `DOORTILE1` (`names.h:100`) | 128x64 | `0x80000000` | `yofs = 0` |
| 78 | (tile) | height 512 | — | tallest `tilesiz.y` in the local ART set = 512 |
| 142 | `NUKEBUTTON` (`names.h:96`) | 113x93 | `0x00000000` | already recorded in milestone 4 |

Across the 20 local `TILES*.ART` files, 1,411 non-empty tiles have
`tilesiz.y > 64`, 68 exceed 188, and 39 exceed 252; the maximum is 512. This
is the evidence for the 512 px conservative fallback when a decor row omits
`tile_height` (`DEFAULT_DECOR_TILE_HEIGHT`). It is a conservative choice for
the shipped Duke3D ART set, not a claim that no custom ART can ever be taller;
generated rooms top out at 320 px, so unknown-height decor cannot fit any
current generated sector.

### Decor clipping: engine height, per-tile y offset, and root cause

| What | Source | Conclusion |
|---|---|---|
| Sprite height formula | `source/build/src/engine.cpp:12585-12602` `spriteheightofsptr`; line 12590: `hei = (tilesiz[picnum].y*yrepeat)<<2` | A 127 px tile at `yrepeat = 64` renders `127*64*4 = 32,512` stored z-units (127 editor pixels). |
| Per-tile y offset | `source/build/src/engine.cpp:12597-12600`: `zofs -= picanm[picnum].yofs*yrepeat<<2`; draw setup `engine.cpp:5383-5396`: `z2 = tspr->z - ((yoff*tspr->yrepeat)<<2)`, `off.y` includes `picanm[tilenum].yofs` (`engine.cpp:5561`) | `TREE1`'s `yofs = 1` shifts its rendered top up another `1*64*4 = 256` stored units (1 editor pixel). `TREE1` top is therefore `floor_z - 128 px`, not `floor_z - 127 px`. `clip.cpp:2528-2530` uses the same `spriteheightofsptr(..., 1)` offset for hitscan/use intersection. |
| Vertical centering | `engine.cpp:12594-12595`, `5389-5396` | Only when `cstat & 128`; decor is written with `cstat = 257` or 0, so bit 7 is clear. |
| `picanm` disk conversion | `source/build/src/tiles.cpp:385-393`; `source/build/include/build.h:939-968` (`picanm_t`, `int8_t yofs`) | `yofs` is the second byte of the disk `picanm` word. |
| Root cause | `catalogs/decor.toml` had no `tile_height`; `DEFAULT_DECOR_TILE_HEIGHT` was 64; placement approved `127+1` px decor in 88..128 px sectors | The fallback understated the real height. The old 128 px default also left zero margin; PR #9 lower rooms/corridors clipped. Fix: `TREE1` `tile_height = 127`, fallback 512, rooms 192–320 px, default 256 px. |
| Validator context | `crates/mapgen/src/layout.rs` `catalog_tile_heights` → `ValidationContext.tile_heights` → `validate.rs` `check_sprites` | Placement and validation both use `Decor::effective_tile_height()`; unknown decor gets 512 in both. CLI generation uses `generate_with_catalog` and supplies the context. |

### Door tile (`DOORTILE1` 152)

| What | Source | Conclusion |
|---|---|---|
| Picnum | `source/duke3d/src/names.h:100`: `#define DOORTILE1 152` | Stock door face tile; dimensions 128x64 in local ART. |
| Recognized as a door tile | `source/duke3d/src/sector.cpp:148-176` `CheckDoorTile` lists `DOORTILE1__` (line 153) among the door tiles | Engine treats it as a door tile (door face drawing, activation handling, no bullet decal on door tile at `player.cpp:707`). |
| Closed-door face drawing | `source/build/src/engine.cpp:4710-4715` upper wall, `4823-4828` lower wall; already recorded above | Portal wall `picnum` fills the closed door opening; both sides and the door sector's jambs get the door tile. |

### Access switch as a single sprite

| What | Source | Conclusion |
|---|---|---|
| Picnum | `source/duke3d/src/names.h:90`: `#define ACCESSSWITCH 130` | Same structural picnum as before; local ART size 64x32. |
| Sprite switch support | `source/duke3d/src/sector.cpp:1264` `SWITCH_WALL/SWITCH_SPRITE`; `1276-1302` reads sprite `lotag`, `hitag`, `xyz`, `picnum`, `pal` | `P_ActivateSwitch` accepts a sprite switch with nonzero `lotag`. |
| Key palette and use flow | `sector.cpp:1315-1342` checks `key_switchpal = {0,21,23}` and stores `access_spritenum`; `player.cpp:3617-3627` re-activates the sprite after the use animation and clears `got_access` | A wall-aligned `ACCESSSWITCH` sprite with the key palette and matching `lotag` unlocks the `ACTIVATORLOCKED` door. |
| Wall-sprite bits and visibility | `source/build/include/buildtypes.h:113-138`: `CSTAT_SPRITE_ONE_SIDED = 1<<6`, `CSTAT_SPRITE_ALIGNMENT_WALL = 1<<4`; `source/build/src/engine.cpp:1823-1825` one-sided wall sprite visibility test | `cstat = 80` (16+64) is wall-aligned and one-sided; the nuke button already uses the same value. |
| Shipping-map convention (local `DUKE3D.GRP` maps, not committed) | Parsed the 41 `*.MAP` files on 2026-12-22 | 69 `ACCESSSWITCH` sprites vs. 3 `ACCESSSWITCH` wall uses; 49/69 sprites use `cstat` 80; common repeats 32x32 (49), 40x40 (5), 24x24 (3). Generator uses one wall-aligned sprite with repeat 64 so the 32-px-tall tile spans 16..48 px above the floor and covers all standing use rays (eye 40 px, plus 8/16 px fallback rays from `actors.h:39-40` / `sector.cpp:3383-3396`). 1 Build unit inset matches the nuke-button nudge above. |
| No full-wall tiling | Earlier generator set wall `picnum = 130`; Build repeats a wall texture across the segment | Fixed by placing a single sprite; tests assert no wall has picnum 130 and each lock has exactly one matching switch sprite. |

### Validator note

`crates/mapgen/src/validate.rs` `check_key_before_lock` already collects
`ACCESSSWITCH`/`ACCESSSWITCH2` switches from both walls and sprites; the
generated representation is now the sprite form. The ceiling-clearance check
uses the same shared effective-height map (fallback 512) supplied by
`generate_with_catalog`. New tests: `catalog_tile_heights_includes_the_unknown_decor_fallback`,
`unknown_height_fallback_rejects_a_clipping_decor_sprite`,
`placed_decor_never_pokes_above_its_sector_ceiling_with_the_shipped_catalog`,
`missing_decor_tile_height_uses_the_safe_fallback_and_never_clips`,
`each_lock_has_exactly_one_switch_sized_wall_sprite_and_no_switch_wall`.

## Milestone 9: config, batch generation, docs

No engine facts or constants were added in milestone 9. `--config` parsing,
precedence, path resolution, and `--count` seed derivation/filenames are
project policy recorded in `docs/decisions.md`; no vendor-ref source was
needed or consulted for new numbers. Map bytes and goldens are unchanged. The
only new bounds reuse existing project constants: `MAX_SECTORS` 1024 (rooms),
`MIN_ROOM_TILES` 4 (room_size min), `i16::MAX` 32767 (decor `tile_height`, from
the engine i16 tile table already cited in milestone 8), `MAXTILES` 30720
(picnum range), and the existing difficulty/density validation ranges. All
option descriptions and examples are in `docs/cli.md`; all catalog fields are
in `docs/catalog-schema.md`.

## Post-M9: `tile-gallery` format facts (2026-12-26)

Sources consulted only in the pinned `vendor-ref/eduke32/` checkout (no web
search). No real game files are committed; tests synthesize tiny ART/PALETTE/
GRP bytes in temporary directories at runtime.

### ART v1 payload and `picanm`

| What | Source | Conclusion |
|---|---|---|
| ART v1 header, optional `BUILDRAT` magic, version 1, `tilestart`/`tileend` range | `source/build/src/tiles.cpp:302-345` (`artReadHeader`); `source/build/doc/buildinf.txt:25-53`; `MAXUSERTILES` `source/build/include/build.h:94-95` | Little-endian `i32` fields; optional `BUIL`+`DRAT` prefix; range must satisfy `0 <= start <= end < MAXUSERTILES` (30464). `numtiles` is ignored; tile count is `end - start + 1`. |
| Manifest arrays and empty tiles | `source/build/src/tiles.cpp:396-429` (`artReadManifest`, skip at 415-416); `buildinf.txt:55-88` | `i16 tilesizx[n]`, `i16 tilesizy[n]`, then `u32 picanm[n]`. A tile with `width * height == 0` is skipped (no size/picanm applied and no payload bytes). |
| Pixel payload layout | `source/build/src/tiles.cpp:431-456` (`artPreloadFile`, loop at 436-452); `buildinf.txt:90-92` | Payload follows the `picanm` array: one `width * height` byte block per non-empty tile, in tile order; empty slots contribute zero bytes. |
| Column-major pixel order | `buildinf.txt:94-106` (4x4 offset diagram); `source/build/src/tiles.cpp:811-833` (`artConvertRGB`, index `buf[sizy * x + y]` at line 819); `source/build/src/engine.cpp:2018` ("column-major"); `tiles.cpp:880-881` (`x*ysiz + y`) | The palette index for screen pixel `(x, y)` is at `pixels[x * height + y]`. We decode to row-major RGBA with that index formula. |
| `picanm` animation fields | `buildinf.txt:65-88` bit diagram; `source/build/src/tiles.cpp:385-394` (`tileConvertAnimFormat`); `source/build/include/build.h:939-968` (`picanm_t`, `PICANM_*`); `source/build/src/engine.cpp:2484-2507` (`animateoffs`) | On disk: `num = disk & 63` (bits 0-5), animation type = bits 6-7 (`0` none, `1` oscillate, `2` forward, `3` backward), signed `xofs` = bits 8-15, signed `yofs` = bits 16-23, speed = `(disk >> 24) & 15`. Forward/backward cycle through `num + 1` frames including this tile; `num == 0` returns offset 0. |
| Duplicate ART picnums | `source/build/src/tiles.cpp:597-625` (`artLoadFiles` loops indexed files ascending at 609-610); `tiles.cpp:485-505` (`artGetIndexedFileName` builds `TILES###.ART`); `tiles.cpp:405-425` writes global `tilesiz`/`picanm` unconditionally per tile | Base ART files load in ascending `TILES000`, `TILES001`, ... order, so a later file overwrites an earlier file's tile with the same picnum. Our GRP/directory sources follow that name order; explicit CLI `--art` paths apply in argument order with the same later-wins rule. |

### `PALETTE.DAT` scaling and transparency

| What | Source | Conclusion |
|---|---|---|
| First 768 bytes are the 6-bit RGB palette | `buildinf.txt:110-124` (read first 768 bytes of `palette.dat` and write them to the VGA DAC); `source/build/src/palette.cpp:155-165` (reads `palette.dat` 768 bytes); `palette.cpp:692-698` (`curpalette[i].r = dapal[i*3+0]`, g = +1, b = +2) | 256 RGB triples in R, G, B file order; values are 6-bit DAC components. `palette.cpp` confirms byte 0 is red for entry `i`. |
| 6-bit to 8-bit scaling | `source/build/src/palette.cpp:164-165`: `for (unsigned char & k : palette) k <<= 2;` | Each component is multiplied by 4 in 8-bit arithmetic (`v << 2`), not bit-replicated (`(v << 2) | (v >> 4)`). 63 becomes 252 (white is not 255); we implement the same wrapping multiply by 4. |
| Palette index 255 is transparent | `source/build/src/tiles.cpp:821-822` (`artConvertRGB` skips `index == 255`); `tiles.cpp:880-884` (`tileCopySection` skips `dat != 255`); `source/build/src/engine.cpp:3418` (`if (ch != 255) *p = pal[ch]`); `source/build/src/polymost.cpp:2732` ("masked(255 is transparent)"); `source/build/doc/build.txt:430` ("color 255 (transparent color)"); `palette.cpp:311` (skips transparent color) | Index 255 is the masked/transparent color in every path. We decode it to RGBA `[0, 0, 0, 0]` (alpha 0) without reading a palette RGB for it. |

### Build GRP container

| What | Source | Conclusion |
|---|---|---|
| Header and directory layout | `source/tools/src/kgroup.cpp:148-158` (writes `"KenSilverman"` 12 bytes, `numfiles` `i32`, `numfiles * 16` bytes of directory, then file data); `source/build/src/vfs.cpp:528-550`; `source/build/src/kplib.cpp:2519-2546`; `source/tools/src/kextract.cpp:66-88,150` | 12-byte magic `KenSilverman`, little-endian `u32 numfiles`, `numfiles` records of 16 bytes (12-byte name + little-endian `u32` length), then file data in directory order starting at `(numfiles + 1) * 16` (`kextract.cpp:150`). `vfs.cpp:543` zeroes the byte after the 12-byte name, so a name is NUL-terminated or exactly 12 chars. |
| Names are looked up case-insensitively | `source/build/src/vfs.cpp:21-39` (`toupperlookup`, ASCII A-Z only); `vfs.cpp:804-815` compares entry/query bytes through `toupperlookup`; `source/build/src/kplib.cpp:2409-2427` hashes/compares uppercase names; `source/build/include/kplib.h:55-62` (`filnamcmp`) | GRP entry names match case-insensitively (ASCII), e.g. `tiles000.art` matches `TILES000.ART` and `palette.DAT` matches `PALETTE.DAT`. |
| Duplicate GRP directory entries | `source/build/src/vfs.cpp:804` searches directory indices from `gnumfiles - 1` down to `0`; `source/build/src/kplib.cpp:2526-2543` prepends each later entry to the hash chain (`kzhashead[hashind] = kzhashpos` at 2542) | A later duplicate directory entry wins the lookup. We return the last matching entry, and collapse duplicate `TILES*.ART` names to the later entry. |
| `TILES*.ART` load order | `source/build/src/tiles.cpp:485-505` (`TILES%03d.ART` names), `tiles.cpp:597-625` (loads indexed files in ascending order); `source/tools/src/kextract.cpp:51` examples use `TILES000.ART`/`PALETTE.DAT` | We collect `TILES*.ART` entries sorted by case-insensitive name; later files override duplicate picnums (same rule as separate ART files). |
