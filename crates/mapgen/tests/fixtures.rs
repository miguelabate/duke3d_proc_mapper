//! Round-trip real v7 maps when a local fixture folder is present.
//!
//! The folder is git-ignored (`/fixtures/local/` in the repo `.gitignore`).
//! Official maps must not be committed. If the folder is missing, or it has
//! no `.map` files, this test returns without failing.

use std::fs;
use std::path::{Path, PathBuf};

use mapgen::mapfile::{Map, MapError};

#[test]
fn real_maps_round_trip_when_fixtures_present() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/local");
    if !dir.is_dir() {
        eprintln!("skipped: {} is absent", dir.display());
        return;
    }
    let maps = collect_maps(&dir);
    if maps.is_empty() {
        eprintln!("skipped: no .map files in {}", dir.display());
        return;
    }

    let mut checked = 0usize;
    for path in maps {
        let original = fs::read(&path).unwrap_or_else(|err| {
            panic!("could not read {}: {err}", path.display());
        });
        let map = match Map::read_bytes(&original) {
            Ok(map) => map,
            Err(MapError::UnsupportedVersion(version)) => {
                eprintln!(
                    "skipped {} (version {version}, only v7 is round-tripped)",
                    path.display()
                );
                continue;
            }
            Err(err) => panic!("{}: {err}", path.display()),
        };
        let written = map.write_bytes().unwrap_or_else(|err| {
            panic!("could not rewrite {}: {err}", path.display());
        });
        // engineLoadBoard warns about trailing bytes and drops them on save.
        // The prefix we write must match the prefix we read.
        assert_eq!(
            written.as_slice(),
            &original[..written.len()],
            "round-trip prefix mismatch for {}",
            path.display()
        );
        let again = Map::read_bytes(&written).unwrap();
        assert_eq!(
            again,
            map,
            "structural round-trip mismatch for {}",
            path.display()
        );
        checked += 1;
    }
    assert!(
        checked > 0,
        "fixtures/local had maps, but none were version 7"
    );
}

fn collect_maps(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => panic!("could not list {}: {err}", dir.display()),
    };
    let mut paths: Vec<PathBuf> = entries
        .map(|entry| entry.expect("fixture directory entry").path())
        .collect();
    // Sort so a failure message does not depend on directory order.
    paths.sort();
    for path in paths {
        if path.is_dir() {
            found.extend(collect_maps(&path));
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("map"))
        {
            found.push(path);
        }
    }
    found
}
