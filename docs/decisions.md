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

## 2026-11-29 — Catalogs load from text the CLI already read, and do not change map bytes

**Decision.** Milestone 5 adds a catalog loader in the library and optional flags on `generate`. The library never opens a catalog path. The CLI reads the TOML (and `--names-h` or `names.resolved.toml`) and passes the text in. `--catalog` is opt-in. If it is omitted, generation uses the verified fixture and does not read `catalogs/`. A loaded catalog is validated in strict mode and then ignored for geometry: wall, floor, and ceiling picnums stay `BRICK` (626), and the exit stays the nuke button. Enemies, pickups, and decor are not placed.

**Reason.** SPEC.md section 6 lists `--catalog` with default `catalogs/`, and section 14 says catalogs take over from milestone 5. The milestone 5 prompt is more specific: the fixture stays the default when no catalog is given, so existing goldens stay byte-identical, and themes in generated geometry are milestone 8. Applying catalog tiles even behind `--catalog` would start that work and would make "the catalog was validated" and "the map changed" the same event. Validation is the milestone 5 result. The conflict with the spec's default directory is this decision, not a silent guess about tile numbers.

## 2026-11-29 — Draft warnings versus strict errors

**Decision.** `catalog::load` has draft and strict modes. Unknown fields, bad types, unknown names, and out-of-range values (weight <= 0, tier or difficulty outside 1..=5, clearance < 0, shade outside an `i8`, picnum outside `0..MAXTILES`) are always errors. Completeness and placeholders (every theme has real wall, floor, ceiling, and door tiles; tiers 1–3 cover every difficulty; every pickup kind has an entry; `placeholder = true` or a missing/empty tile list) are warnings in draft mode and errors in strict mode. `generate` uses strict mode. `--shareware` drops anything that is not `shareware = true` and then requires those same rules to still hold; a gap after the filter is always an error, in both modes, because SPEC.md section 14.5 says the filter must fail with a clear message.

All semantic problems found in one load are returned together. A TOML type error or unknown field stops that one file at the first bad value (serde); the other files are still parsed, and their problems are included. A file that does not parse is not also blamed for every missing tier. `picnum = 0` is accepted: tile 0 is a real ART tile. A tile entry that omits `picnum` and is not `placeholder = true` is an error, not a silent draft. An omitted tile weight defaults to 1. `unique_per_map` and `scarcity_with_difficulty` default to false so the shape in SPEC.md section 14.4 loads. `door_tile` has no weight; a `weight` key there is an unknown field.

**Reason.** SPEC.md section 14.5 requires both modes so `init-catalog` drafts can load later, and it requires every problem at once. The defaults that the field tables do not mark optional are the ones the illustrative example omits. Shade is an `i8` in the sector struct (`docs/verify.md`), so a range that cannot be stored is an out-of-range value, not a draft gap.

## 2026-11-29 — Name tables, reviewed entries, and room budgets

**Decision.** Sprite names resolve through `--names-h` if it is passed, otherwise `<catalog>/names.resolved.toml`, otherwise they fail. `--names-h` wins and the resolved file is not also read. The pinned `names.h` format is `#define NAME <decimal>`, blank lines, `//` comments, and a `/* */` block comment. Hex and expressions are rejected. A trailing `//` on a define is accepted. `names.resolved.toml` is `[[name]]` entries with `name`, `picnum`, and optional `source`, sorted by name when we write one by hand.

`--theme`, `--shareware`, `--strict-catalog`, and `--names-h` require `--catalog`. Without a theme, no default theme is selected. "Used" for `--strict-catalog` means entries that survive the shareware filter; if `--theme` is set, only that theme, plus decor whose `group` is in that theme's `decor_groups`. Enemies and pickups are not filtered by theme until placement exists. The default is one summary warning, not one warning per entry. `decor_groups` are not cross-checked against `decor.toml` in this milestone. Duplicate theme names and duplicate room-type rows are errors. Duplicate sprite names are allowed.

`rooms.toml` is optional. Missing types keep built-in budgets (a start room has no enemies). Those numbers are generator policy for milestone 7, not engine constants, and `generate` does not read them yet. A `rooms.toml` row replaces the built-in row for that type.

The shipped catalog marks every entry `reviewed = false` and `shareware = "unknown"`. Tiers, weights, clearance, and room types are drafts. Clearance is a spacing hint in Build x/y units, not Duke's `clipdist`. `STEROIDS` is `kind = "powerup"` because the schema has no inventory kind and Mapster32 lists it under Inventory. `ACCESSCARD` with `key_color = "blue"` is the pal-0 card; the palette is not written into a map yet.

**Reason.** SPEC.md section 14.2 names those two name sources and leaves the resolved-file shape to us. Section 14.5 does not require a decor-group cross-check, and inventing one would reject drafts `init-catalog` can legally emit. The shipped catalog has to be strict-valid so `generate --catalog catalogs/` succeeds, and it has to stay `reviewed = false` because no human has checked appearance, tiers, or shareware. `--shareware` on that catalog therefore fails, which is the specified filter behavior.

## 2026-11-30 — `init-catalog` classifies in a fixed order and does not guess

**Decision.** A name from `names.h` is an enemy only when a CON `useractor` type sets the badguy bits (type 1, 2, 5, or 6). A classic `actor` is not an enemy. Patterns then classify pickups and decor, first match in file order. Anything left goes to `unclassified.toml`. A CON enemy wins over a pattern, so a name is never written to two categories. `eventloadactor` is skipped: `gamedef.cpp` does not set `SFLAG_BADGUY` for it. The first actor block for a tile wins; a later block is a warning. CON `include` is not followed.

**Reason.** SPEC.md section 14.6 says CON is the primary signal for enemies and that patterns classify pickups and decor, and that anything unclassified must not be guessed into a category. The badguy bits are the only enemy flag the parser sets (`gamedef.cpp` around line 3263). Original `GAME.CON` is not in this checkout, so treating every `actor` as an enemy would mis-file item actors. Recorded with the sources in `docs/verify.md`.

## 2026-11-30 — Pattern table, CON keywords, and the extra `--patterns` flag

**Decision.** Patterns live in `data/name-patterns.toml` (`contains` / `prefix` / `suffix` / `exact`, plus `exclude`). The CLI searches upward from the working directory for that file. `--patterns` overrides the search. It is not in the SPEC.md 14.6 flag list; the table has to be editable data, and a test or a copied tree must be able to point at a different file. CON keywords live in `data/con-keywords.txt` and are compiled in with `include_str!`. They are engine syntax, not a user tuning file, so the library does not open that path at runtime.

**Reason.** AGENTS.md rule 5a says the pattern table is data, not a match list in Rust. A runtime file is what "easy to edit" means. Keywords are a verified copy of `vm_keywords[]`; users do not tune them. The engine's `hash_find` is case-sensitive on the lowercase spellings. This tool accepts any ASCII case so a draft is not dropped for capitalization. That difference is intentional and recorded here.

## 2026-11-30 — Draft field defaults, and what harvest will not invent

**Decision.** Unknown strength is tier 2. Known strength uses buckets 1–40, 41–80, 81–150, 151–400, and 401+ for tiers 1–5. `min_difficulty` is 1 for tiers 1–2 and equal to the tier otherwise. Tier 5 gets `max_per_map = 1`. Enemy clearance is 512 Build units; blocking decor is 512, other decor is 256. Those are spacing hints, not `clipdist`. Enemy rooms are `monster_den` and `trap`. Pickup scarcity, uniqueness, and room types follow the kind (keys and weapons are unique; ammo, health, and armor get scarcer with difficulty). Decor placement is `scatter` unless the pattern says otherwise. Blocking is true only when the pattern says the spawn path sets `cstat` 257. Weight is 1, or the sprite count from harvested maps. `shareware` stays `"unknown"` unless a shareware map contained the picnum. It is never set to false for absence.

