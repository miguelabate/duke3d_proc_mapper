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

## 2026-11-27 — Clockwise test follows Mapster32's `clockdir`

**Decision.** The validator's winding check is a port of `clockdir`, widened to `i64` for the cross product. Shoelace signed area is a helper and a test cross-check, not the pass/fail test.

**Reason.** Mapster32 decides the outer loop with `clockdir` (`CLOCKDIR_CW` = outer). The engine's multiply is `int32_t` and can wrap near the editor extent. The room is at ±4096, where the widened form matches. v1 geometry is convex and axis-aligned, which is where shoelace and `clockdir` agree.
