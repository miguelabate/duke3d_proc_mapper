//! The CLI writes the same bytes the library golden file locks in.

use std::process::Command;

/// Path to the `duke3d-mapgen` binary.
///
/// Cargo sets `CARGO_BIN_EXE_<name>` with the binary name exactly as written
/// (hyphen included). Current Cargo exposes it at runtime, and `cargo clippy
/// --all-targets` does not define it for `env!`, so this reads it when the
/// test runs.
fn bin_path() -> String {
    std::env::var("CARGO_BIN_EXE_duke3d-mapgen")
        .expect("CARGO_BIN_EXE_duke3d-mapgen should be set for this integration test")
}

#[test]
fn generate_room_writes_the_golden_map() {
    let bin = bin_path();
    let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("room.map");
    let output = Command::new(bin)
        .args(["generate-room", "--out"])
        .arg(&out)
        .output()
        .expect("spawn duke3d-mapgen");
    assert!(
        output.status.success(),
        "generate-room failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let written = std::fs::read(&out).expect("read generated map");
    let golden = include_bytes!("../../../tests/golden/single_room.map");
    assert_eq!(written, golden.as_slice());
}

#[test]
fn help_lists_generate_room() {
    let bin = bin_path();
    let output = Command::new(bin)
        .arg("--help")
        .output()
        .expect("spawn --help");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("help is utf-8");
    assert!(stdout.contains("generate-room"));
}
