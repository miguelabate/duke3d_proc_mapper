# Needs a human

Things the generator cannot confirm without the game. The hand-built maps have no seed. Seeded layouts print the seed they used; the commands below include it.

Paths below use two placeholders. Set them once in your shell before running the commands:

```sh
export REPO=/path/to/duke3d_proc_mapper   # this repository's root
export DUKE3D_DIR=/path/to/your/duke3d    # the folder holding your own DUKE3D.GRP
cd "$REPO"
```

The EDuke32 and Mapster32 binaries are the ones built from `vendor-ref/eduke32` (`scripts/init-vendor-ref.sh`). If you use binaries installed elsewhere, substitute their paths.

## Generate

From the repo root (`$REPO`):

```sh
cargo run -p cli -- generate-room --out out/room.map
```

That writes a version 7 map with one square sector, player 1's start in the header, and one nuke-button sprite on the east wall. `out/` is git-ignored.

## Load in EDuke32

Binary: `vendor-ref/eduke32/eduke32`.
GRP: `$DUKE3D_DIR/DUKE3D.GRP` (folder passed with `-j`).

```sh
$REPO/vendor-ref/eduke32/eduke32 \
  -j $DUKE3D_DIR \
  -map $REPO/out/room.map
```

`-j` adds the GRP's folder to EDuke32's search list so it finds `DUKE3D.GRP` as the base game; `-map` loads our file. Do not use `-g` for the base GRP: it only adds extra game data, and on its own EDuke32 reports "Found no recognized game data!" (seen on the NAS, 2026-11-28). Flags are in `source/duke3d/src/cmdline.cpp`. If the GRP is missing, the game will not start; that is an environment gap, not a map-format failure. The game needs a real display: with SDL's dummy video driver it stalls during the game-data search, so this check cannot run headless.

Checklist:

- [ ] The process starts and loads the map (no "invalid version" / "bad player start point").
- [ ] The view is inside the room, not in the void.
- [ ] The player is standing on the floor, not crushed into the ceiling and not falling through it.
- [ ] Turning and walking stay inside the room. Walls block movement.
- [ ] The floor does not damage the player and does not take the pistol away.
- [ ] The ceiling is close (editor-default 64-pixel room). Note if a jump hits it. That height is intentional for this milestone; say if it is unplayable.

## Open in Mapster32

Binary: `vendor-ref/eduke32/mapster32`. A bare `.map` argument is the board (`source/duke3d/src/astub.cpp`).

```sh
$REPO/vendor-ref/eduke32/mapster32 \
  -j $DUKE3D_DIR \
  $REPO/out/room.map
```

Checklist:

- [ ] The map opens with no corruption dialog.
- [ ] 2D view shows one clockwise rectangle, four walls, no red walls, and one sprite (the nuke button) on the east wall, not an `APLAYER`.
- [ ] The player start arrow is in the middle of the room, facing +X (angle 0).
- [ ] Sector lotag and hitag are 0. Wall lotag and hitag are 0.
- [ ] Wall, floor, and ceiling picnum are 626 (`BRICK` in `names.h`). In the tile selector, confirm that tile looks like a surface and not a garbage sprite. If it looks wrong, record the tile that should replace it; do not guess a replacement in code.
- [ ] `overpicnum` 0 on the walls is the unused masked texture, not a missing wall texture. Confirm the walls still draw.

## Two rooms and a corridor (milestone 2)

Same GRP folder and the same `-j` rule as above. Do not use `-g`. There is no seed.

### Generate

From the repo root:

```sh
cargo run -p cli -- generate-two-rooms --out out/two_rooms.map
```

That writes a version 7 map: sector 0 is an 8-tile start room, sector 1 is a 4-tile by 2-tile corridor, sector 2 is the far 8-tile room. The header start is the center of sector 0, angle 0, facing the corridor. One nuke-button sprite is on the far wall of sector 2. `out/` is git-ignored.

### Load in EDuke32

