//! Thin CLI for the map generator.
//!
//! Milestone 1 exposes `generate-room`. Milestone 2 adds `generate-two-rooms`.
//! Milestone 3 adds `generate`: a seeded BSP layout of rooms and corridors.
//! `init-catalog` arrives later. Catalog and config I/O will live here; the
//! library stays free of that I/O.

use std::path::PathBuf;

use anyhow::{Context, Result};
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
    /// the farthest room. `--difficulty` is accepted so the documented command
    /// works; it does not change the map yet.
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
        /// Skill level 1-5. Parsed and ignored until enemies exist.
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        difficulty: Option<u8>,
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

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Generate {
            seed,
            rooms,
            loops,
            room_size,
            difficulty: _,
            out,
        } => {
            let seed = match seed {
                Some(seed) => seed,
                None => entropy_seed()?,
            };
            // Printed even when generation fails, so the run can be repeated.
            println!("seed: {seed}");
            let params =
                mapgen::GenerateParams::try_new(seed, rooms, loops, room_size.min, room_size.max)?;
            let map = mapgen::generate(&params)?;
            write_map(
                &out,
                &map,
                &format!(
                    "{rooms} rooms, {loops} extra loops, room size {}-{}",
                    room_size.min, room_size.max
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
