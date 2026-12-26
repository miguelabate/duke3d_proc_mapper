//! `generate --catalog` validates a catalog, applies its theme, and populates.

use std::path::PathBuf;
use std::process::Command;

fn bin_path() -> String {
    std::env::var("CARGO_BIN_EXE_duke3d-mapgen")
        .expect("CARGO_BIN_EXE_duke3d-mapgen should be set for this integration test")
}

fn catalogs_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../catalogs")
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(bin_path())
        .args(args)
        .output()
        .expect("spawn duke3d-mapgen")
}

#[test]
fn generate_with_the_shipped_catalog_populates_the_map() {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("catalog_populated.map");
    let output = Command::new(bin_path())
        .args(["generate", "--seed", "1", "--rooms", "10", "--catalog"])
        .arg(catalogs_dir())
        .arg("--out")
        .arg(&out)
        .output()
        .expect("spawn generate");
    assert!(
        output.status.success(),
        "generate --catalog failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8(output.stderr).expect("stderr is utf-8");
    assert!(
        stderr.contains("reviewed"),
        "unreviewed entries should warn: {stderr}"
    );
    assert!(
        stderr.contains("applying theme textures"),
        "the theme-application summary should be printed: {stderr}"
    );
    assert!(
        !stderr.contains("tile_height"),
        "shipped TREE1 has a verified tile_height now: {stderr}"
    );
    let written = std::fs::read(&out).expect("read generated map");
    let map = mapgen::Map::read_bytes(&written).expect("generated map parses");
    assert!(
        map.sprites.len() > 1,
        "catalog generation must place catalog sprites"
    );
    // Sprite 0 stays the exit, as in milestone 4.
    assert_eq!(map.sprites[0].picnum, mapgen::fixture::NUKEBUTTON);
    let golden = include_bytes!("../../../tests/golden/generate_seed1_rooms10.map");
    assert_ne!(
        written.as_slice(),
        golden.as_slice(),
        "a populated map differs from the no-catalog fixture golden"
    );
}

#[test]
fn missing_tile_height_warns_and_skips_unknown_tall_decor() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("catalog_missing_tile_height");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp catalog");
    for name in [
        "themes.toml",
        "enemies.toml",
        "pickups.toml",
        "decor.toml",
        "names.resolved.toml",
    ] {
        std::fs::copy(catalogs_dir().join(name), dir.join(name))
            .unwrap_or_else(|err| panic!("copy {name}: {err}"));
    }
    let decor_path = dir.join("decor.toml");
    let decor = std::fs::read_to_string(&decor_path)
        .expect("read decor")
        .lines()
        .filter(|line| !line.trim_start().starts_with("tile_height"))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&decor_path, decor).expect("write decor without tile_height");
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("missing_tile_height.map");
    let output = Command::new(bin_path())
        .args([
            "generate",
            "--seed",
            "1",
            "--rooms",
            "10",
            "--loops",
            "2",
            "--difficulty",
            "3",
            "--decor",
            "1.0",
            "--keys",
            "--secrets",
            "1",
            "--catalog",
        ])
        .arg(&dir)
        .args(["--out"])
        .arg(&out)
        .output()
        .expect("spawn generate");
    assert!(
        output.status.success(),
        "generate with missing tile_height failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8(output.stderr).expect("stderr utf-8");
    assert!(
        stderr.contains("tile_height") && stderr.contains("512"),
        "missing tile_height must warn and name the fallback: {stderr}"
    );
    let map = mapgen::Map::read_bytes(&std::fs::read(&out).expect("read map"))
        .expect("generated map parses");
    assert!(
        map.sprites.iter().all(|sprite| sprite.picnum.get() != 908),
        "unknown-height TREE1 must be skipped, not placed clipping"
    );
    mapgen::validate(&map).expect("generated map validates");
}

#[test]
fn strict_catalog_fails_on_the_unreviewed_shipped_catalog() {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("strict_catalog.map");
    let output = Command::new(bin_path())
        .args([
            "generate",
            "--seed",
            "1",
            "--rooms",
            "2",
            "--strict-catalog",
            "--catalog",
        ])
        .arg(catalogs_dir())
        .args(["--out"])
        .arg(&out)
        .output()
        .expect("spawn generate");
    assert!(
        !output.status.success(),
        "strict-catalog should fail while entries are reviewed = false"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("reviewed"), "{stderr}");
    assert!(stderr.contains("enemies.toml"), "{stderr}");
    assert!(!out.exists(), "a rejected catalog must not write a map");
}

#[test]
fn shareware_on_the_shipped_catalog_fails_clearly() {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("shareware.map");
    let output = Command::new(bin_path())
        .args([
            "generate",
            "--seed",
            "1",
            "--rooms",
            "2",
            "--shareware",
            "--catalog",
        ])
        .arg(catalogs_dir())
        .args(["--out"])
        .arg(&out)
        .output()
        .expect("spawn generate");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("shareware"), "{stderr}");
    assert!(!out.exists());
}

#[test]
fn catalog_flags_without_a_catalog_are_a_usage_error() {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no_catalog.map");
    let output = run(&[
        "generate",
        "--rooms",
        "2",
        "--theme",
        "fixture",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--catalog"), "{stderr}");
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains("seed:"),
        "a usage error should not print a seed"
    );
}

#[test]
fn unknown_field_names_the_catalog_file() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bad_catalog");
    let _ = std::fs::remove_dir_all(&dir);
    copy_shipped(&dir);
    std::fs::write(
        dir.join("enemies.toml"),
        "\
[[enemy]]
name = \"LIZTROOP\"
tier = 1
min_difficulty = 1
weight = 1
clearance = 0
room_types = [\"empty\"]
not_a_field = 1
",
    )
    .expect("write bad enemies.toml");
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bad_catalog.map");
    let output = Command::new(bin_path())
        .args(["generate", "--seed", "1", "--rooms", "2", "--catalog"])
        .arg(&dir)
        .args(["--out"])
        .arg(&out)
        .output()
        .expect("spawn generate");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("enemies.toml"), "{stderr}");
    assert!(stderr.contains("not_a_field"), "{stderr}");
}

#[test]
fn unclassified_toml_is_ignored() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("with_unclassified");
    let _ = std::fs::remove_dir_all(&dir);
    copy_shipped(&dir);
    std::fs::write(dir.join("unclassified.toml"), "this is not toml { {\n").expect("write junk");
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("unclassified.map");
    let output = Command::new(bin_path())
        .args(["generate", "--seed", "1", "--rooms", "4", "--catalog"])
        .arg(&dir)
        .args(["--out"])
        .arg(&out)
        .output()
        .expect("spawn generate");
    assert!(
        output.status.success(),
        "unclassified.toml must be ignored: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let golden = include_bytes!("../../../tests/golden/generate_seed1_rooms10.map");
    // Different room count, so only check that a map was written, not the golden.
    let written = std::fs::read(&out).expect("read map");
    assert!(!written.is_empty());
    assert_ne!(written.as_slice(), golden.as_slice());
}

fn copy_shipped(dest: &std::path::Path) {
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
