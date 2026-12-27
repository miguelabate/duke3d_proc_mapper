# CLI reference

The binary is `duke3d-mapgen` (`cargo run -p cli -- <command> ...`). This page
documents every command and option, defaults, ranges, interactions, config
files, batch mode, and catalog harvesting. The same text is available from
`<command> --help`. Catalog fields are documented in
[docs/catalog-schema.md](catalog-schema.md). Duke 3D file formats (GRP, ART,
PALETTE.DAT, LOOKUP.DAT, TABLES.DAT, MAP, CON, names.h, audio, saves,
`.def`/`.grpinfo`) are documented in
[docs/duke3d-file-formats.md](duke3d-file-formats.md).

## Commands

| Command | Purpose |
|---|---|
| `generate` | Write one seeded BSP dungeon map, or a batch with `--count`. |
| `generate-room` | Write the hand-built single-room milestone-1 map (deterministic, no seed). |
| `generate-two-rooms` | Write the hand-built two-room/corridor milestone-2 map (deterministic, no seed). |
| `init-catalog` | Write a draft catalog from `names.h` and optional CON/map/ART inputs instead of a map. |
| `tile-gallery` | Render your own `TILES*.ART`/`PALETTE.DAT` into one local, self-contained HTML tile gallery (embedded PNGs). Post-M9 extra. |

## Exit codes and errors

- `0`: success.
- `2`: clap usage error (unknown command/option, wrong CLI value, missing a
  clap-required CLI flag for `generate-room`, `generate-two-rooms`, or
  `init-catalog`, or a malformed/reversed `tile-gallery --range` or bad
  `--min-size`).
- `1`: runtime or validation error (`anyhow` in the CLI, `thiserror` in the
  library): bad config file, invalid catalog, missing input path, generation
  or validation failure, missing `rooms`/`out` after config merging,
  `tile-gallery` invalid input combinations, malformed GRP/ART/PALETTE/catalog
  files, or an existing output file without `--force`.

No code path panics on user input. Config, catalog, and CLI errors name the
file/option/key they refer to. `generate` prints the seed it uses before
generation; usage/config errors are detected before the seed is drawn.

## `generate`

Writes a Build version 7 map with a seeded recursive-BSP layout of rectangular
rooms and corridors. Every room connection gets a thin closed `ST_20` door
where the geometry permits (64 Build units deep along the passage, 2 tiles
wide, `DOORTILE1` 152 by default). Player 1's start is the map header in the
top-left room (no `APLAYER` sprite); the exit is a nuke button in the room
farthest from the start on the room graph.

**Without `--catalog`** the map uses the verified fixture: `BRICK` 626 on
walls/floors/ceilings and `DOORTILE1` 152 on doors, no catalog sprites. It does
not read `catalogs/` even though SPEC.md lists that directory as a default;
`--catalog` is intentionally opt-in (see `docs/decisions.md`). With
`--catalog`, the strict loader runs, the selected theme's textures, shade range,
and visibility are applied, and enemies/pickups/decor are placed.

### Options

