//! Thin CLI for the map generator.
//!
//! Milestone 1 exposes `generate-room`. Milestone 2 adds `generate-two-rooms`.
//! Milestone 3 adds `generate`: a seeded BSP layout of rooms and corridors.
//! Milestone 5 adds optional catalog loading on `generate`. The library parses
//! the text; this binary reads the files. Milestone 6 adds `init-catalog`,
//! which writes a draft catalog instead of a map. Milestone 7 populates the
//! generated map from the loaded catalog (enemies, pickups, decor) with
//! difficulty and density controls. Milestone 8 adds themes, doors, keys,
//! secrets, and decor ceiling fit. Milestone 9 adds `--config` (TOML config
//! file), `--count` (batch generation), full option help, and `docs/cli.md`.
//!
//! Every user-facing error is an `anyhow` error printed by `main` (exit code
//! 1); clap usage errors exit with 2. No code path panics on user input.

mod catalog_io;
mod config_io;
mod init_catalog;
mod tile_gallery;

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use clap::{Parser, Subcommand};
use rand::RngCore;

use mapgen::config::DEFAULT_COUNT;

#[derive(Debug, Parser)]
#[command(
    name = "duke3d-mapgen",
    version,
    about = "Write Duke Nukem 3D Build version 7 maps",
    long_about = "Write Duke Nukem 3D Build version 7 maps, draft catalogs, and local tile galleries.\n\n\
Commands:\n  \
generate             write one map, or a batch of maps with --count\n  \
generate-room        write the hand-built single-room map\n  \
generate-two-rooms   write the hand-built two-room/corridor map\n  \
init-catalog         write a draft catalog from names.h and optional inputs\n  \
tile-gallery         render your own ART tiles into a local HTML tile gallery\n\n\
Run `<command> --help` for every option, its default and range, interactions, \
and examples. Full reference: docs/cli.md. Catalog schemas: docs/catalog-schema.md."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Write a seeded BSP dungeon (one map, or a batch with `--count`).
    ///
    /// Rooms are placed by recursive BSP partition, then joined by a spanning
    /// tree of corridors and `--loops` extra connections. Every connection gets
    /// a thin closed `ST_20` door where the geometry allows one. Player 1's
    /// start is the map header in the top-left room, not an APLAYER sprite; the
    /// exit is a nuke button in the farthest room.
    ///
    /// Without `--catalog`, the map uses the verified fixture (BRICK 626 on
    /// walls/floors/ceilings, DOORTILE1 152 on doors), does not read
    /// `catalogs/`, and places no catalog sprites. With `--catalog`, the strict
    /// loader runs, the selected theme's textures/shade/visibility are applied,
    /// and enemies/pickups/decor are placed.
    ///
    /// Parameter precedence: explicit CLI flags override `--config` values,
    /// which override built-in defaults. A config file uses snake_case keys
    /// matching the long option names (see `--config`).
    #[command(after_help = r#"Examples:
  duke3d-mapgen generate --seed 1 --rooms 10 --difficulty 3 --out out/test.map
  duke3d-mapgen generate --seed 1 --rooms 10 --loops 2 --out out/loops.map
  duke3d-mapgen generate --seed 1 --rooms 10 --catalog catalogs/ --theme fixture --keys --secrets 1 --out out/dungeon.map
  duke3d-mapgen generate --seed 7 --rooms 10 --count 3 --out out/batch
  duke3d-mapgen generate --config out/dungeon.toml
  duke3d-mapgen generate --config out/dungeon.toml --difficulty 5 --out out/hard.map

Config file (--config):
  TOML with snake_case keys: seed, rooms, loops, room_size = "6-10",
  difficulty, enemies, items, decor, secrets, keys, catalog, theme,
  shareware, strict_catalog, names_h, out, count.
  Unknown keys are errors. Values are validated with the same ranges as CLI
  flags; errors name the file and key. Paths inside the config (catalog,
  names_h, out) are resolved relative to the config file's directory.
  Booleans (keys, shareware, strict_catalog) accept true/false; passing the CLI
  flag turns the option on and overrides a config value of false (there is no
  --no-... form). Config values override built-in defaults.

Interactions:
  --enemies, --items, --decor, --theme, --keys, --shareware, --strict-catalog,
  and --names-h require --catalog.
  --difficulty without --catalog is accepted but has no map effect.
  --count 1 writes the exact --out file path; --count > 1 treats --out as a
  directory (created if needed) and writes map-<index:04>-seed-<seed>.map.
  Batch seed derivation: derived seed = base seed wrapping_add 0-based index.
  --keys needs a catalog with at least one kind = "key" pickup entry.
  --strict-catalog fails on reviewed = false; default is one warning summary.