```sh
$REPO/vendor-ref/eduke32/eduke32 \
  -j $DUKE3D_DIR \
  -map $REPO/out/two_rooms.map
```

Checklist:

- [ ] The process starts and loads the map (no "invalid version" / "bad player start point").
- [ ] The view starts in the first room, standing, facing the doorway, not in the void.
- [ ] Walking through the doorway enters the corridor, and walking on enters the far room. Coming back works too.
- [ ] The corridor walls block movement. The player is not pushed out at the doorway.
- [ ] No see-through walls: solid walls do not show the void, and the doorway is an opening into the next sector, not a masked hole.
- [ ] The floor does not damage the player. Ceiling height matches the milestone 1 room (64 pixels). Note if a jump hits it.

### Open in Mapster32

```sh
$REPO/vendor-ref/eduke32/mapster32 \
  -j $DUKE3D_DIR \
  $REPO/out/two_rooms.map
```

Checklist:

- [ ] The map opens with no corruption dialog.
- [ ] 2D view shows two rectangles and a corridor between them. Each room wall at the join is three segments (left, portal, right). The corridor is four walls.
- [ ] Red walls are only the two doorway pairs (four walls). No unexpected red walls. Solid walls are white, not red.
- [ ] The player start arrow is in the middle of the first room, facing +X (angle 0), toward the corridor.
- [ ] Sector and wall lotag and hitag are 0. One sprite: the nuke button in the far room, not an `APLAYER`.
- [ ] Wall, floor, and ceiling picnum are 626 (`BRICK`). If that tile looks wrong, record a replacement; do not guess one in code.

## BSP layout (milestone 3)

Same GRP folder and the same `-j` rule as above. Do not use `-g`. `--difficulty` is accepted and does not change the map. `--loops` is a count of extra corridors, not a fraction.

### Generate

From the repo root. These three files are the ones to look at. `out/` is git-ignored.

```sh
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 3 --out out/m3_seed1.map
cargo run -p cli -- generate --seed 1 --rooms 10 --loops 2 --out out/m3_seed1_loops.map
cargo run -p cli -- generate --seed 2 --rooms 10 --loops 2 --out out/m3_seed2_loops.map
```

The first command is the one in `AGENTS.md`. It writes a spanning tree (no extra loops). The other two add two extra connections. The program prints `seed: ...` before the path. Player 1's start is the header, in the top-left room, angle 0. One nuke-button sprite is in the farthest room. Ceiling height is still the editor default (64 pixels).

### Load in EDuke32

Binary: `vendor-ref/eduke32/eduke32`. Repeat for each file above. Example for seed 1 with loops:

```sh
$REPO/vendor-ref/eduke32/eduke32 \
  -j $DUKE3D_DIR \
  -map $REPO/out/m3_seed1_loops.map
```

Checklist, for seed 1 (no loops) and for seeds 1 and 2 (two loops):

- [ ] The process starts and loads the map (no "invalid version" / "bad player start point").
- [ ] The view starts inside a room, standing, not in the void and not crushed into the ceiling.
- [ ] Walking can reach every room and every corridor. No room is sealed off. Coming back works.
- [ ] Corridor walls block movement. Doorways can be walked through. The player is not pushed out at a join.
- [ ] No see-through walls: solid walls do not show the void, and a doorway is an opening into the next sector, not a masked hole.
- [ ] The floor does not damage the player. Ceiling height matches the milestone 1 room (64 pixels). Note if a jump hits it.

### Open in Mapster32

Binary: `vendor-ref/eduke32/mapster32`. Example:

```sh
$REPO/vendor-ref/eduke32/mapster32 \
  -j $DUKE3D_DIR \
  $REPO/out/m3_seed1_loops.map
```

Checklist, for the same three maps:

