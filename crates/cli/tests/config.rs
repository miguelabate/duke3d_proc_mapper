//! Milestone 9 CLI tests: `generate --config <file>`.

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
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&path);
    let _ = std::fs::remove_file(&path);
    path
}

fn run_in(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(bin_path())
        .current_dir(dir)
        .args(args)
        .output()
        .expect("spawn duke3d-mapgen")
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(bin_path())
        .args(args)
        .output()
        .expect("spawn duke3d-mapgen")
}

fn copy_shipped_catalog(dest: &Path) {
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

#[test]
fn config_loads_values_and_cli_flags_override_config() {
    let dir = tmp("m9_config_basic");
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("dungeon.toml");
    std::fs::write(&config, "seed = 1\nrooms = 10\nloops = 2\ndifficulty = 3\n").unwrap();
    let out = dir.join("from_config.map");
    let output = run(&[
        "generate",
        "--config",
        config.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "config generate failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let written = std::fs::read(&out).expect("read config map");
    let golden = include_bytes!("../../../tests/golden/generate_seed1_rooms10_loops2.map");
    assert_eq!(
        written.as_slice(),
        golden.as_slice(),
        "config values (seed, rooms, loops) should drive generation"
    );

    // CLI --loops 0 overrides the config's loops = 2 and matches the no-loops golden.
    let overridden = dir.join("from_cli.map");
    let output = run(&[
        "generate",
        "--config",
        config.to_str().unwrap(),
        "--loops",
        "0",
        "--out",
        overridden.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "overridden generate failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let written = std::fs::read(&overridden).expect("read overridden map");
    let golden = include_bytes!("../../../tests/golden/generate_seed1_rooms10.map");
    assert_eq!(
        written.as_slice(),
        golden.as_slice(),
        "the explicit --loops flag must override the config value"
    );
}

#[test]
fn config_paths_are_relative_to_the_config_file_and_cli_overrides_paths() {
    let dir = tmp("m9_config_paths");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    copy_shipped_catalog(&project.join("catalogs"));
    std::fs::write(
        project.join("dungeon.toml"),
        "seed = 1\nrooms = 10\nloops = 2\ndifficulty = 3\nkeys = true\ncatalog = \"catalogs\"\nout = \"out/from_config.map\"\n",
    )
    .unwrap();

    // Run from a different working directory so relative-to-config resolution
    // is distinguishable from relative-to-cwd resolution.
    let output = run_in(&dir, &["generate", "--config", "project/dungeon.toml"]);
    assert!(
        output.status.success(),
        "config with relative paths failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let relative_out = project.join("out/from_config.map");
    assert!(
        relative_out.is_file(),
        "out should resolve relative to the config file: {}",
        relative_out.display()
    );
    assert!(
        !dir.join("out/from_config.map").exists(),
        "out must not resolve relative to the working directory"
    );
    let map = Map::read_bytes(&std::fs::read(&relative_out).unwrap()).unwrap();
    mapgen::validate(&map).expect("config-generated catalog map validates");
    assert!(
        map.sprites.iter().any(|sprite| sprite.picnum.get() == 60),
        "keys = true from config should place a key pickup"
    );

    // CLI --catalog / --out override the config's paths and stay relative to cwd.
    let cwd = project.join("cwd");
    std::fs::create_dir_all(&cwd).unwrap();
    copy_shipped_catalog(&cwd.join("catalogs"));
    let output = run_in(
        &cwd,
        &[
            "generate",
            "--config",
            "../dungeon.toml",
            "--catalog",
            "catalogs",
            "--out",
            "cli_out.map",
        ],
    );
    assert!(
        output.status.success(),
        "CLI path override failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        cwd.join("cli_out.map").is_file(),
        "CLI --out is relative to cwd"
    );
}

#[test]
fn unknown_key_in_config_is_an_error_naming_file_and_key() {
    let dir = tmp("m9_config_unknown");
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("bad.toml");
    std::fs::write(&config, "rooms = 4\nnot_a_key = 1\n").unwrap();
    let output = run(&[
        "generate",
        "--config",
        config.to_str().unwrap(),
        "--out",
        dir.join("x.map").to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("bad.toml"), "{stderr}");
    assert!(stderr.contains("not_a_key"), "{stderr}");
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains("seed:"),
        "config errors happen before drawing a seed"
    );
    assert!(!dir.join("x.map").exists());
}

#[test]
fn out_of_range_config_value_is_an_error_naming_file_and_key() {
    let dir = tmp("m9_config_range");
    std::fs::create_dir_all(&dir).unwrap();
    for (key, value) in [
        ("rooms", "0"),
        ("difficulty", "9"),
        ("enemies", "2.0"),
        ("room_size", "\"2-8\""),
        ("count", "0"),
        ("keys", "\"yes\""),
    ] {
        let config = dir.join("range.toml");
        std::fs::write(&config, format!("{key} = {value}\n")).unwrap();
        let output = run(&[
            "generate",
            "--config",
            config.to_str().unwrap(),
            "--out",
            dir.join("x.map").to_str().unwrap(),
        ]);
        assert!(
            !output.status.success(),
            "{key} = {value} in config should fail"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("range.toml"), "{stderr}");
        assert!(stderr.contains(key), "{stderr}");
    }
}

#[test]
fn cli_boolean_flag_overrides_a_false_config_value() {
    let dir = tmp("m9_config_bool");
    std::fs::create_dir_all(&dir).unwrap();
    copy_shipped_catalog(&dir.join("catalogs"));
    std::fs::write(
        dir.join("c.toml"),
        "seed = 1\nrooms = 10\ncatalog = \"catalogs\"\nkeys = false\n",
    )
    .unwrap();
    let out = dir.join("keys.map");
    let output = run_in(
        &dir,
        &[
            "generate",
            "--config",
            "c.toml",
            "--keys",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert!(
        output.status.success(),
        "CLI --keys should override keys = false: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let map = Map::read_bytes(&std::fs::read(&out).unwrap()).unwrap();
    assert!(map.sprites.iter().any(|sprite| sprite.picnum.get() == 60));
}

#[test]
fn config_can_supply_required_rooms_and_out() {
    let dir = tmp("m9_config_required");
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("c.toml");
    std::fs::write(&config, "seed = 1\nrooms = 4\nout = \"only_out.map\"\n").unwrap();
    let output = run(&["generate", "--config", config.to_str().unwrap()]);
    assert!(
        output.status.success(),
        "config should supply rooms and out: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(dir.join("only_out.map").is_file());

    // Without rooms/out anywhere, the error is readable and names the options.
    let empty = dir.join("empty.toml");
    std::fs::write(&empty, "seed = 1\n").unwrap();
    let output = run(&["generate", "--config", empty.to_str().unwrap()]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--rooms") && stderr.contains("config"),
        "{stderr}"
    );
}