See docs/cli.md for the full option reference and docs/catalog-schema.md for
catalog fields."#)]
    Generate {
        /// Seed for generation (u64).
        ///
        /// If omitted, one u64 is drawn from OS entropy, printed as `seed: ...`,
        /// and used for the whole run. Same seed + parameters + catalog gives
        /// byte-identical output. Config key: `seed` (non-negative integer).
        #[arg(long)]
        seed: Option<u64>,

        /// Number of rooms, 1-1024 (the classic sector limit).
        ///
        /// Required unless `rooms` is set in `--config`. Config key: `rooms`.
        #[arg(long)]
        rooms: Option<u32>,

        /// Extra connections beyond the spanning tree: a whole number >= 0.
        ///
        /// Default 0. A decimal such as 0.5 is rejected (this is a count, not
        /// a fraction). Generation fails cleanly if fewer can be routed.
        /// Config key: `loops`.
        #[arg(long, value_parser = parse_loops)]
        loops: Option<u32>,

        /// Room side range in tiles as `<min>-<max>` (default 6-10).
        ///
        /// `min` must be >= 4 (a 2-tile doorway needs a 1-tile shoulder on
        /// each side) and <= `max`. Config key: `room_size` (a string).
        #[arg(long, value_parser = parse_room_size)]
        room_size: Option<RoomSize>,

        /// Skill level 1-5 (default 3).
        ///
        /// Scales enemy count/tier, enemy eligibility, and ammo/health
        /// scarcity when `--catalog` is used. Without `--catalog` it is
        /// accepted but has no map effect. Config key: `difficulty`.
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        difficulty: Option<u8>,

        /// Enemy density 0.0-1.0; overrides the density implied by difficulty.
        ///
        /// Requires `--catalog`. Default: derived from `--difficulty`
        /// (0.30 at difficulty 1 up to 1.00 at difficulty 5). Config key:
        /// `enemies`.
        #[arg(long, value_parser = parse_density)]
        enemies: Option<f64>,

        /// Pickup density 0.0-1.0; 0.0 suppresses pickups.
        ///
        /// Requires `--catalog`. Default 0.65. Config key: `items`.
        #[arg(long, value_parser = parse_density)]
        items: Option<f64>,

        /// Decorative sprite density 0.0-1.0; 0.0 suppresses decor.
        ///
        /// Requires `--catalog`. Default 0.65. Config key: `decor`.
        #[arg(long, value_parser = parse_density)]
        decor: Option<f64>,

        /// Number of unused interior rooms to tag secret (sector lotag 32767).
        ///
        /// Default 0. Asking for more than fit is a clean error. Works with or
        /// without `--catalog`. Config key: `secrets`.
        #[arg(long)]
        secrets: Option<u32>,

        /// Enable the key + locked-door system.
        ///
        /// Requires `--catalog` with at least one `kind = "key"` entry in
        /// pickups.toml. Config key: `keys` (boolean).
        #[arg(long)]
        keys: bool,

        /// Catalog directory. Opt-in: if omitted, use the verified fixture.
        ///
        /// Without `--catalog`, the map uses BRICK 626 surfaces and DOORTILE1
        /// 152 doors, does not read `catalogs/`, and places no catalog sprites.
        /// With `--catalog`, the strict loader runs and the selected theme's
        /// textures, shade, visibility, and sprite population are applied.
        /// Config key: `catalog` (path relative to the config file).
        #[arg(long)]
        catalog: Option<PathBuf>,

        /// Theme name inside the catalog. Requires `--catalog`.
        ///
        /// Default: the catalog's first theme in file order. If the selected
        /// theme has non-empty `decor_groups`, only matching decor is placed.
        /// Config key: `theme`.
        #[arg(long)]
        theme: Option<String>,

        /// Keep only entries with `shareware = true`, then require strict rules.
        ///
        /// Requires `--catalog`. A gap after filtering is an error even in
        /// other modes. `"unknown"` is not evidence of shareware availability
        /// and is filtered out. Config key: `shareware` (boolean).
        #[arg(long)]
        shareware: bool,

        /// Fail if any catalog entry that would be used is `reviewed = false`.
        ///
        /// Requires `--catalog`. Default: one summary warning on stderr.
        /// Config key: `strict_catalog` (boolean).
        #[arg(long)]
        strict_catalog: bool,

        /// `names.h` used to resolve sprite names. Requires `--catalog`.
        ///
        /// If omitted, `<catalog>/names.resolved.toml` is used when present.
        /// If both are present, names.h wins same-name conflicts and the
        /// cached table fills names absent from names.h (such as CON-defined
        /// actor tile names from an older names.h). Config key: `names_h`
        /// (path relative to the config file).
        #[arg(long)]
        names_h: Option<PathBuf>,

        /// TOML config file supplying any `generate` options.
        ///
        /// Keys are snake_case long-option names. CLI flags override config
        /// values; config values override built-in defaults. Unknown keys and
        /// out-of-range values fail with errors naming the file and key. Paths
        /// in the config are relative to the config file's directory. This
        /// option itself cannot appear inside a config (`config` is unknown).
        #[arg(long)]
        config: Option<PathBuf>,

        /// Number of maps to generate (>= 1, default 1).
        ///
        /// `--count 1` keeps single-file behavior: `--out` is the `.map` path.
        /// `--count > 1` makes `--out` a directory (created if needed) and
        /// writes `map-<index:04>-seed-<seed>.map` (index is 1-based, padded to
        /// at least 4 digits). Derived seed for index i (0-based) is
        /// `base.wrapping_add(i as u64)`, so the same base seed reproduces the
        /// batch. Config key: `count`.
        #[arg(long, value_parser = parse_count)]
        count: Option<u32>,

        /// Output `.map` file (count 1) or directory (count > 1).
        ///
        /// Required unless `out` is set in `--config`. Parent directories are
        /// created. With `--count 1`, this exact path is written; with
        /// `--count > 1` it is the output directory. Config key: `out` (path
        /// relative to the config file).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Write a hand-built single-room v7 map (milestone 1).
    ///
    /// Deterministic: no seed and no RNG. Player 1's start is the map header,
    /// not an APLAYER sprite. The exit is a nuke button on the east wall, the
    /// wall the start faces. Room height is 256 editor pixels, matching the
    /// default generation height.
    #[command(after_help = r#"Examples:
  duke3d-mapgen generate-room --out out/room.map

The map is byte-identical on every run. Open it in Mapster32/EDuke32 with the
commands in docs/needs-human-check.md."#)]
    GenerateRoom {
        /// Output `.map` path. Required. Parent directories are created.
        #[arg(long)]
        out: PathBuf,
    },
    /// Write two rooms joined by a corridor (milestone 2).
    ///
    /// Deterministic: no seed and no RNG. Player 1's start is the map header in
    /// the first room, facing the corridor, not an APLAYER sprite. The exit is
    /// a nuke button in the far room. The doorway splits each room wall into
    /// left, portal, and right segments.
    #[command(after_help = r#"Examples:
  duke3d-mapgen generate-two-rooms --out out/two_rooms.map

The map is byte-identical on every run. Open it in Mapster32/EDuke32 with the
commands in docs/needs-human-check.md."#)]
    GenerateTwoRooms {
        /// Output `.map` path. Required. Parent directories are created.
        #[arg(long)]
        out: PathBuf,
    },
    /// Write a draft catalog from `names.h` instead of a map.
    ///
    /// Every drafted entry is `reviewed = false` and `shareware = "unknown"`
    /// unless a shareware map contained that picnum. Enemies come only from CON
    /// `useractor` blocks marked enemy/enemystayput; pickups and decor come
    /// from `data/name-patterns.toml`; anything unmatched goes to
    /// `unclassified.toml` (never guessed into a category). Without
    /// `--harvest-maps`, the theme is a placeholder skeleton (`picnum` omitted,
    /// `placeholder = true`). `generate` still uses the fixture unless
    /// `--catalog` is passed, and refuses a catalog that has placeholders.
    ///
    /// Outputs six files in `--out`: `themes.toml`, `enemies.toml`,
    /// `pickups.toml`, `decor.toml`, `unclassified.toml`, and
    /// `names.resolved.toml`. `rooms.toml` is not written. Writes are
    /// deterministic (sorted, date-free).
    #[command(after_help = r#"Examples:
  # Print a draft from names.h and write nothing:
  duke3d-mapgen init-catalog --names-h vendor-ref/eduke32/source/duke3d/src/names.h --out out/draft-catalog --dry-run

  # Write a draft, marking enemies from CON, harvesting a generated map as a theme,
  # and reading ART tile heights for decor:
  duke3d-mapgen init-catalog --names-h names.h --con GAME.CON --harvest-maps out/room.map --art /path/to/TILES000.ART --out out/draft-catalog

  # Harvest official shareware maps too: assets seen there get shareware = true.
  duke3d-mapgen init-catalog --names-h names.h --shareware-maps /path/to/shareware-maps/ --out out/draft-catalog

  # Keep existing rows (reviewed = true is never rewritten) and append new names:
  duke3d-mapgen init-catalog --names-h names.h --out catalogs/ --merge

Outputs and rules:
  themes.toml          one [[theme]] per harvested map (named after its file stem), plus the
                       placeholder --theme-name skeleton if no map has that name; textures are
                       weighted by usage count; door_tile is a placeholder (harvest never guesses
                       a door lotag). source = "harvest:<mapname>".
  enemies.toml         CON useractor enemy/enemystayput rows; tier from strength buckets (policy);
                       no --con means no enemy rows.
  pickups.toml         rows matching pickup patterns (data/name-patterns.toml), with per-kind
                       defaults for scarcity, uniqueness, and room_types.
  decor.toml           rows matching decor patterns; tile_height comes only from --art.
  unclassified.toml    names matching nothing. Ignored by generate.
  names.resolved.toml  cached name -> picnum table so generate can resolve names without --names-h.

  --harvest-maps / --shareware-maps accept a .map file or a directory of *.map
  files (directories are read non-recursively, sorted). --shareware-maps also
  marks picnums it contains shareware = true; absence stays "unknown".
  --merge keeps existing row text and appends only new names; it never
  rewrites reviewed = true. --force replaces the six files. With neither flag,
  an existing output file is an error. If both are set, merge wins and a
  warning is printed. --dry-run prints the files and summary, does not create
  the output directory, and still refuses to overwrite without --force/--merge.

See docs/cli.md (harvest worked example) and docs/catalog-schema.md (every
output field)."#)]
    InitCatalog {
        /// `names.h` to parse. Required. Every `#define NAME <decimal>` is a row.
        ///
        /// Must be the engine names.h format (`#define NAME <decimal>`,
        /// comments, blank lines). Hex and expressions are rejected. Every
        /// resolved name is cached in `names.resolved.toml`, plus CON-defined
        /// actor tile names that names.h does not define.
        #[arg(long)]
        names_h: PathBuf,

        /// Directory to write the draft catalog into. Required.
        ///
        /// Created if needed. Must not be an existing non-directory file.
        #[arg(long)]
        out: PathBuf,

        /// CON file to scan for `actor` / `useractor`. Repeatable.
        ///
        /// Only `useractor` blocks whose type sets the badguy bits (enemy or
        /// enemystayput) become enemies. A classic `actor` is not an enemy.
        /// Without any `--con`, `enemies.toml` is empty. An actor tile token
        /// may be a names.h name, a CON `define` name, or a decimal picnum; a
        /// CON define whose picnum has no names.h name uses the define name
        /// and is cached in `names.resolved.toml` (a bare decimal with no name
        /// uses its decimal spelling). Define collisions warn and never fail.
        /// `define` directives from all `--con` files are resolved together
        /// independent of order (duplicates keep the first in `--con` order;
        /// cycles are errors; expressions are rejected). `include` lines warn
        /// and are not followed.
        #[arg(long, action = clap::ArgAction::Append)]
        con: Vec<PathBuf>,

        /// Map file, or directory of `.map` files, to harvest. Repeatable.
        ///
        /// Each harvested map produces one theme named after its file stem with
        /// wall/floor/ceiling textures weighted by usage count, and sets draft
        /// weights and `source = "harvest:<mapname>"` on sprite rows whose
        /// picnum appears. Directories contribute `*.map` files in that
        /// directory only, sorted. An empty surface list becomes a placeholder.
        /// Inputs are your own maps; never committed.
        #[arg(long, action = clap::ArgAction::Append)]
        harvest_maps: Vec<PathBuf>,

        /// Shareware map file or directory; harvested like `--harvest-maps`.
        ///
        /// Every picnum that appears in one of these maps (sprites, walls,
        /// floors, ceilings) is marked `shareware = true`. Assets not seen stay
        /// `"unknown"` because absence is not proof. Using the same file in
        /// both lists reads it once and marks it shareware.
        #[arg(long, action = clap::ArgAction::Append)]
        shareware_maps: Vec<PathBuf>,

        /// Directory of ART files, or explicit `TILES*.ART` files. Repeatable.
        ///
        /// Reads Build ART v1 headers and copies `tilesiz[picnum].y` into
        /// `tile_height` on drafted decor rows. A directory contributes its
        /// `*.ART` files sorted; later sources override duplicate picnums.
        /// User-supplied files only; no ART/GRP is committed. Decor with no
        /// matching tile keeps `tile_height` omitted and warns; `generate`
        /// then uses the conservative 512 px fallback and skips it.
        #[arg(long, action = clap::ArgAction::Append)]
        art: Vec<PathBuf>,

        /// Name of the placeholder theme when no harvested map uses it.
        ///
        /// Default `default`. If a harvested map has this file stem, that
        /// harvested theme replaces the skeleton.
        #[arg(long, default_value = "default")]
        theme_name: String,

        /// Name-pattern table (TOML). Default: search upward for `data/name-patterns.toml`.
        ///
        /// Without this option, `init-catalog` finds `data/name-patterns.toml`
        /// by searching upward from the current working directory (up to 8
        /// levels). Run from the repo root, or pass `--patterns <path>`.
        /// Patterns are tried in file order; the first match wins. This option
        /// is not in SPEC.md's flag list but keeps the table editable data.
        #[arg(long)]
        patterns: Option<PathBuf>,

        /// Keep existing rows and append names that are not already present.
        ///
        /// Never rewrites a `reviewed = true` row (or any existing row): old
        /// text is kept as-is. `names.resolved.toml` is rebuilt from this run's
        /// `names.h`, CON-only actor tile names, plus old names they do not
        /// define. A name left in `unclassified.toml` is not promoted by a
        /// later merge. If both `--merge` and `--force` are passed, merge wins
        /// (with a warning).
        #[arg(long)]
        merge: bool,

        /// Replace existing output files.
        ///
        /// Without `--force` or `--merge`, an existing output file is an error
        /// and nothing is written. When combined with `--merge`, merge wins and
        /// existing rows are kept. `--force` rewrites all six files fresh.
        #[arg(long)]
        force: bool,

        /// Print what would be written; do not write or create directories.
        ///
        /// Still validates inputs, computes the full draft, and enforces the
        /// overwrite check (use `--force`/`--merge` to preview over existing
        /// files). Prints each file path and body plus the summary.
        #[arg(long)]
        dry_run: bool,
    },
    /// Render your own ART tiles into a local, self-contained HTML gallery.
    ///
    /// Reads tile art from your own game files and writes one HTML file with
    /// embedded PNG data URIs, names, sizes, animation info, and optional
    /// catalog-usage marks. Nothing is downloaded and no network requests are
    /// made. The input tiles are never copied into the repository.
    ///
    /// Inputs (choose one): `--grp <DUKE3D.GRP>` reads `TILES*.ART` and
    /// `PALETTE.DAT` from a Build GRP container; or `--art <path>...` supplies
    /// a directory of `*.ART` files or explicit ART files and requires
    /// `--palette <PALETTE.DAT>`. `--grp` cannot be mixed with `--art` or
    /// `--palette`.
    ///
    /// Output: one self-contained HTML file (default
    /// `out/tile-gallery.gallery.html`). It embeds tile art decoded from your
    /// own files, so it is for local use only: do not commit or redistribute
    /// it (`*.gallery.html` is git-ignored).
    ///
    /// Format facts (verified against EDuke32): ART pixels are column-major
    /// palette indices; index 255 is transparent; `PALETTE.DAT` starts with
    /// 768 bytes of 6-bit RGB scaled by `v << 2`; empty 0x0 tiles are skipped;
    /// a later ART file overrides duplicate picnums. Palette index 255 is
    /// shown transparent.
    #[command(after_help = r#"Examples:
  # Render every tile from your own DUKE3D.GRP to the default output:
  duke3d-mapgen tile-gallery --grp /path/to/DUKE3D.GRP

  # Render explicit ART files with a separate palette:
  duke3d-mapgen tile-gallery --art /path/to/TILES000.ART --palette /path/to/PALETTE.DAT --out out/tiles.gallery.html

  # Label with names.h, mark catalog tiles, and filter the cards:
  duke3d-mapgen tile-gallery --art /path/to/duke3d/ --palette /path/to/PALETTE.DAT --names-h vendor-ref/eduke32/source/duke3d/src/names.h --catalog catalogs/ --range 0-1023 --min-size 32 --force

Inputs and interactions:
  --grp <DUKE3D.GRP>       read TILES*.ART and PALETTE.DAT from the GRP;
                           cannot be combined with --art or --palette.
  --art <path>...          repeatable directory of *.ART files or explicit ART
                           files; requires --palette.
  --palette <PALETTE.DAT>  first 768 bytes are 6-bit RGB; required with --art.
  --names-h <path>         labels tiles with names.h names, or accepts a
                           names.resolved.toml table. Overrides a catalog's
                           names.resolved.toml. If --catalog is given and no
                           --names-h is passed, <catalog>/names.resolved.toml is
                           used when present.
  --catalog <dir>          marks tiles referenced by themes.toml (wall_tiles,
                           floor_tiles, ceiling_tiles, door_tile), decor.toml,
                           enemies.toml, and pickups.toml, and lists where each
                           tile is used.
  --range <start>-<end>    inclusive picnum range (0..=30719); default all.
  --min-size <pixels>      skip tiles whose width or height is below this
                           value; default 0.
  --out <file.html>        default: out/tile-gallery.gallery.html.
  --force                  overwrite an existing output file; without it an
                           existing output is an error.

Details:
  - Empty 0x0 ART tiles are skipped and counted in the summary.
  - Duplicate picnums: the later ART source wins (matching engine ART order).
  - The page has a search box (picnum or name), "named tiles only", and (with
    --catalog) "catalog tiles only". Click a card to copy its picnum; a
    fallback handles file:// where the clipboard API is unavailable.
  - Output is deterministic: same inputs give byte-identical HTML.
  - The HTML is self-contained with no external URLs or network requests, but
    it contains game art: keep it local, never commit or redistribute it.
  - Exit codes: 0 success; 2 clap usage/value errors; 1 runtime/IO/format errors.

See docs/cli.md (tile-gallery section) and docs/verify.md (engine facts)."#)]
    TileGallery {
        /// Build GRP container supplying `TILES*.ART` and `PALETTE.DAT`.
        ///
        /// Entries are looked up case-insensitively, matching the engine.
        /// Cannot be combined with `--art` or `--palette`. Use your own
        /// legally obtained game file; never commit or redistribute it.
        #[arg(long, value_name = "DUKE3D.GRP")]
        grp: Option<PathBuf>,

        /// Directory of `*.ART` files or explicit `TILES*.ART` files.
        ///
        /// Repeatable. A directory contributes its `*.ART` files sorted;
        /// explicit files apply in argument order. Requires `--palette`.
        /// Cannot be combined with `--grp`. Later sources override duplicate
        /// picnums. Use your own game files only; never commit ART/GRP files.
        #[arg(long, action = clap::ArgAction::Append, value_name = "PATH")]
        art: Vec<PathBuf>,

        /// `PALETTE.DAT` supplying the 6-bit RGB palette.
        ///
        /// Required with `--art`; cannot be combined with `--grp` (which reads
        /// PALETTE.DAT from the container). The first 768 bytes are 256 RGB
        /// triples; each component is scaled by `v << 2` like EDuke32.
        #[arg(long, value_name = "PALETTE.DAT")]
        palette: Option<PathBuf>,

        /// Output HTML file (default `out/tile-gallery.gallery.html`).
        ///
        /// Parent directories are created. Existing files are not overwritten
        /// without `--force`. The output embeds game art: local use only.
        #[arg(long, default_value = tile_gallery::DEFAULT_OUT, value_name = "FILE.html")]
        out: PathBuf,

        /// Name table for tile labels: `names.h` or `names.resolved.toml`.
        ///
        /// Accepts `#define NAME <decimal>` lines or a cached `[[name]]` TOML
        /// table. Overrides `<catalog>/names.resolved.toml`. If a tile has
        /// several names, all of them are shown and searchable.
        #[arg(long, value_name = "PATH")]
        names_h: Option<PathBuf>,

        /// Catalog directory whose tile usage is marked on the cards.
        ///
        /// Reads `themes.toml` (`wall_tiles`, `floor_tiles`, `ceiling_tiles`,
        /// `door_tile`), `decor.toml`, `enemies.toml`, and `pickups.toml`
        /// (sprite entries resolve by `name`). Also supplies labels from
        /// `names.resolved.toml` unless `--names-h` overrides. Draft
        /// placeholders and missing files are tolerated.
        #[arg(long, value_name = "DIR")]
        catalog: Option<PathBuf>,

        /// Inclusive picnum range as `<start>-<end>` (for example `0-1023`).
        ///
        /// Default: all tiles. Both endpoints must be in 0..=30719 and
        /// `start <= end`; a reversed or malformed range is a usage error.
        #[arg(long, value_parser = parse_picnum_range, value_name = "START-END")]
        range: Option<(i32, i32)>,

        /// Skip tiles whose width or height is below this many pixels.
        ///
        /// Default 0 (keep every non-empty tile). Both dimensions must be at
        /// least this value. Negative or out-of-range values are usage errors.
        #[arg(long, default_value_t = 0, value_name = "PIXELS")]
        min_size: u16,

        /// Overwrite an existing output HTML file.
        ///
        /// Without `--force`, an existing `--out` path is an error and nothing
        /// is written. Directory output paths are always rejected.
        #[arg(long)]
        force: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RoomSize {
    min: u32,
    max: u32,
}

/// `--config` is resolved against the config file's directory by the config
/// loader, so this struct holds the path fields exactly as clap parsed them.
struct GenerateCli {
    seed: Option<u64>,
    rooms: Option<u32>,
    loops: Option<u32>,
    room_size: Option<RoomSize>,
    difficulty: Option<u8>,
    enemies: Option<f64>,
    items: Option<f64>,
    decor: Option<f64>,
    secrets: Option<u32>,
    keys: bool,
    catalog: Option<PathBuf>,
    theme: Option<String>,
    shareware: bool,
    strict_catalog: bool,
    names_h: Option<PathBuf>,
    config: Option<PathBuf>,
    count: Option<u32>,
    out: Option<PathBuf>,
}

fn parse_loops(raw: &str) -> std::result::Result<u32, String> {
    // SPEC.md lists a 0.0–1.0 fraction. This project uses a count, so a
    // decimal is a usage error rather than a silent truncation. See
    // docs/decisions.md.
    if raw.contains('.') {
        return Err(format!(
            "loops must be a whole number of extra connections (for example 2), not a fraction (got {raw})"
        ));
    }
    raw.parse::<u32>()
        .map_err(|_| format!("invalid loops count {raw}"))
}

fn parse_room_size(raw: &str) -> std::result::Result<RoomSize, String> {
    let Some((min, max)) = raw.split_once('-') else {
        return Err(format!("room size must be <min>-<max> in tiles, got {raw}"));
    };
    let min = min
        .parse::<u32>()
        .map_err(|_| format!("invalid room size min '{min}'"))?;
    let max = max
        .parse::<u32>()
        .map_err(|_| format!("invalid room size max '{max}'"))?;
    Ok(RoomSize { min, max })
}

fn parse_density(raw: &str) -> std::result::Result<f64, String> {
    let value: f64 = raw
        .parse()
        .map_err(|_| format!("density must be a number between 0.0 and 1.0, got {raw}"))?;
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(format!("density must be between 0.0 and 1.0, got {raw}"));
    }
    Ok(value)
}

fn parse_picnum_range(raw: &str) -> std::result::Result<(i32, i32), String> {
    let Some((start_raw, end_raw)) = raw.split_once('-') else {
        return Err(format!(
            "range must be <start>-<end> (inclusive picnums, for example 0-1023), got {raw}"
        ));
    };
    let start = start_raw
        .parse::<i32>()
        .map_err(|_| format!("invalid range start '{start_raw}' in {raw}"))?;
    let end = end_raw
        .parse::<i32>()
        .map_err(|_| format!("invalid range end '{end_raw}' in {raw}"))?;
    let max = mapgen::mapfile::MAX_TILES - 1;
    if start < 0 || end < 0 {
        return Err(format!(
            "range endpoints must be non-negative picnums 0..={max}, got {raw}"
        ));
    }
    if start > end {
        return Err(format!(
            "range start {start} is greater than range end {end} in {raw}"
        ));
    }
    if end > max {
        return Err(format!(
            "range end {end} exceeds the maximum picnum {max} (0..=30719)"
        ));
    }
    Ok((start, end))
}

fn parse_count(raw: &str) -> std::result::Result<u32, String> {
    let value = raw
        .parse::<u32>()
        .map_err(|_| format!("count must be a whole number >= 1, got {raw}"))?;
    if value == 0 {
        return Err("--count must be at least 1 (use --count 1 for a single map)".to_string());
    }
    Ok(value)
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Generate {
            seed,
            rooms,
            loops,
            room_size,
            difficulty,
            enemies,
            items,
            decor,
            secrets,
            keys,
            catalog,
            theme,
            shareware,
            strict_catalog,
            names_h,
            config,
            count,
            out,
        } => run_generate(GenerateCli {
            seed,
            rooms,
            loops,
            room_size,
            difficulty,
            enemies,
            items,
            decor,
            secrets,
            keys,
            catalog,
            theme,
            shareware,
            strict_catalog,
            names_h,
            config,
            count,
            out,
        }),
        Command::GenerateRoom { out } => {
            // The library validates before returning. A failed check is a bug in
            // the hand-built map, not bad user input, but it must still be a readable error.
            let map = mapgen::single_room().context("the hand-built room failed validation")?;
            write_map(&out, &map, "hand-built single room, no seed")
        }
        Command::GenerateTwoRooms { out } => {
            let map = mapgen::two_rooms().context("the two-room map failed validation")?;
            write_map(&out, &map, "two rooms joined by a corridor, no seed")
        }
        Command::InitCatalog {
            names_h,
            out,
            con,
            harvest_maps,
            shareware_maps,
            art,
            theme_name,
            patterns,
            merge,
            force,
            dry_run,
        } => init_catalog::run(&init_catalog::InitArgs {
            names_h,
            out,
            con,
            harvest_maps,
            shareware_maps,
            art,
            theme_name,
            patterns,
            merge,
            force,
            dry_run,
        }),
        Command::TileGallery {
            grp,
            art,
            palette,
            out,
            names_h,
            catalog,
            range,
            min_size,
            force,
        } => tile_gallery::run(&tile_gallery::TileGalleryArgs {
            grp,
            art,
            palette,
            out,
            names_h,
            catalog,
            range,
            min_size,
            force,
        }),
    }
}

