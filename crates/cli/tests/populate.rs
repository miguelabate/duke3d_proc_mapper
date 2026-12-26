//! Milestone 7 CLI tests: catalog population, density flags, and determinism.

use std::path::{Path, PathBuf};
use std::process::Command;

use mapgen::Map;

fn bin_path() -> String {
    std::env::var("CARGO_BIN_EXE_duke3d-mapgen")
        .expect("CARGO_BIN_EXE_duke3d-mapgen should be set for this integration test")
}

fn catalogs_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../catalogs")
}

fn tmp(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(bin_path())
        .args(args)
        .output()
        .expect("spawn duke3d-mapgen")
}

fn generate(catalog: &Path, seed: &str, difficulty: &str, extra: &[&str], name: &str) -> Vec<u8> {
    let out = tmp(name);
    let mut args = vec![
        "generate".to_string(),
        "--seed".to_string(),
        seed.to_string(),
        "--rooms".to_string(),
        "10".to_string(),
        "--difficulty".to_string(),
        difficulty.to_string(),
        "--catalog".to_string(),
        catalog.display().to_string(),
        "--out".to_string(),
        out.display().to_string(),
    ];
    args.extend(extra.iter().map(|item| item.to_string()));
    let output = Command::new(bin_path())
        .args(&args)
        .output()
        .expect("spawn generate");
    assert!(
        output.status.success(),
        "generate failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read(&out).expect("read generated map")
}

fn assert_door_depths(map: &Map) {
    let depth = mapgen::layout::DOOR_DEPTH_UNITS;
    let width = 2 * mapgen::units::TILE_XY;
    let mut doors = 0usize;
    for (index, sector) in map.sectors.iter().enumerate() {
        if (sector.lotag & 0xff) != 20 {
            continue;
        }
        doors += 1;
        let start = sector.wallptr as usize;
        let end = start + sector.wallnum as usize;
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for wall in &map.walls[start..end] {
            min_x = min_x.min(wall.x.get());
            min_y = min_y.min(wall.y.get());
            max_x = max_x.max(wall.x.get());
            max_y = max_y.max(wall.y.get());
        }
        let w = max_x - min_x;
        let h = max_y - min_y;
        assert!(
            (w == depth && h == width) || (h == depth && w == width),
            "door sector {index} extent {w}x{h} is not {depth} deep x {width} wide"
        );
        assert_eq!(sector.ceiling_z, sector.floor_z);
    }
    assert!(doors > 0, "generated map should contain doors");
}

fn copy_shipped(dest: &Path) {
    let _ = std::fs::remove_dir_all(dest);
    std::fs::create_dir_all(dest).expect("create temp catalog");
    for name in [
        "themes.toml",
        "enemies.toml",
        "pickups.toml",
        "decor.toml",
        "names.resolved.toml",
    ] {
        std::fs::copy(catalogs_dir().join(name), dest.join(name))
            .unwrap_or_else(|err| panic!("copy {name}: {err}"));
    }
}

// Picnums from the shipped catalogs/names.resolved.toml (and names.h).
const LIZTROOP: i16 = 1680;
const PIGCOP: i16 = 2000;
const LIZMAN: i16 = 2120;
const SHOTGUNAMMO: i16 = 49;
const COLA: i16 = 51;
const SHIELD: i16 = 54;

fn enemy_count(map: &Map) -> usize {
    map.sprites
        .iter()
        .filter(|s| matches!(s.picnum.get(), LIZTROOP | PIGCOP | LIZMAN))
        .count()
}

fn tier_score(map: &Map) -> usize {
    map.sprites
        .iter()
        .filter_map(|s| match s.picnum.get() {
            LIZTROOP => Some(1),
            PIGCOP => Some(2),
            LIZMAN => Some(3),
            _ => None,
        })
        .sum()
}

fn scarce_pickup_count(map: &Map) -> usize {
    map.sprites
        .iter()
        .filter(|s| matches!(s.picnum.get(), SHOTGUNAMMO | COLA | SHIELD))
        .count()
}

#[test]
fn fixed_seed_catalog_difficulty_is_byte_identical() {
    let first = generate(&catalogs_dir(), "1", "3", &[], "m7_repeat_a.map");
    let second = generate(&catalogs_dir(), "1", "3", &[], "m7_repeat_b.map");
    assert_eq!(first, second);
    let map = Map::read_bytes(&first).expect("parse map");
    assert!(map.sprites.len() > 1);
    assert_eq!(map.sprites[0].picnum, mapgen::fixture::NUKEBUTTON);
}

#[test]
fn difficulty_one_to_five_raises_enemies_and_lowers_scarce_pickups() {
    let easy_bytes = generate(&catalogs_dir(), "1", "1", &[], "m7_d1.map");
    let hard_bytes = generate(&catalogs_dir(), "1", "5", &[], "m7_d5.map");
    let easy = Map::read_bytes(&easy_bytes).unwrap();
    let hard = Map::read_bytes(&hard_bytes).unwrap();
    assert!(
        enemy_count(&hard) > enemy_count(&easy),
        "difficulty 5 should have more enemies than difficulty 1: {} vs {}",
        enemy_count(&hard),
        enemy_count(&easy)
    );
    assert!(
        tier_score(&hard) > tier_score(&easy),
        "difficulty 5 should have a higher tier score: {} vs {}",
        tier_score(&hard),
        tier_score(&easy)
    );
    assert!(
        scarce_pickup_count(&hard) < scarce_pickup_count(&easy),
        "difficulty 5 should have fewer scarce pickups: {} vs {}",
        scarce_pickup_count(&hard),
        scarce_pickup_count(&easy)
    );
}

#[test]
fn zero_density_suppresses_each_sprite_category() {
    // Each flag suppresses only its own category. The exit remains in all cases.
    let no_enemies = Map::read_bytes(&generate(
        &catalogs_dir(),
        "1",
        "3",
        &["--enemies", "0.0"],
        "m7_no_enemies.map",
    ))
    .unwrap();
    assert_eq!(enemy_count(&no_enemies), 0);
    assert!(no_enemies.sprites.len() > 1, "pickups/decor still present");

    let no_items = Map::read_bytes(&generate(
        &catalogs_dir(),
        "1",
        "3",
        &["--items", "0.0"],
        "m7_no_items.map",
    ))
    .unwrap();
    assert_eq!(scarce_pickup_count(&no_items), 0);
    assert!(
        no_items
            .sprites
            .iter()
            .all(|s| !(s.shade == -17 && s.xrepeat == 32)),
        "no pickup sprites when --items 0.0"
    );
    assert!(enemy_count(&no_items) > 0, "enemies still present");

    let no_decor = Map::read_bytes(&generate(
        &catalogs_dir(),
        "1",
        "3",
        &["--decor", "0.0"],
        "m7_no_decor.map",
    ))
    .unwrap();
    assert!(
        no_decor.sprites.iter().all(|s| s.xrepeat != 64),
        "no decor sprites when --decor 0.0"
    );

    let none = Map::read_bytes(&generate(
        &catalogs_dir(),
        "1",
        "3",
        &["--enemies", "0.0", "--items", "0.0", "--decor", "0.0"],
        "m7_none.map",
    ))
    .unwrap();
    assert_eq!(none.sprites.len(), 1, "only the exit remains");
    assert_eq!(none.sprites[0].picnum, mapgen::fixture::NUKEBUTTON);
}

#[test]
fn out_of_range_densities_fail_with_readable_errors() {
    for (flag, value) in [
        ("--enemies", "1.1"),
        ("--enemies", "-0.1"),
        ("--items", "2.0"),
        ("--decor", "nan"),
    ] {
        let arg = format!("{flag}={value}");
        let out = tmp("m7_bad_density.map");
        let _ = std::fs::remove_file(&out);
        let output = run(&[
            "generate",
            "--seed",
            "1",
            "--rooms",
            "2",
            "--catalog",
            catalogs_dir().to_str().unwrap(),
            &arg,
            "--out",
            out.to_str().unwrap(),
        ]);
        assert!(!output.status.success(), "{flag} {value} should fail");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("0.0") && stderr.contains("1.0"),
            "density error should name the range: {stderr}"
        );
        assert!(!out.exists(), "a bad density must not write a map");
    }
}

