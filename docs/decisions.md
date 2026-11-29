# Decisions

## 2026-11-27 — Stored z uses the editor/Duke pixel scale (`<< 8`), not Ken's shift of 4

**Decision.** One editor "pixel" of height is 256 stored z units. The milestone 1 room uses the editor's new-sector heights, `ceilingz = -(32<<8)` and `floorz = +(32<<8)`, and a start z of `floorz - (40<<8)`.

**Reason.** SPEC.md and Ken's `buildinf.txt` say z is shifted up 4 (multiplied by 16). The code that actually loads a map and moves Duke does not. Mapster32 creates sectors at `<< 8` and prints pixel height as `(floorz-ceilingz)>>8`. Duke's standing offset is `floorzoffset = 40<<8` (`premap.cpp`). A room built at `× 16` would be shorter than the player and would fail the crush checks. Sources and the conflict are in `docs/verify.md`.

## 2026-11-27 — Serialize field by field, little-endian

**Decision.** The writer appends each field with `to_le_bytes`. It does not transmute a `#[repr(C)]` struct.

**Reason.** SPEC.md and AGENTS.md require manual little-endian serialization and tests that the on-disk sizes are 40 / 32 / 44. A host struct could pick up padding or native endianness. Offsets were checked with `offsetof` against `buildtypes.h` and locked by unit tests.

## 2026-11-27 — The writer does not run the gameplay validator

**Decision.** `Map::write_bytes` checks the version and the classic counts, then writes the fields it was given. `single_room` runs the milestone 1 validator and returns the map only if that passes. The CLI writes that result.

**Reason.** A reader/writer has to round-trip real maps, including ones our incremental validator does not yet understand. The spec's "returned only if it passes" rule applies to generation, not to parsing. Fixture tests compare bytes; they do not require every official map to pass milestone 1 checks.

## 2026-11-27 — Reader keeps raw angles and ignores a trailing suffix

**Decision.** The loaded angle is stored as the `i16` in the file, not masked with 2047. Bytes after the sprite array are dropped.

**Reason.** `enginePrepareLoadBoard` masks the angle for the running game, but `saveboard` writes the value it has. Masking on read would change a file whose angle was outside 0..2048 and break byte-identical round-trip. The engine already warns about and then drops a trailing suffix. Generated maps still use a canonical angle, and the validator rejects any other.

## 2026-11-27 — No `APLAYER` sprite in the room

**Decision.** Player 1's start is only the map header (x, y, z, angle, sector 0). The sprite array is empty.

**Reason.** `premap.cpp` loads the header into player 0, and `G_ResetAllPlayers` inserts the in-game `APLAYER` at that position when the sector index is valid. An `APLAYER` sprite in the file is a multiplayer start, which is a v1 non-goal. Verified in `docs/verify.md`.

## 2026-11-27 — One named tile, `BRICK` (626), on every surface

**Decision.** Wall, floor, and ceiling picnum are `BRICK` from `names.h` line 207. `overpicnum` is 0 because the walls are not masked.

**Reason.** Milestones 1–4 may hardcode only a verified fixture. `FLOORSLIME`, `FLOORPLASMA`, and `HURTRAIL` are named but damage the player. `W_TECHWALL*` tiles break or animate. `BRICK` had no such handler in the Duke sources searched. Tile 0 is a real ART tile; it is not used as a texture we still mean to pick. `overpicnum` 0 is the editor's memset default for a masked texture the engine will not draw (cstat bit 4 is clear). Appearance of tile 626 still needs a human.

## 2026-11-27 — Room is the editor's default height, 8 tiles wide, centered on the origin

**Decision.** The square runs from -4096 to 4096 on x and y (8 tiles of 1024). Ceiling and floor are the editor's new-sector defaults. Wall `yrepeat` is 8 and `xrepeat` is 64, from `fixrepeats`.