/// Merge one `generate` invocation from CLI flags, an optional config file, and
/// the built-in defaults. Returns only after every usage/range check that does
/// not need a seed has passed, so a bad invocation never prints a seed or
/// writes a file.
fn run_generate(cli: GenerateCli) -> Result<()> {
    // File I/O and path resolution stay in the CLI. The library parses and
    // range-checks the text, including unknown keys and per-key errors.
    let loaded = match &cli.config {
        Some(path) => Some(config_io::read_config(path)?),
        None => None,
    };
    let cfg = loaded.as_ref().map(|loaded| &loaded.config);
    let cfg_dir = loaded.as_ref().map(|loaded| loaded.dir.as_path());

    let seed = cli.seed.or(cfg.and_then(|cfg| cfg.seed));
    let rooms = cli.rooms.or(cfg.and_then(|cfg| cfg.rooms)).ok_or_else(|| {
        anyhow!("--rooms is required (pass --rooms <n> or set `rooms` in the config file)")
    })?;
    let loops = cli.loops.or(cfg.and_then(|cfg| cfg.loops)).unwrap_or(0);
    let room_size = cli
        .room_size
        .map(|size| (size.min, size.max))
        .or(cfg.and_then(|cfg| cfg.room_size))
        .unwrap_or((mapgen::DEFAULT_ROOM_MIN, mapgen::DEFAULT_ROOM_MAX));
    let difficulty = cli
        .difficulty
        .or(cfg.and_then(|cfg| cfg.difficulty))
        .unwrap_or(mapgen::DEFAULT_DIFFICULTY);
    let enemies = cli.enemies.or(cfg.and_then(|cfg| cfg.enemies));
    let items = cli.items.or(cfg.and_then(|cfg| cfg.items));
    let decor = cli.decor.or(cfg.and_then(|cfg| cfg.decor));
    let secrets = cli.secrets.or(cfg.and_then(|cfg| cfg.secrets)).unwrap_or(0);
    // Boolean CLI flags have no `--no-...` form. Passing the flag turns the
    // option on; otherwise the config value (true or false) or false applies.
    let keys = cli.keys || cfg.and_then(|cfg| cfg.keys).unwrap_or(false);
    let shareware = cli.shareware || cfg.and_then(|cfg| cfg.shareware).unwrap_or(false);
    let strict_catalog =
        cli.strict_catalog || cfg.and_then(|cfg| cfg.strict_catalog).unwrap_or(false);
    let theme = cli.theme.or_else(|| cfg.and_then(|cfg| cfg.theme.clone()));
    let catalog = merge_path(
        cli.catalog,
        cfg.and_then(|cfg| cfg.catalog.as_ref()),
        cfg_dir,
    );
    let names_h = merge_path(
        cli.names_h,
        cfg.and_then(|cfg| cfg.names_h.as_ref()),
        cfg_dir,
    );
    let count = cli
        .count
        .or(cfg.and_then(|cfg| cfg.count))
        .unwrap_or(DEFAULT_COUNT);
    let out =
        merge_path(cli.out, cfg.and_then(|cfg| cfg.out.as_ref()), cfg_dir).ok_or_else(|| {
            anyhow!("--out is required (pass --out <path> or set `out` in the config file)")
        })?;

    if count == 0 {
        bail!("--count must be at least 1 (use --count 1 for a single map)");
    }

    // These flags have nothing to filter or populate until a catalog is loaded.
    // Reject them before drawing a seed so a usage error is not paired with a
    // seed that never generated a map.
    if catalog.is_none() && (enemies.is_some() || items.is_some() || decor.is_some()) {
        bail!(
            "--enemies, --items, and --decor require --catalog (without --catalog, generate keeps the verified fixture layout and places no catalog sprites)"
        );
    }
    if catalog.is_none() && keys {
        bail!("--keys requires --catalog (keys come from pickups.toml kind = \"key\" entries)");
    }
    if catalog.is_none() && (theme.is_some() || shareware || strict_catalog || names_h.is_some()) {
        bail!(
            "--theme, --shareware, --strict-catalog, and --names-h require --catalog (without --catalog, generate keeps the verified fixture tiles and does not read catalogs/)"
        );
    }

    // Validate the static ranges before reading entropy or loading files. A
    // dummy seed is fine: this only runs GenerateParams::check, which does not
    // use the seed.
    let static_check = mapgen::GenerateParams::try_new_with_population(
        0,
        rooms,
        loops,
        room_size.0,
        room_size.1,
        difficulty,
        enemies,
        items,
        decor,
    )?
    .with_features(keys, secrets);
    static_check.check()?;

    let base_seed = match seed {
        Some(seed) => seed,
        None => entropy_seed()?,
    };
    // Printed even when generation fails, so the run can be repeated.
    println!("seed: {base_seed}");

    let loaded_catalog = match catalog {
        Some(dir) => Some(catalog_io::load_for_generate(
            &catalog_io::CatalogRequest {
                dir,
                theme,
                shareware_only: shareware,
                require_reviewed: strict_catalog,
                names_h,
            },
        )?),
        None => None,
    };

    let label = format!(
        "{rooms} rooms, {loops} extra loops, room size {}-{}, difficulty {}, secrets {}, keys {}",
        room_size.0, room_size.1, difficulty, secrets, keys
    );

    if count == 1 {
        let params = mapgen::GenerateParams::try_new_with_population(
            base_seed,
            rooms,
            loops,
            room_size.0,
            room_size.1,
            difficulty,
            enemies,
            items,
            decor,
        )?
        .with_features(keys, secrets);
        params.check()?;
        let map = build_map(&params, loaded_catalog.as_ref())?;
        return write_map(&out, &map, &label);
    }

    // Batch mode: --out is a directory. Refuse an existing regular file before
    // generating anything; create the directory only after validation succeeds.
    if out.exists() && !out.is_dir() {
        bail!(
            "--out {} exists and is not a directory; --count {} writes one .map per seed into a directory",
            out.display(),
            count
        );
    }
    std::fs::create_dir_all(&out)
        .with_context(|| format!("could not create directory {}", out.display()))?;

    // Derived seed: base_seed.wrapping_add(index). For count 1 this would be
    // the base seed; count 1 keeps the exact --out path above instead.
    for index in 0..count {
        let derived_seed = base_seed.wrapping_add(u64::from(index));
        let params = mapgen::GenerateParams::try_new_with_population(
            derived_seed,
            rooms,
            loops,
            room_size.0,
            room_size.1,
            difficulty,
            enemies,
            items,
            decor,
        )?
        .with_features(keys, secrets);
        params.check()?;
        // build_map/generate validate before returning, so each map is
        // validated before it is written.
        let map = build_map(&params, loaded_catalog.as_ref())?;
        let filename = format!("map-{:04}-seed-{derived_seed}.map", index + 1);
        let path = out.join(filename);
        write_map(&path, &map, &format!("seed {derived_seed}; {label}"))?;
    }
    Ok(())
}