- [ ] The map opens with no corruption dialog.
- [ ] 2D view shows rectangular rooms and rectangular corridors. Sectors do not overlap. They meet only at doorways.
- [ ] Red walls are only at intended portals (a room/corridor join, or a corridor elbow). No unexpected red walls. Solid walls are white, not red.
- [ ] No see-through walls. A doorway is an opening, not a masked hole.
- [ ] The player start arrow is inside the top-left room, facing +X (angle 0), not on a wall.
- [ ] Sector and wall lotag and hitag are 0. One sprite: the nuke button, not an `APLAYER`.
- [ ] Wall, floor, and ceiling picnum are 626 (`BRICK`). If that tile looks wrong, record a replacement; do not guess one in code.

## Start and exit (milestone 4)

Same GRP folder and the same `-j` rule as above. Do not use `-g`. The hand-built maps have no seed. The seeded maps print `seed: ...`.

The exit is a wall-mounted nuke button (picnum 142, `lotag` -1, `pal` 0). It is 8 editor pixels above the floor and 1 Build unit in front of a solid wall (flush, matching Mapster32's wall-sprite nudge). Press Open (the use key; `gamefunc_Open` sets `SK_OPEN` in `player.cpp`) while standing in front of it and looking at it. If nothing happens, check the Open binding in the game; do not guess a different sprite.

### Generate

From the repo root. `out/` is git-ignored.

```sh
cargo run -p cli -- generate-room --out out/room.map
cargo run -p cli -- generate-two-rooms --out out/two_rooms.map
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 3 --out out/m4_seed1.map
cargo run -p cli -- generate --seed 1 --rooms 10 --loops 2 --out out/m4_seed1_loops.map
```

`generate-room` puts the button on the east wall of the only room, which is the wall the start faces (angle 0). `generate-two-rooms` puts it on the far wall of the second room (sector 2), at about (20479, 4096). The seeded maps put it in the farthest room. For seed 1, ten rooms, that sprite is in sector 9, facing north (angle 1536), at about (35840, 38911), with or without `--loops 2`.

### Load in EDuke32

Binary: `vendor-ref/eduke32/eduke32`. Repeat for each file. Example for the seeded map:

```sh
$REPO/vendor-ref/eduke32/eduke32 \
  -j $DUKE3D_DIR \
  -map $REPO/out/m4_seed1.map
```

Checklist, for the single room, the two-room map, and seed 1 (no loops and two loops):

- [ ] The process starts and loads the map (no "invalid version" / "bad player start point").
- [ ] The player spawns in the start room, standing, not in the void and not crushed into the ceiling. In the single room and the two-room map that room is the first one, and the view faces +X. In the seeded maps it is the top-left room, angle 0.
- [ ] Walking can reach the room with the nuke button. In the two-room map that is the far room. In the seeded maps it is not the start room.
- [ ] Standing in front of the button and pressing Open ends the level (the fist animation, then the level exit). It does not warp to a secret level, and it does not do nothing.
- [ ] The floor does not damage the player. Ceiling height is still 64 pixels. Note if a jump hits it.

### Open in Mapster32

Binary: `vendor-ref/eduke32/mapster32`. Example:

```sh
$REPO/vendor-ref/eduke32/mapster32 \
  -j $DUKE3D_DIR \
  $REPO/out/m4_seed1.map
```

Checklist, for the same maps:

- [ ] The map opens with no corruption dialog.
- [ ] The player start arrow is inside the start room, facing +X (angle 0), not on a wall. There is no `APLAYER` sprite.
- [ ] One sprite, picnum 142 (`NUKEBUTTON`), `cstat` 80, `pal` 0, `lotag` -1, `hitag` 0, `statnum` 0. It sits just in front of a solid wall, not in a doorway and not in the void.
- [ ] In the tile selector, tile 142 looks like the nuke button. If it does not, record that; do not guess a replacement in code.
- [ ] Red walls are only at intended portals. The button's wall is white (solid), not red, and its `overpicnum` is 0.

## Catalog loader (milestone 5)

No new map to play. `generate` without `--catalog` is unchanged, and `generate --catalog catalogs/` writes the same fixture tiles. The catalog is data for later milestones. A human still has to check it before `reviewed` or `shareware` can be set:

- [ ] In Mapster32's tile selector, confirm the shipped names look like what the catalog claims: `BRICK` 626 as a surface, `LIZTROOP` / `PIGCOP` / `LIZMAN` as enemies, the six pickups, and `TREE1` as decor. The loader does not place them.
- [ ] Set `shareware` from a shareware GRP. Absence in this checkout is not evidence; the files say `"unknown"` on purpose.
- [ ] Tiers, weights, clearance, and room types are drafts. Correct them and set `reviewed = true` only after that check.

Do not invent a playtest for this milestone. The maps are the milestone 4 maps.

## Catalog draft (`init-catalog`, milestone 6)

No new map to play. `generate` without `--catalog` is unchanged. A catalog this command writes is a draft: `generate` loads it in strict mode and refuses it while placeholders and gaps remain. This checklist is a catalog review, not a playtest.

From the repo root. `--dry-run` prints the files and does not write. Do not point `--out` at the shipped `catalogs/` unless you mean to replace it (`--force`) or append (`--merge`).

```sh
cargo run -p cli -- init-catalog \
  --names-h vendor-ref/eduke32/source/duke3d/src/names.h \
  --con /path/to/GAME.CON \
  --out out/draft-catalog \
  --dry-run
```

`GAME.CON` is not in the source checkout. Pass the CON files from your game data if you have them; pass every file you need (`GAME.CON`, `DEFS.CON`, `USER.CON`, `FLAMETHROWER.CON`, etc.) with repeated `--con`. Defines are resolved across all passed CON files together and independent of order, so `USER.CON` can use `NO`/`YES` from `DEFS.CON` and `GAME.CON` can use strength defines from `USER.CON`; `include` lines are warned about, not followed. Actor tile tokens may be `names.h` names, CON `define` names, or decimal picnums; a CON define whose picnum is absent from your `names.h` uses the define name (for example `ONFIRE`) and is cached in `names.resolved.toml` with `con:<file>:<line>` provenance. A CON define that disagrees with a `names.h` name, or two CON defines naming the same picnum, only warns (see `docs/cli.md#con-defines`). Without `--con`, `enemies.toml` stays empty: a name is an enemy only when CON marks `useractor` enemy or enemystayput. The pattern table is `data/name-patterns.toml`; without `--patterns`, `init-catalog` finds it by searching upward from the current working directory, so run from the repo root or pass `--patterns <path>`.

```sh
cargo run -p cli -- init-catalog \
  --names-h vendor-ref/eduke32/source/duke3d/src/names.h \
  --out out/draft-catalog
```

Then open Mapster32's tile selector (same `-j` GRP folder as the other checks) and review the drafted files. `out/` is git-ignored.

Checklist:

- [ ] Enemies, pickups, and decor look like what the file claims. A mismatch stays `reviewed = false`. Do not guess a replacement picnum in code; fix the row or move it to `unclassified.toml`.
- [ ] CON-only actor tile names (names absent from your `names.h`, such as `ONFIRE` from `DEFS.CON`) point at the intended tile art in Mapster32's selector; their `source` is `con:<file>:<line>` and their picnum is in `names.resolved.toml`. Check any collision warning (CON define differing from names.h, or two CON defines sharing a picnum).
- [ ] Tiers, weights, clearance, room types, placement, and `blocking` are drafts. The health buckets and the 512-unit clearance are generator policy, not actor data from `GAME.CON`. Correct them.
- [ ] `shareware` is `"unknown"` unless a map passed as `--shareware-maps` contained that picnum. Set `true` or `false` from a shareware GRP. Absence in the files you harvested is not proof.
- [ ] Placeholder textures have no picnum. Fill wall, floor, ceiling, and door tiles, or harvest your own maps (`--harvest-maps`) and still fill the door: harvest does not guess a door lotag. `picnum = 0` is a real tile, not a blank to fill.
- [ ] Set `reviewed = true` only after that check. `generate --catalog out/draft-catalog --strict-catalog` should then be the command that proves the catalog is strict-valid. It still will not retexture the map (milestone 8).

## Catalog population (milestone 7)

This milestone places enemies, pickups, and decor from `catalogs/`. The
shipped catalog is still `reviewed = false`, so `generate --catalog catalogs/`
prints one unreviewed-summary warning; that is expected. `--strict-catalog`
and `--shareware` still fail on the shipped catalog until a human reviews it.
Textures are still the fixture `BRICK` tile (milestone 8).

From the repo root (`$REPO`). `out/` is
git-ignored.

```sh
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 3 --catalog catalogs/ --out out/m7_seed1_d3.map
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 1 --catalog catalogs/ --out out/m7_seed1_d1.map
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 5 --catalog catalogs/ --out out/m7_seed1_d5.map
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 3 --catalog catalogs/ --enemies 0.0 --items 0.0 --decor 0.0 --out out/m7_seed1_empty.map
```

`m7_seed1_d3.map` has the exit first, then catalog enemies (LIZTROOP/PIGCOP/
LIZMAN), pickups (no ACCESSCARD: keys wait for milestone 8), and TREE1 decor.
`m7_seed1_d1.map` vs `m7_seed1_d5.map` should show more enemies and higher
tiers, and fewer scarce ammo/health/armor pickups at difficulty 5.
`m7_seed1_empty.map` should contain only the nuke-button exit.

### Load in EDuke32

Same `-j` rule as the earlier checks; do not use `-g` for the base GRP.

```sh
$REPO/vendor-ref/eduke32/eduke32 \
  -j $DUKE3D_DIR \
  -map $REPO/out/m7_seed1_d3.map
```

Repeat for `out/m7_seed1_d1.map`, `out/m7_seed1_d5.map`, and
`out/m7_seed1_empty.map`.

Checklist:

- [ ] The process starts and loads the map with no "bad player start point" or sprite errors.
- [ ] The player starts in the safe start room; no enemy is on top of the start point.
- [ ] Enemies are visible in monster dens/traps/corridors, attack, and are not stuck in walls or doorways. Compare d1 and d5; d5 feels busier/tougher.
- [ ] Skill filtering: load with a different in-game skill and confirm enemies whose catalog `min_difficulty` is above the chosen skill are hidden, and the others are present. The shipped entries all have `min_difficulty = 1`; to test higher thresholds use a reviewed test catalog with `min_difficulty = 2..5` (lotag 1..4, with 5 capped at 4).
- [ ] Ammo/health/armor pickups are visibly rarer at difficulty 5 than difficulty 1; no blue access card is placed yet (milestone 8).
- [ ] Pickups can be picked up and are not floating or buried. No sprite is on the player start or in front of the nuke button.
- [ ] TREE1 decor blocks movement; no blocking sprite or enemy blocks a doorway or the 2-tile corridor. Sprites do not visibly stack on each other.
- [ ] The nuke button still ends the level when used.
- [ ] `out/m7_seed1_empty.map` has no enemies, pickups, or decor; only the exit remains.

### Open in Mapster32

Same GRP folder and bare `.map` argument as the earlier checks.

```sh
$REPO/vendor-ref/eduke32/mapster32 \
  -j $DUKE3D_DIR \
  $REPO/out/m7_seed1_d3.map
```

Checklist:

- [ ] The map opens with no corruption dialog.
- [ ] Sprite 0 is the nuke button; the other sprites are catalog entries, not `APLAYER`.
- [ ] No sprite lies on a wall; all sprites sit inside their room/corridor sector with z on the floor (or 8 pixels up for the exit).
- [ ] Enemy sprites have `statnum` 0 in the file, `xrepeat`/`yrepeat` 40, `clipdist` 80, `cstat` 257, `shade` 0, and `lotag` equal to clipped `min_difficulty`. `pal` 0 is expected in the file; the game may recolor LIZTROOP at spawn.
- [ ] Pickup sprites have `cstat` 0, `xrepeat`/`yrepeat` 32, `shade` -17, `clipdist` 32, `statnum` 0.
- [ ] TREE1 decor has `cstat` 257 (`blocking = true` in the catalog); a non-blocking decor entry would have `cstat` 0.
- [ ] Press `'` then `D` in Mapster32 to cycle the actor skill display and confirm the `lotag` thresholds count actors per skill.
- [ ] Characters and objects look like what their catalog names claim (the shipped entries are still drafts; see the milestone 5/6 review checklists).

## Milestone 8: heights, decor fit, themes, doors, keys, secrets

Milestone 8 (revised after the M8 playtest) raises the default room height to
`256 << 8`, varies room/corridor heights roughly 192–320 editor pixels
(minimum walkable clearance `192 << 8`), adds thin `ST_20` doors (64 Build
units / 1/16 tile deep along the passage, still 2 tiles wide) with the
distinct `DOORTILE1` (152) face/jamb texture, catalog theme
textures/shade/visibility, decor vertical fit, `--keys` locked doors with one
wall-aligned `ACCESSSWITCH` sprite per lock, `--secrets`, and
`init-catalog --art`.

Same base GRP rules as all earlier checks: use `-j $DUKE3D_DIR`
and `-map <path>` with EDuke32 (never `-g` for the base GRP). `out/` is
git-ignored.

### Generate the M8 maps

From the repo root (`$REPO`):

```sh
cargo run -p cli -- generate-room --out out/m8_room.map
cargo run -p cli -- generate-two-rooms --out out/m8_two_rooms.map
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 3 --out out/m8_nocat.map
cargo run -p cli -- generate --seed 1 --rooms 10 --loops 2 --out out/m8_nocat_loops2.map
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 3 --catalog catalogs/ --theme fixture --out out/m8_theme.map
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 3 --catalog catalogs/ --theme fixture --keys --secrets 1 --out out/m8_keys_secrets.map
cargo run -p cli -- generate --seed 2 --rooms 10 --difficulty 5 --catalog catalogs/ --theme fixture --keys --secrets 1 --out out/m8_seed2_keys.map
```

Playtest maps from the M8 report (regenerate into git-ignored `out/`):

```sh
cargo run -p cli -- generate --seed 1 --rooms 10 --loops 2 --catalog catalogs/ --difficulty 3 --keys --secrets 1 --out out/m8_seed1_d3_keys_secrets.map
cargo run -p cli -- generate --seed 2 --rooms 10 --loops 2 --catalog catalogs/ --difficulty 3 --keys --secrets 1 --out out/m8_seed2_d3_keys_secrets.map
cargo run -p cli -- generate --seed 1 --rooms 10 --loops 2 --catalog catalogs/ --difficulty 5 --keys --secrets 2 --out out/m8_seed1_d5_keys_secrets.map
```

These playtest maps (and the two seeded goldens) now use thin 64-Build-unit
`ST_20` door sectors.

The shipped catalog is unreviewed, so `generate --catalog catalogs/` prints the
expected `reviewed = false` warning. `TREE1` now carries the verified
`tile_height = 127` from the local ART header, so it no longer gets the
missing-height warning; a draft decor row without `tile_height` still warns
about the 512 px fallback and is skipped rather than clipped. `--strict-catalog`
and `--shareware` still fail until a human reviews the entries.

Optional decor-fit check with your own ART (in `out/`, never committed):

```sh
cargo run -p cli -- init-catalog \
  --names-h vendor-ref/eduke32/source/duke3d/src/names.h \
  --art /path/to/your/TILES000.ART \
  --out out/m8_draft_catalog
```

Then inspect `out/m8_draft_catalog/decor.toml` for `tile_height = <n>` on
`TREE1` (or whichever decor names were drafted) and load the draft catalog
with `--catalog` only if it is strict-valid/reviewed as needed.

### Load in EDuke32

```sh
$REPO/vendor-ref/eduke32/eduke32 \
  -j $DUKE3D_DIR \
  -map $REPO/out/m8_keys_secrets.map
```

Repeat for `out/m8_room.map`, `out/m8_two_rooms.map`, `out/m8_nocat.map`,
`out/m8_nocat_loops2.map`, `out/m8_theme.map`, and `out/m8_seed2_keys.map`.

Checklist:

- [ ] `m8_room.map` and `m8_two_rooms.map` load and are visibly taller than the earlier 64-pixel rooms; rooms feel tall at 256 px; the player is not crushed and jumping does not clip the ceiling.
- [ ] `m8_nocat.map` / `m8_nocat_loops2.map`: rooms and corridors have some floor/ceiling height variation around 192–320 px, no sector feels cramped (nothing below 192 editor pixels of clearance), and every doorway has a visible `ST_20` ceiling door that opens and closes with Open (use) from either side. Door panels are visually distinct from the walls and show the stock `DOORTILE1` (152) tile when closed; ordinary walls/floors/ceilings are still `BRICK` (626).
- [ ] Doors look like thin standard doors (64 Build units / 1/16 tile deep, 2 tiles wide across the opening), not thick 1-tile slabs. Each opens fully to the neighboring ceiling and the whole 2-tile doorway is passable while open; closed doors block movement, and the player is not snagged on the thin jambs.
- [ ] `m8_theme.map`: with the `fixture` theme, surfaces are `BRICK` 626 and doors use `DOORTILE1` 152, shade is uniform `[0,0]`; with a human-themed catalog, wall/floor/ceiling/door tiles match the theme (a distinct theme `door_tile` is used; a door tile equal to the wall tile falls back to 152 so doors stay findable), room brightness varies within `shade_range`, and lighting/visibility looks sensible (no pitch-black rooms).
- [ ] Trees never clip ceilings: no `TREE1` (or other tall decor) sprite pokes into or gets clipped by a room or corridor ceiling in any of the maps, including the three `m8_seed*_keys_secrets.map` files; lower-ceilinged sectors skip tall decor cleanly rather than clipping or distorting sprite scale. Decor with a missing `tile_height` is skipped, not clipped.
- [ ] `m8_keys_secrets.map` / `m8_seed2_keys.map` / the three `out/m8_seed*_keys_secrets.map` playtest maps: the blue `ACCESSCARD` key is visible on the floor in a room on the start side of the locked door and can be picked up.
- [ ] Each lock shows exactly one switch, not a wall tiled with the switch texture: the `ACCESSSWITCH` sprite is wall-aligned, switch-sized, and sits once on an approach-side solid wall. Using it without the card refuses (Need Blue Key quote); picking up the blue card then using the switch unlocks the door (quote/feedback), and the locked door then opens with Open. The locked door cannot be opened directly before unlocking. On the diff-5 seed-1 map with `--secrets 2`, the one lock and both secret sectors still behave and reach the exit.
- [ ] Entering the secret room awards secret credit (HUD `S:1/...` or found-secret quote) and the secret sector lotag clears after the first entry.
- [ ] `m8_seed2_keys.map` / `out/m8_seed2_d3_keys_secrets.map` at difficulty 5 still reaches the exit, enemies/pickups scale, and no key/door/enemy blocks a doorway or corridor.

### Open in Mapster32

```sh
$REPO/vendor-ref/eduke32/mapster32 \
  -j $DUKE3D_DIR \
  $REPO/out/m8_keys_secrets.map
```

Checklist:

- [ ] The map opens with no corruption dialog.
- [ ] Room/corridor sectors have varied floor and ceiling z around 192–320 px; no walkable room/corridor height is below 192 editor pixels; adjacent portal floor steps are small (<=20 pixels).
- [ ] Door sectors have lotag 20 (`CEILING DOOR`), `ceilingz == floorz` when closed, two red portal walls, and two solid side walls. The sector is 64 Build units deep along the passage and 2048 units wide across it; the adjacent corridor piece is still a positive rectangle. Door faces and jambs use a distinct door tile (`DOORTILE1` 152 without `--catalog`, or the theme `door_tile` when distinct); ordinary walls keep their wall tile.
- [ ] On the key/lock maps, the locked door sector contains an invisible `ACTIVATORLOCKED` sprite (picnum 4, lotag matching the switch); there is exactly one approach-side `ACCESSSWITCH` **sprite** (picnum 130, wall-aligned, cstat 80, xrepeat/yrepeat 64, pal 0 blue / 21 red / 23 yellow) with the same lotag, and no wall uses picnum 130. Key sprite picnum 60 (`ACCESSCARD`) has pal matching its color and sits on the floor in a room before the lock.
- [ ] Exactly one secret room sector per requested secret has lotag 32767 (`SECRET AREA`); verify `--secrets 1` produced one tagged sector.
- [ ] `TREE1` decor has the verified `tile_height = 127` and no sprite pokes above its sector ceiling; a catalog with missing `tile_height` warns about the 512 px fallback and skips the decor.
- [ ] `init-catalog --art` drew `tile_height` from a synthetic/real user ART without committing any ART/GRP into the repo.
- [ ] Tall `TREE1` tiles, `DOORTILE1` 152, and door/theme textures look right in the tile selector; record any mismatches rather than guessing replacements in code.

## Milestone 9: config file, batch generation, docs

Milestone 9 changes no map bytes; the existing goldens and M8 playtest maps
above still apply. These checks exercise the new CLI/config/batch paths and
the documentation. All commands run from the repo root and write only into
git-ignored `out/`.

### Config file and batch maps

```sh
mkdir -p out/m9
cat > out/m9/dungeon.toml <<'EOF'
seed = 1
rooms = 10
difficulty = 3
catalog = "../../catalogs"
theme = "fixture"
keys = true
secrets = 1
out = "maps/config_dungeon.map"
EOF
cargo run -p cli -- generate --config out/m9/dungeon.toml
cargo run -p cli -- generate --config out/m9/dungeon.toml --difficulty 5 --out out/m9/maps/config_hard.map
cargo run -p cli -- generate --seed 7 --rooms 6 --count 3 --out out/m9/batch
```

Expected files: `out/m9/maps/config_dungeon.map` (out path resolved relative
to the config file), `out/m9/maps/config_hard.map` (CLI overrides config), and
`out/m9/batch/map-0001-seed-7.map`, `map-0002-seed-8.map`,
`map-0003-seed-9.map`. The shipped catalog warns about `reviewed = false` as
before.

Checklist:

- [ ] `config_dungeon.map` loads in EDuke32 and Mapster32, has a key, a locked
      door, and one secret sector, and `config_hard.map` differs only as
      expected from difficulty 5 (more/tougher enemies, scarcer pickups).
- [ ] Each of the three batch maps loads and plays from start to exit; the
      files are reproducible byte-for-byte with the same command.
- [ ] Re-running with `--count 1 --out out/m9/single.map` writes that exact
      filename (not a directory).
- [ ] `generate --help`, `generate-room --help`, `generate-two-rooms --help`,
      and `init-catalog --help` describe every option, default, range, and
      interaction shown in `docs/cli.md`.
- [ ] `docs/cli.md`, `docs/catalog-schema.md`, and README statements match the
      behavior you observe (especially config path resolution, precedence,
      boolean config handling, batch filenames, and harvest field values).
- [ ] Harvest worked-example commands in `docs/cli.md` produce the summarized
      outputs using only generator-made maps and synthetic CON/ART inputs; no
      real game map, ART, or GRP file is added to the repo.
- [ ] The config/batch error paths are readable and use exit codes 1/2 as
      documented (unknown config key, out-of-range config value, `--count 0`,
      `--out` regular file with `--count > 1`, catalog flag without
      `--catalog`).
