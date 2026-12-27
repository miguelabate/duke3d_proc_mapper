//! `init-catalog` writes a draft catalog and does not touch map generation.

use std::path::PathBuf;
use std::process::Command;

fn bin_path() -> String {
    std::env::var("CARGO_BIN_EXE_duke3d-mapgen")
        .expect("CARGO_BIN_EXE_duke3d-mapgen should be set for this integration test")
}

fn tmp(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    if path.exists() {
        std::fs::remove_dir_all(&path).ok();
    }
    path
}

fn write_inputs(dir: &std::path::Path) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join("names.h"),
        "#define LIZTROOP 1680\n#define SHOTGUNAMMO 49\n#define MYSTERY 12\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("actors.con"),
        "useractor enemy LIZTROOP 30\nenda\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("patterns.toml"),
        "[[pattern]]\nmatch = \"contains\"\ntext = \"AMMO\"\ncategory = \"pickup\"\nkind = \"ammo\"\n",
    )
    .unwrap();
}

fn run(args: &[String]) -> std::process::Output {
    Command::new(bin_path())
        .args(args)
        .output()
        .expect("spawn duke3d-mapgen")
}

#[test]
fn dry_run_prints_a_draft_and_writes_nothing() {
    let dir = tmp("init_dry");
    write_inputs(&dir);
    let out = dir.join("catalog");
    let output = run(&[
        "init-catalog".into(),
        "--names-h".into(),
        dir.join("names.h").display().to_string(),
        "--con".into(),
        dir.join("actors.con").display().to_string(),
        "--patterns".into(),
        dir.join("patterns.toml").display().to_string(),
        "--out".into(),
        out.display().to_string(),
        "--dry-run".into(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("dry-run: would write"));
    assert!(stdout.contains("LIZTROOP"));
    assert!(stdout.contains("init-catalog summary"));
    assert!(stdout.contains("unclassified:"));
    assert!(
        !out.exists(),
        "dry-run must not create the output directory"
    );
}

#[test]
fn refuses_to_overwrite_without_force_or_merge() {
    let dir = tmp("init_refuse");
    write_inputs(&dir);
    let out = dir.join("catalog");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("enemies.toml"), "keep me\n").unwrap();
    let output = run(&[
        "init-catalog".into(),
        "--names-h".into(),
        dir.join("names.h").display().to_string(),
        "--patterns".into(),
        dir.join("patterns.toml").display().to_string(),
        "--out".into(),
        out.display().to_string(),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("refusing to overwrite"), "{stderr}");
    assert_eq!(
        std::fs::read_to_string(out.join("enemies.toml")).unwrap(),
        "keep me\n"
    );
}

#[test]
fn force_replaces_and_merge_keeps_a_reviewed_row() {
    let dir = tmp("init_merge");
    write_inputs(&dir);
    let out = dir.join("catalog");
    std::fs::create_dir_all(&out).unwrap();
    let reviewed = "\
[[enemy]]
name = \"LIZTROOP\"
tier = 9
min_difficulty = 1
weight = 3
clearance = 10
room_types = [\"monster_den\"]
shareware = \"unknown\"
reviewed = true
source = \"hand\"
";
    std::fs::write(out.join("enemies.toml"), reviewed).unwrap();

    let merged = run(&[
        "init-catalog".into(),
        "--names-h".into(),
        dir.join("names.h").display().to_string(),
        "--con".into(),
        dir.join("actors.con").display().to_string(),
        "--patterns".into(),
        dir.join("patterns.toml").display().to_string(),
        "--out".into(),
        out.display().to_string(),
        "--merge".into(),
    ]);
    assert!(
        merged.status.success(),
        "{}",
        String::from_utf8_lossy(&merged.stderr)
    );
    let enemies = std::fs::read_to_string(out.join("enemies.toml")).unwrap();
    assert!(enemies.contains("tier = 9"), "{enemies}");
    assert!(enemies.contains("reviewed = true"), "{enemies}");
    assert!(
        enemies.contains("SHOTGUNAMMO")
            || std::fs::read_to_string(out.join("pickups.toml"))
                .unwrap()
                .contains("SHOTGUNAMMO")
    );
    assert!(std::fs::read_to_string(out.join("unclassified.toml"))
        .unwrap()
        .contains("MYSTERY"));

    std::fs::write(out.join("enemies.toml"), "replace me\n").unwrap();
    let forced = run(&[
        "init-catalog".into(),
        "--names-h".into(),
        dir.join("names.h").display().to_string(),
        "--patterns".into(),
        dir.join("patterns.toml").display().to_string(),
        "--out".into(),
        out.display().to_string(),
        "--force".into(),
    ]);
    assert!(
        forced.status.success(),
        "{}",
        String::from_utf8_lossy(&forced.stderr)
    );
    let replaced = std::fs::read_to_string(out.join("enemies.toml")).unwrap();
    assert!(!replaced.contains("replace me"), "{replaced}");
    assert!(replaced.contains("reviewed = false"));
}

#[test]
fn harvest_a_map_written_by_the_generator() {
    let dir = tmp("init_harvest");
    write_inputs(&dir);
    let map_path = dir.join("room.map");
    let generated = Command::new(bin_path())
        .args(["generate-room", "--out"])
        .arg(&map_path)
        .output()
        .expect("spawn generate-room");
    assert!(
        generated.status.success(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );
    let out = dir.join("catalog");
    let output = run(&[
        "init-catalog".into(),
        "--names-h".into(),
        dir.join("names.h").display().to_string(),
        "--patterns".into(),
        dir.join("patterns.toml").display().to_string(),
        "--harvest-maps".into(),
        map_path.display().to_string(),
        "--out".into(),
        out.display().to_string(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let written = mapgen::Map::read_from(&map_path).expect("read generated room");
    let wall_pic = written.walls[0].picnum.get();
    let themes = std::fs::read_to_string(out.join("themes.toml")).unwrap();
    assert!(themes.contains("name = \"room\""), "{themes}");
    assert!(themes.contains(&format!("picnum = {wall_pic}")), "{themes}");
    assert!(themes.contains("weight = 4"), "{themes}");
    assert!(themes.contains("source = \"harvest:room\""), "{themes}");
    assert!(themes.contains("placeholder = true"), "{themes}");
}

fn synthetic_art(tilestart: i32, tiles: &[(i16, i16)]) -> Vec<u8> {
    let tileend = tilestart + tiles.len() as i32 - 1;
    let mut out = Vec::new();
    out.extend_from_slice(&1i32.to_le_bytes());
    out.extend_from_slice(&(tiles.len() as i32).to_le_bytes());
    out.extend_from_slice(&tilestart.to_le_bytes());
    out.extend_from_slice(&tileend.to_le_bytes());
    for &(w, _) in tiles {
        out.extend_from_slice(&w.to_le_bytes());
    }
    for &(_, h) in tiles {
        out.extend_from_slice(&h.to_le_bytes());
    }
    for _ in tiles {
        out.extend_from_slice(&0u32.to_le_bytes());
    }
    out
}

#[test]
fn art_harvests_decor_tile_height_from_a_directory() {
    let dir = tmp("init_art");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("names.h"),
        "#define TREE1 908\n#define BRICK 626\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("patterns.toml"),
        "[[pattern]]\nmatch = \"exact\"\ntext = \"TREE1\"\ncategory = \"decor\"\ngroup = \"outdoor\"\nplacement = \"corner\"\nblocking = true\n",
    )
    .unwrap();
    let art_dir = dir.join("art");
    std::fs::create_dir_all(&art_dir).unwrap();
    // Tile 908 is 64x132 in this tiny synthetic ART v1 file.
    std::fs::write(
        art_dir.join("TILES000.ART"),
        synthetic_art(
            900,
            &[
                (16, 16),
                (16, 16),
                (16, 16),
                (16, 16),
                (16, 16),
                (16, 16),
                (16, 16),
                (16, 16),
                (64, 132),
            ],
        ),
    )
    .unwrap();
    let out = dir.join("catalog");
    let output = run(&[
        "init-catalog".into(),
        "--names-h".into(),
        dir.join("names.h").display().to_string(),
        "--patterns".into(),
        dir.join("patterns.toml").display().to_string(),
        "--art".into(),
        art_dir.display().to_string(),
        "--out".into(),
        out.display().to_string(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let decor = std::fs::read_to_string(out.join("decor.toml")).unwrap();
    assert!(decor.contains("name = \"TREE1\""), "{decor}");
    assert!(decor.contains("tile_height = 132"), "{decor}");
    assert!(
        decor.contains("art=TILES000.ART") || decor.contains("art=\""),
        "header should record the art input: {decor}"
    );
}

#[test]
fn art_parse_errors_are_readable() {
    let dir = tmp("init_art_bad");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("names.h"), "#define TREE1 908\n").unwrap();
    std::fs::write(dir.join("patterns.toml"), "").unwrap();
    let bad = dir.join("TILES000.ART");
    std::fs::write(&bad, b"not an art file").unwrap();
    let out = dir.join("catalog");
    let output = run(&[
        "init-catalog".into(),
        "--names-h".into(),
        dir.join("names.h").display().to_string(),
        "--patterns".into(),
        dir.join("patterns.toml").display().to_string(),
        "--art".into(),
        bad.display().to_string(),
        "--out".into(),
        out.display().to_string(),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("TILES000.ART"), "{stderr}");
    assert!(!out.exists());
}

#[test]
fn con_defines_resolve_across_files_in_the_order_the_user_passed_them() {
    let dir = tmp("init_con_defines");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("names.h"),
        "#define LIZTROOP 1680\n#define SHOTGUNAMMO 49\n",
    )
    .unwrap();
    std::fs::write(dir.join("patterns.toml"), "").unwrap();
    std::fs::write(dir.join("DEFS.CON"), "define NO 0\ndefine YES 1\n").unwrap();
    std::fs::write(
        dir.join("USER.CON"),
        "define CAMERASDESTRUCTABLE NO\n\
define FREEZERHURTOWNER YES\n\
define TROOPSTRENGTH 30\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("GAME.CON"),
        "useractor enemy LIZTROOP TROOPSTRENGTH\nenda\n",
    )
    .unwrap();
    let out = dir.join("catalog");
    let game = dir.join("GAME.CON").display().to_string();
    let defs = dir.join("DEFS.CON").display().to_string();
    let user = dir.join("USER.CON").display().to_string();
    for con_files in [[&game, &defs, &user], [&user, &defs, &game]] {
        let mut args = vec![
            "init-catalog".to_string(),
            "--names-h".to_string(),
            dir.join("names.h").display().to_string(),
            "--patterns".to_string(),
            dir.join("patterns.toml").display().to_string(),
            "--out".to_string(),
            out.display().to_string(),
            "--dry-run".to_string(),
        ];
        for con in con_files {
            args.push("--con".to_string());
            args.push(con.to_string());
        }
        let output = run(&args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.contains("name = \"LIZTROOP\""), "{stdout}");
        assert!(stdout.contains("tier = 1"), "{stdout}");
    }
    assert!(
        !out.exists(),
        "dry-run must not create the output directory"
    );
}

#[test]
fn con_define_cycle_across_files_is_a_readable_error() {
    let dir = tmp("init_con_cycle");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("names.h"), "#define LIZTROOP 1680\n").unwrap();
    std::fs::write(dir.join("patterns.toml"), "").unwrap();
    std::fs::write(dir.join("A.CON"), "define A B\n").unwrap();
    std::fs::write(dir.join("B.CON"), "define B A\n").unwrap();
    let out = dir.join("catalog");
    let output = run(&[
        "init-catalog".into(),
        "--names-h".into(),
        dir.join("names.h").display().to_string(),
        "--con".into(),
        dir.join("A.CON").display().to_string(),
        "--con".into(),
        dir.join("B.CON").display().to_string(),
        "--patterns".into(),
        dir.join("patterns.toml").display().to_string(),
        "--out".into(),
        out.display().to_string(),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("cycle"), "{stderr}");
    assert!(stderr.contains("A.CON:1"), "{stderr}");
    assert!(stderr.contains("B.CON:1"), "{stderr}");
    assert!(!out.exists(), "a failed run must not write a catalog");
}

#[test]
fn a_missing_names_h_is_an_error_and_does_not_touch_the_shipped_catalog() {
    let shipped = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../catalogs/enemies.toml");
    let before = std::fs::read(&shipped).expect("shipped catalog");
    let output = run(&[
        "init-catalog".into(),
        "--names-h".into(),
        "missing-names.h".into(),
        "--out".into(),
        "catalogs".into(),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("missing-names.h"), "{stderr}");
    assert_eq!(std::fs::read(&shipped).unwrap(), before);
}

#[test]
fn con_defined_actor_tile_names_draft_merge_and_dry_run_without_failing() {
    let dir = tmp("init_con_defined_tile");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("names.h"),
        "#define LIZTROOP 1680\n#define SHOTGUNAMMO 49\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("DEFS.CON"),
        "define ONFIRE 5152\ndefine ONFIRESMOKE 5143\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("FLAMETHROWER.CON"),
        "actor ONFIRE 1\nenda\nactor ONFIRESMOKE 1\nenda\n",
    )
    .unwrap();
    std::fs::write(dir.join("patterns.toml"), "").unwrap();
    let out = dir.join("catalog");
    let defs = dir.join("DEFS.CON").display().to_string();
    let flame = dir.join("FLAMETHROWER.CON").display().to_string();
    let make_args = |out: &std::path::Path, extra: &[&str]| {
        let mut args = vec![
            "init-catalog".to_string(),
            "--names-h".to_string(),
            dir.join("names.h").display().to_string(),
            "--con".to_string(),
            defs.clone(),
            "--con".to_string(),
            flame.clone(),
            "--patterns".to_string(),
            dir.join("patterns.toml").display().to_string(),
            "--out".to_string(),
            out.display().to_string(),
        ];
        args.extend(extra.iter().map(|arg| arg.to_string()));
        args
    };

    // --dry-run must also accept CON-only tile names and write nothing.
    let dry_out = dir.join("dry");
    let dry = run(&make_args(&dry_out, &["--dry-run"]));
    assert!(
        dry.status.success(),
        "{}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let stdout = String::from_utf8(dry.stdout).unwrap();
    assert!(
        stdout.contains("name = \"ONFIRE\"\npicnum = 5152"),
        "{stdout}"
    );
    assert!(
        stdout.contains("name = \"ONFIRESMOKE\"\npicnum = 5143"),
        "{stdout}"
    );
    assert!(
        !dry_out.exists(),
        "dry-run must not create the output directory"
    );

    let written = run(&make_args(&out, &[]));
    assert!(
        written.status.success(),
        "{}",
        String::from_utf8_lossy(&written.stderr)
    );
    let unclassified = std::fs::read_to_string(out.join("unclassified.toml")).unwrap();
    assert!(
        unclassified.contains("name = \"ONFIRE\"\npicnum = 5152"),
        "{unclassified}"
    );
    assert!(
        unclassified.contains("name = \"ONFIRESMOKE\"\npicnum = 5143"),
        "{unclassified}"
    );
    let resolved = std::fs::read_to_string(out.join("names.resolved.toml")).unwrap();
    assert!(
        resolved.contains("name = \"ONFIRE\"\npicnum = 5152"),
        "{resolved}"
    );
    assert!(resolved.contains("DEFS.CON:1"), "{resolved}");
    assert!(
        resolved.contains("name = \"ONFIRESMOKE\"\npicnum = 5143"),
        "{resolved}"
    );

    // --merge keeps an existing reviewed row verbatim and still rebuilds
    // names.resolved.toml with the CON-defined names.
    let reviewed = "\
[[enemy]]
name = \"LIZTROOP\"
tier = 9
min_difficulty = 1
weight = 3
clearance = 10
room_types = [\"monster_den\"]
shareware = \"unknown\"
reviewed = true
source = \"hand\"
";
    // LIZTROOP was drafted into unclassified.toml; clear it so the hand-made
    // reviewed enemy row below is the only definition of that name.
    std::fs::write(out.join("unclassified.toml"), "").unwrap();
    std::fs::write(out.join("enemies.toml"), reviewed).unwrap();
    let merged = run(&make_args(&out, &["--merge"]));
    assert!(
        merged.status.success(),
        "{}",
        String::from_utf8_lossy(&merged.stderr)
    );
    let enemies = std::fs::read_to_string(out.join("enemies.toml")).unwrap();
    assert!(enemies.starts_with(reviewed), "{enemies}");
    let resolved = std::fs::read_to_string(out.join("names.resolved.toml")).unwrap();
    assert!(
        resolved.contains("name = \"ONFIRE\"\npicnum = 5152"),
        "{resolved}"
    );
    assert!(
        resolved.contains("name = \"ONFIRESMOKE\"\npicnum = 5143"),
        "{resolved}"
    );
}