/// Pick a CLI path if present, otherwise resolve a config-file path relative to
/// the config file's directory. CLI paths are never rewritten.
fn merge_path(
    cli: Option<PathBuf>,
    config: Option<&PathBuf>,
    config_dir: Option<&Path>,
) -> Option<PathBuf> {
    if cli.is_some() {
        return cli;
    }
    config.map(|path| match config_dir {
        Some(dir) => config_io::resolve_path(dir, path),
        None => path.clone(),
    })
}

/// Generate one map from already-validated params and an optional catalog.
/// Both library entry points validate before returning the map.
fn build_map(
    params: &mapgen::GenerateParams,
    catalog: Option<&mapgen::catalog::Catalog>,
) -> Result<mapgen::Map> {
    let map = match catalog {
        Some(catalog) => mapgen::generate_with_catalog(params, catalog)?,
        None => mapgen::generate(params)?,
    };
    Ok(map)
}

/// One `u64` from the OS RNG. This is the only entropy the program reads.
/// The library then uses that value as a `ChaCha8Rng` seed and nothing else.
fn entropy_seed() -> Result<u64> {
    let mut bytes = [0u8; 8];
    rand::rngs::OsRng
        .try_fill_bytes(&mut bytes)
        .context("could not read OS entropy to choose a seed")?;
    Ok(u64::from_le_bytes(bytes))
}

fn write_map(out: &Path, map: &mapgen::Map, label: &str) -> Result<()> {
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("could not create directory {}", parent.display()))?;
        }
    }
    map.write_to(out)
        .with_context(|| format!("could not write {}", out.display()))?;
    println!("wrote {} ({label})", out.display());
    Ok(())
}
