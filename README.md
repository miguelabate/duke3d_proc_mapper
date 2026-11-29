# duke3d_proc_mapper

A Rust library and CLI that writes Build **version 7** `.map` files for Duke Nukem 3D (Mapster32 / EDuke32). Milestone 1 is the map reader/writer and one hand-built room. Milestone 2 is two rooms joined by a corridor with reciprocal portals. Milestone 3 is a seeded BSP layout: rectangular rooms, a spanning tree of corridors, and optional extra loops. Milestone 4 adds the level exit: generated maps include a header player start and a nuke-button sprite in the farthest room.

The design is in [SPEC.md](SPEC.md). Agent rules are in [AGENTS.md](AGENTS.md).

## Build and test

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Real v7 maps dropped in `fixtures/local/` (git-ignored) are round-tripped by the tests. The test skips that check when the folder is absent. Do not commit GRP, ART, or official map files.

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

`--rooms` is required. `--loops` is a count of extra corridors after the spanning tree (default 0), not a fraction. `--room-size` is `<min>-<max>` in tiles (default `6-10`; the minimum cannot be below 4). `--difficulty` is accepted and does not change the map yet. Player 1's start is the header, in the top-left room, not an `APLAYER` sprite. The exit is a nuke button in the room farthest from that start.

How to load a generated file in EDuke32 and Mapster32 is in [docs/needs-human-check.md](docs/needs-human-check.md). Field layouts and the tile numbers are in [docs/verify.md](docs/verify.md).