| Option | Default | Valid values / range | Purpose and interactions |
|---|---|---|---|
| `--seed <u64>` | omit -> draw from OS entropy | `u64` (0..=18446744073709551615) | Reproduction seed. Omitted: one `u64` is read from OS entropy, printed as `seed: ...`, and used for the run. Same seed + params + catalog = byte-identical output. Config key `seed` (non-negative TOML integer, max `i64::MAX`). |
| `--rooms <n>` | required (CLI or config) | `1..=1024` (classic sector limit) | Number of rectangular rooms. Required unless `rooms` is in `--config`. Config key `rooms`. |
| `--loops <n>` | `0` | integer `>= 0`; decimals rejected | Number of extra room-to-room connections after the spanning tree (a count, not a SPEC fraction). Generation fails cleanly if fewer can be routed without overlap. Config key `loops`. |
| `--room-size <min>-<max>` | `6-10` | tiles; `min >= 4`, `min <= max`, both fit `i32` | Room side range in tiles. `4` is the smallest side that fits a 2-tile doorway with a 1-tile shoulder on each side. Config key `room_size` (TOML string). |
| `--difficulty <1-5>` | `3` | `1..=5` | Scales enemy count/tier/eligibility and ammo/health/armor scarcity with `--catalog`. Without `--catalog` it is accepted but has no map effect. Config key `difficulty`. |
| `--enemies <0.0-1.0>` | derived from difficulty: `0.30, 0.475, 0.65, 0.825, 1.0` for difficulty 1..5 | finite number `0.0..=1.0` | Overrides the difficulty-implied enemy density. Requires `--catalog`. Config key `enemies`. |
| `--items <0.0-1.0>` | `0.65` | finite number `0.0..=1.0` | Pickup density; `0.0` suppresses pickups. Requires `--catalog`. Config key `items`. |
| `--decor <0.0-1.0>` | `0.65` | finite number `0.0..=1.0` | Decor density; `0.0` suppresses decor. Requires `--catalog`. Config key `decor`. |
| `--secrets <n>` | `0` | integer `>= 0` | Tags `n` unused interior rooms (not start/exit/key rooms) with secret sector lotag `32767`. Works with or without `--catalog`. Asking for more than fit is a clean error. Config key `secrets`. |
| `--keys` | off | flag | Enables one key + locked door per distinct `key_color` in `pickups.toml`; places key pickups reachable before their locks, one wall-aligned `ACCESSSWITCH` sprite per lock, and validates key-before-lock. Requires `--catalog` with at least one `kind = "key"` entry. Config key `keys` (bool). |
| `--catalog <dir>` | none (fixture) | existing directory | Opt-in catalog directory. Enables strict loading, theme application, population, and all flags below that require a catalog. Config key `catalog` (path relative to config file). |
| `--theme <name>` | catalog's first theme in file order | existing theme name after shareware filtering | Selects the theme and its decor-group filter. Requires `--catalog`. Unknown names error listing known themes. Config key `theme`. |
| `--shareware` | off | flag | Keeps only entries with `shareware = true` and re-checks strict completeness; gaps after filtering are errors. `"unknown"` is filtered out. Requires `--catalog`. Config key `shareware` (bool). |
| `--strict-catalog` | off (one warning summary) | flag | Fails if any used catalog entry is `reviewed = false`. Requires `--catalog`. Config key `strict_catalog` (bool). |
| `--names-h <path>` | `<catalog>/names.resolved.toml` when present | existing file | Parses this `names.h` to resolve sprite names. If `<catalog>/names.resolved.toml` is also present, it fills in names absent from `names.h` (for example CON-defined actor tile names from an older names.h); `names.h` wins a same-name conflict. Requires `--catalog`. Config key `names_h` (path relative to config file). |
| `--config <file>` | none | existing TOML file | Supplies any `generate` options from a TOML file. CLI flags override config; config overrides defaults. Cannot itself appear inside the config. Path is relative to the current working directory. |
| `--count <n>` | `1` | integer `>= 1` | Number of maps to generate. `1` writes the exact `--out` file; `> 1` treats `--out` as a directory and writes deterministic seed-named files (see Batch mode). `0` is rejected. Config key `count`. |
| `--out <path>` | required (CLI or config) | file path (`count = 1`) or directory (`count > 1`) | Output location. Parent directories are created. Required unless `out` is in `--config`. Config key `out` (path relative to config file). |

### Option interactions

- `--enemies`, `--items`, `--decor`, `--theme`, `--keys`, `--shareware`,
  `--strict-catalog`, and `--names-h` **require `--catalog`** and are rejected
  before a seed is drawn/printed if no catalog is active.
- `--difficulty` without `--catalog` is accepted (the documented command uses
  it) but cannot change the fixture map.
- `--keys` needs a catalog containing at least one `pickup` row with
  `kind = "key"` and a valid `key_color`.
- `--theme` does not excuse a broken sibling theme from strict completeness;
  only the `reviewed` check is narrowed to the selected theme (plus decor in
  its `decor_groups`).
- `--shareware` excludes any entry whose `shareware` is not `true`; if that
  leaves a theme, enemy tier 1-3 at some difficulty, or pickup kind uncovered,
  the load fails with that gap listed.
- `--strict-catalog` converts unreviewed entries that would be used into
  errors; without it, the loader prints one summary warning naming the files.
- `--secrets` without `--catalog` still tags sectors; without a catalog there
  are no catalog sprites in secret rooms.
- `--count > 1` changes the meaning of `--out` from a file path to a directory.
- `--names-h` is authoritative over `<catalog>/names.resolved.toml` for same-name conflicts, but the cached table still supplies names that `names.h` does not define. This lets a catalog drafted from an older `names.h` plus CON-defined actor tile names load with either name source.

### Config file (`--config`)

`--config <file>` loads a UTF-8 TOML file. Keys are the snake_case names of
the long options (the `--` is dropped and `-` becomes `_`):

```toml
# out/dungeon.toml
seed = 1
rooms = 10
loops = 2
room_size = "6-10"
difficulty = 3
enemies = 0.65       # optional; requires catalog
items = 0.65         # optional; requires catalog
decor = 0.65         # optional; requires catalog
secrets = 1
keys = true
catalog = "catalogs"
theme = "fixture"
shareware = false
strict_catalog = false
names_h = "names.h"
out = "maps/dungeon.map"
count = 1
```

Rules:

- **Unknown keys are errors.** Both unknown keys and invalid values name the
  config file and key (unknown-key errors also list the allowed keys). TOML
  syntax errors and duplicate keys name the file.
- **Values use the same ranges as CLI flags.** Errors name the file and key,
  for example: `out/bad.toml: key \`difficulty\`: difficulty must be from 1 to 5, got 9`.
- **Precedence:** explicit CLI flag > config value > built-in default.
  Required options (`rooms`, `out`) may come from either the CLI or the config;
  if neither supplies them, the error names both.
- **Paths in the config are relative to the config file's directory.** This
  applies to `catalog`, `names_h`, and `out`. Absolute paths are kept as-is.
  Paths passed as CLI flags stay relative to the current working directory.
- **Booleans**: `keys`, `shareware`, and `strict_catalog` take `true`/`false`.
  The CLI flags only turn an option on (there is no `--no-keys` form): passing
  the flag overrides a config value of `false`; omitting it keeps the config
  value (or `false` if absent). To turn off a `true` config value, edit the
  config or use a different config file.
