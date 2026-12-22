# duke3d_proc_mapper

A Rust library and CLI that writes Build **version 7** `.map` files for Duke Nukem 3D (Mapster32 / EDuke32). Milestone 1 is the map reader/writer and one hand-built room. Milestone 2 is two rooms joined by a corridor with reciprocal portals. Milestone 3 is a seeded BSP layout: rectangular rooms, a spanning tree of corridors, and optional extra loops. Milestone 4 adds the level exit: generated maps include a header player start and a nuke-button sprite in the farthest room. Milestone 5 loads a catalog (textures, enemies, pickups, decor) and validates it. Milestone 6 drafts a catalog from `names.h` (`init-catalog`). Milestone 7 places catalog-driven enemies, pickups, and decor when `--catalog` is used, with difficulty scaling. The default generate path without `--catalog` still uses the verified fixture and does not read `catalogs/`.

The design is in [SPEC.md](SPEC.md). Agent rules are in [AGENTS.md](AGENTS.md).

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

`--rooms` is required. `--loops` is a count of extra corridors after the spanning tree (default 0), not a fraction. `--room-size` is `<min>-<max>` in tiles (default `6-10`; the minimum cannot be below 4). `--difficulty` is 1–5 (default 3); without `--catalog` it is accepted but cannot change the fixture map. Player 1's start is the header, in the top-left room, not an `APLAYER` sprite. The exit is a nuke button in the room farthest from that start.

If you omit `--catalog`, the map uses the verified fixture tiles (`BRICK` 626, nuke button 142), does not read `catalogs/`, and places no catalog sprites. That is the default, so the commands above stay byte-identical. SPEC.md lists `catalogs/` as the default directory; this project keeps the fixture unless you pass `--catalog`. See [docs/decisions.md](docs/decisions.md).

## Populate a map from a catalog

```sh
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 3 --catalog catalogs/ --out out/test.map
cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 5 --catalog catalogs/ --enemies 0.8 --items 0.5 --decor 0.4 --out out/test.map
```

With `--catalog`, the loader runs in strict mode, prints any `reviewed = false` warnings to stderr, and places enemies, pickups, and decor from the catalog. The exit stays sprite 0. Same seed + params + catalog = byte-identical `.map`.

- `--difficulty <1-5>` (default 3) scales enemy count/tier, enemy eligibility, and ammo/health scarcity.
- `--enemies <0.0-1.0>` overrides the enemy density implied by difficulty. `--items <0.0-1.0>` and `--decor <0.0-1.0>` set pickup and decor density; `0.0` suppresses that category. Out-of-range values fail with a clear error.
- `--enemies`, `--items`, and `--decor` require `--catalog`; without a catalog there are no catalog sprites to scale.
- Room types are assigned deterministically from the seed (`start` and `exit` fixed, the rest drawn from monster den / treasure / trap / empty; corridors are `corridor`). The start room has no enemies by default and every sprite is kept clear of the start, the nuke button, walls, and doorways.
- Enemies get `lotag = min(min_difficulty, 4)` so Duke's `lotag > ud.player_skill` check hides them below that skill. Keys (`kind = "key"`) are not placed until milestone 8.
- `--theme <name>` filters decor to that theme's `decor_groups` when non-empty. Catalog textures are still not applied to geometry (milestone 8).
- `--names-h path/to/names.h` resolves sprite names from that file. If omitted, `catalogs/names.resolved.toml` is used.
- `unclassified.toml`, if present, is ignored.

The hand-written catalog is strict-valid and unreviewed, so `--strict-catalog` fails until a human sets `reviewed = true`, and `--shareware` fails until entries are marked `shareware = true` (`"unknown"` is not enough). `--theme`, `--shareware`, `--strict-catalog`, and `--names-h` require `--catalog`.

## Draft a catalog

```sh
cargo run -p cli -- init-catalog \
  --names-h vendor-ref/eduke32/source/duke3d/src/names.h \
  --out out/draft-catalog \
  --dry-run
```

`--dry-run` prints the files and a summary and does not write. Drop `--dry-run` to write `themes.toml`, `enemies.toml`, `pickups.toml`, `decor.toml`, `unclassified.toml`, and `names.resolved.toml`. The command does not read or replace the shipped `catalogs/` unless you pass that directory as `--out`.

- `--con` (repeatable) marks enemies from `useractor` enemy / enemystayput. Without it, `enemies.toml` is empty. A classic `actor` is not treated as an enemy.
- Patterns live in `data/name-patterns.toml` (or `--patterns`). Names that match nothing go to `unclassified.toml`. The tool does not guess a category.
- `--harvest-maps` / `--shareware-maps` read maps you supply (a file or a directory of `.map` files). They are not committed. A shareware map sets `shareware = true` on picnums it contains. Anything it does not contain stays `"unknown"`.
- Every drafted row is `reviewed = false`. `--merge` keeps existing rows and appends new names. It does not rewrite a `reviewed = true` row. `--force` replaces the output files. Without one of those, an existing output file is an error.
- `generate` still uses the fixture tiles unless you pass `--catalog`. A draft catalog fails that strict load until placeholders are filled. See [docs/needs-human-check.md](docs/needs-human-check.md).

How to load a generated file in EDuke32 and Mapster32 is in [docs/needs-human-check.md](docs/needs-human-check.md). Field layouts and the tile numbers are in [docs/verify.md](docs/verify.md).
