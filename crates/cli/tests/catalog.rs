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

#[test]
fn drafted_catalog_with_con_defined_enemy_loads_with_or_without_names_h() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("catalog_con_defined_name");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    std::fs::write(
        dir.join("names.h"),
        "\
#define SHOTGUNAMMO 49
#define SHOTGUNSPRITE 28
#define COLA 51
#define SHIELD 54
#define ACCESSCARD 60
#define STEROIDS 55
",
    )
    .unwrap();
    std::fs::write(
        dir.join("patterns.toml"),
        "\
[[pattern]]
match = \"exact\"
text = \"SHOTGUNAMMO\"
category = \"pickup\"
kind = \"ammo\"

[[pattern]]
match = \"exact\"
text = \"SHOTGUNSPRITE\"
category = \"pickup\"
kind = \"weapon\"

[[pattern]]
match = \"exact\"
text = \"COLA\"
category = \"pickup\"
kind = \"health\"

[[pattern]]
match = \"exact\"
text = \"SHIELD\"
category = \"pickup\"
kind = \"armor\"

[[pattern]]
match = \"exact\"
text = \"ACCESSCARD\"
category = \"pickup\"
kind = \"key\"
key_color = \"blue\"

[[pattern]]
match = \"exact\"
text = \"STEROIDS\"
category = \"pickup\"
kind = \"powerup\"
",
    )
    .unwrap();
    std::fs::write(
        dir.join("DEFS.CON"),
        "define ONFIRE 5152\ndefine ONFIRE2 5153\ndefine ONFIRE3 5154\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("ACTORS.CON"),
        "\
useractor enemy ONFIRE 30
enda
useractor enemy ONFIRE2 60
enda
useractor enemy ONFIRE3 100
enda
",
    )
    .unwrap();

    let room_map = dir.join("room.map");
    let room = Command::new(bin_path())
        .args(["generate-room", "--out"])
        .arg(&room_map)
        .output()
        .expect("spawn generate-room");
    assert!(
        room.status.success(),
        "{}",
        String::from_utf8_lossy(&room.stderr)
    );

    let catalog = dir.join("catalog");
    let init = Command::new(bin_path())
        .args(["init-catalog", "--names-h"])
        .arg(dir.join("names.h"))
        .arg("--con")
        .arg(dir.join("DEFS.CON"))
        .arg("--con")
        .arg(dir.join("ACTORS.CON"))
        .arg("--patterns")
        .arg(dir.join("patterns.toml"))
        .arg("--harvest-maps")
        .arg(&room_map)
        .arg("--theme-name")
        .arg("room")
        .arg("--out")
        .arg(&catalog)
        .output()
        .expect("spawn init-catalog");
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );

    // The draft's only strict gaps are the harvested map's door placeholder
    // and the tier-3 min_difficulty policy. Fill those two so the test checks
    // that the CON-defined enemy names resolve through names.resolved.toml.
    let themes_path = catalog.join("themes.toml");
    let themes = std::fs::read_to_string(&themes_path).unwrap();
    let themes = themes
        .lines()
        .map(|line| {
            if line.starts_with("door_tile = ") {
                "door_tile = { picnum = 626, note = \"door\" }".to_string()
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&themes_path, themes + "\n").unwrap();
    let enemies_path = catalog.join("enemies.toml");
    let enemies = std::fs::read_to_string(&enemies_path).unwrap();
    assert!(enemies.contains("name = \"ONFIRE\""), "{enemies}");
    std::fs::write(
        &enemies_path,
        enemies.replace("min_difficulty = 3\n", "min_difficulty = 1\n"),
    )
    .unwrap();

    for extra_args in [
        vec![],
        vec![
            "--names-h".to_string(),
            dir.join("names.h").display().to_string(),
        ],
    ] {
        let out = dir.join(format!("out_{}.map", extra_args.len()));
        let generate = Command::new(bin_path())
            .args(["generate", "--seed", "1", "--rooms", "4", "--catalog"])
            .arg(&catalog)
            .args(["--out"])
            .arg(&out)
            .args(&extra_args)
            .output()
            .expect("spawn generate");
        assert!(
            generate.status.success(),
            "generate with {:?} failed: {}",
            extra_args,
            String::from_utf8_lossy(&generate.stderr)
        );
        let stderr = String::from_utf8_lossy(&generate.stderr);
        assert!(stderr.contains("3 enemies"), "{stderr}");
        assert!(out.is_file(), "generate must write the map");
    }
}
