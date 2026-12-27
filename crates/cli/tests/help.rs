//! Milestone 9 CLI tests: help lists every command, option, and example.

use std::process::Command;

fn bin_path() -> String {
    std::env::var("CARGO_BIN_EXE_duke3d-mapgen")
        .expect("CARGO_BIN_EXE_duke3d-mapgen should be set for this integration test")
}

fn help(args: &[&str]) -> String {
    let output = Command::new(bin_path())
        .args(args)
        .output()
        .expect("spawn duke3d-mapgen --help");
    assert!(
        output.status.success(),
        "help {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("help is utf-8")
}

fn assert_contains_all(text: &str, needles: &[&str], what: &str) {
    for needle in needles {
        assert!(
            text.contains(needle),
            "{what} help missing `{needle}`:\n{text}"
        );
    }
}

#[test]
fn top_level_help_lists_every_command_and_doc_links() {
    let text = help(&["--help"]);
    assert_contains_all(
        &text,
        &[
            "generate",
            "generate-room",
            "generate-two-rooms",
            "init-catalog",
            "tile-gallery",
            "docs/cli.md",
            "docs/catalog-schema.md",
        ],
        "top-level",
    );
}

#[test]
fn generate_help_lists_every_option_defaults_interactions_and_examples() {
    let text = help(&["generate", "--help"]);
    assert_contains_all(
        &text,
        &[
            "--seed",
            "--rooms",
            "--loops",
            "--room-size",
            "--difficulty",
            "--enemies",
            "--items",
            "--decor",
            "--secrets",
            "--keys",
            "--catalog",
            "--theme",
            "--shareware",
            "--strict-catalog",
            "--names-h",
            "--config",
            "--count",
            "--out",
            "Examples:",
            "Config file (--config):",
            "Interactions:",
            "1-1024",
            "0.0-1.0",
            "Requires `--catalog`",
            "wrapping_add",
        ],
        "generate",
    );
}

#[test]
fn generate_room_and_two_rooms_help_list_out_and_examples() {
    for command in ["generate-room", "generate-two-rooms"] {
        let text = help(&[command, "--help"]);
        assert_contains_all(
            &text,
            &["--out", "Examples:", "docs/needs-human-check.md"],
            command,
        );
    }
}

#[test]
fn tile_gallery_help_lists_every_option_and_interactions() {
    let text = help(&["tile-gallery", "--help"]);
    assert_contains_all(
        &text,
        &[
            "--grp",
            "--art",
            "--palette",
            "--out",
            "--names-h",
            "--catalog",
            "--range",
            "--min-size",
            "--force",
            "Examples:",
            "Inputs and interactions:",
            "out/tile-gallery.gallery.html",
            "TILES*.ART",
            "PALETTE.DAT",
            "column-major",
            "names.resolved.toml",
            "wall_tiles",
            "door_tile",
            "never commit or redistribute",
            "docs/cli.md",
            "docs/verify.md",
        ],
        "tile-gallery",
    );
}

#[test]
fn init_catalog_help_lists_every_option_and_harvest_behavior() {
    let text = help(&["init-catalog", "--help"]);
    assert_contains_all(
        &text,
        &[
            "--names-h",
            "--out",
            "--con",
            "--harvest-maps",
            "--shareware-maps",
            "--art",
            "--theme-name",
            "--patterns",
            "--merge",
            "--force",
            "--dry-run",
            "Examples:",
            "harvest:<mapname>",
            "shareware = true",
            "reviewed = true",
            "tile_height",
            "docs/cli.md",
            "docs/catalog-schema.md",
        ],
        "init-catalog",
    );
}