**Reason.** Those numbers come from the editor and from Duke's standing offset, not from a guessed "typical Duke room". Eight tiles makes the repeat formula land on 64 and leaves the player (clipdist far below 1024) space to turn. The room is only 64 pixels tall, so a jump may hit the ceiling; standing clearance was checked against Duke's 18-pixel crush threshold and is recorded in `docs/verify.md`. Whether it feels right in play is a human check.

## 2026-11-28 — Two 8-tile rooms, a 4-tile corridor, a 2-tile doorway

**Decision.** The milestone 2 map is two 8-tile squares. A 4-tile corridor joins them. The doorway is 2 tiles wide and centered, so each joined wall splits into 3 + 2 + 3 tiles. Coordinates start at the origin and run +X. The header start is the center of the first room, angle 0 (facing the corridor). No seed, no RNG.

**Reason.** Eight tiles is the verified milestone 1 room, so full-wall repeats stay 64. The doorway has to sit strictly inside the wall or the split would drop a piece, which is not the three-segment doorway in SPEC.md section 4. Four tiles of corridor is the spacing between the rooms: their interiors do not overlap, and they meet only on the portal segments. Two tiles is 2048 Build units, wider than Duke's `clipdist` of 164 on both sides (`premap.cpp` `P_ResetExtents`), so the opening is not a slit the player cannot enter. Sources are in `docs/verify.md`.

## 2026-11-28 — An opening has `cstat` 0

**Decision.** Portal walls store `cstat` 0. Solid walls keep the milestone 1 bits (`CSTAT_WALL_BLOCK` and `CSTAT_WALL_BLOCK_HITSCAN`). `overpicnum` stays 0. The mask bit is clear.

**Reason.** `clipmove` treats a red wall as solid when bit 0 is set (`clip.cpp`). Bit 6 is the hitscan mask (`CLIPMASK1`). Bit 4 would draw `overpicnum` as a see-through mask, which is the "see-through wall" this milestone must not emit. `cstat` 0 is the editor's memset default for a new wall. Mapster32 paints a non-blocking two-sided wall with `editorcolors[4]`, and `vgapal16[4]` is red; a blocking two-sided wall uses `editorcolors[5]` (magenta). Both sides of each pair use the same `cstat`, so the mismatch color (`editorcolors[2]`) is not used. The human checklist asks for red walls only at the portals.

## 2026-11-28 — Adjacent sectors share the editor default height

**Decision.** All three sectors use `ceilingz = -(32<<8)` and `floorz = +(32<<8)`. The step across a portal is 0. The validator does not yet enforce a numeric step limit.

**Reason.** The verified walk-up is `autostep` (`20<<8` standing, `4<<8` crouching). A step of 0 is inside that. Jump height is not a single constant in the player code consulted (it is a run of `sintable` impulses). Milestone 8 owns height variation. Enabling a numeric ceiling now would freeze a number we might have to revise, and an enabled check must not be weakened. Equal heights satisfy SPEC.md section 4 without guessing a jump limit.

## 2026-11-28 — Every sector must be reachable from the start sector

**Decision.** The validator, after the milestone 1 checks, walks `nextsector` from the header start and rejects a map that leaves any sector unvisited. Key-before-lock is not added. The winding oracle stays Mapster32's `clockdir`; the two-room tests also require positive shoelace area.

**Reason.** This milestone's map has no exit, so SPEC.md section 8 item 3 ("start reaches the exit") is still milestone 4. The prompt requires both rooms reachable from the start. The corridor is a sector, so the check is "every sector on the portal graph". That matches the later spanning-tree rule that every room is reachable, and it does not add lock logic. Shoelace stays a cross-check, as decided on 2026-11-27: `clockdir` is what the editor uses, and on these convex loops the two agree.

## 2026-11-28 — BSP room placement, not a grid packer

