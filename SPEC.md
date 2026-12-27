# SPEC: Rust random map generator for Duke Nukem 3D (Build engine, EDuke32-compatible)

Items marked **VERIFY** are details that must be checked against EDuke32 source/docs (see section 13) and must NOT be taken from memory or guesswork.

## 1. Goal
A Rust library plus CLI that writes valid `.map` files. Each map is a random, fully playable, Rogue-style dungeon. It must open in Mapster32 and run in EDuke32. Generation is deterministic from a seed, and the main knobs are CLI params.

## 2. Key decisions

1. **Output format: Build map version 7** (classic Duke3D format). Do not use v8/v9. Best compatibility with Mapster32, EDuke32 and other ports.
2. **Own the binary writer.** Write the `.map` file directly. Never shell out to Mapster32.
3. **Architecture:** a Cargo workspace with a `mapgen` library crate (pure logic, except I/O in the `mapfile` reader/writer module) and a thin `cli` binary. Catalog and config file I/O live in the CLI; the library parses data it is given. Pipeline: params -> abstract layout -> geometry (sectors/walls) -> decoration/population -> validation -> serialize.
4. **Determinism:** `rand_chacha::ChaCha8Rng` seeded from `--seed`. `--seed` is optional: if omitted, OS entropy may be used only to pick the seed, which is then printed and used for all generation. No other nondeterminism. Same seed + params + catalogs = byte-identical map.
5. **Layout algorithm:** grid- or BSP-based room placement, then corridors.
   - Build a spanning tree first so every room is reachable.
   - Then add extra loops (`--loops`), optional dead-ends and secret rooms.
   - Rooms are mostly rectangles. Optional variants later: L-shaped, octagonal, pillared.
6. **Rogue feel:** rooms and corridors on a coarse grid, clear start room and exit room, room types (empty, treasure/items, monster den, key room, trap, secret), doors and secret doors, a mix of cramped corridors and larger rooms.
7. **Sector modeling:** every room is a sector, every corridor segment is a sector, doors are separate sectors.
8. **Data-driven catalogs, not hardcoded numbers.** Sprite and tile numbers live in external TOML/JSON catalogs (enemies, pickups, decorations, textures per theme). Never invent tile numbers from memory; derive them from EDuke32's `names.h` / game CON files and human-verified tile viewing. Until catalogs exist (milestones 1–4), use only a tiny verified fixture of tile numbers, with the source of each recorded in `docs/verify.md`. The exact schema is in section 14, and the program can bootstrap a starter catalog itself with the `init-catalog` subcommand (section 14.6) so users tune a working draft instead of writing files from scratch.
9. **Shareware compatibility option:** each catalog entry carries a flag for shareware availability; `--shareware` restricts generation to those entries.
10. **Licensing:** ship no game assets (ART/GRP/MAP files from the game). The repo contains only numbers, names and original code.
11. **Security:** Never hardcode secrets, API keys, passwords, or tokens. Always use environment variables or a secrets manager. Never commit .env or credential files.

## 3. Build v7 binary format (little-endian)
- **Header:** version (`i32` = 7), start x/y/z (`i32` x3), start angle (`i16`), start sector (`i16`).
- Then `u16 numsectors` + sectors, `u16 numwalls` + walls, `u16 numsprites` + sprites.
- **Struct sizes:** sector = 40 bytes, wall = 32 bytes, sprite = 44 bytes. Add a unit test asserting these sizes.
- **Classic limits:** 1024 sectors, 8192 walls, 4096 sprites. Hard-fail with a clear error when exceeded.
- **Coordinate range:** about +/-65536 in x/y. Grid unit is 1024 (one tile). z is stored scaled (z = world height x 16).
- Write a **reader** as well and use it for round-trip tests and for loading real maps as fixtures.
- Cross-check field layouts against the engine structs (`sectortype`, `walltype`, `spritetype`) and the loader/saver in the EDuke32 source. **VERIFY**

