//! Thin CLI for the map generator.
//!
//! Milestone 1 exposes `generate-room`. Milestone 2 adds `generate-two-rooms`.
//! Milestone 3 adds `generate`: a seeded BSP layout of rooms and corridors.
//! Milestone 5 adds optional catalog loading on `generate`. The library parses
//! the text; this binary reads the files. Milestone 6 adds `init-catalog`,
//! which writes a draft catalog instead of a map. Milestone 7 populates the
//! generated map from the loaded catalog (enemies, pickups, decor) with
//! difficulty and density controls.

mod catalog_io;
mod init_catalog;

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use rand::RngCore;

#[derive(Debug, Parser)]
#[command(
    name = "duke3d-mapgen",
    version,
    about = "Write Duke Nukem 3D Build version 7 maps"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Write a seeded BSP dungeon.
    ///
    /// Rooms are placed by recursive partition, then joined by a spanning tree
    /// and `--loops` extra corridors. Player 1's start is the map header, in
    /// the top-left room, not an APLAYER sprite. The exit is a nuke button in
    /// the farthest room. With `--catalog`, enemies, pickups, and decor are
    /// placed from the catalog; without it the map keeps the verified fixture
    /// layout and no catalog sprites are placed.
    Generate {
        /// Seed for generation. If omitted, one `u64` is drawn from OS entropy,
        /// printed, and used for every later choice.
        #[arg(long)]
        seed: Option<u64>,
        /// Number of rooms.
        #[arg(long)]
        rooms: u32,
        /// Extra connections beyond the spanning tree. A whole number, not a
        /// fraction: `2` means two extra corridors.
        #[arg(long, value_parser = parse_loops, default_value_t = 0)]
        loops: u32,
        /// Room side range in tiles, as `<min>-<max>`. Default is 6-10.
        /// The minimum cannot be below 4 (a 2-tile door needs a shoulder on
        /// each side).
        #[arg(long, value_parser = parse_room_size, default_value = "6-10")]
        room_size: RoomSize,
        /// Skill level 1-5. Scales enemy count/tier and pickup scarcity when
        /// `--catalog` is used. Default 3 (docs/decisions.md). Without a
        /// catalog it is accepted but cannot change the fixture map.
        #[arg(
            long,
            value_parser = clap::value_parser!(u8).range(1..=5),
            default_value_t = mapgen::DEFAULT_DIFFICULTY
        )]
        difficulty: u8,
        /// Enemy density 0.0-1.0. Overrides the density implied by
        /// `--difficulty`. Requires `--catalog`.
        #[arg(long, value_parser = parse_density)]
        enemies: Option<f64>,
        /// Pickup density 0.0-1.0. `0.0` suppresses pickups. Requires
        /// `--catalog`.
        #[arg(long, value_parser = parse_density)]
        items: Option<f64>,
        /// Decorative sprite density 0.0-1.0. `0.0` suppresses decor. Requires
        /// `--catalog`.
        #[arg(long, value_parser = parse_density)]
        decor: Option<f64>,
        /// Number of secret rooms to tag with sector lotag 32767. Default 0.
        #[arg(long, default_value_t = 0)]
        secrets: u32,
        /// Enable the key + locked-door system. Requires `--catalog` with a
        /// `kind = "key"` pickup entry.
        #[arg(long)]
        keys: bool,
        /// Catalog directory. If omitted, the map uses the verified fixture
        /// tiles, does not read `catalogs/`, and places no catalog sprites.
        /// With `--catalog`, the strict loader runs and the selected theme's
        /// textures, shade range, and lighting are applied. See
        /// docs/decisions.md.
        #[arg(long)]
        catalog: Option<PathBuf>,
        /// Theme name inside the catalog. Requires `--catalog`. If omitted,
        /// the catalog's first theme is used.
        #[arg(long)]
        theme: Option<String>,
        /// Keep only catalog entries with `shareware = true`, then require
        /// the strict catalog rules to still hold. Requires `--catalog`.
        #[arg(long)]
        shareware: bool,
        /// Fail if a catalog entry that would be used is still
        /// `reviewed = false`. Requires `--catalog`. The default is a warning
        /// summary on stderr.
        #[arg(long)]
        strict_catalog: bool,
        /// `names.h` used to resolve sprite names. Requires `--catalog`.
        /// If omitted, `<catalog>/names.resolved.toml` is used when present.
        #[arg(long)]
        names_h: Option<PathBuf>,
        /// Output `.map` path. Parent directories are created.
        #[arg(long)]
        out: PathBuf,
    },
    /// Write a hand-built single-room v7 map (milestone 1).
    ///
    /// The map is deterministic: there is no seed and no RNG. Player 1's start
    /// is the map header, not an APLAYER sprite. The exit is a nuke button on
    /// the east wall, which is the wall the start faces.
    GenerateRoom {
        /// Output `.map` path. Parent directories are created.
        #[arg(long)]
        out: PathBuf,
    },
    /// Write two rooms joined by a corridor (milestone 2).
    ///
    /// The map is deterministic: there is no seed and no RNG. Player 1's start
    /// is the map header, in the first room, not an APLAYER sprite. The exit
    /// is a nuke button in the far room.
    GenerateTwoRooms {
        /// Output `.map` path. Parent directories are created.
        #[arg(long)]
        out: PathBuf,
    },
    /// Write a draft catalog from `names.h` instead of a map.
    ///
    /// Every drafted entry is `reviewed = false` and `shareware = "unknown"`
    /// unless a shareware map contained that picnum. Names that do not match
    /// a CON enemy or a pattern go to `unclassified.toml`. Without
    /// `--harvest-maps`, the theme is a placeholder skeleton (`picnum` is
    /// omitted; tile 0 is not used as a TODO). `generate` still uses the
    /// fixture tiles unless `--catalog` is passed, and it refuses a catalog
    /// that still has placeholders.
    InitCatalog {
        /// `names.h` to parse. Required. Every `#define NAME <decimal>` becomes a row.
        #[arg(long)]
        names_h: PathBuf,
        /// Directory to write the draft catalog into. Created if needed.
        #[arg(long)]
        out: PathBuf,
        /// CON file to scan for `actor` / `useractor`. Repeat for more than one.
        #[arg(long, action = clap::ArgAction::Append)]
        con: Vec<PathBuf>,
        /// Map file or directory of `.map` files. Textures become a theme
        /// named after the file. Repeat to pass more than one path.
        #[arg(long, action = clap::ArgAction::Append)]
        harvest_maps: Vec<PathBuf>,
        /// Map file or directory harvested the same way, and any picnum that
        /// appears is marked `shareware = true`. Absence stays `"unknown"`.
        #[arg(long, action = clap::ArgAction::Append)]
        shareware_maps: Vec<PathBuf>,
        /// Directory of ART files or explicit `TILES*.ART` files. Harvests
        /// `tilesiz[picnum].y` into `tile_height` for drafted decor rows.
        /// User-supplied files only; no ART/GRP is committed.
        #[arg(long, action = clap::ArgAction::Append)]
        art: Vec<PathBuf>,
        /// Name of the placeholder theme written when no harvested map uses it.
        #[arg(long, default_value = "default")]
        theme_name: String,
        /// Name-pattern table. Default: search upward for `data/name-patterns.toml`.
        #[arg(long)]
        patterns: Option<PathBuf>,
        /// Keep existing rows and append names that are not already present.
        /// Never rewrites a `reviewed = true` entry.
        #[arg(long)]
        merge: bool,
        /// Replace existing output files. Ignored for row updates when `--merge`
        /// is also set: merge still keeps existing rows.
        #[arg(long)]
        force: bool,
        /// Print the files and the summary. Do not create the output directory.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Clone, Copy, Debug)]
struct RoomSize {
    min: u32,
    max: u32,
}

fn parse_loops(raw: &str) -> std::result::Result<u32, String> {
    // SPEC.md lists a 0.0–1.0 fraction. This milestone uses a count, so a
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
            out,
        } => {
            // These flags have nothing to filter or populate until a catalog
            // is loaded. Reject them before drawing a seed so a usage error is
            // not paired with a seed that never generated a map.
            if catalog.is_none() && (enemies.is_some() || items.is_some() || decor.is_some()) {
                bail!(
                    "--enemies, --items, and --decor require --catalog (without --catalog, generate keeps the verified fixture layout and places no catalog sprites)"
                );
            }
            if catalog.is_none() && keys {
                bail!(
                    "--keys requires --catalog (keys come from pickups.toml kind = \"key\" entries)"
                );
            }
            if catalog.is_none()
                && (theme.is_some() || shareware || strict_catalog || names_h.is_some())
            {
                bail!(
                    "--theme, --shareware, --strict-catalog, and --names-h require --catalog (without --catalog, generate keeps the verified fixture tiles and does not read catalogs/)"
                );
            }
            let seed = match seed {
                Some(seed) => seed,
                None => entropy_seed()?,
            };
            // Printed even when generation fails, so the run can be repeated.
            println!("seed: {seed}");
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
            let params = mapgen::GenerateParams::try_new_with_population(
                seed,
                rooms,
                loops,
                room_size.min,
                room_size.max,
                difficulty,
                enemies,
                items,
                decor,
            )?
            .with_features(keys, secrets);
            params.check()?;
            let map = match loaded_catalog.as_ref() {
                Some(catalog) => mapgen::generate_with_catalog(&params, catalog)?,
                None => mapgen::generate(&params)?,
            };
            write_map(
                &out,
                &map,
                &format!(
                    "{rooms} rooms, {loops} extra loops, room size {}-{}, difficulty {}, secrets {}, keys {}",
                    room_size.min, room_size.max, difficulty, secrets, keys
                ),
            )
        }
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
    }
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

fn write_map(out: &std::path::Path, map: &mapgen::Map, label: &str) -> Result<()> {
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
