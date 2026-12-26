//! Milestone 9 CLI tests: `generate --count <n>` batch generation.

use std::path::{Path, PathBuf};
use std::process::Command;

use mapgen::Map;

fn bin_path() -> String {
    std::env::var("CARGO_BIN_EXE_duke3d-mapgen")
        .expect("CARGO_BIN_EXE_duke3d-mapgen should be set for this integration test")
}

fn tmp(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&path);
    let _ = std::fs::remove_file(&path);
    path
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(bin_path())
        .args(args)
        .output()
        .expect("spawn duke3d-mapgen")
}

fn read_dir_map_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("read batch dir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn count_writes_deterministic_named_files_and_reproduces_the_batch() {
    let first_dir = tmp("m9_batch_first");
    let output = run(&[
        "generate",
        "--seed",
        "7",
        "--rooms",
        "4",
        "--count",
        "3",
        "--out",
        first_dir.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "batch generate failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("seed: 7"), "{stdout}");

    let expected_names = vec![
        "map-0001-seed-7.map".to_string(),
        "map-0002-seed-8.map".to_string(),
        "map-0003-seed-9.map".to_string(),
    ];
    assert_eq!(read_dir_map_names(&first_dir), expected_names);

    // Each batch map equals a single-map generation with the derived seed and
    // parses/validates cleanly.
    for (index, name) in expected_names.iter().enumerate() {
        let seed = 7 + index as u64;
        let single = tmp(&format!("m9_batch_single_{seed}")).with_extension("map");
        let one = run(&[
            "generate",
            "--seed",
            &seed.to_string(),
            "--rooms",
            "4",
            "--out",
            single.to_str().unwrap(),
        ]);
        assert!(
            one.status.success(),
            "single seed {seed} failed: {}",
            String::from_utf8_lossy(&one.stderr)
        );
        let batch_bytes = std::fs::read(first_dir.join(name)).expect("read batch map");
        let single_bytes = std::fs::read(&single).expect("read single map");
        assert_eq!(
            batch_bytes, single_bytes,
            "batch map {name} must equal single-map seed {seed}"
        );
        let map = Map::read_bytes(&batch_bytes).expect("parse batch map");
        mapgen::validate(&map).expect("each batch map validates");
    }

    // Same base seed reproduces the byte-identical batch in another directory.
    let second_dir = tmp("m9_batch_second");
    let output = run(&[
        "generate",
        "--seed",
        "7",
        "--rooms",
        "4",
        "--count",
        "3",
        "--out",
        second_dir.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "second batch failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(read_dir_map_names(&second_dir), expected_names);
    for name in &expected_names {
        assert_eq!(
            std::fs::read(first_dir.join(name)).unwrap(),
            std::fs::read(second_dir.join(name)).unwrap(),
            "{name} differs between identical runs"
        );
    }
}

#[test]
fn count_one_keeps_the_exact_out_file_and_golden() {
    let out = tmp("m9_batch_count_one").with_extension("map");
    let output = run(&[
        "generate",
        "--seed",
        "1",
        "--rooms",
        "10",
        "--count",
        "1",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "count 1 failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(out.is_file(), "count 1 writes the exact --out path");
    let golden = include_bytes!("../../../tests/golden/generate_seed1_rooms10.map");
    assert_eq!(std::fs::read(&out).unwrap().as_slice(), golden.as_slice());
}

#[test]
fn count_zero_fails_clearly_and_writes_nothing() {
    let out = tmp("m9_batch_zero");
    let output = run(&[
        "generate",
        "--seed",
        "1",
        "--rooms",
        "4",
        "--count",
        "0",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("count") && stderr.contains("1"),
        "count 0 should name the minimum: {stderr}"
    );
    assert!(!out.exists());
}

#[test]
fn batch_refuses_a_regular_file_as_out_directory() {
    let dir = tmp("m9_batch_file_out");
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    std::fs::write(&dir, b"not a directory").unwrap();
    let output = run(&[
        "generate",
        "--seed",
        "1",
        "--rooms",
        "4",
        "--count",
        "2",
        "--out",
        dir.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not a directory"), "{stderr}");
    assert_eq!(std::fs::read(&dir).unwrap(), b"not a directory");
}

#[test]
fn batch_with_catalog_and_keys_validates_every_map() {
    let out = tmp("m9_batch_catalog");
    let catalogs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../catalogs");
    let output = run(&[
        "generate",
        "--seed",
        "2",
        "--rooms",
        "6",
        "--count",
        "2",
        "--catalog",
        catalogs.to_str().unwrap(),
        "--keys",
        "--secrets",
        "1",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "catalog batch failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let names = read_dir_map_names(&out);
    assert_eq!(names, vec!["map-0001-seed-2.map", "map-0002-seed-3.map"]);
    for name in names {
        let map = Map::read_bytes(&std::fs::read(out.join(name)).unwrap()).unwrap();
        mapgen::validate(&map).expect("catalog batch map validates");
    }
}