**Decision.** Milestone 3 places rooms with a BSP, not a grid packer. This is Mike's choice. The generator splits one square recursively, keeps a split only when both children can hold the room counts assigned to them, and places one axis-aligned rectangle in each leaf. Leaves are inset by 2 tiles (the corridor width) so rooms do not touch. Corridors are their own sectors. A spanning tree is built first, by connecting one room from each side of every split. `--loops` then adds that many extra connections. If fewer than requested can be routed without overlapping sectors, generation fails instead of quietly adding fewer.

**Reason.** SPEC.md section 2 lists grid or BSP as alternatives. The milestone 3 prompt requires BSP and asks that this choice be recorded as Mike's. A capacity check on each split (`floor(w / min) * floor(h / min)`) is what makes "exactly N rooms" succeed whenever the root square can hold them, instead of hoping a random split sequence does not get stuck. The 2-tile inset is the spacing margin from SPEC.md section 4 and is wide enough for the gutter a jog corridor uses. Facing rooms (projections overlap) are therefore at least 4 tiles apart. Diagonal rooms can be closer; they still do not overlap or share an edge.

## 2026-11-28 — `--loops` is a count of extra connections, not a fraction

**Decision.** `--loops` is a non-negative integer: the number of room-to-room connections added after the spanning tree. `0` is the tree alone. `2` means exactly two extra connections. A decimal such as `0.5` is a usage error, not a silent truncation. The default is 0.

**Reason.** SPEC.md section 6 lists `--loops` as a 0.0–1.0 fraction. The milestone 3 prompt gives `--loops 2` as the invocation and says to pick one interpretation and record it, rather than guess. A count is what "loop count behaves as specified" can assert: a successful map has `rooms - 1 + loops` connections. A fraction would need a rounding rule the spec does not give. Failing when the geometry cannot hold that many extras keeps the count honest; the property tests already accept a clean error.

## 2026-11-28 — Layout defaults that the spec does not pin down

**Decision.** `--room-size` defaults to 6-10 tiles. A room side below 4 is rejected. Corridor and doorway width stay 2 tiles. Every sector uses the editor default height (`±(32<<8)`). The map starts at the origin and grows toward +X/+Y. A layout whose root square would pass ±65536 Build units is rejected. `--difficulty` is parsed (1-5) and ignored. The start room is the leaf with the smallest partition y, then x (top-left in screen space). The header start is that room's center, angle 0, sector 0. There is no retry with a derived seed.

**Reason.** The documented `generate` command does not pass `--room-size`, so a default is required. 6-10 is the milestone 1/2 room (8 tiles) with a little variation, and 4 is the smallest side that can hold a 2-tile door with a 1-tile shoulder on each side (`split_axis_aligned_wall` rejects a portal that touches an end). The 2-tile width is the milestone 2 doorway, already checked against `clipdist` 164. Equal heights continue the 2026-11-28 decision; milestone 8 owns steps. ±65536 is SPEC.md section 3's coordinate note and the minimum `editorgridextent` (`docs/verify.md`); `BXY_MAX` is larger, and we do not use that extra range. Difficulty cannot affect geometry until enemies exist, but the documented command passes it, so rejecting it would break that command. The top-left start is a stable Rogue-like corner and does not need an extra RNG draw. SPEC.md section 8's retry rule is not assigned to this milestone; a failed layout is a clean error instead.

## 2026-11-28 — The exit is a pal-0 nuke button in the farthest room

**Decision.** The level exit is one `NUKEBUTTON` sprite (picnum 142). `pal` is 0, `lotag` is -1, `cstat` is 80 (wall-aligned and one-sided), `statnum` is 0, and x/y repeat are 24. It sits 8 editor pixels above the floor, 128 Build units in front of a solid wall, facing into the room. (The 128-unit inset was replaced on 2026-11-29; see below.) The room is the one farthest from the start on the room graph (corridors are not nodes). A distance tie takes the smaller room index. The wall is that room's solid segment whose midpoint is farthest from the start position. A distance tie prefers the wall most in front of the start facing (+X), then the smaller wall index. There is still no retry with a derived seed. Sector lotag 65535 is not used.

