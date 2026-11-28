# AGENTS.md

Guidance for AI coding agents working in this repository.

## Project
A Rust library and CLI that generates random, playable, Rogue-style dungeon maps for Duke Nukem 3D as Build **version 7** `.map` files (Mapster32 / EDuke32 compatible). The full specification is in `SPEC.md`. Read it before making design changes, and follow it unless the human says otherwise.

## Repository layout (target)
```
Cargo.toml              # workspace
crates/mapgen/          # library: layout, geometry, decoration, validation, mapfile reader/writer
crates/cli/             # binary: argument parsing, catalog/config file I/O, file output
catalogs/               # TOML/JSON: textures, enemies, pickups, decor, themes
tests/                  # integration, golden and property tests
docs/                   # notes, decisions log
vendor-ref/             # git-ignored: local EDuke32 source/docs for reference only
SPEC.md
AGENTS.md
```

## Commands
- Build: `cargo build --workspace`
- Release build: `cargo build --workspace --release`
- Test: `cargo test --workspace`
- Lint: `cargo clippy --workspace --all-targets -- -D warnings`
- Format: `cargo fmt --all` (CI-style check: `cargo fmt --all -- --check`)
- Generate a map: `cargo run -p cli -- generate --seed 1 --rooms 10 --difficulty 3 --out out/test.map`
- Create a starter catalog: `cargo run -p cli -- init-catalog --names-h vendor-ref/names.h --out catalogs/ --dry-run`

All of build, the release build, test, clippy and fmt must pass before you consider a task done.

## Hard rules
1. **Never invent tile, sprite or picnum numbers, lotags or hitags from memory.** Take them from EDuke32's `names.h`, CON files, source code or the wiki (see `vendor-ref/` or the web). Anything uncertain gets recorded in `docs/verify.md` with the source consulted, or flagged for a human, not guessed. In milestones 1–4, the only allowed hardcoded tile numbers are a tiny verified fixture whose source is recorded in `docs/verify.md`.
2. **Target map version 7 only.** Respect the classic limits: 1024 sectors, 8192 walls, 4096 sprites. Fail with clear errors when exceeded.
2a. **Single-player start is the map header** (position, angle, start sector). An `APLAYER` sprite is only for multiplayer starts (a v1 non-goal). VERIFY this against EDuke32 / Mapster32 docs; do not invent a start sprite.
3. **Determinism.** `--seed` is optional. If omitted, OS entropy may be used only to pick the seed, which is then printed and passed into a `ChaCha8Rng`. All other randomness comes from that seeded RNG. No `thread_rng`, no further use of system time, no `HashMap` iteration order affecting output (use `BTreeMap` or sorted vectors). Same seed + params + catalogs must give byte-identical output.
4. **No game assets in the repo.** Do not commit or generate GRP, ART or official map files. Reference fixtures live outside the repo or are git-ignored.
5. **Catalogs are data.** From milestone 5 on, sprite and texture choices come from `catalogs/`, never hardcoded in Rust source. The schema and loader rules are in `SPEC.md` section 14. Name-pattern tables used by `init-catalog` are data files too, not code. In milestones 1–4, use only the verified fixture described in rule 1.
5a. **`init-catalog` never guesses silently.** Unclassifiable names go to `unclassified.toml`, every drafted entry is `reviewed = false`, `shareware` defaults to `"unknown"`, and `--merge` never touches `reviewed = true` entries. Tests for it use small synthetic `names.h`/CON snippets, never real engine or game files. The catalog loader has a draft mode, or `init-catalog` emits stubs, so drafts load; `generate` applies the strict loader rules (see `SPEC.md` section 14.5). Do not use `picnum = 0` as a TODO sentinel (tile 0 is a valid ART tile); use `placeholder = true` and omit `picnum`.
6. **Never panic on user input.** CLI params, config files and catalogs are validated and produce readable errors (`thiserror` in the library, `anyhow` in the CLI).
7. **A map is returned only if it passes the validator.** The validator is incremental: each milestone enables the checks its features need (see `SPEC.md` section 8). Key-before-lock applies from milestone 8. Do not weaken an already-enabled check to make tests pass.
8. **Keep geometry axis-aligned in v1.** No non-orthogonal walls or room-over-room tricks without a spec change.
9. **Secrets.** Never hardcode secrets, API keys, passwords, or tokens. Always use environment variables or a secrets manager. Never commit .env or credential files.

## Code conventions
- Library code is pure: no I/O outside the `mapfile` reader/writer module. Catalog and config file I/O belong in the CLI; the library parses data it is given.
- Small modules with clear ownership: `layout`, `geometry`, `portals`, `decorate`, `validate`, `mapfile`, `catalog`, `params`.
- Use newtypes or clear type aliases for Build units (tile units vs. Build x/y units vs. scaled z) so unit mix-ups become compile errors.
- Use `#[repr(C)]`-style explicit field layouts only inside `mapfile`; serialize manually in little-endian and assert struct sizes (sector 40, wall 32, sprite 44) in tests.
- Document every non-obvious engine rule at the point it is implemented, with a pointer to where it was verified.
- Write didactic comments that explain each flow (what the code is doing and why), not just a restatement of the next line.
- Keep public APIs small. Prefer returning `Result` over panicking.

## Testing expectations
- Unit tests for each geometry helper (winding, point-in-polygon, wall splitting, portal pairing).
- Reader/writer round-trip tests (including real maps from a local, git-ignored fixtures folder, skipped when absent).
- Property tests (`proptest`): for many seeds and parameter combinations, generation either yields a map that passes the validator or fails with a clean error.
- Golden test: fixed seed and params produce a byte-identical file.
- Any bug fix gets a regression test.

## Workflow
1. Work through the milestones in `SPEC.md` section 11 in order. Finish and test one before starting the next. One milestone per PR.
2. Make small, reviewable commits with clear messages.
3. Record non-trivial design decisions in `docs/decisions.md` (date, decision, reason).
4. Things you cannot verify without running the game (does it load, does the door open, is the exit reachable in play) go in `docs/needs-human-check.md` as a concrete checklist with the seed and command used to generate the map.
5. If the spec is ambiguous or contradicts engine behavior you found in the source, stop and report the conflict rather than silently choosing.

## Definition of done (per task)
- Code builds (including `cargo build --workspace --release`), tests pass, clippy and fmt are clean.
- New behavior is covered by tests.
- No unverified engine constants were introduced (or they are listed in `docs/verify.md`).
- `docs/` updated where relevant.
- Short summary of what changed, what was verified and what still needs human playtesting.

## What needs a human
- Visual confirmation that chosen textures and sprites look right (via Mapster32's tile selector).
- Confirming which catalog entries exist in the shareware GRP.
- Playtesting generated maps in EDuke32 (load, movement, doors, keys, exit, difficulty feel).
