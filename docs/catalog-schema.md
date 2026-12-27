# Catalog schema

This reference documents every file, field, default, range, and generation
effect used by the catalog loader and `init-catalog`. It matches the serde
structs and validation in `crates/mapgen/src/catalog/` (`parse.rs`, `check.rs`,
`names.rs`, `patterns.rs`, `init.rs`). The CLI reference is
[docs/cli.md](cli.md).

All catalog files are UTF-8 TOML. **Unknown fields are rejected**
(`deny_unknown_fields`) so a typo is an error rather than a silently ignored
knob. Problems are reported together where possible and name the file, line,
field, and entry.

A catalog directory (`--catalog <dir>`) contains:

```text
catalogs/
  themes.toml           texture sets (required for strict generation)
  enemies.toml          enemy sprites (required for strict generation)
  pickups.toml          pickup sprites (required for strict generation)
  decor.toml            decorative sprites (optional file)
  rooms.toml            per-room-type budgets (optional file)
  names.resolved.toml   cached name -> picnum table (alternative or fallback to --names-h)
  unclassified.toml     written by init-catalog; ignored by generate
```

`generate` reads `themes.toml`, `enemies.toml`, `pickups.toml`, `decor.toml`,
`rooms.toml` (if present), and the name table: `--names-h`, `names.resolved.toml`
when `--names-h` is omitted, or both when `--names-h` is passed and the cache
exists (`names.h` wins same-name conflicts; the cache fills names absent from
`names.h`).
`init-catalog` writes six files (`themes.toml`, `enemies.toml`, `pickups.toml`,
`decor.toml`, `unclassified.toml`, `names.resolved.toml`); it does not write
`rooms.toml`.

## Loader modes and shared rules

Two modes share the same schema checks:

- **Draft mode** (used when loading an `init-catalog` draft): completeness and
  placeholder problems are warnings.
- **Strict mode** (`generate`): completeness and placeholder problems are
  errors. `--shareware` drops every entry whose `shareware` is not `true`, then
  applies the strict completeness rules again; any gap after that filter is an
  error even in draft mode.

Always errors in both modes: unknown fields, wrong TOML types, unknown room
types or pickup kinds, unknown sprite names, out-of-range numbers, duplicate
theme names, duplicate room-type rows, and empty required strings (per field
below).

### Name resolution

Sprite rows use symbolic `name` strings (for example `LIZTROOP`), never a raw
picnum. Most come from `names.h`; `init-catalog` also records a CON `define`
name used as an `actor`/`useractor` tile when no `names.h` name owns that
picnum (and a normalized decimal spelling when a bare decimal has no name at
all). They are resolved by `--names-h`, by `<catalog>/names.resolved.toml` when
`--names-h` is omitted, or by both when `--names-h` is given and the cache
exists: `names.h` wins a same-name conflict and the cache fills names missing
from `names.h`. If neither is present, every sprite name fails with a message
pointing at the row. Textures use raw `picnum` numbers plus a `note`.

Valid picnums are `0..=30719` (`0..MAXTILES`, where `MAXTILES = 30720`). Tile
`0` is a real ART tile, not an empty sentinel.

