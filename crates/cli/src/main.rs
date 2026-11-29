//! Thin CLI for the map generator.
//!
//! Milestone 1 exposes `generate-room`, which writes the hand-built single-room
//! map. Milestone 2 adds `generate-two-rooms`, two rooms joined by a corridor.
//! `generate` and `init-catalog` arrive in later milestones. Catalog and config
//! I/O will live here; the library stays free of that I/O.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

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
    /// Write a hand-built single-room v7 map (milestone 1).
    ///
    /// The map is deterministic: there is no seed and no RNG. Player 1's start
    /// is the map header, not an APLAYER sprite.
    GenerateRoom {
        /// Output `.map` path. Parent directories are created.
        #[arg(long)]
        out: PathBuf,
    },
    /// Write two rooms joined by a corridor (milestone 2).
    ///
    /// The map is deterministic: there is no seed and no RNG. Player 1's start
    /// is the map header, in the first room, not an APLAYER sprite.
    GenerateTwoRooms {
        /// Output `.map` path. Parent directories are created.
        #[arg(long)]
        out: PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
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
