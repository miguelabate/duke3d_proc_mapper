# duke3d_proc_mapper

[![CI](https://github.com/miguelabate/duke3d_proc_mapper/actions/workflows/ci.yml/badge.svg)](https://github.com/miguelabate/duke3d_proc_mapper/actions/workflows/ci.yml)

A Rust library and CLI that writes Build **version 7** `.map` files for Duke Nukem 3D (Mapster32 / EDuke32). Milestone 1 is the map reader/writer and one hand-built room. Milestone 2 is two rooms joined by a corridor with reciprocal portals. Milestone 3 is a seeded BSP layout: rectangular rooms, a spanning tree of corridors, and optional extra loops. Milestone 4 adds the level exit: generated maps include a header player start and a nuke-button sprite in the farthest room. Milestone 5 loads a catalog (textures, enemies, pickups, decor) and validates it. Milestone 6 drafts a catalog from `names.h` (`init-catalog`). Milestone 7 places catalog-driven enemies, pickups, and decor when `--catalog` is used, with difficulty scaling. Milestone 8 raises the default room height to 256 editor pixels, varies room/corridor heights (192–320 px, minimum 192 px clearance), places thin closed `ST_20` doors (64 Build units / 1/16 tile deep, still 2 tiles wide) with a distinct `DOORTILE1` face, applies catalog theme textures/shade/visibility, adds keys and locked doors (`--keys`) with one wall-aligned `ACCESSSWITCH` sprite per lock, secret rooms (`--secrets`), decor ceiling-fit checks with `tile_height`/`init-catalog --art`, and key-before-lock validation. Milestone 9 adds `generate --config <file>` (TOML config, CLI flags override it), batch generation with `--count <n>` (deterministic seed derivation and seed-named files), complete per-option help/examples, and the CLI/catalog/harvest documentation. The default generate path without `--catalog` still uses the verified fixture and does not read `catalogs/`. A post-M9 extra adds `tile-gallery`, which renders your own ART tiles into a local, self-contained HTML gallery for picking texture/sprite picnums.

The design is in [SPEC.md](SPEC.md). Agent rules are in [AGENTS.md](AGENTS.md).
CLI reference: [docs/cli.md](docs/cli.md). Catalog field reference:
[docs/catalog-schema.md](docs/catalog-schema.md). Duke 3D file format
reference (GRP, ART, PALETTE.DAT, MAP, CON, names.h, and the ignored runtime
files): [docs/duke3d-file-formats.md](docs/duke3d-file-formats.md).

## Build and test

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Real v7 maps dropped in `fixtures/local/` (git-ignored) are round-tripped by the tests. The test skips that check when the folder is absent. Do not commit GRP, ART, or official map files.

## Reference checkout (`vendor-ref/`)

The engine constants in [docs/verify.md](docs/verify.md) were read from EDuke32's source. To create or refresh that checkout at the pinned commit:

```sh
scripts/init-vendor-ref.sh
```

- Upstream: `https://voidpoint.io/terminx/eduke32.git`
- Pinned commit: `0baaeaab4d4169e6842a45002298b4458aff49a0`

`vendor-ref/` is git-ignored (see `.gitignore`) and is never committed, and there is no submodule entry for it: it is a read-only third-party reference, not part of the build.

The script is idempotent. It does nothing when the checkout is already at the pin, keeps untracked files (such as a local build), and refuses to discard tracked changes or replace a directory that is not a git checkout unless you pass `--force`. It fetches the pinned commit shallowly when the server allows it and falls back to a full fetch otherwise. `EDUKE32_URL`, `EDUKE32_COMMIT`, and `VENDOR_DIR` override the defaults. Its offline tests run with `bash scripts/init-vendor-ref.test.sh`.

## Generate the milestone 1 room

```sh
cargo run -p cli -- generate-room --out out/room.map
```

There is no seed. The same command always writes the same bytes. Player 1's start is the map header, not an `APLAYER` sprite. The exit is a nuke button on the east wall.

## Generate the milestone 2 corridor

```sh
cargo run -p cli -- generate-two-rooms --out out/two_rooms.map
```

Also no seed. The map is two 8-tile rooms joined by a 4-tile corridor. The doorway splits each room wall into left, portal, and right. Player 1's start is the header, in the first room, facing the corridor. The exit is a nuke button in the far room.

## Generate a seeded layout

```sh
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 3 --out out/test.map
cargo run -p cli -- generate --seed 1 --rooms 10 --loops 2 --out out/test.map
```

`--seed` is optional. If you omit it, the program draws one `u64` from OS entropy, prints `seed: ...`, and uses that for every later choice. The same seed and params write the same bytes.

`--rooms` is required unless supplied in a `--config` file. `--loops` is a count of extra corridors after the spanning tree (default 0), not a fraction. `--room-size` is `<min>-<max>` in tiles (default `6-10`; the minimum cannot be below 4). `--difficulty` is 1–5 (default 3); without `--catalog` it is accepted but cannot change the fixture map. Player 1's start is the header, in the top-left room, not an `APLAYER` sprite. The exit is a nuke button in the room farthest from that start.

Generate a batch, or drive `generate` from a TOML config file (snake_case keys
matching the long options; CLI flags override config values; paths inside the
config are relative to the config file):

```sh
cargo run -p cli -- generate --seed 7 --rooms 10 --count 3 --out out/batch
cargo run -p cli -- generate --config out/dungeon.toml
```

With `--count 3 --seed 7`, `--out` is a directory and the files are
`map-0001-seed-7.map`, `map-0002-seed-8.map`, and `map-0003-seed-9.map`
(derived seed = base seed + 0-based index, wrapping). `--count 1` keeps the
single-file behavior. Unknown config keys and out-of-range values fail with
errors naming the file and key. See [docs/cli.md](docs/cli.md) for the complete
option, config, and batch reference with examples.

The start room uses the 256-editor-pixel default height (`256 << 8` stored z-units). Other rooms and corridors get deterministic height variation roughly 192–320 editor pixels (floor steps inside Duke's auto-step limit, clearances never below `192 << 8`). Room connections get thin closed `ST_20` door sectors (lotag 20, `ceiling_z == floor_z`, 64 Build units deep along the passage and 2 tiles wide across it) whose faces and jambs use the stock door tile `DOORTILE1` (152) so they are distinct from walls. `--secrets <n>` (default 0) tags `n` unused interior rooms with secret-sector lotag `32767`; asking for more than fit is a clean error.

If you omit `--catalog`, the map uses the verified fixture tiles (`BRICK` 626 on walls/floor/ceiling, nuke button 142, stock door tile `DOORTILE1` 152), does not read `catalogs/`, and places no catalog sprites. SPEC.md lists `catalogs/` as the default directory; this project keeps the fixture unless you pass `--catalog`. See [docs/decisions.md](docs/decisions.md).

## Populate a map from a catalog

```sh
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 3 --catalog catalogs/ --out out/test.map
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 5 --catalog catalogs/ --enemies 0.8 --items 0.5 --decor 0.4 --out out/test.map
cargo run -p cli -- generate --seed 1 --rooms 10 --catalog catalogs/ --theme fixture --keys --secrets 1 --out out/test_m8.map
```

With `--catalog`, the loader runs in strict mode, prints warnings (including missing decor `tile_height` and the `reviewed = false` summary) to stderr, applies the selected theme's wall/floor/ceiling/door textures (falling back to stock `DOORTILE1` 152 if the theme door tile equals its wall tile), per-sector shade range and visibility, and places enemies, pickups, decor, keys/locks, and secret rooms from the catalog. The exit stays sprite 0. Same seed + params + catalog = byte-identical `.map`.

- `--difficulty <1-5>` (default 3) scales enemy count/tier, enemy eligibility, and ammo/health scarcity.
- `--enemies <0.0-1.0>` overrides the enemy density implied by difficulty. `--items <0.0-1.0>` and `--decor <0.0-1.0>` set pickup and decor density; `0.0` suppresses that category. Out-of-range values fail with a clear error.
- `--enemies`, `--items`, and `--decor` require `--catalog`; without a catalog there are no catalog sprites to scale.
- Room types are assigned deterministically from the seed (`start`, `exit`, `key_room`, `secret`, and the rest drawn from monster den / treasure / trap / empty; corridors are `corridor`). The start room has no enemies by default and every sprite is kept clear of the start, the nuke button, walls, and doorways.
- Enemies get `lotag = min(min_difficulty, 4)` so Duke's `lotag > ud.player_skill` check hides them below that skill.
- `--theme <name>` selects a theme; if omitted, the catalog's first theme is used. The theme supplies wall/floor/ceiling/door tiles, `shade_range`, and filters decor to its `decor_groups` when non-empty.
- `--keys` enables the key + locked-door system and requires `--catalog`. One key per distinct `key_color` in `pickups.toml` is placed in a key room reachable before its lock; the matching thin locked `ST_20` door uses an `ACTIVATORLOCKED` sprite inside the 64-unit door sector and one wall-aligned `ACCESSSWITCH` sprite (picnum 130, `cstat` 80, repeat 64, 1 Build unit off the approach wall) with the key palette (`pal` 0 blue, 21 red, 23 yellow). The switch appears once, not tiled across the wall. The validator checks key-before-lock reachability.
- `--secrets <n>` tags `n` unused interior rooms with lotag `32767` (default 0). Asking for more than fit fails cleanly.
- Decor is checked against sector ceiling clearance using `tile_height * yrepeat * 4 + (4 << 8) <= floor_z - ceiling_z` (plus the 4 px margin covering `TREE1`'s 1 px tile y offset). Entries that do not fit are skipped (no `yrepeat` rescale). Missing `tile_height` warns and falls back to the conservative 512 px limit, which fits no generated room, so unknown-height decor is skipped rather than clipping; fill the real height via review or `init-catalog --art`. The shipped `TREE1` row records 127 px from verified local ART headers.
- `--names-h path/to/names.h` resolves sprite names from that file; if the catalog has `names.resolved.toml`, it fills in names absent from `names.h` (names.h wins a same-name conflict), so a catalog drafted from an older `names.h` plus CON-defined actor tile names still loads. If `--names-h` is omitted, `catalogs/names.resolved.toml` is used.
- `unclassified.toml`, if present, is ignored.

The hand-written catalog is strict-valid and unreviewed, so `--strict-catalog` fails until a human sets `reviewed = true`, and `--shareware` fails until entries are marked `shareware = true` (`"unknown"` is not enough). `--theme`, `--keys`, `--shareware`, `--strict-catalog`, and `--names-h` require `--catalog`.

## Draft a catalog

```sh
cargo run -p cli -- init-catalog \
  --names-h vendor-ref/eduke32/source/duke3d/src/names.h \
  --out out/draft-catalog \
  --dry-run
```

To harvest `tile_height` for decor from your own ART files (never committed):

```sh
cargo run -p cli -- init-catalog \
  --names-h vendor-ref/eduke32/source/duke3d/src/names.h \
  --art /path/to/duke3d/ \
  --out out/draft-catalog
```

`--dry-run` prints the files and a summary and does not write. Drop `--dry-run` to write `themes.toml`, `enemies.toml`, `pickups.toml`, `decor.toml`, `unclassified.toml`, and `names.resolved.toml`. The command does not read or replace the shipped `catalogs/` unless you pass that directory as `--out`.

- `--con` (repeatable) marks enemies from `useractor` enemy / enemystayput. Without it, `enemies.toml` is empty. A classic `actor` is not treated as an enemy. Defines are resolved across all `--con` files together, independent of `--con` order (for example `GAME.CON` before `DEFS.CON`/`USER.CON`), so a file may use a define from another file; duplicate names keep the first definition in `--con` order (different redefinitions warn), cycles are errors naming file and line, expressions are rejected, and `include` lines merely warn (pass each file with `--con`). Actor tiles may be `names.h` names, CON `define` names, or decimal picnums. A CON define whose picnum has no `names.h` name is not an error: the define name is used and its picnum is cached in `names.resolved.toml` with `con:<file>:<line>` provenance; a bare decimal with no name uses its normalized decimal spelling. A CON define colliding with a different `names.h` picnum warns and `names.h` wins; two CON defines naming one picnum warn and the first actor in `--con` order keeps the name. See [docs/cli.md](docs/cli.md#con-defines) and [docs/decisions.md](docs/decisions.md).
- Patterns live in `data/name-patterns.toml` (or `--patterns`). Without `--patterns`, `init-catalog` finds `data/name-patterns.toml` by searching upward from the current working directory, so run it from the repo root or pass `--patterns <path>`. Names that match nothing go to `unclassified.toml`. The tool does not guess a category.
- `--harvest-maps` / `--shareware-maps` read maps you supply (a file or a directory of `.map` files). They are not committed. Harvesting produces one theme per map named after its file stem, weights textures and sprite rows by usage, and sets `source = "harvest:<mapname>"`. A shareware map additionally sets `shareware = true` on picnums it contains. Anything it does not contain stays `"unknown"`. A full worked harvest example and output excerpts are in [docs/cli.md](docs/cli.md#harvest-mode-worked-example); every catalog field is documented in [docs/catalog-schema.md](docs/catalog-schema.md).
- `--art <dir or TILES*.ART>...` reads user-supplied Build ART v1 headers and harvests `tilesiz[picnum].y` into `decor.toml`'s optional `tile_height`. A directory contributes its `*.ART` files sorted; later sources override duplicate picnums. No ART/GRP files are committed. If a drafted decor row has no matching tile, `tile_height` is omitted and a warning is printed; `generate` falls back to 512 px and warns on catalog load.
- Every drafted row is `reviewed = false`. `--merge` keeps existing rows and appends new names. It does not rewrite a `reviewed = true` row. `--force` replaces the output files. Without one of those, an existing output file is an error.
- `generate` still uses the fixture tiles unless you pass `--catalog`. A draft catalog fails that strict load until placeholders are filled. See [docs/needs-human-check.md](docs/needs-human-check.md).

How to load a generated file in EDuke32 and Mapster32 is in [docs/needs-human-check.md](docs/needs-human-check.md). Field layouts and the tile numbers are in [docs/verify.md](docs/verify.md). Design decisions (including the opt-in `--catalog` conflict with SPEC's default directory, config precedence/path rules, and batch seed/naming) are in [docs/decisions.md](docs/decisions.md).

## Render a local tile gallery

`tile-gallery` shows each non-empty tile from **your own** game files with its
picnum, `names.h` name, size, animation info, and optional catalog-usage
marks, so you can pick `picnum` values for `themes.toml` or names for sprite
catalogs. It writes one self-contained HTML file with embedded PNG data URIs
(default `out/tile-gallery.gallery.html`), with search, named/catalog filters,
and click-to-copy picnum:

```sh
# From your own GRP (TILES*.ART + PALETTE.DAT read from inside it):
cargo run -p cli -- tile-gallery --grp /path/to/DUKE3D.GRP --catalog catalogs/

# Or separate ART files/directory plus PALETTE.DAT, with names.h labels:
cargo run -p cli -- tile-gallery \
  --art /path/to/TILES000.ART --palette /path/to/PALETTE.DAT \
  --names-h vendor-ref/eduke32/source/duke3d/src/names.h \
  --out out/tiles.gallery.html
```

**The generated HTML contains game art from your own files and is for local
use only.** Do not commit or redistribute it. The default output is under the
git-ignored `/out/`, and `*.gallery.html` is also git-ignored. No GRP/ART/PALETTE
files are included in the repository. Engine format facts (GRP layout, ART
column-major pixels, palette scaling, transparency) are recorded in
[docs/verify.md](docs/verify.md), options are in
[docs/cli.md](docs/cli.md#tile-gallery), and design choices are in
[docs/decisions.md](docs/decisions.md).

## Credits and third-party data

`data/con-keywords.txt`, and the sprite/tile names and numbers in `catalogs/` and in the built-in fixture, come from [EDuke32](https://voidpoint.io/terminx/eduke32) (GPL-2.0) at the pinned commit `0baaeaab4d4169e6842a45002298b4458aff49a0`. They are used as factual reference data: names, tile numbers, keyword lists, and format constants. No EDuke32 source code is included in this repository. The optional `vendor-ref/` checkout is downloaded separately by `scripts/init-vendor-ref.sh` and is never committed.

## Disclaimer

This is an unofficial fan tool. It is not affiliated with or endorsed by Gearbox, 3D Realms, or Apogee. Duke Nukem 3D is a trademark of its respective owners.

To play or inspect generated maps you need your own legally obtained `DUKE3D.GRP`. No game data (GRP, ART, or official maps) is included in or distributed with this repository.

## License

This project is licensed under the MIT License. See [LICENSE](LICENSE).