#[test]
fn theme_keys_secrets_are_deterministic_and_validated_across_seeds() {
    for seed in 1..=3u64 {
        let seed_string = seed.to_string();
        let first = generate(
            &catalogs_dir(),
            &seed_string,
            "3",
            &["--theme", "fixture", "--keys", "--secrets", "1"],
            &format!("m8_seed{seed}_a.map"),
        );
        let second = generate(
            &catalogs_dir(),
            &seed_string,
            "3",
            &["--theme", "fixture", "--keys", "--secrets", "1"],
            &format!("m8_seed{seed}_b.map"),
        );
        assert_eq!(first, second, "seed {seed} must be byte-identical");
        let map = Map::read_bytes(&first).expect("parse m8 map");
        mapgen::validate(&map).expect("m8 map validates");
        assert_door_depths(&map);
        let door_sectors: std::collections::BTreeSet<usize> = map
            .sectors
            .iter()
            .enumerate()
            .filter(|(_, sector)| (sector.lotag & 0xff) == 20)
            .map(|(index, _)| index)
            .collect();
        for sprite in &map.sprites {
            if door_sectors.contains(&(sprite.sectnum as usize)) {
                assert_eq!(
                    sprite.picnum.get(),
                    mapgen::fixture::ACTIVATORLOCKED.get(),
                    "only the structural lock companion may sit in a door sector"
                );
            }
        }
        assert_eq!(map.sectors.iter().filter(|s| s.lotag == 32767).count(), 1);
        assert!(map
            .sectors
            .iter()
            .any(|s| (s.lotag & 0xff) == 20 && s.ceiling_z == s.floor_z));
        assert!(map
            .sprites
            .iter()
            .any(|s| s.picnum.get() == 60 && s.pal == 0));
        assert!(map.sprites.iter().any(|s| s.picnum.get() == 4));
        assert!(map
            .sprites
            .iter()
            .any(|s| s.picnum.get() == 130 && s.pal == 0 && s.lotag != 0));
        assert!(
            map.walls.iter().all(|w| w.picnum.get() != 130),
            "lock switch is one sprite, not a wall texture"
        );
    }
}