- **`config` is not a config key.** It is an unknown key if written inside the
  file.
- **Types:** `room_size` is a string `"<min>-<max>"`. `seed` is a non-negative
  TOML integer (`0..=9223372036854775807`; TOML integers are signed 64-bit, so
  use `--seed` for larger `u64` values). Densities accept TOML integers or
  floats in `0.0..=1.0` (for example `decor = 1` or `decor = 0.5`). `count`,
  `rooms`, `loops`, `difficulty`, and `secrets` are integers. The string keys
  `theme`, `catalog`, `names_h`, and `out` must not be empty.
- Config values are validated even if a CLI flag overrides them: a broken
  config is reported instead of silently ignored.

### Batch mode (`--count`)

- `--count 1` (the default) is the original single-file behavior: `--out` is
  the exact `.map` path written.
- `--count n` with `n > 1` treats `--out` as a directory. It creates the
  directory if needed and rejects an existing regular file clearly.
- Each map is generated and validated by the library **before** it is written.
  If a map fails, the command exits with an error; maps already written for
  earlier indices remain on disk.
- **Seed derivation:** map index `i` (0-based, `0..count-1`) uses
  `derived_seed = base_seed.wrapping_add(i as u64)`. With `--seed 7 --count 3`
  the maps use seeds 7, 8, and 9. Without `--seed`, the base seed is drawn from
  OS entropy and printed as usual; the derived seeds are then deterministic
  from it. Same base seed + params + catalog reproduces the batch byte for
  byte.
- **File naming:** `<out>/map-<index:04>-seed-<derived_seed>.map`, with
  `index` 1-based and padded to at least 4 digits (for example
  `map-0001-seed-7.map`, `map-0002-seed-8.map`). Seeds are decimal without
  padding.
- The catalog is loaded once and reused for every map; theme, shareware, and
  strict-catalog filtering apply to the whole batch.
- `--count 0` is rejected with a clear error and writes nothing.

### Examples

```sh
# The documented command (no catalog: fixture tiles, no catalog sprites).
duke3d-mapgen generate --seed 1 --rooms 10 --difficulty 3 --out out/test.map

# Extra loop corridors.
duke3d-mapgen generate --seed 1 --rooms 10 --loops 2 --out out/loops.map

# Catalog population with difficulty and density controls.
duke3d-mapgen generate --seed 1 --rooms 10 --difficulty 5 --catalog catalogs/ \
  --enemies 0.8 --items 0.5 --decor 0.4 --out out/dense.map

# Theme, keys, and a secret room.
duke3d-mapgen generate --seed 1 --rooms 10 --catalog catalogs/ --theme fixture \
  --keys --secrets 1 --out out/m8_keys_secrets.map

# Batch of three maps, seeds 7, 8, 9, into out/batch/.
duke3d-mapgen generate --seed 7 --rooms 10 --count 3 --out out/batch

# Config file, with one CLI override.
duke3d-mapgen generate --config out/dungeon.toml
duke3d-mapgen generate --config out/dungeon.toml --difficulty 5 --out out/hard.map
```

## `generate-room`

Writes the milestone-1 hand-built single-room map. Deterministic: no seed, no
RNG, no catalog. One clockwise rectangular sector 8 tiles wide, 256 editor
pixels tall; player start in the map header (no `APLAYER` sprite); a nuke
button (picnum 142) on the east wall, 8 pixels above the floor, 1 Build unit in
front of the wall. Uses `BRICK` 626 on all surfaces. The library validates
before the CLI writes.

| Option | Default | Valid values | Purpose |
|---|---|---|---|
| `--out <path>` | required | file path | Output `.map` path. Parent directories are created. Required by clap. |

```sh
duke3d-mapgen generate-room --out out/room.map
```

The output is byte-identical to `tests/golden/single_room.map`.

## `generate-two-rooms`

Writes the milestone-2 hand-built map. Deterministic: no seed, no RNG, no
catalog. Two 8-tile rooms joined by a 4-tile corridor; each joined wall is
split into left, portal, and right segments; player start is the header in the
first room facing `+X`; the exit is a nuke button in the far room. Uses `BRICK`
626.

| Option | Default | Valid values | Purpose |
|---|---|---|---|
| `--out <path>` | required | file path | Output `.map` path. Parent directories are created. Required by clap. |

```sh
duke3d-mapgen generate-two-rooms --out out/two_rooms.map
```

The output is byte-identical to `tests/golden/two_rooms.map`.

## `init-catalog`

Writes a draft catalog instead of a map. Every drafted row is
`reviewed = false`; `shareware` is `"unknown"` unless a shareware map contained
that picnum. The tool never guesses a category: names that match no CON enemy
row and no pattern go to `unclassified.toml`. Output is deterministic (sorted,
date-free) and is six files: `themes.toml`, `enemies.toml`, `pickups.toml`,
`decor.toml`, `unclassified.toml`, and `names.resolved.toml`. It does **not**
write `rooms.toml`; `generate` uses the built-in room budgets then.

### Options