**Reason.** The shipping maps end a normal level with this sprite, not with a sector lotag. `neartag` (tagsearch 1) only sees a non-zero lotag, and `pal` 0 is what makes `P_DoFist` call `P_EndLevel` instead of warping to a secret level. `-1` and `cstat` 80 are the common values on those buttons; sources are in `docs/verify.md`. The room graph, not the portal graph, is the distance: a jogged corridor would otherwise outrank a room, and the exit does not belong in a corridor. The smaller-index tie and the facing tie are fixed orderings, so the same seed cannot pick a different wall. yrepeat 16, the most common shipping size, does not cover the standing use-ray in an editor-default 64-pixel room; 24 does, and shipping maps do use 24. SPEC.md section 4 says a sprite's z sits on the floor. A wall switch cannot: the official buttons are 8 pixels up, and a floor-level button in our short rooms is below every `neartag` ray. The validator allows z on the floor for a later floor sprite, and separately requires the exit to be 8 pixels up, so that check does not have to be weakened. SPEC.md section 8's retry rule is still not assigned a number. Exit placement does not fail on its own once a layout exists (every room has a solid shoulder), so a derived-seed retry would not change the outcome. A failed layout stays a clean error, as in the 2026-11-28 milestone 3 decision.

## 2026-11-28 — Goldens grew by one sprite

**Decision.** `tests/golden/single_room.map`, `two_rooms.map`, `generate_seed1_rooms10.map`, and `generate_seed1_rooms10_loops2.map` were regenerated. Each now ends with one 44-byte sprite. The geometry of the hand-built maps did not change.

**Reason.** Milestone 4's validator refuses a map with no usable exit. The hand-built commands have to keep passing it. The bytes differ only by that sprite (and the sprite count).

## 2026-11-29 — The exit button sits 1 unit in front of the wall

**Decision.** `EXIT_WALL_INSET` is 1 Build unit, not 128. The sprite is still at the solid-wall midpoint, moved one unit along the inward normal. It is not placed on the wall segment (distance 0). yrepeat 24 and the 8-pixel height are unchanged. The validator's "not on a wall" check is unchanged. The goldens were regenerated: only the exit sprite's x or y moved by 127 units.

**Reason.** Mike playtested `m4_seed1.map` and the button floated in front of the wall (128 units is an eighth of a 1024-unit tile). Shipping maps put pal-0 nuke buttons at distance 0 or 1 from the wall. Mapster32's `correct_ornamented_sprite` (`build.cpp`) places a wall-aligned ornament at the hitscan point, then if `inside()` is not 1, nudges it one unit inward (`x -= ksgn(dy)`, `y += ksgn(dx)`). `inside()` only treats a wall *vertex* as exactly-on-wall; a midpoint on a horizontal edge of a rectangular sector is not inside, so that nudge is required there. Distance 0 would sit on the segment: the validator rejects that, and the sprite can z-fight with the wall. 1 unit matches the editor nudge, stays in the sector, and is visually flush. `P_FindWall` still hits the wall behind the button because the sprite does not set `CSTAT_SPRITE_BLOCK`. `neartag`'s range is 1280 and Duke's `clipdist` is 164, so Open still works. The 8-pixel z and yrepeat 24 are about the standing use-ray in a 64-pixel room, not the xy inset, so they stay. This replaces the 128-unit inset in the 2026-11-28 exit decision.

## 2026-11-27 — Clockwise test follows Mapster32's `clockdir`

**Decision.** The validator's winding check is a port of `clockdir`, widened to `i64` for the cross product. Shoelace signed area is a helper and a test cross-check, not the pass/fail test.

**Reason.** Mapster32 decides the outer loop with `clockdir` (`CLOCKDIR_CW` = outer). The engine's multiply is `int32_t` and can wrap near the editor extent. The room is at ±4096, where the widened form matches. v1 geometry is convex and axis-aligned, which is where shoelace and `clockdir` agree.