A harvested map produces one theme named after the file stem, textures weighted by use. `overpicnum` 0 is not counted (editor default for an unused mask). A non-zero `overpicnum` counts as a wall texture. The door tile stays a placeholder: door lotags are milestone 8 and are not guessed. An empty surface list becomes a placeholder rather than an empty list. `--shareware-maps` is harvested the same way and also sets `shareware = true` on the theme and on seen picnums. A path in both lists is one theme, shareware true. Directories contribute `*.map` in that directory only, sorted by name. Two maps with the same stem are an error.

The skeleton theme uses shade `[-4, 8]` and `decor_groups = ["fixture"]`. If a harvested map uses the `--theme-name` label, that theme replaces the skeleton. `rooms.toml` is not written. `names.resolved.toml` is written so `generate --catalog` can resolve names without `--names-h`.

**Reason.** SPEC.md 14.6 asks for conservative defaults plus a simple health rule, and for harvest to weight real assets. The buckets and the clearance numbers are generator policy. GAME.CON is not in the checkout, so they are not copied from actor health. The door placeholder is the same rule as the skeleton: do not invent a tile. Shareware absence is the spec's rule, not a guess that the asset is missing.

## 2026-11-30 — `--merge` appends; `--force` replaces; both means merge

**Decision.** With neither flag, an existing output file is an error and nothing is written. `--force` replaces the six output files. `--merge` keeps every existing row as original text and appends names that are not already in any of the sprite files (or, for themes, a theme name that is not already present). A `reviewed = true` row is therefore untouched, and so is an unreviewed row. A name left in `unclassified.toml` is not promoted on a later merge; delete that row and re-run, or use `--force`. `--merge` together with `--force` follows merge, so reviewed rows are not destroyed. On merge, `names.resolved.toml` is rebuilt from the `names.h` of this run, plus names from the old resolved file that this `names.h` does not define, so a kept row can still resolve. `--dry-run` prints the texts and the summary and does not create the directory. The overwrite check still applies.

**Reason.** SPEC.md says do not overwrite without `--force`, and `--merge` never modifies `reviewed = true`. "Add only new names" is read as append, not as a refresh of unreviewed rows. Preserving the original bytes is the only way "untouched" is true. Merge winning over force is the conservative reading when both flags are set: the user asked not to touch reviewed entries.

## 2026-11-27 — Clockwise test follows Mapster32's `clockdir`

**Decision.** The validator's winding check is a port of `clockdir`, widened to `i64` for the cross product. Shoelace signed area is a helper and a test cross-check, not the pass/fail test.

**Reason.** Mapster32 decides the outer loop with `clockdir` (`CLOCKDIR_CW` = outer). The engine's multiply is `int32_t` and can wrap near the editor extent. The room is at ±4096, where the widened form matches. v1 geometry is convex and axis-aligned, which is where shoelace and `clockdir` agree.

## 2026-12-01 — `vendor-ref/` is a pinned, git-ignored clone, refreshed by a script

**Decision.** `scripts/init-vendor-ref.sh` clones `https://voidpoint.io/terminx/eduke32.git` into `vendor-ref/eduke32` and checks out `0baaeaab4d4169e6842a45002298b4458aff49a0` detached. The URL, commit, and destination are variables (`EDUKE32_URL`, `EDUKE32_COMMIT`, `VENDOR_DIR`) at the top of the script. It tries `git fetch --depth=1 origin <sha>` first and falls back to a full `git fetch` when the server refuses a fetch by object id. `vendor-ref/` stays git-ignored and is not a submodule.