## 4. Geometry rules (where generators usually break)
- Each sector is a closed loop of walls via `point2`. `wallptr`/`wallnum` must be contiguous and consistent.
- Wall winding is fixed by the engine. Get it right (clockwise in Build's screen coordinates) and test with a signed-area check. **VERIFY**
- **Portals (red walls):** `nextwall`/`nextsector` must be reciprocal. The two wall segments must coincide exactly (same endpoints), so split room walls where a door or corridor joins. A doorway splits the room wall into three segments (left, portal, right).
- Sectors must not overlap except as the engine intends. Keep a spacing margin between rooms.
- Every sprite's `sectnum` must match the sector it lies in (inside-polygon test), and its z must sit on the floor.
- **Height differences:** keep step heights between adjacent sectors within what the player can climb/jump. Conservative, configurable default. **VERIFY** the exact limit.
- v1 uses axis-aligned geometry only. It is far less fragile than arbitrary angles.

## 5. Gameplay-critical elements (all **VERIFY** against EDuke32 docs/source)
- **Player 1 start:** the single-player start comes from the map header (start x/y/z, angle, and start sector) and must lie in the start room. An `APLAYER` sprite is only for multiplayer (DukeMatch / co-op) starts, which are a v1 non-goal; do not require one for single-player maps. **VERIFY** the header fields and that no start sprite is required for single-player.
- **Level exit:** switch or end-of-level sector with the correct lotag/hitag convention.
- **Doors:** sector lotag convention for doors, plus any required companion sprites. Generated `ST_20` door sectors are thin (64 Build units deep along the passage, 2 tiles wide across it); see section 11.8.
- **Keys and locked doors:** red/blue/yellow key pickups and matching locked doors. The key must be reachable before its lock.
- **Secret areas:** secret-sector lotag; some rooms reachable only via secrets.
- **Skill-level filtering of enemies:** the sprite field Duke uses to hide an actor below a given skill level (check the spawn logic in the game source), so one map supports all skills.
- **Liquids, effects, music/SFX sprites:** optional later.
- **Lighting:** per-theme texture sets, shade and visibility variation for ambience.

## 6. CLI parameters
The CLI has these subcommands:
- `generate`: creates maps (the default behavior). Parameters below.
- `init-catalog`: an alternative mode that creates a starter catalog instead of a map (section 14.6).
- `tile-gallery`: a post-M9 local-only HTML tile viewer for picking catalog picnums (note below).

### `generate`
| Param | Purpose |
|---|---|
| `--seed <u64>` | optional; reproducibility. If omitted, pick a seed from OS entropy, print it, and use that seed |
| `--rooms <n>` | number of rooms |
| `--difficulty <1-5>` | scales enemy count/tier, ammo/health scarcity |
| `--decor <0.0-1.0>` | decorative sprite density |
| `--enemies <0.0-1.0>` | overrides enemy density implied by difficulty |
| `--items <0.0-1.0>` | pickup density |
| `--loops <0.0-1.0>` | extra connections beyond the spanning tree |
| `--secrets <n>` | number of secret rooms |
| `--room-size <min>-<max>` | room dimensions in tiles |
| `--theme <name>` | texture/decoration set (e.g. dungeon, lab, sewer) |
| `--keys` | enable key + locked-door system |
| `--shareware` | restrict to shareware-available assets |
| `--count <n>` | generate multiple maps in one run |
| `--out <path>` | output file or directory |
| `--catalog <path>` | catalog directory (default `catalogs/`) |
| `--strict-catalog` | fail if any catalog entry used is still `reviewed = false` (default: warn with a summary) |
| `--config <file>` | all of the above from a TOML file |

CLI flags override the config file. Validate ranges and give clear errors. The parameters of `init-catalog` are listed in section 14.6.

**Post-M9 extra (not a milestone 10): `tile-gallery`.** An additional local-only subcommand renders the user's own `TILES*.ART` and `PALETTE.DAT` into one self-contained HTML gallery with embedded PNG data URIs, `names.h`/`names.resolved.toml` labels, optional `--catalog` usage marks, `--range`/`--min-size` filters, and `--force`. Inputs are `--grp <DUKE3D.GRP>` (reading `TILES*.ART` and `PALETTE.DAT` from the container) or `--art <path>... --palette <PALETTE.DAT>`, never mixed. Default output is `out/tile-gallery.gallery.html`. The result contains game art from the user's own files: it is for local use only and must not be committed or redistributed (`*.gallery.html` is git-ignored). No game assets are shipped. Every engine format fact (GRP container, column-major ART pixels, 6-bit RGB palette scaling, palette index 255 transparency, `picanm`) is cited in `docs/verify.md`; choices are in `docs/decisions.md`; full options are in `docs/cli.md`.

## 7. Decoration and population
- **Placement:** per-room-type spawn tables with weights, so enemy dens and treasure rooms differ.
- **Rules:** keep sprites away from doorways, inside the room polygon with a wall-clearance margin, with minimum spacing between sprites. From milestone 8, decor placement also checks vertical fit: a floor-anchored sprite (`z = floor_z`, `cstat & 128 == 0`) has world height `tile_height * yrepeat * 4` stored z-units (`(tilesiz[picnum].y * yrepeat) << 2`, verified in `vendor-ref/eduke32/source/build/src/engine.cpp`, `spriteheightofsptr`), plus the tile's `picanm.yofs` upward shift when known. Only place a decor entry if `rendered_height + (4 << 8) <= floor_z - ceiling_z`; otherwise deterministically skip it and try a smaller eligible entry (do not rescale `yrepeat`). A decor entry without `tile_height` uses the conservative fallback described in section 11.8; that fallback must be large enough that unknown-height decor cannot clip.
- **Budget:** respect the sprite limit and Duke's per-level actor limits.
- **Ambience:** random shade variation, light sprites, decor clustered along walls and in corners. Decor choice depends on theme and room type.
- **Difficulty curve:** rooms farther (by graph distance) from the start get tougher enemies. Ammo/health scale inversely with difficulty.

## 8. Validation (a generated map is returned only if it passes the checks enabled for the current milestone)
The validator is incremental: each milestone enables the checks its features need. Do not weaken a check once it is enabled.
1. Structural (from milestones 1–2): closed loops, reciprocal portals, struct sizes and limits, winding.
2. Sprites are inside their sectors and not inside walls (from the milestone that first places sprites; the header start sector must be consistent from milestone 1). From milestone 8, also check vertical ceiling clearance: for any sprite whose picnum has an effective tile height (its reviewed `tile_height` or, for a decor entry without one, the same conservative fallback placement uses), fail if its rendered top (`z - tile_height * yrepeat * 4`, or shifted by half height when `cstat & 128` is set, plus any per-tile y offset) pokes above `sector.ceiling_z`. The CLI generation path supplies this height context, including the fallback. Do not skip the check merely because a decor entry has no reviewed `tile_height`.
3. **Reachability** (from milestone 4): graph search from start must reach the exit.
4. **Key-before-lock** (from milestone 8): every key is reachable before the door it opens.
5. On failure, retry with a derived seed up to N times, then error out.

## 9. Testing
- Unit tests: struct sizes, reader/writer round-trip, polygon/winding helpers, wall splitting.
- Property tests: for many seeds, generated maps pass the validator.
- Golden test: fixed seed + params gives a byte-identical file.
- Manual acceptance (human): open in Mapster32 with no errors, run in EDuke32 with `-map`, walk from start to exit, test one door and one key.

## 10. Suggested crates
`clap` (derive), `serde` + `toml`, `rand` + `rand_chacha`, `thiserror`/`anyhow`, `proptest`. Prefer manual little-endian writing over extra dependencies.

## 11. Milestones
Milestones 1–4 use a tiny verified fixture of tile numbers, with the source of each recorded in `docs/verify.md`. Do not invent picnums. Catalogs take over from milestone 5.
1. Map reader/writer plus a hand-built single-room map that loads in EDuke32.
2. Two rooms joined by a corridor with correct portals.
3. Full room placement and corridor generation (spanning tree + loops).
4. Player start (map header), exit, and the validator (structural, sprite-in-sector, and start-to-exit reachability; key-before-lock is added in milestone 8).
5. Catalog schema, loader and validation (section 14), with a tiny hand-written catalog.
6. `init-catalog` subcommand: `names.h` parsing and draft catalog output (section 14.6). The optional map-harvesting mode (14.6) can follow once the map reader is proven.
7. Enemies, items and decor driven by catalogs, with difficulty scaling.
8. Doors, keys, secrets, themes, height variation, ceiling height, and decor vertical fit:
   - **Raise default room height (revised after the M8 playtest):** milestones 1–7 used Mapster32's default `64 << 8` (`16,384` stored z-units: `ceiling_z = -32 << 8`, `floor_z = +32 << 8`, 64 editor pixels), which feels cramped above Duke's `PHEIGHT = 38 << 8` (`9,728` z-units) and clips tall decor. PR #9 raised the default to **`128 << 8` (`32,768` stored z-units, 128 editor pixels)** with an `80 << 8` minimum, but the M8 playtest showed that 128 px still clipped `TREE1` in varied lower rooms/corridors. This **supersedes the PR #9 numbers**: the default room floor-to-ceiling height is now **`256 << 8` (`65,536` stored z-units, 256 editor pixels)**, height variation across rooms/corridors is roughly **192–320 editor pixels**, and the minimum walkable clearance is **`192 << 8` (`49,152` stored z-units, 192 editor pixels)** for rooms and corridors. A closed `ST_20` door sector is the only zero-height exception (`ceiling_z == floor_z`). Adjacent floor steps must stay within the verified `autostep` limit (`20 << 8`). Any sector receiving decor must still fit that decor with the 4 px ceiling margin.
   - **Decor vertical fit:** before placing a decor sprite at `z = floor_z`, compute its world height `tile_height * yrepeat * 4` stored z-units (verified against `vendor-ref/eduke32/source/build/src/engine.cpp:12590`, `spriteheightofsptr`) and require `rendered_height + (4 << 8) <= floor_z - ceiling_z` (4 editor pixels of ceiling margin). The engine also shifts a sprite upward by `picanm[picnum].yofs * yrepeat * 4` stored units (`engine.cpp:5389`, `12600`); the 4 px margin covers the verified `TREE1` y offset of 1 px and the tile-height facts are shared with the validator. If an entry does not fit, deterministically **skip it and try a smaller eligible entry** rather than rescaling `yrepeat`, so art proportions stay intact.
   - **Tile-height source:** the generator does not read the GRP at runtime, so `decor.toml` gains an optional `tile_height` field (ART height in pixels, `> 0`), filled during catalog review or harvested by `init-catalog --art <dir or TILES*.ART>` from user-supplied ART headers (never committing ART/GRP files). The shipped `TREE1` row records `tile_height = 127` from verified local ART headers (`docs/verify.md`). If `tile_height` is omitted, fall back to a conservative **512 px** default (the tallest `tilesiz.y` observed in the local Duke3D ART files, `docs/verify.md`) and emit a warning so tall decor is flagged for review. Because the tallest generated room is 320 px, unknown-height decor cannot fit any generated sector and is skipped instead of clipping.
   - **Validator:** add a ceiling-clearance check (section 8) that flags any sprite whose effective height (reviewed `tile_height` or the same conservative fallback placement uses) makes its top poke above `sector.ceiling_z`. The CLI generation path supplies that context, including the fallback; unknown decor heights are not silently ignored.
   - **Thin door sectors:** each carved closed `ST_20` door sector is **64 Build units deep** along the passage (1/16 tile, `DOOR_DEPTH_UNITS = 64`), not a full 1-tile slice; the width across the passage stays 2 tiles (2048 units). The depth is the common stock value measured from the local E1 maps (`docs/decisions.md`, `docs/verify.md`). Layout planning stays tile-based; door and trimmed-corridor geometry use integer Build-unit rectangles so all walls stay on integer Build coordinates and the remaining corridor keeps a positive length. Each door still has two reciprocal portal walls and two solid jamb walls.
   - **Distinct door texture:** `ST_20` door portal faces and door-sector jamb walls use a distinct stock door tile, `DOORTILE1` (152, verified by `CheckDoorTile`), instead of the wall tile. Without `--catalog` surfaces stay `BRICK` (626) and only doors use 152. With `--catalog` a theme's `door_tile` is used when it is a real, distinguishable door texture; if it equals every wall tile (as the old fixture theme did) generation falls back to 152. Normal walls keep their wall tile.
   - **Lock representation:** a locked door stores one invisible `ACTIVATORLOCKED` sprite in the center of the door sector and **one** wall-aligned `ACCESSSWITCH` sprite (picnum 130, `cstat` 80 = wall-aligned + one-sided, `xrepeat = yrepeat = 64`, 1 Build unit off a solid approach wall) with the key palette (`pal` 0/21/23) and lock `lotag`. Do not paint picnum 130 onto a wall (that tiles the switch texture across the whole segment). The sprite sits 16 px above the approach floor so it spans 16–48 px above the floor and covers the standing use rays. Key-before-lock validation accepts switch sprites.
   - **Goldens:** raising the default ceiling height, changing the no-catalog door tile, thinning door sectors to 64 Build units, and the lock representation intentionally change the existing no-catalog map goldens (`tests/golden/*.map`). Regenerate them as part of milestone 8 and record the change in `docs/decisions.md`.
9. CLI polish, config file, batch generation, docs.
   - Milestone 9 note: `--config` keys are the snake_case long-option names (`room_size = "6-10"`, `strict_catalog`, `names_h`, etc.) and `config` itself is not a config key; paths inside the config are resolved relative to the config file's directory; CLI flags override config values, which override built-in defaults. `--count > 1` treats `--out` as a directory and writes `map-<index:04>-seed-<seed>.map` using `derived_seed = base_seed.wrapping_add(index)` (0-based), so the same base seed reproduces the batch. `--catalog` remains opt-in (without it the verified fixture is used and `catalogs/` is not read), preserving `docs/decisions.md`. Full option, harvest, and catalog-schema references are in `docs/cli.md` and `docs/catalog-schema.md`. No engine constants were added in this milestone.

## 12. Non-goals for v1
Non-axis-aligned walls, room-over-room tricks, custom CON scripting, multiplayer/Duke Match layouts, episode packaging (single maps only).

## 13. External resources the agent needs

### A. Must be available to the agent (reference material)
| Resource | Why | Notes |
|---|---|---|
| **EDuke32 source checkout** (pin a release/commit) | Authoritative struct layouts, map load/save code, sprite/sector/wall field meanings, lotag behavior, spawn and skill-filter logic | Official repo is hosted at voidpoint.io. Key places: engine map loader/saver, `buildtypes.h` (structs), Duke game source (`names.h`, actors, premap/spawn code, sector effects) |
| **`names.h`** (from that checkout) | Name -> picnum mapping for sprites and tiles | Source of truth for catalogs; do not use remembered numbers |
| **Default CON files** (`GAME.CON`, `DEFS.CON`, `USER.CON`) | Actor definitions, behaviors, which sprites are enemies/items | Included in the EDuke32 source or in the game data |
| **Ken Silverman's Build documentation** (`BUILDINF.TXT` / map format description) | Original, clear description of map structures | Publicly available from Ken's site |
| **EDuke32 / Mapster32 wiki and Mapster32 help** | Lotag/hitag tables, sector effectors, door and exit conventions, editor behavior | Use to confirm every **VERIFY** item |

### B. Needed on the human's machine for testing (not for the agent to ship)
| Resource | Why | Notes |
|---|---|---|
| **EDuke32 + Mapster32 binaries** | Open and run generated maps | Use matching versions to the source checkout when possible |
| **`DUKE3D.GRP`** (your legally owned copy: shareware, Atomic Edition, or a Megaton/other release) | The game data (ART tiles, sounds, base maps) needed by both executables | Do not commit it. Shareware GRP covers episode 1 only, which defines the `--shareware` asset set |
| **A few official `.map` files** (e.g. from your GRP, extracted with a GRP tool) | Real-world fixtures for the reader and round-trip tests | Keep them outside the repo or git-ignored |

### C. Human-supplied inputs (the agent cannot produce these reliably)
1. **Seed catalogs** (`catalogs/*.toml`): wall/floor/ceiling textures grouped by theme, enemy sprites, pickups, decor sprites. The `init-catalog` subcommand (section 14.6) drafts them from `names.h`, CON files and optionally from real maps; a human then eyeballs tile appearance in Mapster32's tile selector, fixes mismatches and flips `reviewed = true` on entries they have checked.
2. **Shareware availability flags**: which entries exist in the shareware GRP. Verify by running generated maps against the shareware GRP.
3. **Acceptance playtests**: the manual checks listed in section 9.

### D. Agent environment
- Rust stable toolchain (`cargo`, `clippy`, `rustfmt`).
- Either internet access, or the EDuke32 source and docs placed in the repo under a git-ignored `vendor-ref/` directory (read-only reference, not part of the build).

## 14. Catalogs: schema and bootstrap tool

### 14.1 Purpose and layout
Catalogs are TOML files in a catalog directory (default `catalogs/`). They tell the generator which tiles and sprites it may use and how. Nothing about specific sprites or textures is hardcoded in Rust.

```
catalogs/
  themes.toml      # textures per theme
  enemies.toml     # monsters
  pickups.toml     # weapons, ammo, health, armor, keys, powerups
  decor.toml       # decorative sprites
  rooms.toml       # optional: per-room-type budgets and tables
  unclassified.toml  # written by init-catalog: names it could not classify (ignored by generate)
```

### 14.2 Conventions shared by all files
- **Symbolic names, not numbers.** Sprites are referenced by their `names.h` name (e.g. `LIZTROOP`), or by a CON `define` tile name cached by `init-catalog` when no `names.h` name owns that picnum. Names are resolved to picnums when the catalog is loaded, by parsing a `names.h` (path from `--names-h`, config, or a copy cached in the catalog directory as `names.resolved.toml`). When `--names-h` is passed and `names.resolved.toml` exists, `names.h` is authoritative for conflicts and the cached table fills in names absent from `names.h`. An unknown name is a hard error that points at the file and entry. VERIFY the exact `names.h` line format in the pinned EDuke32 checkout (expected `#define NAME number`, but newer versions may differ).
- **Raw picnums** are allowed where no symbolic name exists (typically textures). Always accompanied by a `note`. The post-M9 `tile-gallery` subcommand (section 6 note) renders the user's own tiles with names and catalog-usage marks to help pick those picnums; its output is local-only game art and is never committed.
- **`placeholder`** (bool, default `false`): `true` marks a draft texture that still needs a real `picnum`. Tile 0 is a valid ART tile and must not be used as a TODO sentinel. A placeholder entry may omit `picnum`. An omitted or empty tile list is also treated as unfilled.
- **`reviewed`** (bool, default `false`): `true` means a human checked the entry (appearance, tier, flags). Entries written by `init-catalog` are always `reviewed = false`.
- **`shareware`** (`true` | `false` | `"unknown"`, default `"unknown"`): whether the asset exists in the shareware GRP. `--shareware` mode uses only `true`.
- **`source`** (string, optional): provenance, e.g. `"names.h:1234"`, `"con:GAME.CON"`, `"harvest:E1L1.MAP"`.
- **`weight`** (number > 0): relative likelihood within its group.
- **`room_types`**: any of `start`, `exit`, `empty`, `treasure`, `monster_den`, `key_room`, `trap`, `secret`, `corridor`.
- Unknown fields are rejected (`deny_unknown_fields`). Files are UTF-8, sorted deterministically when written by the tool.

### 14.3 Schemas

**`themes.toml`** (`[[theme]]`)
| Field | Type | Meaning |
|---|---|---|
| `name` | string, unique | theme id used by `--theme` |
| `wall_tiles` | list of `{picnum?, note, weight?, placeholder?}` | wall textures; use `placeholder = true` and omit `picnum` until filled |
| `floor_tiles` | list of the same | floor textures |
| `ceiling_tiles` | list of the same | ceiling textures |
| `door_tile` | `{picnum?, note, placeholder?}` | door texture; same placeholder rules |
| `shade_range` | `[min, max]` ints | per-room brightness variation |
| `decor_groups` | list of strings (optional) | which `decor.toml` `group` values suit this theme |
| `shareware`, `reviewed`, `source` | as above | |

**`enemies.toml`** (`[[enemy]]`)
| Field | Type | Meaning |
|---|---|---|
| `name` | string (names.h) | sprite name |
| `tier` | int 1-5 | 1 weak ... 5 boss |
| `min_difficulty` | int 1-5 | lowest `--difficulty` where it may appear |
| `weight` | number | relative likelihood within its tier |
| `clearance` | int (Build units) | free radius needed around the spawn point |
| `room_types` | list | where it may spawn |
| `max_per_map` | int (optional) | cap, e.g. for bosses |
| `shareware`, `reviewed`, `source` | as above | |

**`pickups.toml`** (`[[pickup]]`)
| Field | Type | Meaning |
|---|---|---|
| `name` | string (names.h) | sprite name |
| `kind` | `ammo` \| `weapon` \| `health` \| `armor` \| `key` \| `powerup` | category |
| `weight` | number | relative likelihood within its kind |
| `scarcity_with_difficulty` | bool | fewer spawns at higher difficulty |
| `room_types` | list | where it may spawn |
| `key_color` | `red` \| `blue` \| `yellow` (keys only) | lock matching; exact palette/lock mechanics are a VERIFY item |
| `unique_per_map` | bool | at most once per map |
| `shareware`, `reviewed`, `source` | as above | |

**`decor.toml`** (`[[decor]]`)
| Field | Type | Meaning |
|---|---|---|
| `name` | string (names.h) | sprite name |
| `group` | string | thematic group, referenced from `themes.toml` |
| `placement` | `corner` \| `wall` \| `center` \| `scatter` | where in a room it goes |
| `weight` | number | relative likelihood within its group |
| `clearance` | int | free radius needed |
| `blocking` | bool | whether it blocks movement (verify in engine/CON data) |
| `tile_height` | int (optional, ART pixels > 0) | tile pixel height (`tilesiz[picnum].y`) for vertical ceiling-fit checks (milestone 8); filled by review or `init-catalog --art` |
| `room_types` | list (optional) | restrict to certain room types |
| `shareware`, `reviewed`, `source` | as above | |

**`rooms.toml`** (`[[room_type]]`, optional)
| Field | Type | Meaning |
|---|---|---|
| `name` | one of the room types | |
| `enemy_budget` | `[min, max]` | enemies per room before difficulty scaling |
| `pickup_budget` | `[min, max]` | |
| `decor_budget` | `[min, max]` | |
| `preferred_kinds` | list of pickup kinds | |
Defaults are built in, so the file may be absent.

### 14.4 Example (illustrative: names must be verified against `names.h`)
```toml
# enemies.toml
[[enemy]]
name = "LIZTROOP"
tier = 1
min_difficulty = 1
weight = 10
clearance = 512
room_types = ["monster_den", "corridor", "trap"]
shareware = true
reviewed = false
source = "names.h:1234"

# pickups.toml
[[pickup]]
name = "SHOTGUNAMMO"
kind = "ammo"
weight = 8
scarcity_with_difficulty = true
room_types = ["treasure", "monster_den", "corridor"]
shareware = true
reviewed = false

# decor.toml
[[decor]]
name = "TREE1"
group = "outdoor"
placement = "corner"
weight = 5
clearance = 256
blocking = true
shareware = "unknown"
reviewed = false

# themes.toml
[[theme]]
name = "dungeon"
wall_tiles    = [{ placeholder = true, note = "TODO grey brick" }]
floor_tiles   = [{ placeholder = true, note = "TODO flagstone" }]
ceiling_tiles = [{ placeholder = true, note = "TODO dark ceiling" }]
door_tile     = { placeholder = true, note = "TODO door" }
shade_range   = [-4, 8]
decor_groups  = ["dungeon"]
shareware     = "unknown"
reviewed      = false
```
A `placeholder = true` entry (or an omitted / empty tile list) is a draft marker: `generate` must refuse to use any theme containing placeholder or missing textures and say which entries need filling. Never use `picnum = 0` as that marker.

### 14.5 Loader validation rules
The loader has a **draft mode** and a **generate / strict mode**. `init-catalog` output must load: either draft mode treats the completeness rules below (every pickup kind, enemy tiers 1–3 usable at each difficulty, no placeholders, every theme has real wall/floor/ceiling/door tiles) as warnings rather than errors, or `init-catalog` emits stub entries so those completeness rules pass. `generate` always applies the strict rules (placeholders and missing required tiles are errors). Report all problems at once, not just the first.
- All referenced names resolve; all present (non-placeholder) `picnum` values are within the tile range of the target format.
- Weights > 0; tiers and difficulties in range; `clearance` >= 0; `shade_range` ordered.
- Every theme has at least one wall, floor and ceiling tile and a door tile.
- Every tier 1-3 has at least one enemy usable at each difficulty, and every pickup kind has at least one entry, otherwise generation could dead-end.
- Placeholder textures (`placeholder = true`, or a missing/empty wall, floor, ceiling or door tile) are an error at generation time, a warning in draft / `init-catalog` mode.
- With `--shareware`, filtering must leave every strict requirement above still satisfied, or fail with a clear message.

### 14.6 `init-catalog` subcommand: generate a starter catalog
Purpose: instead of generating a map, produce a draft catalog the user can tune later. It must be useful with only a `names.h`, and better with extra inputs.

```
cli init-catalog --names-h <path> --out catalogs/
    [--con <GAME.CON / DEFS.CON path>...]
    [--harvest-maps <dir or file list>]
    [--shareware-maps <dir or file list>]
    [--art <dir or TILES*.ART>...] # optional (milestone 8): harvest tilesiz.y into tile_height
    [--theme-name <name>]          # name for a single default theme (default: "default")
    [--merge]                      # keep existing reviewed=true entries, add only new names
    [--force]                      # overwrite existing files
    [--dry-run]                    # print what would be written
```

**Inputs and behavior**
1. **`names.h` (required):** parse every name -> picnum pair. Record the line as `source`.
2. **CON files (optional but recommended):** parse actor definitions (`actor`/`useractor` and related constructs, VERIFY syntax in the CON files) to identify which names are enemies and actors, and their basic properties where available (e.g. health). Defines are resolved across all `--con` files together, independent of file order, so one file can use a define from another; duplicate definitions keep the first in `--con` order (a different redefinition warns), cycles are errors naming file and line, expressions are rejected, and `include` lines are not followed (pass each file with `--con`). Actor tile tokens may be `names.h` names, CON `define` names, or decimal picnums. A CON define whose picnum has no `names.h` name uses the define name and is cached in `names.resolved.toml` (`con:<file>:<line>`); a bare decimal with no name uses its normalized decimal spelling. A differing CON/`names.h` value collision warns and `names.h` wins; two CON defines naming one picnum warn and the first in `--con` actor order keeps the name. This is the primary signal for `enemies.toml`.
3. **Name-pattern table (built in, easy to edit as data):** classifies pickups and decor by name patterns (e.g. names containing `AMMO`, `HEALTH`, `ACCESS`, `ARMOR`). Patterns live in a data file inside the repo, not in code. VERIFY every pattern against real names.
4. **Anything it cannot classify** goes to `unclassified.toml` with name, picnum and source, never silently guessed into a category.
5. **Defaults for tuning fields** (tier, weight, clearance, room_types, placement, blocking) come from conservative defaults plus simple rules (e.g. tier from health if known, else tier 2). All such entries are written with `reviewed = false` and `shareware = "unknown"`.
6. **Textures:** `names.h` rarely names wall and floor textures. Without extra inputs, the tool writes a theme skeleton with `placeholder = true` entries (no `picnum`) and `TODO` notes (which `generate` will refuse to use). With `--harvest-maps`, see below.
7. **`--harvest-maps` (optional, uses the map reader):** read real `.map` files (the user's own, never committed) and collect which wall, floor and ceiling picnums and which sprite picnums they actually use.
   - Produce one theme per source map (named after the map) with textures weighted by usage frequency, so the textures really are real assets that go together.
   - Use frequencies to set draft `weight` values for decor, pickups and enemies.
   - Set `source = "harvest:<mapname>"`.
8. **`--shareware-maps` (optional):** harvest from official shareware maps. Any asset that appears there is marked `shareware = true`. Assets not seen stay `"unknown"` (absence of evidence is not proof).
9. **Output rules:** deterministic (sorted by name/picnum), header comment in each file stating the tool version, inputs and date-free provenance, no overwriting without `--force`. `--merge` never modifies an entry with `reviewed = true`.
10. **Summary:** at the end, print counts per category, number of placeholders still to fill, number of unclassified names, and the next steps for the user (review in Mapster32, set `reviewed = true`).
11. **Result must load:** a catalog produced by `init-catalog` must load under 14.5 (draft mode or with stubs). `generate` still applies the strict rules, so it will refuse placeholder or incomplete catalogs until they are filled (e.g. via harvesting or review).

**Testing for `init-catalog`**
- Use a tiny synthetic `names.h` and CON snippet written for the tests (do not commit real game or engine files).
- Golden test: same inputs give byte-identical output.
- `--merge` test: reviewed entries survive untouched, new names are appended.
- Loader test: generated catalog loads, and the placeholder rule behaves as specified.
- Harvest test: build a small map with the writer, harvest it, and check the resulting theme and weights.

**Human step after running it:** open Mapster32, check enemies/pickups/decor/textures visually, correct tiers and flags, set `shareware` and `reviewed`, and delete or fix placeholders.