#[test]
fn keys_without_catalog_is_a_usage_error() {
    let output = run(&["generate", "--rooms", "4", "--keys", "--out", "x.map"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--catalog"), "{stderr}");
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains("seed:"),
        "usage error before seed"
    );
}

#[test]
fn too_many_secrets_is_a_clean_error_and_writes_nothing() {
    let out = tmp("m8_too_many_secrets.map");
    let _ = std::fs::remove_file(&out);
    let output = run(&[
        "generate",
        "--seed",
        "1",
        "--rooms",
        "3",
        "--secrets",
        "5",
        "--catalog",
        catalogs_dir().to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("secret"), "{stderr}");
    assert!(!out.exists());
}

#[test]
fn density_flags_without_catalog_are_a_usage_error() {
    for flag in ["--enemies", "--items", "--decor"] {
        let output = run(&["generate", "--rooms", "2", flag, "0.5", "--out", "x.map"]);
        assert!(
            !output.status.success(),
            "{flag} without --catalog must fail"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("--catalog"), "{stderr}");
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains("seed:"),
            "usage error should happen before drawing/printing a seed"
        );
    }
}

#[test]
fn shareware_and_strict_catalog_work_with_population() {
    let dir = tmp("m7_reviewed_catalog");
    copy_shipped(&dir);
    for name in ["themes.toml", "enemies.toml", "pickups.toml", "decor.toml"] {
        let path = dir.join(name);
        let text = std::fs::read_to_string(&path).expect("read catalog file");
        let updated = text
            .replace("reviewed = false", "reviewed = true")
            .replace("shareware = \"unknown\"", "shareware = true");
        std::fs::write(&path, updated).expect("write reviewed catalog file");
    }
    let out = tmp("m7_strict_shareware.map");
    let output = run(&[
        "generate",
        "--seed",
        "1",
        "--rooms",
        "10",
        "--difficulty",
        "3",
        "--catalog",
        dir.to_str().unwrap(),
        "--theme",
        "fixture",
        "--shareware",
        "--strict-catalog",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "reviewed shareware catalog should succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let map = Map::read_bytes(&std::fs::read(&out).unwrap()).unwrap();
    assert!(map.sprites.len() > 1, "population still runs");
    assert!(
        map.sprites.iter().any(|s| s.picnum.get() == LIZTROOP
            || s.picnum.get() == PIGCOP
            || s.picnum.get() == LIZMAN),
        "enemies are placed with the shareware filter"
    );
}
