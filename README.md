# duke3d_proc_mapper

A Rust library and CLI that writes Build **version 7** `.map` files for Duke Nukem 3D (Mapster32 / EDuke32). Generation will be a seeded Rogue-style dungeon. Milestone 1 is the map reader/writer and one hand-built room.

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

There is no seed. The same command always writes the same bytes. Player 1's start is the map header, not an `APLAYER` sprite.

How to load that file in EDuke32 and Mapster32 is in [docs/needs-human-check.md](docs/needs-human-check.md). Field layouts and the tile numbers in the room are in [docs/verify.md](docs/verify.md).