| Option | Default | Valid values | Purpose and interactions |
|---|---|---|---|
| `--names-h <path>` | required | existing `names.h` file | Parses `#define NAME <decimal>` lines (decimal only, comments/blank lines allowed). Required by clap. Every name is cached in `names.resolved.toml`, along with CON-defined actor tile names that `names.h` does not define. |
| `--out <dir>` | required | directory path | Output directory. Created if needed; an existing non-directory is an error. Required by clap. |
| `--con <path>` | none | repeatable CON file | Scans CON `actor`/`useractor`. Only `useractor` types with badguy bits (`enemy`/`enemystayput`) become enemies; classic `actor` is not an enemy. Without `--con`, `enemies.toml` is empty. Actor tile tokens may be `names.h` names, CON `define` names, or decimal picnums; a CON define without a `names.h` name uses the define name and is cached in `names.resolved.toml`. Repeat for `GAME.CON`, `DEFS.CON`, `USER.CON`, etc.; defines are resolved across all `--con` files together, independent of order (see CON defines below). `include` lines are warned about, not followed. |
| `--harvest-maps <path>` | none | repeatable `.map` file or directory | Harvests user-supplied version 7 maps: one theme per map named after its file stem, texture weights by usage, sprite weights/sources for picnums seen. Directories read `*.map` in that directory only, sorted. See Harvest mode. |
| `--shareware-maps <path>` | none | repeatable `.map` file or directory | Harvests like `--harvest-maps` and also sets `shareware = true` on every picnum that appears (sprites, walls, floors, ceilings). Assets not seen stay `"unknown"`. Same file in both lists is read once and marked shareware. |
| `--art <path>` | none | repeatable directory of `*.ART` or explicit ART files | Reads Build ART v1 headers and copies `tilesiz[picnum].y` into `tile_height` on drafted decor rows. Directory contributes `*.ART` sorted; later sources override duplicate picnums. Unmatched decor warns and omits `tile_height`. User-supplied files only; no ART/GRP is committed. |
| `--theme-name <name>` | `default` | non-empty string | Name of the placeholder skeleton theme written when no harvested map has that file stem. If a harvested map label equals it, that harvested theme replaces the skeleton. |
| `--patterns <path>` | search upward from the current working directory for `data/name-patterns.toml` (up to 8 levels) | existing TOML pattern table | Overrides the pattern table. Without it, run from the repo root or a subdirectory of it; elsewhere pass this option. Patterns classify pickups/decor by name; first match in file order wins. See `docs/catalog-schema.md`. |
| `--merge` | off | flag | Keeps existing file text/rows and appends only names (or theme names) not already present. Never rewrites a `reviewed = true` row (or any existing row). `names.resolved.toml` is rebuilt from this run's `names.h`, CON-only actor tile names, plus old names they do not define. An old unclassified name is not promoted. |
| `--force` | off | flag | Replaces the six output files fresh. Without `--force` or `--merge`, any existing output file is an error and nothing is written. If both `--merge` and `--force` are passed, merge wins and a warning is printed. |
| `--dry-run` | off | flag | Prints each output path and body plus the summary; does not create `--out` or write files. Still validates inputs and enforces the overwrite check (use `--force`/`--merge` to preview over existing files). |

### CON defines

All `--con` files are parsed as one pool. Every `define NAME VALUE` directive
from every file is collected first; the names are then resolved together with
repeated passes, and only then are `actor`/`useractor` blocks read using the
combined table. This makes cross-file references work in any `--con` order:
`USER.CON` may use `NO`/`YES` from `DEFS.CON`, and `GAME.CON` may use strength
defines such as `TROOPSTRENGTH` from `USER.CON`, even when `GAME.CON` is passed
first. Chains through several files work too.

- Values are decimal integers or another define. Expressions (`1+2`, `A+B`)
  are rejected; each error names the file and line.
- Define cycles (including cycles spanning files) are errors that name the
  file and line of each define in the cycle. Unresolvable names report that
  the value is not a decimal integer or a known define.
- Duplicates keep the **first** definition in `--con` command-line order
  (then earlier line within a file); resolution itself does not depend on
  that order. A later redefinition with a different value warns and keeps the
  first value; the same value is quiet. A redefinition that names another
  define is resolved before it is compared.
- `include` / `#include` are not followed: the tool warns naming the included
  file. Pass each needed file with `--con`.
- **Actor tiles.** `actor`/`useractor` tile tokens may be `names.h` names,
  CON `define` names, or decimal picnums. A CON define whose picnum has no
  `names.h` name is not an error: the define name counts as the tile's name
  (for example `define ONFIRE 5152` + `actor ONFIRE ...` drafts `ONFIRE` with
  `picnum = 5152`), and the pair is cached in `names.resolved.toml` with
  `source = "con:<file>:<line>"`. When a `names.h` name already owns that
  picnum, the `names.h` name is used (existing alias behavior, no duplicate
  name in the cache).
- **Bare decimal tiles.** A decimal tile with a `names.h`/CON owner resolves
  to that owner. With no name at all, the normalized decimal spelling is used
  as the name (for example `actor 5152` drafts name `"5152"`, picnum 5152,
  cached in `names.resolved.toml`), so such an actor never fails validation.
