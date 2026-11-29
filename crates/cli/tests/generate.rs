//! `generate` writes the same bytes the library golden files lock in.

use std::process::Command;

fn bin_path() -> String {
    std::env::var("CARGO_BIN_EXE_duke3d-mapgen")
        .expect("CARGO_BIN_EXE_duke3d-mapgen should be set for this integration test")
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(bin_path())
        .args(args)
        .output()
        .expect("spawn duke3d-mapgen")
}

#[test]
fn generate_writes_the_loops_golden_map() {
    let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("loops.map");
    let output = Command::new(bin_path())
        .args([
            "generate", "--seed", "1", "--rooms", "10", "--loops", "2", "--out",
        ])
        .arg(&out)
        .output()
        .expect("spawn generate");
    assert!(
        output.status.success(),
        "generate failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("stdout is utf-8");
    assert!(stdout.contains("seed: 1"), "seed must be printed: {stdout}");
    let written = std::fs::read(&out).expect("read generated map");
    let golden = include_bytes!("../../../tests/golden/generate_seed1_rooms10_loops2.map");
    assert_eq!(written, golden.as_slice());
}

#[test]
fn generate_with_difficulty_matches_the_no_loops_golden() {
    // AGENTS.md's documented command. Difficulty is accepted and ignored.
    let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("agents.map");
    let output = Command::new(bin_path())
        .args([
            "generate",
            "--seed",
            "1",
            "--rooms",
            "10",
            "--difficulty",
            "3",
            "--out",
        ])
        .arg(&out)
        .output()
        .expect("spawn generate");
    assert!(
        output.status.success(),
        "documented command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let written = std::fs::read(&out).expect("read generated map");
    let golden = include_bytes!("../../../tests/golden/generate_seed1_rooms10.map");
    assert_eq!(written, golden.as_slice());
}

#[test]
fn omitted_seed_is_printed_and_the_map_is_written() {
    let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("entropy.map");
    let output = Command::new(bin_path())
        .args(["generate", "--rooms", "4", "--out"])
        .arg(&out)
        .output()
        .expect("spawn generate");
    assert!(
        output.status.success(),
        "entropy generate failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("stdout is utf-8");
    assert!(
        stdout.contains("seed: "),
        "an omitted seed must be printed: {stdout}"
    );
    assert!(out.is_file(), "map file should exist");
}

#[test]
fn bad_loops_and_room_size_are_readable_errors() {
    let fraction = run(&[
        "generate", "--rooms", "4", "--loops", "0.5", "--out", "x.map",
    ]);
    assert!(!fraction.status.success());
    let err = String::from_utf8_lossy(&fraction.stderr);
    assert!(
        err.contains("whole number") || err.contains("fraction"),
        "fraction loops should be rejected clearly: {err}"
    );

    let narrow = run(&[
        "generate",
        "--seed",
        "1",
        "--rooms",
        "4",
        "--room-size",
        "2-6",
        "--out",
        "x.map",
    ]);
    assert!(!narrow.status.success());
    let err = String::from_utf8_lossy(&narrow.stderr);
    assert!(
        err.contains("4") && err.contains("doorway"),
        "a too-narrow room should name the doorway limit: {err}"
    );
}

#[test]
fn help_lists_generate_and_the_earlier_commands() {
    let output = run(&["--help"]);
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("help is utf-8");
    assert!(stdout.contains("generate"));
    assert!(stdout.contains("generate-room"));
    assert!(stdout.contains("generate-two-rooms"));
}