To pick `picnum` values and check tile appearance or names, run
`tile-gallery` on your own ART/GRP files (see
[docs/cli.md](cli.md#tile-gallery)). It marks tiles used by the catalog and
labels them from `names.h`/`names.resolved.toml`. Its HTML embeds game art from
your own files, so it is for local use only and must never be committed or
redistributed.

### Common entry metadata

These fields appear on theme, enemy, pickup, and decor rows:

| Field | Type | Required | Default | Range / values | Effect |
|---|---|---|---|---|---|
| `shareware` | bool or string | no | `"unknown"` | TOML `true`, `false`, or string `"unknown"` | Metadata and filter. With `--shareware`, only `true` entries survive; `"unknown"` is not proof of availability and is filtered out. |
| `reviewed` | bool | no | `false` | `true` / `false` | Human-review gate. `--strict-catalog` fails if a used entry is `false`; otherwise one summary warning is printed. Never changes map bytes on its own. |
| `source` | string | no | omitted | any string | Provenance metadata only (for example `"names.h:428"`, `"con:GAME.CON"`, `"harvest:E1L1"`). Not used by generation. |

Used for `--strict-catalog`: with `--theme`, only that theme plus decor in its
`decor_groups` is counted; otherwise all surviving themes count. Enemies and
pickups always count when they survive the shareware filter.

### `room_types` values

The fixed set is `start`, `exit`, `empty`, `treasure`, `monster_den`,
`key_room`, `trap`, `secret`, `corridor`. Unknown names are errors.

Room assignment: `start` is the start room, `exit` is the farthest room;
interior rooms draw from `monster_den`, `treasure`, `trap`, `empty` (with the
first interior forced to `monster_den` if none was drawn); `--keys` can force
`key_room`; `--secrets` forces `secret`; corridors use `corridor`.

### `pickup` kinds

The fixed set is `ammo`, `weapon`, `health`, `armor`, `key`, `powerup`. Strict
completeness requires at least one row for **every** kind.

---

## `themes.toml`

Top-level `[[theme]]` tables. Strict completeness requires at least one theme
that survives filtering and, for every surviving theme, at least one real
(non-placeholder) `wall_tiles`, `floor_tiles`, and `ceiling_tiles` entry plus a
real `door_tile`. Missing/empty lists and `placeholder = true` are draft
warnings and strict errors. Duplicate theme names are errors.

When `--catalog` is supplied, the effective theme is `--theme <name>` if given,
otherwise the first theme in file order. The stored `themes.toml` is in the
shipped catalog: `fixture`.

### Fields of `[[theme]]`

| Field | Type | Required | Default | Units / range | Effect in generation |
|---|---|---|---|---|---|
| `name` | string | yes | — | non-empty, unique | Theme id for `--theme`. Selected theme supplies textures, shade, visibility, and decor group filter. |
| `wall_tiles` | array of tile tables | no (strict needs >= 1 real) | `[]` | see tile table | Weighted draw per sector to pick the wall picnum for ordinary solid walls. |
| `floor_tiles` | array of tile tables | no (strict needs >= 1 real) | `[]` | see tile table | Weighted draw per sector for `floor_picnum`. |
| `ceiling_tiles` | array of tile tables | no (strict needs >= 1 real) | `[]` | see tile table | Weighted draw per sector for `ceiling_picnum`. |
| `door_tile` | door tile table | no (strict requires real) | absent | see door table | Applied to `ST_20` door portal faces and door-sector jamb walls. If its picnum equals every wall tile in the theme, generation falls back to stock `DOORTILE1` (152) so doors stay distinct. |
| `shade_range` | array of 2 integers | yes | — | each `-128..=127` (`i8`), `min <= max` | Inclusive range for per-sector `shade`; each sector draws an integer uniformly from `min..=max`. The generated map also draws sector `visibility` from 0..=16 (fixed generator policy, not a schema field). |
| `decor_groups` | array of strings | no | `[]` | each non-empty string | When the effective theme's list is non-empty, only `decor.toml` rows whose `group` is listed are eligible. Empty means all decor groups are eligible. Groups are not cross-checked against `decor.toml` during loading. |
| `shareware` | bool or `"unknown"` | no | `"unknown"` | `true` / `false` / `"unknown"` | Metadata/filter; see common metadata. |
| `reviewed` | bool | no | `false` | `true` / `false` | Review gate; see common metadata. |
| `source` | string | no | omitted | any string | Provenance metadata only. |

### Tile table (`wall_tiles`, `floor_tiles`, `ceiling_tiles`)

| Field | Type | Required | Default | Units / range | Effect |
|---|---|---|---|---|---|
| `picnum` | integer | required unless `placeholder = true` | — | `0..=30719` | Raw Build tile number used in the map. Tile 0 is valid. |
| `note` | string | yes | — | non-empty | Human note (e.g. which tile/name); required on placeholders too. Metadata only. |
| `weight` | number | no | `1.0` | finite, `> 0` | Relative weight in the per-sector weighted draw for that surface list. Validated even on a placeholder, but a placeholder is still dropped. |
| `placeholder` | bool | no | `false` | `true` / `false` | `true` marks an unfilled draft tile: it is omitted from the loaded catalog, emits a draft warning, and fails strict generation. With `placeholder = true`, `picnum` may be omitted. Never use `picnum = 0` as a marker. |

A tile that is not a placeholder and omits `picnum` is an error in both modes.

### `door_tile` table

| Field | Type | Required | Default | Range | Effect |
|---|---|---|---|---|---|
| `picnum` | integer | required unless `placeholder = true` | — | `0..=30719` | Door face/jamb tile. |
| `note` | string | yes | — | non-empty | Human note / provenance. |
| `placeholder` | bool | no | `false` | bool | Unfilled draft marker; same draft/strict behavior as surface tiles. |

`door_tile` has **no** `weight` field: adding `weight` is an unknown-field
error.

### Annotated `themes.toml` example

```toml
# One table per selectable theme.
[[theme]]
name = "fixture"                         # required, unique; --theme fixture

# Inline tables: each has a picnum (0..30719), a required note, optional weight,
# and optional placeholder. `placeholder = true` omits picnum instead of using 0.
wall_tiles = [
  { picnum = 626, note = "BRICK, names.h:207", weight = 1 },
]
floor_tiles = [
  { picnum = 626, note = "BRICK, names.h:207", weight = 1 },
]
ceiling_tiles = [
  { picnum = 626, note = "BRICK, names.h:207", weight = 1 },
]

# Door tile has no weight key.
door_tile = { picnum = 152, note = "DOORTILE1, names.h:100" }

shade_range = [0, 0]                     # inclusive i8 pair, min <= max
decor_groups = ["fixture"]               # only decor with group "fixture"
shareware = "unknown"                    # true | false | "unknown"
reviewed = false                         # --strict-catalog fails while false
source = "names.h:207, names.h:100"      # provenance metadata
```

A draft skeleton produced without harvested maps looks like:

```toml
[[theme]]
name = "default"
wall_tiles = [
    { placeholder = true, note = "TODO wall texture (names.h does not name a wall set; fill this or pass --harvest-maps)" },
]
floor_tiles = [
    { placeholder = true, note = "TODO floor texture (names.h does not name a floor set; fill this or pass --harvest-maps)" },
]
ceiling_tiles = [
    { placeholder = true, note = "TODO ceiling texture (names.h does not name a ceiling set; fill this or pass --harvest-maps)" },
]
door_tile = { placeholder = true, note = "TODO door texture" }
shade_range = [-4, 8]
decor_groups = ["fixture"]
shareware = "unknown"
reviewed = false
source = "init-catalog:skeleton"
```

---

## `enemies.toml`

Top-level `[[enemy]]` tables. Strict completeness requires, for each tier
1, 2, and 3 and for each difficulty 1 through 5, at least one surviving enemy
with that `tier` and `min_difficulty <= difficulty`. Tiers 4 and 5 are
optional. Duplicate sprite names are allowed (each row is independent). A
missing file fails strict completeness.

### Fields of `[[enemy]]`

| Field | Type | Required | Default | Units / range | Effect in generation |
|---|---|---|---|---|---|
| `name` | string | yes | — | symbolic name (`names.h` or CON-only actor tile) | Resolved to picnum through the name table. Unknown names are errors. |
| `tier` | integer | yes | — | `1..=5` | 1 weak ... 5 boss. Feeds the difficulty curve: target tier grows with room distance and difficulty; selection weight is `weight / (1 + (tier - target)^2)`. |
| `min_difficulty` | integer | yes | — | `1..=5` | Lowest `--difficulty` where the enemy is eligible. Written to sprite `lotag = min(min_difficulty, 4)` for Duke's skill filter. |
| `weight` | number | yes | — | finite, `> 0` | Base relative likelihood in the eligible weighted draw. |
| `clearance` | integer | yes | — | `>= 0`, fits `i32` | Free radius around the spawn in Build x/y units. Generator spacing hint (wall, doorway, start/exit, and other sprite clearance), not Duke `clipdist`. |
| `room_types` | array of strings | yes | — | fixed room-type names | Enemy is eligible only in listed room types. Empty list means never eligible. |
| `max_per_map` | integer | no | unlimited | `>= 1`, fits `u32` | Cap on placements of this row per generated map (bosses often use `1`). |
| `shareware` | bool or `"unknown"` | no | `"unknown"` | `true` / `false` / `"unknown"` | Metadata/filter; `--shareware` keeps only `true`. |
| `reviewed` | bool | no | `false` | bool | Review gate. |
| `source` | string | no | omitted | any string | Provenance metadata. |

### Annotated `enemies.toml` example

```toml
[[enemy]]
name = "LIZTROOP"                               # names.h symbol -> picnum
tier = 1                                        # 1..5 (tiers 1-3 required at every difficulty)
min_difficulty = 1                              # 1..5; also sprite lotag (capped at 4)
weight = 10                                     # > 0; relative likelihood
clearance = 512                                 # >= 0 Build units; spacing hint
room_types = ["monster_den", "corridor", "trap"] # eligible room types
max_per_map = 4                                 # optional per-row cap (omit for unlimited)
shareware = "unknown"                           # true | false | "unknown"
reviewed = false                                # set true after human review
source = "names.h:428"                          # provenance metadata
```

---

## `pickups.toml`

Top-level `[[pickup]]` tables. Strict completeness requires at least one
surviving entry for every pickup kind: `ammo`, `weapon`, `health`, `armor`,
`key`, `powerup`.

### Fields of `[[pickup]]`

| Field | Type | Required | Default | Units / range | Effect in generation |
|---|---|---|---|---|---|
| `name` | string | yes | — | symbolic name (`names.h` or CON-only actor tile) | Resolved to picnum through the name table; unknown names are errors. |
| `kind` | string | yes | — | `ammo` \| `weapon` \| `health` \| `armor` \| `key` \| `powerup` | Category. Strict rules require every kind. `key` rows are placed by `--keys`, never rolled by the random pickup table. |
| `weight` | number | yes | — | finite, `> 0` | Relative selection weight, multiplied 3x if the room budget lists this kind in `preferred_kinds`. |
| `scarcity_with_difficulty` | bool | no | `false` | bool | When true, higher `--difficulty` lowers the expected number of this pickup (factor `1.0 - 0.15*(difficulty-1)`, 1.0 down to 0.40), scaling both slots and selection mix. |
| `room_types` | array of strings | yes | — | fixed room-type names | Eligible only in listed room types; empty list means never eligible. |
| `key_color` | string | only when `kind = "key"` | — | `red` \| `blue` \| `yellow` | Required for keys; forbidden on other kinds. Maps to sprite `pal` 0 blue, 21 red, 23 yellow, matching the locked door's switch palette. `--keys` locks one connection per distinct key color present. |
| `unique_per_map` | bool | no | `false` | bool | At most one copy of this row is placed per map (map-wide across rooms). Key rows are already unique for the placed row. |
| `shareware` | bool or `"unknown"` | no | `"unknown"` | `true` / `false` / `"unknown"` | Metadata/filter; `--shareware` keeps only `true`. |
| `reviewed` | bool | no | `false` | bool | Review gate. |
| `source` | string | no | omitted | any string | Provenance metadata. |

### Annotated `pickups.toml` example

```toml
[[pickup]]
name = "SHOTGUNAMMO"                    # names.h name -> picnum
kind = "ammo"                            # one of the six pickup kinds
weight = 8                               # > 0; relative likelihood (x3 if preferred)
scarcity_with_difficulty = true          # fewer as --difficulty rises
room_types = ["treasure", "monster_den", "corridor"]
# key_color is omitted and forbidden for non-key kinds
unique_per_map = false                   # optional, default false
shareware = "unknown"
reviewed = false
source = "names.h:57"

[[pickup]]
name = "ACCESSCARD"
kind = "key"
weight = 1
scarcity_with_difficulty = false
room_types = ["key_room", "treasure"]
key_color = "blue"                       # required for keys: red | blue | yellow
unique_per_map = true                    # at most one blue card row per map
shareware = "unknown"
reviewed = false
source = "names.h:66"
```

---

## `decor.toml`

Top-level `[[decor]]` tables. The file is optional: a missing or empty
`decor.toml` is valid in strict mode and simply places no decor. There is no
completeness requirement for decor. A row with no `tile_height` is always a
warning (see below).

### Fields of `[[decor]]`

| Field | Type | Required | Default | Units / range | Effect in generation |
|---|---|---|---|---|---|
| `name` | string | yes | — | symbolic name (`names.h` or CON-only actor tile) | Resolved to picnum through the name table; unknown names are errors. |
| `group` | string | yes | — | non-empty | Thematic group matched against the effective theme's non-empty `decor_groups`. |
| `placement` | string | yes | — | `corner` \| `wall` \| `center` \| `scatter` | Candidate placement strategy inside the room: inner corners, inner wall lines at 1/4,1/2,3/4, center/1/8 span, or 96 seeded scatter points. |
| `weight` | number | yes | — | finite, `> 0` | Relative likelihood among eligible, ceiling-fitting decor. |
| `clearance` | integer | yes | — | `>= 0`, fits `i32` | Free radius around the spawn in Build x/y units; wall/doorway/start/exit/sprite spacing hint. |
| `blocking` | bool | yes | — | bool | True writes `cstat = 257` (blocks movement and hitscan); false writes `cstat = 0`. |
| `tile_height` | integer | no | absent (512 px fallback + warning) | `1..=32767` ART pixels (`i16::MAX`) | ART tile height (`tilesiz[picnum].y`). Ceiling fit requires `tile_height * 64 * 4 + (4 << 8) <= floor_z - ceiling_z` stored z-units. If omitted, loading warns and generation uses the conservative 512 px fallback, which fits no generated sector (max 320 px) so the entry is skipped rather than clipping. Fill from review or `init-catalog --art`. |
| `room_types` | array of strings | no | omitted/empty = all | fixed room-type names | Restricts placement to listed room types. Unlike enemies/pickups, an omitted or empty list allows all room types. |
| `shareware` | bool or `"unknown"` | no | `"unknown"` | `true` / `false` / `"unknown"` | Metadata/filter; `--shareware` keeps only `true`. |
| `reviewed` | bool | no | `false` | bool | Review gate. |
| `source` | string | no | omitted | any string | Provenance metadata. |

### Annotated `decor.toml` example

```toml
[[decor]]
name = "TREE1"                          # names.h name -> picnum
group = "fixture"                       # matched against theme decor_groups
placement = "scatter"                   # corner | wall | center | scatter
weight = 5                              # > 0; relative likelihood among fitting decor
clearance = 256                         # >= 0 Build units; spacing hint
blocking = true                         # cstat 257 when true, 0 when false
tile_height = 127                       # optional ART pixels (1..32767); omit -> 512 px fallback + warning
# room_types = ["treasure", "monster_den"] # optional; omitted/empty means all room types
shareware = "unknown"
reviewed = false
source = "names.h:262; TILES000.ART tile 908 tilesiz.y=127 (local DUKE3D.GRP, not committed)"
```

If an entry does not fit the sector's ceiling, selection filters it out
deterministically and tries smaller eligible entries; `yrepeat` is never
rescaled. The 4 editor-pixel margin covers per-tile `yofs` (for example
`TREE1`'s verified 1 px). The validator enforces the same height/fallback
context.

---

## `rooms.toml` (optional)

Top-level `[[room_type]]` tables. If the file is absent, or a room type is not
listed, built-in budgets apply. A row replaces all four budget fields for that
room type. Unknown room types and duplicate rows are errors. `init-catalog`
does not write this file.

### Built-in defaults

| Room type | `enemy_budget` | `pickup_budget` | `decor_budget` | `preferred_kinds` |
|---|---|---|---|---|
| `start` | `[0, 0]` | `[0, 0]` | `[0, 1]` | `[]` |
| `exit` | `[0, 0]` | `[0, 1]` | `[0, 1]` | `[]` |
| `empty` | `[0, 0]` | `[0, 1]` | `[0, 2]` | `[]` |
| `treasure` | `[0, 1]` | `[1, 3]` | `[0, 2]` | `ammo`, `health`, `armor` |
| `monster_den` | `[1, 4]` | `[0, 1]` | `[0, 1]` | `ammo` |
| `key_room` | `[0, 2]` | `[1, 1]` | `[0, 1]` | `key` |
| `trap` | `[1, 3]` | `[0, 1]` | `[0, 1]` | `[]` |
| `secret` | `[0, 1]` | `[1, 2]` | `[0, 2]` | `health`, `ammo` |
| `corridor` | `[0, 1]` | `[0, 1]` | `[0, 1]` | `ammo` |

A budget `[min, max]` scales to `round(min + (max - min) * density)` where
density is `--enemies` / `--items` / `--decor` (or their defaults). Density
`0.0` always yields 0 slots, even when `min > 0`. Pickup scarcity and
difficulty scaling are applied after that.

### Fields of `[[room_type]]`

| Field | Type | Required | Default | Units / range | Effect |
|---|---|---|---|---|---|
| `name` | string | yes | — | one of the room types | Which room type this row overrides. Unknown and duplicate rows are errors. |
| `enemy_budget` | array of 2 integers | yes | built-in row | each `>= 0`, fits `u32`, `min <= max` | Base enemy slots per room before density scaling. |
| `pickup_budget` | array of 2 integers | yes | built-in row | same | Base pickup slots per room before density/scarcity scaling. |
| `decor_budget` | array of 2 integers | yes | built-in row | same | Base decor slots per room before density scaling. |
| `preferred_kinds` | array of strings | no | `[]` | pickup kinds; unknown errors | Pickups of these kinds get a 3x selection-weight multiplier in this room type. |

### Annotated `rooms.toml` example

```toml
[[room_type]]
name = "monster_den"          # one of the nine fixed room types
enemy_budget = [1, 5]         # [min, max] slots; >= 0, fits u32, min <= max
pickup_budget = [0, 2]        # scaled by item density/scarcity
decor_budget = [0, 1]         # scaled by decor density
preferred_kinds = ["ammo"]    # 3x selection weight for ammo in this room
```

---

## `names.resolved.toml`

A cached name -> picnum table, written by `init-catalog` so a catalog can load
without the engine checkout. It contains every `names.h` name plus any CON-only
actor tile names (and decimal fallback names) drafted from `--con`. It is the
sole name table when `--names-h` is omitted. When `--names-h` is passed and the
cache is present, `names.h` is authoritative for same-name conflicts and the
cache fills in names absent from `names.h`; an explicit `generate --names-h
names.h` therefore still loads a catalog drafted from an older `names.h` plus
CON-defined actor tile names.

### Fields of `[[name]]`

| Field | Type | Required | Default | Range | Effect |
|---|---|---|---|---|---|
| `name` | string | yes | — | non-empty, unique | Symbolic sprite name used by catalog `name` fields. Duplicate names are errors. |
| `picnum` | integer | yes | — | `0..=30719` | Resolved Build tile number. Tile 0 is valid. Out of range is an error. |
| `source` | string | no | omitted | any string | Provenance metadata only (for example `"names.h:428"` for names.h or `"con:DEFS.CON:751"` for a CON define). |

### Annotated `names.resolved.toml` example

```toml
[[name]]
name = "LIZTROOP"       # symbolic name referenced by catalog rows
picnum = 1680           # 0..30719 (MAXTILES - 1)
source = "names.h:428"  # optional provenance; not used in generation

[[name]]
name = "TREE1"
picnum = 908
source = "names.h:262"

[[name]]
name = "ONFIRE"         # CON actor tile name absent from an older names.h
picnum = 5152
source = "con:DEFS.CON:751"
```

The same `name`/`picnum` pairs can come from `--names-h`, whose accepted
format is `#define NAME <decimal>` lines, `//` comments, a leading `/* */`
block comment, and blank lines. Hex and expressions are rejected. Duplicate
defines are errors.

---

## CON inputs (`init-catalog --con`)

`--con` files are inputs to `init-catalog`, not files `generate` reads. The
tool scans `actor`/`useractor` blocks for enemy signals and strengths, and
uses `define NAME VALUE` directives to resolve those names and numbers.

All `--con` files are resolved as one pool, independent of `--con` order:
first every raw `define` from every file is collected; then all names are
resolved together with repeated passes (so define chains can cross files, and
a file passed earlier can use a define from a file passed later); finally
actors are read with the combined table. `USER.CON` using `NO`/`YES` from
`DEFS.CON`, and `GAME.CON` using strength defines from `USER.CON`, both work
in any order.

- Values are decimal integers or another define. Expressions such as `1+2` or
  `A+B` are errors naming the file and line.
- Cycles (including cycles spanning files) are errors naming the file and
  line of each define in the cycle. Unresolvable names report that the value
  is not a decimal integer or a known define.
- Duplicates keep the first definition in `--con` command-line order (then
  earlier line within a file). A later redefinition with a different value
  warns and keeps the first value; the same value is quiet. A redefinition
  that names another define is resolved before comparison.
- `include` / `#include` are not followed. The tool warns naming the included
  file; pass every needed file with `--con`.
- `actor` / `useractor` tile tokens may be `names.h` names, CON `define`
  names, or decimal picnums. If a CON define names a picnum that no `names.h`
  name owns, the define name is used as the tile name and the pair is written
  to `names.resolved.toml` with `source = "con:<file>:<line>"`. If a `names.h`
  name owns the picnum, the alias uses the `names.h` name instead. A bare
  decimal with no name at all uses its normalized decimal spelling as the name
  (for example `"5152"`).
- An actor tile token that is both a `names.h` name and a CON define with a
  different value warns and uses `names.h`. Two CON defines naming the same
  picnum (with no `names.h` owner) warn; the first actor in `--con` order keeps
  the name and later ones reuse it. Neither collision is fatal.

---

## `unclassified.toml`

Written by `init-catalog` for names from `names.h` and CON-only actor tiles
that matched no CON enemy row and no pattern. It is **not** a loader input: `generate` ignores it
completely (even invalid TOML in it does not fail a map). `--merge` reads its
`[[unclassified]]` tables only to collect existing `name`/`reviewed` pairs so
it does not append a duplicate; it never promotes a name to a real category.

### Fields of `[[unclassified]]` (init-catalog output format)

| Field | Type | Required in output | Default | Range | Effect |
|---|---|---|---|---|---|
| `name` | string | yes | — | non-empty | Unclassified `names.h` identifier. |
| `picnum` | integer | yes | — | `0..=30719` | Its picnum. |
| `source` | string | yes | — | any string | Provenance (`names.h:line`, or `harvest:<map>` when seen in a harvested map). |
| `shareware` | bool or `"unknown"` | yes | `"unknown"` | `true` / `false` / `"unknown"` | `true` when a `--shareware-maps` map contained the picnum. |
| `reviewed` | bool | yes | `false` | bool | Always `false` from `init-catalog`. |

### Annotated `unclassified.toml` example

```toml
[[unclassified]]
name = "MYSTERY"             # unmatched names.h symbol
picnum = 12                  # its names.h number
source = "names.h:3"         # or "harvest:<map>"
shareware = "unknown"        # true if a shareware map contained picnum 12
reviewed = false             # drafts are always unreviewed
```

---

## `data/name-patterns.toml` (tool data)

Not a catalog file; `generate` never reads it. `init-catalog` uses it to
classify names that did not come from a CON enemy block. `--patterns` overrides
it; otherwise the CLI walks upward from the current directory (up to 8 levels)
looking for `data/name-patterns.toml`. Patterns are tried in file order, the
first match wins, matching is case-sensitive, and `exclude` is an exact-name
skip list (an excluded name may match a later pattern). Anything unmatched goes
to `unclassified.toml`.

### Fields of `[[pattern]]`

| Field | Type | Required | Default | Range / values | Effect |
|---|---|---|---|---|---|
| `match` | string | yes | — | `contains` \| `prefix` \| `suffix` \| `exact` | How `text` is matched against the name. |
| `text` | string | yes | — | non-empty | Pattern text. |
| `category` | string | yes | — | `pickup` \| `decor` | Output category. Enemies are not a pattern category (they come from CON). |
| `kind` | string | yes for `pickup` | — | pickup kind | Pickup category; forbidden on decor patterns. |
| `key_color` | string | yes when `kind = "key"` | — | `red` \| `blue` \| `yellow` | Key color for a key pattern; forbidden for other pickups and for decor. The palette is never guessed. |
| `group` | string | no (decor only) | `"fixture"` | non-empty | Decor group written to `decor.toml`; forbidden on pickup patterns. |
| `placement` | string | no (decor only) | `"scatter"` | `corner` \| `wall` \| `center` \| `scatter` | Decor placement written to `decor.toml`; forbidden on pickup patterns. |
| `blocking` | bool | no (decor only) | `false` | bool | Decor `blocking` written to `decor.toml`; forbidden on pickup patterns. |
| `exclude` | array of strings | no | `[]` | exact names | Names this pattern must skip (they can still match later patterns). |

### Annotated `data/name-patterns.toml` example

```toml
[[pattern]]
match = "contains"           # contains | prefix | suffix | exact (case-sensitive)
text = "AMMO"                # non-empty pattern text
category = "pickup"          # pickup | decor
kind = "ammo"                # required for pickup; forbidden for decor
exclude = ["AMMOBOX"]        # exact names skipped by this pattern (later patterns may match)

[[pattern]]
match = "exact"
text = "ACCESSCARD"
category = "pickup"
kind = "key"
key_color = "blue"           # required for kind = "key"; palette is not guessed

[[pattern]]
match = "contains"
text = "TREE"
category = "decor"           # no kind/key_color on decor patterns
group = "fixture"            # optional, default "fixture"
placement = "scatter"        # optional, default "scatter"
blocking = true              # optional, default false (writes cstat 257)
```

`init-catalog` also writes `names.resolved.toml` from the parsed `names.h`
plus CON-only actor tile names; see above. For a full worked harvest example,
field-by-field outputs, and how these files feed `generate`, see
[docs/cli.md](cli.md#harvest-mode-worked-example).