- **Collisions and duplicates (warnings only).** An actor tile whose token is
  a `names.h` name but also a CON define with a different value warns and
  uses the `names.h` picnum (for example a stale CON `define`). Two CON
  defines naming the same picnum with no `names.h` owner warn; the first
  actor in `--con` order names the picnum and later tokens reuse that name
  (and a repeated actor block keeps the first, as before). Determinism comes
  from input order: `--con` flag order, then file line order.

### Outputs and what each contains

| File | Written by `init-catalog` | Consumed by `generate` | Contents |
|---|---|---|---|
| `themes.toml` | yes | yes | One `[[theme]]` per harvested map (named after the map file stem) plus the skeleton theme if needed. Wall/floor/ceiling tiles weighted by usage; `door_tile` placeholder; `shade_range = [-4, 8]`; `decor_groups = ["fixture"]`; `source = "harvest:<map>"` or `"init-catalog:skeleton"`. |
| `enemies.toml` | yes | yes | Rows only from CON `useractor` enemy/enemystayput. Tier from strength buckets (unknown = 2; 1-40 = 1, 41-80 = 2, 81-150 = 3, 151-400 = 4, 401+ = 5); `min_difficulty = tier` for tier 3+, else 1; tier 5 gets `max_per_map = 1`; clearance 512; rooms `monster_den`/`trap`; weight 1 or harvested count. |
| `pickups.toml` | yes | yes | Pattern-matched pickup rows. Per-kind defaults for scarcity/uniqueness/room types; key rows get the pattern's `key_color`; weight 1 or harvested count. |
| `decor.toml` | yes | yes | Pattern-matched decor rows. Blocking decor clearance 512, others 256; placement from pattern/default `scatter`; `tile_height` only from `--art`; weight 1 or harvested count. |
| `unclassified.toml` | yes | **no** (ignored) | Names from `names.h` and CON-only actor tiles matching no CON enemy or pattern, with name, picnum, source, shareware, `reviewed = false`. |
| `names.resolved.toml` | yes | yes (sole table without `--names-h`; fallback for missing names with `--names-h`) | Every `names.h` name -> picnum plus CON-only actor tile names (and decimal fallback names), sorted, with `names.h` or `con:<file>:<line>` source. |
| `rooms.toml` | no | yes (optional) | Not generated; `generate` uses built-in budgets unless you add one. |

The summary printed at the end reports enemies, pickups, decor, themes,
placeholder count, unclassified count, and (for `--merge`) appended and
kept-reviewed counts, followed by next steps for review.

### Harvest mode (worked example)

Harvest mode reads your own maps (never commit game maps/ART/GRP) and turns
what they actually use into a draft catalog that lines up with real assets.

**Inputs**

- `names.h` (always required): every `#define` becomes a potential row and is
  cached in `names.resolved.toml`. It supplies the names for sprites and the
  `source` line provenance. CON-defined actor tile names absent from `names.h`
  are added to the cache with `con:<file>:<line>` provenance.
- `--con` (optional): `useractor` actor blocks identify enemies. Without a CON
  file, no name is classified as an enemy, so `enemies.toml` is empty (patterns
  never classify enemies). Defines are resolved across all `--con` files as
  one pool, independent of `--con` order (see CON defines above); `include`
  lines are warned about, not followed.
- `data/name-patterns.toml` (or `--patterns`): classifies pickups and decor by
  name pattern. First match in file order wins; unmatched names go to
  `unclassified.toml`. Without `--patterns`, `init-catalog` finds
  `data/name-patterns.toml` by searching upward from the current working
  directory (up to 8 levels). Run harvest commands from the repo root, or pass
  `--patterns <path>`; otherwise the command fails with
  `could not find data/name-patterns.toml by walking up from the working directory`.
- `--harvest-maps <path>`: a version 7 `.map` file (or a directory of `*.map`
  files, non-recursive, sorted). Each file's stem becomes a theme name and a
  `harvest:<stem>` source label; duplicate stems are an error.
- `--shareware-maps <path>`: same map inputs, additionally marking every
  picnum contained in those maps `shareware = true`. Absence stays `"unknown"`
  (absence is not proof). Passing the same file in both lists reads it once and
  marks it shareware.
- `--art <path>`: a directory of `*.ART` files (sorted) or explicit
  `TILES*.ART` files. Build ART v1 headers are parsed; `tilesiz[picnum].y` for
  non-empty tiles (width and height nonzero) becomes `tile_height` on matching
  drafted decor rows. Later sources override duplicate picnums. No other ART
  data (pixels, `picanm`) is read; no ART/GRP is copied or committed.

**What harvesting fills**