Re-running at the pin prints that and exits without touching anything. A checkout at another commit is fetched and switched when the work tree has no changes to tracked files. "Dirty" means modified or staged tracked files; untracked files alone do not block the switch, because git itself aborts a checkout that would overwrite one. Without `--force`, a dirty work tree or a destination that is not a git checkout is an error and nothing is deleted. With `--force`, tracked changes are discarded, conflicting untracked files may be overwritten (git's `checkout --force`), and a non-checkout destination is removed after the script prints that it is doing so.

**Reason.** The pin is what every line number in `docs/verify.md` refers to, so a floating branch clone is not a reference. A full clone is large and unnecessary when the server can serve one commit; the automatic fallback keeps the script working on a server that cannot. Untracked files in that tree are a local build or a log, not edits to the reference, so refusing on them would make the script unusable after the first build. Deleting anything the script did not create would risk user work, hence the explicit `--force` and the printed warning. No submodule because the tree is a read-only third-party checkout that must never be committed (AGENTS.md). The env-var names match the values a test needs to redirect: URL, commit, destination.

## 2026-12-21 — Milestone 7 keeps `--catalog` opt-in and leaves no-catalog goldens untouched

**Decision.** `generate` without `--catalog` still uses the verified fixture layout and places no catalog sprites; `tests/golden/*.map` are unchanged. `--difficulty` alone is accepted on that path (the documented command still writes the same bytes) but has no map effect. `--enemies`, `--items`, and `--decor` without `--catalog` are a usage error before a seed is drawn, like the milestone 5 catalog flags. With `--catalog`, the loaded catalog now drives population: enemies, pickups, and decor are placed. Textures are still not applied until milestone 8. The CLI catalog test that expected the fixture golden now expects a populated map; no golden file changed.

**Reason.** SPEC.md lists `catalogs/` as the default directory, but the milestone 5 prompt/decision kept the fixture as the default so existing goldens stay byte-identical. This milestone's prompt repeats that rule. Population is a catalog-driven feature, so connecting it only when a catalog is supplied preserves the no-catalog contract while making `--catalog` meaningful. Rejecting density flags without a catalog avoids silently ignoring a user's population request; `--difficulty` alone is still accepted because it predates population and is in the documented command.

## 2026-12-21 — Default difficulty, densities, and the difficulty curve

**Decision.** Default `--difficulty` is 3. Enemy density implied by difficulty is `0.30 + 0.175 * (difficulty - 1)` (`0.30, 0.475, 0.65, 0.825, 1.0`); `--enemies` replaces that number. Default `--items` and `--decor` densities are `0.65`; `0.0` suppresses the category and `1.0` uses the top of the room budget. A room budget `[min, max]` scales to `round(min + (max - min) * density)` unless density is 0, which always yields 0 even when `min > 0`. `rooms.toml` overrides still replace the built-in row for that room type.

Enemy tier selection uses a target tier `1 + 4 * (0.70 * distance/max_distance + 0.30 * (difficulty-1)/4)` and weighs each eligible enemy by `weight / (1 + (tier - target)^2)`. Eligible enemies must have `min_difficulty <= difficulty`, include the room type, and not exceed `max_per_map`. `--difficulty 1..5` therefore raises enemy budgets, raises the target tier everywhere, and changes which catalog entries pass `min_difficulty`.

**Reason.** SPEC.md says difficulty scales enemy count/tier and ammo/health scarcity, and that farther rooms get tougher enemies. The exact numbers are generator policy, not engine constants. Difficulty 3 is the middle of the 1–5 scale and matches the documented `--difficulty 3` command. A linear density from 0.30 to 1.00 gives count increases across the five levels without making difficulty 1 empty in every room. The target-tier curve gives room distance the larger share so the Rogue-style "farther is tougher" shape survives at every difficulty. The `max_per_map` check is per catalog entry, not per name, because duplicate names are allowed in the schema and each row carries its own cap.

## 2026-12-21 — Room types, budgets, and why keys and secrets wait

**Decision.** The start room is `start` and the exit room is `exit`; the start row has `enemy_budget = [0, 0]` by default, and all sprites are additionally kept clear of the start point. Other rooms draw from `monster_den` (weight 4), `treasure` (3), `trap` (2), and `empty` (3), in room index order using the seeded RNG. If a map has an interior room and the draw gave no `monster_den`, the first interior room is forced to `monster_den`. Corridors use `corridor`. `key_room` and `secret` are not assigned and `kind = "key"` pickups are skipped in milestone 7. A corridor's difficulty-curve distance is the smallest room-graph distance of the rooms it reaches through portal segments without crossing a room.

**Reason.** SPEC.md asks for room types and per-room tables; keys, locked doors, and secret sectors are milestone 8, so assigning a `key_room` with no key or a `secret` room with no secret sector would promise mechanics that do not exist yet. The weighted table gives a mix of combat, loot, traps, and empty rooms. Guaranteeing one monster den keeps the enemy table exercised even on unlucky seeds. Corridors are not room-graph nodes (the exit decision already made that distinction); borrowing the nearest endpoint room's distance lets corridor enemies follow the curve without inventing a separate graph.

## 2026-12-21 — Pickup scarcity and unique pickups

**Decision.** For each room, pickups are filtered to the room type, excluding `kind = "key"` and excluding a `unique_per_map` entry already used. Preferred kinds from the room budget get a 3x selection weight. Scarcity uses `factor = 1.0 - 0.15 * (difficulty - 1)` (`1.0` down to `0.40`). Let `W_s` and `W_n` be the weights of scarce and non-scarce candidates. If only scarce candidates exist, slots become `round(base_slots * factor)`. If only non-scarce exist, slots stay `base_slots`. If both exist, total slots become `round(base_slots * (W_n + factor * W_s) / (W_n + W_s))` and the scarce slot count is `round(total * factor * W_s / (W_n + factor * W_s))`, the rest non-scarce. Entry choice within each category is weighted by entry weight times the preferred-kind multiplier.

**Reason.** Reducing only selection weight does not make ammo/health rarer in a room whose only eligible pickups are scarce (for example a monster den with just ammo/health). Scaling slots as well makes scarcity visible in every room, while the separate category counts keep the expected direction deterministic. The formula is generator policy; SPEC.md only requires fewer scarce pickups at higher difficulty. `unique_per_map` is map-wide (a shared used list across rooms), and `key` exclusion is recorded above.

## 2026-12-21 — Placement clearances and decor placement modes

**Decision.** Every candidate point must be strictly inside the room/corridor rectangle (no zero-clearance point on a wall), at least the entry's `clearance` from every wall, at least `clearance + 512` Build units from every portal segment, at least `clearance + 512` from the player start, and at least `clearance + 512` from the exit button. Pickups use a fixed `PICKUP_CLEARANCE = 256` because the pickup schema has no clearance field. Two placed sprites must be at least `max(clearance_a + clearance_b, 256)` apart. Corridors and rooms share these rules.

Decor `placement` modes: `corner` tries the four inner corners inset by clearance; `wall` tries the inner wall lines at 1/4, 1/2, and 3/4 of each side; `center` tries the rectangle center and four points 1/8 of the span away; `scatter` tries 96 seeded random points inside the inner rectangle. Candidates are shuffled/selected with the seeded RNG; if no candidate is valid, that slot is skipped rather than failing the map. Enemies and pickups use `scatter`. If `--theme` selected a theme with a non-empty `decor_groups` list, decor outside those groups is ineligible; without `--theme` (or with an empty list), all decor groups are eligible.

**Reason.** SPEC.md section 7 asks for wall clearance, doorway clearance, minimum spacing, and the four placement modes, but does not fix distances. 512 Build units is half a tile and 256 is a quarter tile; with a 2-tile corridor these leave a passable centre line and keep blocking sprites and enemies out of the doorway approach. Requiring the full clearance sum for sprite spacing makes the catalog's "free radius" meaningful. Skipping an unplaceable slot matches the "stop placing cleanly" rule instead of failing validation. The theme group filter follows SPEC.md 14.3/14.4 (`decor_groups` suits a theme); milestone 5's "no theme selected by default" decision is preserved.

## 2026-12-21 — Sprite fields written to the map

**Decision.** All catalog sprites are written with `statnum = 0`, `z = sector floor z`, `ang = 1536`, `pal = 0`, `blend = 0`, `xoffset = yoffset = 0`, zero velocities, `hitag = 0`, and `extra = -1` (editor `insert_sprite_common` defaults; see `docs/verify.md`). Enemies write `xrepeat = yrepeat = 40`, `clipdist = 80`, `cstat = 257`, `shade = 0`, and `lotag = min_difficulty.min(4)`. Pickups write `xrepeat = yrepeat = 32`, `clipdist = 32`, `cstat = 0`, `shade = -17`, `lotag = 0`. Decor writes `xrepeat = yrepeat = 64`, `clipdist = 32`, `shade = 0`, `cstat = 257` when `blocking = true` and `0` otherwise.

**Reason.** These values are from `A_Spawn` and `insert_sprite_common` in `docs/verify.md`, not guesses. Enemies are stored with the same 257 bits `A_Spawn` ORs in so preview and runtime agree; pickups and non-blocking decor keep the map-file `cstat = 0` the engine sets for `spriteNum < 0`. Stock EDuke32 has four selectable skills (1..=4) and hides actors where `lotag > ud.player_skill`, so `min_difficulty` 1..=4 is written directly and 5 is capped at 4 so a difficulty-5 map's toughest enemy still appears at the hardest stock skill. `z = floor_z` is allowed by the validator; `A_Fall` settles falling map sprites one editor pixel up at runtime, while TREE1 does not call `A_Fall`.

## 2026-12-21 — Sprite budget and validator spacing check

**Decision.** Population stops adding sprites before reaching `MAX_SPRITES = 4096`; the exit already occupies one slot. No separate per-level actor cap was found in the EDuke32 source consulted (`docs/verify.md`); `MAXSTATUS 1024` bounds `statnum`, not the number of map sprites. The validator gains a minimum sprite-spacing check at `MIN_SPRITE_SPACING = 256` Build units, using the same constant as the placement module; milestone 1–6 maps have at most one sprite and still pass. The existing sprite checks (valid picnum/statnum/sectnum, inside its sector, not on a wall, z in vertical span) are kept unchanged.

**Reason.** SPEC.md section 7 requires respecting the sprite limit and per-level budgets; stopping cleanly at the classic cap avoids overflowing the writer or failing validation. The spacing check makes the new placement rule enforceable by the validator without weakening an existing check. `MAXSTATUS` is a status-list index range in `build.h`, and `max_actors_killed` in the Duke source is a kill counter rather than a spawn limit, so no invented numeric actor cap was added.

## 2026-12-21 — Milestone 8 raises the default height to 128 px and varies heights

**Decision.** The hand-built single room and two-room maps now use a 128-editor-pixel floor-to-ceiling height (`ceiling_z = -64<<8`, `floor_z = +64<<8`; start z = floor - 40 px = `+24<<8`). Seeded layouts keep the start room at 128 px and base floor `+64<<8`, choose other room clearances from `{96,112,128,144}` px and floor offsets from `{-8,-4,0,4,8}` px, and give each corridor the midpoint of its endpoint room floors with clearance `{88,96,104,112}` px. Every walkable sector therefore has at least `80<<8` clearance, and adjacent floor steps are at most 8 px (policy cap `MAX_FLOOR_STEP_PIXELS = 16`, inside Duke's verified `autostep = 20<<8`).

**Reason.** Milestones 1–7 used Mapster32's new-sector default 64 px, which was cramped above Duke's `PHEIGHT = 38<<8` and clipped tall props such as `TREE1`. SPEC.md section 11.8 raises the default to `128<<8` and sets `80<<8` as the minimum walkable clearance. The conservative 16 px step cap (actual max 8 px) leaves margin under `autostep`; the jump code has no single constant (`player.cpp` 5572), so no jump height is used.

**Golden regeneration.** `tests/golden/single_room.map` and `two_rooms.map` changed because their heights/start z changed. `generate_seed1_rooms10*.map` changed intentionally for the height variation, the per-sector visibility draw, and the door sectors added in this milestone. They were regenerated deliberately; see below.

## 2026-12-21 — Decor `tile_height`, ART v1 harvesting, vertical fit, validator context

**Decision.** `decor.toml` gains optional `tile_height` (ART pixels, validated `1..=i16::MAX`). `init-catalog --art` accepts directories (all `.ART` files sorted) or explicit ART files; file I/O is in `crates/cli`, while `mapgen::art::parse_art_v1` parses the header/manifest purely. Later ART inputs override duplicate picnums, matching sequential engine ART loading. The header records `art=...` only when `--art` was supplied, so no-art `init-catalog` goldens stay unchanged. A decor row without `tile_height` warns during catalog loading and uses the conservative 64 px fallback through `Decor::effective_tile_height`.

Placement computes `rendered_height = tile_height * yrepeat * 4` stored z-units (`engine.cpp:12590`) with the editor `yrepeat = 64`, and requires `rendered_height + (4<<8) <= floor_z - ceiling_z`. Selection filters to fitting entries and draws by weight among them; if none fit the slot is skipped, and `yrepeat` is never rescaled. The validator gains `ValidationContext { tile_heights, key_picnums }`; `generate` builds `tile_heights` from the catalog's decor rows (using the same fallback) and checks that any sprite with a known height has rendered top (`z - height`, or `z - height/2` when `cstat & 128`) not above `sector.ceiling_z`. `validate(&map)` without context keeps the old checks.

**Reason.** The generator does not read the GRP at runtime; ART heights come from human-supplied files or review. Skipping tall decor preserves art proportions as SPEC.md section 7 requires. The 64 px fallback plus warning ensures a draft like the shipped `TREE1` row is flagged for review instead of silently treated as exact. The parser errors are readable and tests use synthetic ART bytes only; no game assets are committed.

## 2026-12-21 — Theme selection, textures, shade and visibility

**Decision.** When `--catalog` is supplied, the theme is `--theme <name>` if given, otherwise the catalog's first theme in file order (`Catalog::effective_theme`). Without `--catalog`, generation uses an internal synthetic fixture theme (`BRICK` 626 on wall/floor/ceiling/door, shade `[0,0]`), matching the verified fixture. Each sector makes five deterministic `ChaCha8Rng` draws: floor tile, ceiling tile, wall tile (weighted), shade from `shade_range`, and visibility from `0..=16`. The chosen wall tile applies to non-door walls of the sector; portal walls touching a door sector use `theme.door_tile`; shade applies to the sector's ceiling, floor, and walls. Visibility 0 uses engine global visibility; 1..=16 is a gentle ambience range.

**Reason.** SPEC.md sections 5, 6, 7 and 14.3 ask for per-theme textures and shade/visibility variation. Choosing the first theme when `--theme` is omitted makes `--catalog` alone meaningful while preserving explicit selection. The same draw count for every theme keeps fixture-equivalent catalogs from perturbing geometry. Door faces get the door tile because Build draws the front wall's `picnum` across a closed door section (`engine.cpp:4710-4715`); both sides are set so the door looks right from both rooms. Visibility is not a theme field, so a small bounded policy range is used rather than guessing a game constant.

## 2026-12-21 — Doors: ST_20 closed sectors carved at corridor ends

**Decision.** Every room connection whose room-facing corridor end is a full 2-tile side and has at least 2 tiles of passage length gets one door sector. A 1-tile slice is carved from that corridor end: the room wall keeps the old portal id to the door near wall, the remaining corridor gets a new portal id to the door far wall, and the door has two reciprocal full-side portals plus two solid side walls. The door sector stores lotag 20 (`ST_20_CEILING_DOOR`), `ceiling_z == floor_z` (closed), and floor equal to the adjacent room floor. Portal walls keep `cstat` 0; solid side walls block movement/hitscan. The first door candidate per connection is chosen deterministically (sorted by corridor index and side order); for a locked connection a start-side room candidate is preferred.

**Reason.** Verified in `game.h:546`, `premap.cpp:1332-1341`, `sector.cpp:859-891`, and `sector.cpp:199-217`: ST_20 is closed when ceiling equals floor and opens upward to the neighboring ceiling on use; no companion sprite is required for a basic door. Carving from an existing corridor guarantees no overlap with other sectors and keeps portal reciprocity. Closed doors are the one narrow structural exception allowed in the validator (`ceiling == floor` only for door lotag low byte 20); ordinary sectors still require ceiling above floor.

## 2026-12-21 — Keys and locked doors: ACTIVATORLOCKED + ACCESSSWITCH, validator BFS

**Decision.** `--keys` requires `--catalog`; it selects one pickup entry per distinct `key_color` present in `pickups.toml` (palette order blue 0, red 21, yellow 23). Locked door connections are chosen from room-graph bottlenecks: bridges separating start from exit first, then other bridges, then any door-able connection; each gets a unique tag starting at 256. For each locked door the map stores lotag 20 plus an `ACTIVATORLOCKED` sprite (picnum 4, lotag tag) in the door sector and an `ACCESSSWITCH` wall (picnum 130, pal = key palette, lotag tag) on the solid wall of the start-side approach sector nearest the door (avoiding the exit wall). Key pickups are placed first, in distinct rooms reachable from start without crossing any locked connection (excluding start/exit when possible; start is a last-resort fallback), and `pickup_sprite` writes the key palette from `key_color`. Random pickup rolls never place keys. If rooms cannot host keys/locks the generator returns a clean error.

`validate_with_context` gains key-before-lock validation: it discovers locked door sectors from ACTIVATORLOCKED sprites matched to ACCESSSWITCH walls/sprites, reads key sprites by catalog key picnums (default `ACCESSCARD` 60) and palette 0/21/23, then runs a progressive BFS from the start sector that may enter a locked door only after collecting a key of its color. It requires every key to be reached, the exit to remain reachable once keys are collected, every lock to have a key of its color, and every ACTIVATORLOCKED to be in a door with a matching switch.

**Reason.** The engine only checks keycards on ACCESSSWITCH (`sector.cpp:1315-1332`), `GET_ACCESS` maps pal 0/21/23 (`gameexec.cpp:1032-1039`), `ACTIVATORLOCKED` sets sector lotag bit 16384 at spawn (`game.cpp:2835-2841`), and `G_OperateActivators` toggles that bit when the matching switch is used (`sector.cpp:1117-1130`). Placing keys in the pre-lock start component makes every key reachable before its own lock; choosing gating bridges makes locks real progression bottlenecks where the layout provides them. The engine-mechanism picnums live in `fixture.rs` with `names.h` line references; visible theme textures still come from catalogs. Keys are independent of item density because a zero item budget with locked doors would otherwise fail validation.

## 2026-12-21 — Secret rooms are sectors with lotag 32767

**Decision.** `--secrets <n>` (default 0) tags `n` unused interior rooms (not start, exit, or key rooms) with sector lotag `32767`. The rooms are chosen by seeded shuffle of eligible rooms and receive `RoomType::Secret` budgets when a catalog populates them. If `n` exceeds the available interior rooms, generation fails with `TooManySecrets { requested, available }` and writes nothing. `--secrets` works with or without a catalog. No masked secret-door tile or companion sprite is generated.

**Reason.** `sector.cpp:3293-3297` grants secret credit on entering a sector with lotag 32767 and `premap.cpp:1357-1360` counts those sectors at load; Mapster32 labels 32767 "Secret Room". Searching this checkout found no separate secret-door entity/lotag, so inventing a masked-wall door convention would be a guess. Reachability is unchanged because secret rooms remain connected by their planned corridor/door.

## 2026-12-21 — Milestone 8 golden files and retained fixture expectations

**Decision.** The four `tests/golden/*.map` files were regenerated after the height change, height/visibility variation, and door sectors. Hand-built `single_room`/`two_rooms` still use the fixture `BRICK` tile and no doors or RNG. `generate` without `--catalog` still uses only `BRICK` (626), the nuke-button exit (142), and doors with the fixture door tile; it places no catalog sprites. The shipped `themes.toml` fixture theme has `BRICK` on every surface and shade `[0,0]`, so the existing geometry-equality test between plain and shipped-catalog generation still holds. Catalog warnings now include missing `tile_height` (shipped `TREE1`) and the CLI summary says theme textures/lighting are applied.

**Reason.** SPEC.md section 11.8 explicitly calls out the intentional golden change when raising room height; doors/visibility are part of the same milestone's no-catalog geometry path. Keeping the fixture as the no-catalog texture/door choice preserves the milestone 5 opt-in rule while making `--catalog` apply themes.

## 2026-12-22 — M8 playtest: default 256 px rooms, 192 px minimum, decor clipping root cause

**Decision.** After the M8 playtest, the default room floor-to-ceiling height is raised from `128 << 8` to `256 << 8` stored z-units (256 editor pixels): hand-built rooms are centered at `ceiling_z = -128<<8`, `floor_z = +128<<8`, start z `= floor - 40 px = +88<<8`. Seeded layouts use base floor `+128<<8`, room floor offsets in `{-8,-4,0,4,8}` px, room clearances from `{192,224,256,288,320}` px, and corridor clearances from `{192,224,256}` px with the same midpoint floors. Every walkable room/corridor is at least `192 << 8` stored z-units; closed `ST_20` door sectors still have `ceiling_z == floor_z`. Adjacent floor steps remain at most 8 px (16 px policy cap, inside Duke's verified 20 px `autostep`). This supersedes the PR #9 numbers (`128` default, `80` minimum) in SPEC.md section 11.8.

**Root cause of the `TREE1` ceiling clip (evidence in `docs/verify.md`).** `catalogs/decor.toml` had no `tile_height` for `TREE1`, so `effective_tile_height()` used the old 64 px fallback. The real tile in the local `TILES000.ART` is 118x127 pixels with `picanm.yofs = 1` (verified locally from `DUKE3D.GRP`, never committed). At the editor sprite `yrepeat = 64`, `spriteheightofsptr` makes the rendered height `127 * 64 * 4 = 32,512` stored units (127 editor pixels), and `setup_globals_sprite1` shifts the top up by `picanm.yofs * yrepeat * 4 = 256` stored units (1 pixel). The rendered top is therefore `floor - 128 px`. The 64 px fallback approved the tree in every sector, including PR #9 rooms with 96/112 px clearance and corridors with 88..112 px clearance, where the tree poked 16–40 px above the ceiling. In a 128 px room it also sat exactly flush with the ceiling, leaving none of the 4 px margin. Checked and ruled out as root causes: the `y` height/yrepeat math matched `spriteheightofsptr`; decor `cstat` is 257 (`cstat & 128 == 0`); placement used the same sector floor/ceiling written into the map; doors receive no catalog decor; floor variation is accounted for per sector. The per-tile y offset was a contributing factor, not the primary bug: the missing/underestimated height was.

**Decision on missing `tile_height`.** `DEFAULT_DECOR_TILE_HEIGHT` is now **512** px: the tallest `tilesiz[picnum].y` observed across `TILES000..019.ART` in the local Duke3D GRP is 512 (tile 78). With the largest generated clearance 320 px, an unknown-height decor entry cannot fit any generated sector (`512 + 4 > 320`) and is deterministically skipped, so it cannot clip. The catalog loader warning is kept. The shipped `TREE1` row now carries `tile_height = 127` from the verified local ART header (source recorded in `catalogs/decor.toml` and `docs/verify.md`); 127 + the 4 px margin fits every 192–320 px sector, and the 1 px `yofs` shift leaves at least 63 px headroom in the shortest room. The catalog schema still has no separate `yofs` field; the 4 px margin covers `TREE1`'s verified 1 px offset. If future non-Duke ART is taller than 512 px with omitted `tile_height`, the fallback could be underestimated, but generated sectors max out at 320 px so such an entry still cannot be placed in the current generator.

**Validator context.** The CLI generation path calls `generate_with_catalog`, which builds the validator `tile_heights` map from the catalog decor rows using the same `effective_tile_height()` fallback (factored as `catalog_tile_heights`) and passes it to `validate_with_context`. Thus placement and validation share one height/fallback source. Tests cover the fallback map, a validator rejection using the 512 px fallback, an end-to-end missing-`tile_height` CLI run that warns, skips the tree, and validates, and a many-seed/difficulty regression with `--keys`/`--secrets` checking every placed `TREE1`'s rendered top (including the 1 px `yofs`) against its own sector ceiling.

**Reason.** The root error was trusting a fallback smaller than real art; raising the fallback to the observed maximum makes "unknown height" safe instead of optimistic, while the real reviewed height lets `TREE1` still appear. Raising room clearance to 192–320 px satisfies the playtest request and gives tall props headroom even in corridors. Human playtesting is still required to judge whether 256 px rooms feel right in game.

## 2026-12-22 — M8 playtest: distinct door texture (`DOORTILE1` 152)

**Decision.** `ST_20` door faces and door-sector jamb walls use the stock door tile `DOORTILE1` (picnum 152, `names.h:100`) instead of the wall tile. Without `--catalog`, wall/floor/ceiling surfaces stay `BRICK` 626 and only door walls use 152 (internal fixture theme's `door_tile` is now 152). With `--catalog`, the selected theme's `door_tile` is used when it is a real tile; if `door_tile` equals every wall tile in the theme (the old shipped fixture theme used `BRICK` for both), generation falls back to stock `DOORTILE1` so doors cannot become invisible against walls. The shipped `catalogs/themes.toml` fixture theme now records `door_tile` picnum 152 with a verified note. The door sector's solid side walls (jambs) and both sides of each door portal carry the door tile; ordinary walls keep the sector's wall tile. `DOORTILE1` is listed by `CheckDoorTile` (`sector.cpp:148-176`) as a door tile; closed-door face drawing was already verified at `engine.cpp:4710-4715`/`4823-4828`. Tests assert door faces/jambs use 152 and normal walls stay 626 both with and without a catalog, distinct theme door tiles are honored, and an old door-equals-wall theme falls back to 152.

**Reason.** The playtest reported doors were hard to find because they shared the wall texture. A stock named door tile is verified engine data, not a guessed picnum. Applying it to the whole door sector plus adjacent portal faces makes the closed door read as one distinct panel/frame from both sides.

## 2026-12-22 — M8 playtest: one wall-aligned `ACCESSSWITCH` sprite per lock

**Decision.** A locked door stores its invisible `ACTIVATORLOCKED` sprite in the door sector as before, but the `ACCESSSWITCH` lock is now **one wall-aligned sprite** (picnum 130, `pal` = key palette 0/21/23, `lotag` = lock tag, `cstat` 80 = `CSTAT_SPRITE_ALIGNMENT_WALL | CSTAT_SPRITE_ONE_SIDED`, `xrepeat = yrepeat = 64`, `clipdist` 32, `statnum` 0, editor defaults) mounted at the midpoint of the chosen solid approach wall, nudged 1 Build unit along the inward normal (same verified nudge as the nuke button). Its bottom sits 16 editor pixels above the approach sector floor; the 64x32 switch tile at repeat 64 spans 16..48 px above the floor, covering the standing eye ray (40 px) and the engine's +8/+16 px `neartag` fallback rays. No wall is repainted, so the wall texture is no longer tiled with switch picnum 130. The validator already reads `ACCESSSWITCH` sprites as well as walls in `check_key_before_lock`; the sprite's `lotag`/`pal` link to the `ACTIVATORLOCKED` sprite and the door sector lotag 20. `place_door_wiring` now takes immutable walls and no longer mutates geometry. Tests assert no wall has picnum 130, each lock has exactly one matching switch sprite with sane repeats/cstat, and multi-key palettes still map to matching switches.

**Reason.** Painting picnum 130 onto a solid wall makes Build repeat the texture over the whole wall segment (the playtest reported the lock "repeated to cover the whole wall"). Shipping maps overwhelmingly store access switches as sprites: scanning the 41 local `*.MAP` files found 69 `ACCESSSWITCH` sprites and only 3 wall uses; 49 of the sprites use `cstat` 80. `P_ActivateSwitch` explicitly handles `SWITCH_SPRITE` (`sector.cpp:1264-1302`) and reads sprite `lotag`, `picnum`, and `pal`; the access palette check and `access_spritenum` handoff are at `sector.cpp:1315-1342` and `player.cpp:3617-3627`. One sprite is therefore both the shipping convention and the one-piece visual the playtest asked for.

## 2026-12-22 — Milestone 8 golden files regenerated for playtest fixes

**Decision.** All four `tests/golden/*.map` files were regenerated deliberately after the height, door-tile, and lock-sprite changes. Exact differences from the previous goldens:

- `single_room.map`: header start z `+24<<8` → `+88<<8`; sector 0 `ceiling_z` `-64<<8` → `-128<<8`, `floor_z` `+64<<8` → `+128<<8`; exit sprite z `+56<<8` → `+120<<8` (still 8 px above the new floor). No wall bytes changed.
- `two_rooms.map`: header start z and all three sectors' `ceiling_z`/`floor_z` changed the same way; exit sprite z changed `+56<<8` → `+120<<8`. No wall bytes changed.
- `generate_seed1_rooms10.map`: header start z `+24<<8` → `+88<<8`; every sector's `ceiling_z`/`floor_z` changed for the new 256 px base floor and 192–320 px clearances (including door sectors' floor/ceiling planes); 54 door-face/jamb walls changed `picnum` 626 → 152; exit sprite z `+60<<8` → `+124<<8`. Some sector `visibility` values changed within 0..=16 because changing the clearance choice table size changes the `ChaCha8Rng` rejection-sampling stream consumed by `gen_range`; this is deterministic for a given build and does not alter geometry.
- `generate_seed1_rooms10_loops2.map`: same categories; header start z, all sector ceiling/floor z, 66 door-face/jamb walls `picnum` 626 → 152, exit sprite z, and some visibility values changed by the same RNG-stream effect.

No sector/wall counts, wall coordinates, portal links, or non-exit sprites changed. The lock representation does not appear in these goldens because they are generated without `--catalog` (and `--keys` requires a catalog). Same seed/params/catalog remains byte-identical.

## 2026-12-22 — M8 playtest: thin ST_20 door sectors (64 Build units)

**Decision.** Every carved `ST_20` door sector is now `DOOR_DEPTH_UNITS = 64` Build units deep along the passage (1/16 tile) instead of a full 1-tile (1024-unit) slice. The opening across the passage stays 2 tiles (2048 Build units), so Duke (`clipdist` 164) still fits when the door is open. The depth is a named constant in `crates/mapgen/src/layout.rs` with the stock measurement in its comment.

**Stock measurement (source: a local `DUKE3D.GRP`, read-only measurement in `/tmp`, never copied or committed).** E1L1–E1L6 (E1L7 and E1L8 contain no lotag-20 sectors) contain 83 four-wall lotag-20 door sectors. Their depth (length of the solid side walls, i.e. the short dimension along the passage) in Build units:

| depth | 32 | 45 | 60 | 64 | 91 | 128 | 181 | 192 | 256 | 272 | 896 | 1024 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| count | 22 | 3 | 1 | 22 | 7 | 12 | 4 | 1 | 8 | 1 | 1 | 1 |

The median and one of the two modes is 64; 12 doors are 128. 64 Build units is the common stock value and is inside the reasonable 64–256 unit range.

**Sub-tile representation.** Layout planning (BSP placement, corridors, collision checks) remains in whole tiles (`TileRect`). Emission geometry is in integer Build x/y units:

- `BuildRect` (in `populate.rs`) is the shared half-open Build-unit rectangle; it gains `width`, `height`, and `center` helpers. Rooms convert from `TileRect` through `checked_build_rect` at emission and in `build_areas`.
- `Corridor` keeps its tile-aligned `plan_rect` for pre-carve planning and an `emitted: BuildRect` for the map. `carve_door` slices `DOOR_DEPTH_UNITS` from the door end of `emitted`, moves the corridor's door-end wall inward by 64 units, and leaves `plan_rect` unchanged because all planning already finished. Checked arithmetic rejects a zero/negative remaining rectangle. The candidate filter still requires at least 2 tiles of passage so the remaining corridor is at least 1 tile long.
- `Door.rect` is a `BuildRect`. Door openings stay 2-tile-wide segments; `emit_rect`, `opening_portals`, `build_areas`, and lock wiring now operate on Build-unit rectangles and convert opening endpoints from tiles through `scale_tile` (still enforcing the ±65536 coordinate bound). All wall vertices remain integers.
- `ACTIVATORLOCKED` uses `door.rect.center()` (32 units from each door face), so it stays strictly inside the thin door sector. The `ACCESSSWITCH` sprite selection and placement logic is unchanged: it remains in the approach sector, 1 unit off a solid wall, and the approach sector still portals directly into the door.

**ST_20 behavior and depth.** Checked in the pinned `vendor-ref/eduke32` checkout (`docs/verify.md`): `sector.cpp:859-891` raises the ceiling to a neighboring sector's ceiling via `nextsectorneighborz`; `actors.cpp:6403` and `:7274` recognize `ST_20` for sound/auto-close; neither reads any wall spacing or sector thickness. `nextsectorneighborz` (`engine.cpp:12648-12682`) only scans the door sector's walls for `nextsector` and compares neighboring ceiling z, and our door keeps both reciprocal portals. The open door is passable because its ceiling rises above its floor; no depth threshold exists in these paths. A thin door therefore opens fully like a 1-tile one.

**Tests.** Added door-depth assertions for every generated `ST_20` sector (depth `DOOR_DEPTH_UNITS` on whichever axis is short, width 2048 on the other) across seeds without `--catalog` (`layout::tests::every_generated_door_is_thin_across_seeds`), with the shipped catalog and `--keys`/`--secrets` (`mapgen/tests/populate.rs`, also checking every non-structural sprite stays out of door sectors), and through the CLI with `--keys --secrets` (`cli/tests/populate.rs`). The lock-switch test now also confirms the switch stays in an approach sector that portals into the door and sits 1 unit off a solid wall. Existing portal, validator, lock, and population tests still pass.

**Golden regeneration.** Deliberately regenerated all four `tests/golden/*.map` files with the CLI commands (`generate-room`, `generate-two-rooms`, `generate --seed 1 --rooms 10 --difficulty 3`, `generate --seed 1 --rooms 10 --loops 2`). Exact differences vs. the previous goldens:

- `single_room.map` and `two_rooms.map`: byte-identical. Those hand-built maps have no generated `ST_20` doors.
- `generate_seed1_rooms10.map`: same 29 sectors, 156 walls, and 1 sprite; header, sector fields (z/shade/visibility/lotag), portal links, all wall `point2`/`nextwall`/`nextsector`/`picnum` values, and the exit sprite did not change. The 9 `ST_20` door sectors changed extent from 1024×2048 or 2048×1024 to 64×2048 or 2048×64. Their 9 adjacent corridor pieces grew by 960 Build units (the door's far face moved from 1024 units to 64 units from the room wall). 54 wall records changed: 36 vertices moved in x/y and 36 wall `xrepeat` values changed (18 walls changed both; the total distinct changed walls is 54), covering door faces/jambs and the neighboring corridor walls. Shorter door jambs clamp `xrepeat` to 1.
- `generate_seed1_rooms10_loops2.map`: same 35 sectors, 196 walls, and 1 sprite; no header/sector/sprite/portal/picnum changes. The 11 doors changed from 1024-deep to 64-deep and their 11 adjacent corridor pieces grew back 960 units. 66 wall records changed: 44 vertices moved in x/y and 44 `xrepeat` values changed (22 walls both; 66 total).

No RNG stream changed (the depth is a fixed constant), so heights, themes, visibility, and catalog population for a given seed are unchanged except where corridor/door coordinates moved. Same seed + params + catalog remains byte-identical.

## 2026-12-25 — Milestone 9 config file format, precedence, and path resolution

**Decision.** `generate --config <file>` reads UTF-8 TOML whose top-level keys are the snake_case long-option names: `seed`, `rooms`, `loops`, `room_size`, `difficulty`, `enemies`, `items`, `decor`, `secrets`, `keys`, `catalog`, `theme`, `shareware`, `strict_catalog`, `names_h`, `out`, `count`. `room_size` is a string `"<min>-<max>"` like the flag. `config` itself is not a key. Unknown keys are errors listing the key and allowed keys. The pure parser and per-key range checks live in `crates/mapgen/src/config.rs` (`mapgen::config`), using the same limits as the CLI flags; the CLI owns the filesystem read and path resolution (`crates/cli/src/config_io.rs`). Errors name the config file and key.

Precedence is **explicit CLI flag > config value > built-in default**. Required `rooms` and `out` may come from either; if neither supplies them the error names both. Boolean config keys (`keys`, `shareware`, `strict_catalog`) accept `true`/`false`; the CLI only has positive flags, so passing a flag turns the option on and overrides a config `false`, while omitting it keeps the config value. There is no `--no-...` form. Config values are range-checked when the file is loaded even if a CLI flag would override them, so a broken config is never silently ignored.

The CLI options that previously used clap defaults (`loops`, `room_size`, `difficulty`, `secrets`, `count`) became `Option<T>` so "not supplied" is distinguishable from an explicit flag; defaults are applied after merging. Seeds in TOML are signed 64-bit integers (`0..=i64::MAX`) because TOML integers are signed; `--seed` still accepts the full `u64` range.

**Path resolution.** Paths written inside the config (`catalog`, `names_h`, `out`) are resolved **relative to the directory containing the config file**; absolute paths stay absolute. CLI paths (`--catalog`, `--names-h`, `--out`, `--config`) remain relative to the current working directory as shells expect. This makes a config file portable next to the catalog it references. It is documented in `--help` and `docs/cli.md`.

**Reason.** snake_case matches TOML convention and maps unambiguously to long options; rejecting unknown keys catches typos instead of ignoring them. Relative-to-config paths are the least surprising for a project config file and allow running `generate --config subdir/dungeon.toml` from anywhere. Validating the whole config up front gives deterministic error reporting independent of which flags override which keys. Keeping the parser in the library preserves the "library parses text, CLI does I/O" boundary.

## 2026-12-25 — Milestone 9 batch generation: seed derivation and naming

**Decision.** `generate --count <n>` accepts `n >= 1`; `0` is rejected by both the CLI value parser and the config parser with a clear message. `--count 1` keeps the previous single-file behavior: `--out` is the exact `.map` path written (and existing goldens stay byte-identical). With `n > 1`, `--out` is a directory (created if needed; an existing regular file is an error) and map index `i` (0-based, `0..n-1`) uses `base_seed.wrapping_add(i as u64)`. Files are named `<out>/map-<index:04>-seed-<derived_seed>.map` with `index` 1-based and padded to at least four digits (for example `map-0001-seed-7.map`). Without `--seed`, one base seed is drawn from OS entropy, printed as `seed: ...`, and the batch derives deterministically from it. The catalog is loaded once and reused. Each map is generated and validated by the library before `write_to` is called; generation stops at the first failure, leaving earlier files in place.

**Reason.** `wrapping_add` is the simplest derivation that keeps `--count 1` identical to the single-map seed, is reproducible from the printed base seed, and yields distinct seeds for every possible `u32` count without consuming extra RNG state. Including both the 1-based index and the derived seed in the filename makes files sort in generation order, shows the reproduction seed per file, and avoids name collisions when the same directory is reused with overlapping seed ranges. Loading the catalog once avoids repeated parse/validation work and guarantees every map in a batch uses identical filters. Validating each map inside `generate`/`generate_with_catalog` (and the CLI test re-validating outputs) satisfies "each map is validated before it is written" without a second validation path.

## 2026-12-25 — Milestone 9 keeps `--catalog` opt-in and goldens unchanged

**Decision.** No map-generation byte layout changed in milestone 9. The four `tests/golden/*.map` files and `tests/golden/init_catalog/*` are unchanged. Without `--catalog`, `generate` still uses the verified fixture (`BRICK` 626 surfaces, `DOORTILE1` 152 doors) and does not read `catalogs/`; `--catalog` remains opt-in. This preserves the 2026-11-29 / 2026-12-21 decision and the documented conflict with SPEC.md section 6/14's `catalogs/` default.

**Reason.** Milestone 9 is CLI polish, config, batch, and documentation; none of it should alter map bytes. Keeping fixture behavior avoids surprising byte changes and keeps the golden contract. The conflict is retained and documented in README, `docs/cli.md`, `SPEC.md` milestone 9 note, and `docs/decisions.md`.

## 2026-12-25 — Milestone 9 documentation and catalog schema comments

**Decision.** `docs/cli.md` documents every command and option (purpose, default, range, interactions, exit codes, config, batch, harvest with a worked example using generator-produced maps only) and `docs/catalog-schema.md` documents every field of every catalog file and the pattern table (type, required/optional, default, units, range, generation effect, annotated example). The same option descriptions and examples are in clap long help (`--help`), and the serde structs/fields in `crates/mapgen/src/catalog/` carry doc comments matching the schema. `README.md` links both new documents. Tests in `crates/cli/tests/help.rs` assert every command's `--help` lists every option and example.

**Reason.** The owner asked for complete, accurate option/harvest/catalog documentation and help text matching the code. Keeping doc comments next to the serde fields and in prose makes drift visible during review. No new engine constants were introduced; the only new behavior is CLI/config/batch handling, verified by `crates/cli/tests/config.rs`, `batch.rs`, and `help.rs`.

## 2026-12-27 — `init-catalog` resolves CON defines across all `--con` files as one pool

**Decision.** All `--con` inputs share one `define` table. Parsing has three phases: (1) tokenize each file and collect every raw `define NAME VALUE` from every file into one ordered list; (2) resolve all names globally with repeated passes; (3) read `actor`/`useractor` blocks per file using the combined resolved table. Resolution is independent of `--con` order, so a later file may define a name used earlier (for example `USER.CON` using `NO`/`YES` from `DEFS.CON`, or `GAME.CON` using `TROOPSTRENGTH`/`NEWBEASTSTRENGTH` from `USER.CON`), and define chains may span files. Actors are parsed only after the combined table exists, so cross-file defines work for actor tile names, `useractor` types, and both positional and body `strength` commands.

The first definition of a name in `--con` command-line order (then earlier line within a file) wins, matching the engine's first-value-wins rule. Only that winning definition takes part in resolution, so pass/file order cannot change how a chain resolves. Duplicates are compared after the winner table is complete: a same-value redefinition is quiet, a different value warns with file and line, and a redefinition written as another define (even one from a third file or later in the list) is resolved before comparison. Unresolvable names keep the existing "not a decimal integer or a known define (expressions are not accepted)" error; expressions are still rejected. A define cycle, including one spanning files, is a dedicated error that names each file and line in the cycle (a name merely depending on a cycle keeps the unknown-name error). `include` / `#include` lines are still not followed; the warning names the included path so the user can pass that file with `--con`.

Existing single-file messages and all `init-catalog` goldens are unchanged. Tests use synthetic CON snippets only: cross-file `YES`/`NO`, three-file chains in both orders, cross-file cycles, duplicates (including a redefinition that names another define), rejected expressions, actor strength/tier resolution in both orders, and CLI-level checks. A local manual check against the user's game CON files in the order `GAME.CON DEFS.CON USER.CON FLAMETHROWER.CON` succeeded with no unresolved strength warnings; those files are never copied into the repo.

**Reason.** The stock file layout splits `YES`/`NO` and actor strengths across `DEFS.CON`, `USER.CON`, and `GAME.CON`, while the tool does not follow `include` and the user passes the files in `GAME.CON`-first order. Resolving one file at a time made valid stock syntax fail or silently fell back to the default tier. Two-phase collect/resolve followed by a combined-table actor pass fixes both cases without depending on `--con` order or changing generation behavior.
## 2026-12-26 — Post-M9 `tile-gallery` design choices

**Decision.** Add the `tile-gallery` subcommand which renders the user's own
game tiles into one local, self-contained HTML file. The pure parsing/rendering
lives in `crates/mapgen` (`art.rs` full ART pixel parser, `grp.rs` GRP parser,
`gallery.rs` palette/PNG/base64/filter/catalog-usage/HTML); file I/O stays in
`crates/cli/src/tile_gallery.rs`.

**Engine-faithful decoding.** `PALETTE.DAT`'s first 768 bytes are treated as
256 RGB triples of 6-bit components in file order and scaled with `v * 4`
(wrapping 8-bit `v << 2`), exactly matching EDuke32's `palette.cpp:161-165,
695-697`; we do not use bit replication like `(v << 2) | (v >> 4)`, so 63 maps
to 252. ART pixel indices are read column-major (`pixels[x * height + y]`) and
written row-major RGBA. Palette index 255 maps to `[0, 0, 0, 0]` (transparent),
following `tiles.cpp:821-822`, `engine.cpp:3418`, and `build.txt:430`. `picanm`
bits are decoded with `tileConvertAnimFormat`'s layout (`tiles.cpp:385-394`):
frame count `num + 1`, animation type bits 6-7, speed bits 24-27. Empty `0x0`
tiles are skipped and counted. All citations are in `docs/verify.md`.

**Duplicate picnums.** Later ART sources override earlier ones, matching engine
ART file load order (`tiles.cpp:609-610` loads `TILES000`, `TILES001`, ... while
`artReadManifest` writes the global arrays): GRP `TILES*.ART` entries in sorted
name order, directory `*.ART` files sorted, explicit `--art` arguments in
command-line order. This matches the existing `init-catalog --art` later-source
rule.

**GRP container.** Parsed in the library from bytes with validation of the
12-byte `KenSilverman` magic, little-endian file count, 16-byte directory
records, and each entry's byte range. Lookups are ASCII case-insensitive and a
later duplicate directory entry wins (`vfs.cpp:804`, `kplib.cpp:2542`), as
verified in `docs/verify.md`.

**PNG encoder.** No new crate dependency: `gallery.rs` has a small pure-Rust
PNG writer using one DEFLATE block with fixed Huffman codes and a compact
greedy LZ77 match finder, plus standard CRC32, Adler-32, and base64. Pixel art
is highly repetitive, so even this small compressor keeps a multi-thousand-tile
gallery far smaller than uncompressed output. It is deterministic (same inputs
produce byte-identical HTML/PNG bytes), valid in browsers, and keeps the
dependency/license footprint unchanged. Every PNG is embedded as a
`data:image/png;base64,...` URI; the HTML includes inline CSS/JS and makes no
network requests or external URLs.

**Catalog marking and names.** `--names-h` accepts either `names.h` or a
`names.resolved.toml` table (detected by `.toml` extension/content) and
overrides `<catalog>/names.resolved.toml`. With `--catalog`, the CLI reads
`themes.toml`, `decor.toml`, `enemies.toml`, and `pickups.toml` leniently: theme
tiles use raw `picnum` under `wall_tiles`/`floor_tiles`/`ceiling_tiles`/`door_tile`;
sprite rows resolve `name` through the name table. Placeholders and missing
files are tolerated, malformed TOML errors, and unresolved sprite names produce
stderr warnings instead of guessed picnums. Each card lists `file: entry`
labels deterministically. If a tile has multiple names, all sorted names are
shown and searchable.

**Default output and overwrite.** Default `--out` is
`out/tile-gallery.gallery.html`; `*.gallery.html` is added to `.gitignore` in
addition to `/out/`. Existing outputs require `--force` (consistent with
`init-catalog`). A directory at `--out` is always rejected.

**Local-only art.** The generated HTML embeds decoded game art from the user's
own files. The CLI summary and HTML header state it is for local use only and
must not be committed or redistributed. Tests synthesize tiny ART/GRP/PALETTE
fixtures in temporary directories at runtime; no real game data is added to the
repository.

**Reason.** Users need to see tile art to choose catalog picnums, but game art
is copyrighted and cannot be committed or redistributed. Rendering the user's
own files into a deterministic, self-contained local HTML gallery satisfies that
without shipping assets, adding dependencies, or changing generation behavior.

## 2026-12-27 — CON-defined actor tile names are valid catalog names

**Root cause.** `init-catalog` resolved every `actor`/`useractor` tile token through `names.h` only. A token that was a CON `define` (or a decimal picnum) was mapped through a names.h picnum index; when no names.h name owned that picnum, `resolve_tile` returned a fatal "which has no names.h name" validation error. An older/smaller names.h (for example the user's 748-define file versus 772 in vendor-ref) does not name some CON actor tiles (World Tour `ONFIRE` 5152, `ONFIRESMOKE` 5143, `BURNEDCORPSE` 5173, `WHISPYSMOKE` 5268, `LAVASPLASH` 5371, `LAVAPOOLBUBBLE` 5207, `LAVAPOOL` 5304, all defined in `DEFS.CON`), so a valid set of CON files failed before a catalog could be drafted.

**Decision.** Resolution is now a small ordered pass over all actor blocks, after the combined CON define pool is resolved:

1. A token that is a `names.h` name keeps that name and its picnum. If a CON define also has that identifier with a *different* value, emit a warning naming both values and use `names.h`; a matching value is quiet. (This catches a stale CON define such as `FLAMETHROWERFLAME` 1891 vs names.h 5487 without flooding warnings for unrelated CON constants.)
2. A token that is a CON `define` name but not a `names.h` name resolves to the define's picnum (range-checked as before). If a `names.h` name owns that picnum, keep the existing alias behavior and use the names.h owner name. Otherwise the **CON define name is the tile name**. Its picnum and a `con:<file>:<line>` provenance (the winning define line) are added to an effective name table for classification and to the drafted `names.resolved.toml`. If two CON defines route different actor tokens to the same unowned picnum, warn and keep the first name in `--con` flag order then file/line order; later tokens reuse that canonical name (and repeat-actor handling still keeps the first block). This mirrors the existing "one name per picnum" rule without making a CON duplicate fatal.
3. A bare decimal token uses a names.h owner, else a CON define owner, else (no name anywhere) its normalized decimal spelling as the name (for example `5152`), recorded in `names.resolved.toml` with `con:<file>:<line>` provenance. This keeps the draft non-fatal and resolvable deterministically; normalized spelling avoids `"05152"` vs `"5152"` aliases and cannot collide with a names.h identifier because identifiers cannot start with a digit.

Warnings are deterministic (input order) and none of these collisions is an error. The existing duplicate-names.h-picnum error in `picnum_index` is unchanged for a numeric/define lookup that needs a unique names.h owner.

**Catalog loading consistency.** The CON-only names are written into `names.resolved.toml` (schema unchanged: `[[name]]` with `name`, `picnum`, optional `source`). `generate --catalog DIR` without `--names-h` resolves through that cache. When `--names-h` is also passed, the CLI now reads an existing `<catalog>/names.resolved.toml` as a fallback: names.h wins a same-name conflict, and cached names absent from names.h still resolve. That lets a catalog drafted with an older names.h plus CON-defined actor tile names load without stripping `--names-h`; a malformed cache still fails clearly because it is part of the catalog directory. `--merge` still keeps every existing sprite/theme row verbatim (including `reviewed = true`) and rebuilds `names.resolved.toml` from this run's names.h, the new CON-only actor names, and old names they do not define; `--dry-run` uses the same library path.

`tile-gallery` already tolerates unresolved sprite names (warns and skips) and uses `<catalog>/names.resolved.toml` for labels when `--names-h` is omitted, so a CON-defined name now labels its picnum automatically and an explicit older `--names-h` still exits 0. Its explicit `--names-h` override behavior is deliberately unchanged (existing test expects the explicit table's labels only). `generate`'s populate path uses the same loaded catalog, so it needs no separate change. Tile 626 `BRICK`, the no-catalog fixture, and all map goldens are unchanged.

**Reason.** CON is the authoritative place the engine reads actor tile labels and numbers for these versions; requiring a matching names.h entry wrongly rejected valid World Tour CON files and older names.h copies. Using the CON define name keeps catalog rows readable and avoids inventing synthetic names. Recording the pair in the existing resolved-name cache keeps the schema and determinism intact, and the names.h-over-cache fallback makes later commands agree on the catalog's names without letting an explicit names.h silently change an existing picnum. Tests use synthetic names.h/CON/ART snippets only; `docs/verify.md` records the local observation that motivated the fix, and the local game files are never copied into the repo.