- **Themes:** one `[[theme]]` per harvested map, named after its file stem.
  - `wall_tiles` counts every wall `picnum` plus every non-zero `overpicnum`
    (0 is the editor's unused mask). `floor_tiles` counts every sector's
    `floor_picnum`; `ceiling_tiles` counts every sector's `ceiling_picnum`.
  - Each tile gets `weight = count` and `note = "harvested <kind> picnum N"`.
    If a category has no tiles (for example a map with no walls), the theme
    writes one `placeholder = true` tile instead of an empty list.
  - `door_tile` is always a placeholder (`harvest does not guess a door
    lotag`); door faces currently appear in `wall_tiles` because harvesting
    does not distinguish sector lotags.
  - `shareware = true` if the map came from `--shareware-maps`, otherwise
    `"unknown"`. `source = "harvest:<mapstem>"`. `shade_range = [-4, 8]` and
    `decor_groups = ["fixture"]` are skeleton defaults.
- **Sprite weights and provenance:** for every drafted enemy, pickup, decor,
  and unclassified row whose picnum appears in at least one harvested map:
  - `weight` becomes the **total** sprite count for that picnum across all
    harvested maps (for enemies/pickups/decor; unclassified has no weight).
  - `source` becomes `"harvest:<best-map>"`, where `<best-map>` is the map
    with the largest single-map count for that picnum (sorted label on ties).
  - `shareware` becomes `true` if any `--shareware-maps` map contained the
    picnum. Rows not seen keep weight 1 and `shareware = "unknown"`.
- **ART heights:** for each drafted decor row, if `--art` supplied a height for
  its picnum, `tile_height` is written; otherwise it is omitted and a warning
  names the decor row and picnum. The header records `art=...` only when
  `--art` was passed (so no-art goldens stay stable).

**Worked example** (all map files below are generated by the tool itself, so
no game assets are involved). Run it from the repo root: `init-catalog` finds
`data/name-patterns.toml` by searching upward from the current working
directory. From any other directory, pass
`--patterns /path/to/repo/data/name-patterns.toml` to step 3.

```sh
# 1. Make two small maps to harvest. Use the shipped catalog so sprites appear.
duke3d-mapgen generate --seed 1 --rooms 6 --catalog catalogs/ --keys \
  --out out/example/maps/dungeon.map
duke3d-mapgen generate --seed 2 --rooms 4 --catalog catalogs/ \
  --out out/example/shareware/sw.map

# 2. A tiny synthetic CON fragment so one name is classified as an enemy.
printf 'useractor enemy LIZTROOP 30\nenda\n' > out/example/actors.con

# 3. Build the draft catalog from names.h + CON + harvested map + shareware map.
duke3d-mapgen init-catalog \
  --names-h vendor-ref/eduke32/source/duke3d/src/names.h \
  --con out/example/actors.con \
  --harvest-maps out/example/maps/dungeon.map \
  --shareware-maps out/example/shareware/sw.map \
  --out out/example/catalog
```

Summarized output (the command prints the six file paths plus; `themes: 3` is
the two harvested map themes plus the default skeleton theme because no
harvested map is named `default`):

```text
wrote 6 files in out/example/catalog
init-catalog summary
  enemies: 1
  pickups: 33
  decor: 43
  themes: 3
  placeholders: 6
  unclassified: 695
next: Review each drafted entry in Mapster32's tile selector, ...
```

Short excerpts of the resulting files (abridged; real files include every
classified row):

```toml
# out/example/catalog/themes.toml
[[theme]]
name = "dungeon"                              # file stem of harvested map
wall_tiles = [
    { picnum = 152, note = "harvested wall picnum 152", weight = 30 },
    { picnum = 626, note = "harvested wall picnum 626", weight = 54 },
]
floor_tiles = [
    { picnum = 626, note = "harvested floor picnum 626", weight = 16 },
]
ceiling_tiles = [
    { picnum = 626, note = "harvested ceiling picnum 626", weight = 16 },
]
door_tile = { placeholder = true, note = "TODO door texture (harvest does not guess a door lotag)" }
shade_range = [-4, 8]
decor_groups = ["fixture"]
shareware = "unknown"                         # sw.map theme has shareware = true
reviewed = false
source = "harvest:dungeon"
```

```toml
# out/example/catalog/enemies.toml (from the synthetic CON useractor)
[[enemy]]
name = "LIZTROOP"
tier = 1
min_difficulty = 1
weight = 8                                    # total count in dungeon.map
clearance = 512
room_types = ["monster_den", "trap"]
shareware = true                              # seen in sw.map (--shareware-maps)
reviewed = false
source = "harvest:dungeon"
```

```toml
# out/example/catalog/pickups.toml
[[pickup]]
name = "SHOTGUNAMMO"
kind = "ammo"
weight = 9                                    # count across harvested maps
scarcity_with_difficulty = true
room_types = ["treasure", "monster_den"]
unique_per_map = false
shareware = true
reviewed = false
source = "harvest:dungeon"

# out/example/catalog/decor.toml
[[decor]]
name = "TREE1"
group = "fixture"
placement = "scatter"
weight = 18
clearance = 512
blocking = true
shareware = true
reviewed = false
source = "harvest:dungeon"
```

```toml
# out/example/catalog/unclassified.toml (not read by generate)
[[unclassified]]
name = "LIZMAN"
picnum = 2120
source = "harvest:dungeon"
shareware = true
reviewed = false
```

```toml
# out/example/catalog/names.resolved.toml (sorted name -> picnum cache)
[[name]]
name = "ACCESSCARD"
picnum = 60
source = "names.h:66"
```

Add ART heights for decor from files you own:

```sh
duke3d-mapgen init-catalog \
  --names-h vendor-ref/eduke32/source/duke3d/src/names.h \
  --con out/example/actors.con \
  --harvest-maps out/example/maps/dungeon.map \
  --art /path/to/TILES000.ART \
  --out out/example/catalog_with_art
```

The matching decor row then gains `tile_height = 127` (for example `TREE1`)
and the header records `art=".../TILES000.ART"`; rows with no matching tile
print `warning: decor \`NAME\` (picnum N) has no height in the supplied ART
files; tile_height is omitted`. `generate` warns about those missing heights
and skips them via the conservative 512 px fallback.

**How the draft feeds `generate`:** the harvested draft is intentionally not
strict-valid yet. `generate --catalog out/example/catalog` runs the strict
rules and refuses it while the theme `door_tile` placeholder remains (and
until every pickup kind and enemy tiers 1-3 at every difficulty are covered).
Review the files in Mapster32's tile selector, fill the door tile and any
other placeholders, correct tiers/flags, set `shareware` from a shareware GRP
and `reviewed = true` on entries you checked, then run:

```sh
duke3d-mapgen generate --seed 1 --rooms 10 --difficulty 3 \
  --catalog out/example/catalog --theme dungeon --out out/example/play.map
```

`names.resolved.toml` lets that command resolve names without `--names-h`.
See [docs/catalog-schema.md](catalog-schema.md) for every field and
[docs/needs-human-check.md](needs-human-check.md) for the review checklist.

### Examples

```sh
# Preview a draft from names.h only (placeholder theme, no enemies without CON).
duke3d-mapgen init-catalog \
  --names-h vendor-ref/eduke32/source/duke3d/src/names.h \
  --out out/draft-catalog --dry-run

# Write a draft with CON enemies and harvested maps. Defines may cross files
# (for example GAME.CON using strength defines from USER.CON).
duke3d-mapgen init-catalog --names-h names.h \
  --con GAME.CON --con DEFS.CON --con USER.CON \
  --harvest-maps out/room.map --out out/draft-catalog

# Update an existing catalog without touching reviewed rows.
duke3d-mapgen init-catalog --names-h names.h --out catalogs/ --merge

# Replace existing draft files completely.
duke3d-mapgen init-catalog --names-h names.h --out out/draft-catalog --force
```

## `tile-gallery`

Renders tile art from **your own** game files into one local, self-contained
HTML gallery so you can look at each texture/sprite, see its picnum, name, and
size, and pick `picnum` values for `themes.toml` or names for sprite catalogs.
The command reads your inputs at runtime and writes one HTML file with each
tile embedded as a base64 PNG data URI. It downloads nothing, uses no CDN or
external URL, and does not copy any game data into the repository.

**Copyright and privacy:** the generated HTML contains decoded game art from
your files. It is for **local use only**. Do **not** commit, publish, or
redistribute it. The default output lives under git-ignored `/out/`, and
`*.gallery.html` is also git-ignored (see `.gitignore`). No ART/GRP/PALETTE
files are ever committed; the repository contains only the tool, synthetic
tests, and docs.

### Inputs (choose one mode)

| Mode | Options | Behavior |
|---|---|---|
| GRP container | `--grp <DUKE3D.GRP>` | Reads `TILES*.ART` and `PALETTE.DAT` from inside the Build GRP container. Entries are looked up case-insensitively, matching the engine; `TILES*.ART` are applied in name order. |
| Separate files | `--art <path>... --palette <PALETTE.DAT>` | `--art` is repeatable: each path is a directory of `*.ART` files (read non-recursively, sorted) or an explicit ART file. `--palette` is required with `--art`. |

- `--grp` **cannot** be mixed with `--art` or `--palette`; mixing is a clear
  runtime error (exit 1). `--palette` without `--art` (and without `--grp`)
  is also an error. Passing neither `--grp` nor `--art` is an error.
- Duplicate picnums across ART sources use engine load order: the later source
  wins (later `TILES###.ART` in a GRP or directory, or later explicit `--art`
  path). See `docs/decisions.md` and `docs/verify.md`.
- Build ART v1 requires the `artversion = 1` header (with optional `BUILDRAT`
  magic), tile ranges within `MAXUSERTILES`, `tilesizx`/`tilesizy`, `picanm`,
  and column-major palette-index pixels. Empty `0x0` tiles are skipped and
  counted in the summary. Palette index `255` is transparent (alpha 0).
  `PALETTE.DAT`'s first 768 bytes are 256 6-bit RGB triples (R, G, B), scaled
  exactly like EDuke32 (`v << 2`, i.e. `v * 4`); white is `252`, not `255`.
  `picanm` animation number/type/speed are decoded and shown on cards.

### Options

| Option | Default | Valid values | Purpose and interactions |
|---|---|---|---|
| `--grp <DUKE3D.GRP>` | none | existing GRP file | Read `TILES*.ART` and `PALETTE.DAT` from the container. Case-insensitive lookup. Cannot be combined with `--art` or `--palette`. Use your own legally obtained file. |
| `--art <path>` | none | repeatable directory of `*.ART` or ART file | Read ART v1 tiles. A directory contributes its `*.ART` files sorted; explicit files apply in argument order. Requires `--palette`; cannot be combined with `--grp`. Later sources override duplicate picnums. |
| `--palette <PALETTE.DAT>` | none | existing file, at least 768 bytes | 6-bit RGB palette; first 768 bytes scaled by `v << 2`. Required with `--art`; rejected with `--grp`. |
| `--out <file.html>` | `out/tile-gallery.gallery.html` | writable file path | Output HTML file. Parent directories are created. Existing files are an error unless `--force`; an existing directory is always an error. Contains game art: keep local. |
| `--names-h <path>` | `<catalog>/names.resolved.toml` when `--catalog` has it | existing name table | Accepts either `names.h` (`#define NAME <decimal>`) or a `names.resolved.toml` `[[name]]` table. Labels tiles with every name that maps to the picnum (names are sorted and searchable). Overrides the catalog's `names.resolved.toml`; unresolved catalog sprite names warn and are skipped rather than failing the run. Without `--names-h`, the catalog cache labels CON-defined names too. Unknown/unparseable name files fail clearly. |
| `--catalog <dir>` | none | existing catalog directory | Reads `themes.toml` (`wall_tiles`, `floor_tiles`, `ceiling_tiles`, `door_tile` raw `picnum` fields), `decor.toml`, `enemies.toml`, and `pickups.toml` (sprite rows resolved by `name` through the name table). Marks referenced cards with a `catalog` badge and lists the catalog file/entry for each tile. Also supplies labels from `names.resolved.toml` unless `--names-h` overrides. Draft placeholders/missing files are tolerated; malformed TOML is an error; unresolved sprite names warn and are skipped. Adds the "catalog tiles only" filter. |
| `--range <start>-<end>` | all tiles | inclusive picnums `0..=30719`, `start <= end` | Keep only picnums in the inclusive range. Malformed/reversed/out-of-range values are clap usage errors (exit 2). |
| `--min-size <pixels>` | `0` | unsigned integer (`u16`) | Skip tiles whose width **or** height is below this many pixels. Default 0 keeps every non-empty tile. Negative/non-numeric values are usage errors (exit 2). |
| `--force` | off | flag | Overwrite an existing output file. Without it, an existing `--out` is an error and nothing is written. |

### Output

One self-contained HTML file:

- A responsive grid of cards. Each card shows the embedded PNG
  (`image-rendering: pixelated`, `loading="lazy"`), the picnum, the name(s) if
  known (`(no name)` otherwise), `W × H px`, animation info when `picanm`
  requests it (for example `anim: 4 frames, forward, speed 3`), and — with
  `--catalog` — a `catalog` badge listing each `file: entry` reference.
- Header instructions use the real schema fields from
  [docs/catalog-schema.md](catalog-schema.md): in `themes.toml`,
  `wall_tiles`/`floor_tiles`/`ceiling_tiles` are lists of tile tables with
  `picnum`, and `door_tile` is a tile table with `picnum`; in `decor.toml`,
  `enemies.toml`, and `pickups.toml`, entries refer to tiles by their
  `names.h` `name`.
- A search box filters by picnum or name; "Named tiles only" shows named
  tiles; when `--catalog` was supplied, "Catalog tiles only" shows marked
  tiles. Clicking a card (or focusing and pressing Enter/Space) copies its
  picnum, with a textarea/`execCommand` fallback (and `prompt` last resort) for
  `file://` where the clipboard API is unavailable.
- No external URLs, no CDN, no network requests. All dynamic text (names and
  catalog labels) is HTML-escaped. Same inputs produce byte-identical HTML.
- The command prints a summary to stdout:

  ```text
  tiles written: 1411
  tiles skipped: 520 (empty: 500, filtered: 20)
  wrote out/tile-gallery.gallery.html
  reminder: out/tile-gallery.gallery.html embeds decoded game art from your own files; it is for local use only and must not be committed or redistributed.
  ```

  (`tiles skipped` is `empty + filtered`; empty counts 0x0 ART slots skipped
  across all ART files read, filtered counts non-empty tiles rejected by
  `--range`/`--min-size`.)

### Worked example

```sh
# Every tile from your own DUKE3D.GRP, with labels from the catalog's names
# cache and catalog-usage marks:
cargo run -p cli -- tile-gallery \
  --grp /path/to/DUKE3D.GRP \
  --catalog catalogs/ \
  --names-h vendor-ref/eduke32/source/duke3d/src/names.h \
  --out out/my-tiles.gallery.html

# Separate ART files and palette, filtered to the first 1024 picnums and at
# least 32x32 pixels:
cargo run -p cli -- tile-gallery \
  --art /path/to/duke3d/ \
  --palette /path/to/PALETTE.DAT \
  --catalog catalogs/ \
  --range 0-1023 --min-size 32 \
  --out out/tiles.gallery.html

# Overwrite an existing gallery after regenerating it:
cargo run -p cli -- tile-gallery --grp /path/to/DUKE3D.GRP --force
```

Open `out/tile-gallery.gallery.html` in a local browser. When you find a tile
you want, click its card to copy the picnum into `themes.toml`, or use the
printed `names.h` name in `decor.toml`/`enemies.toml`/`pickups.toml`. Remember
the HTML contains your game's art: keep it in `out/` or another local folder and
never commit or redistribute it.
