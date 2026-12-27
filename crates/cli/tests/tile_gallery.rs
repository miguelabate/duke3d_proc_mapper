//! CLI integration tests for `tile-gallery`.
//!
//! Every ART/PALETTE/GRP fixture is synthesized in memory and written to a
//! unique temporary directory at test runtime. No real game asset is committed
//! or read by these tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

fn bin() -> String {
    std::env::var("CARGO_BIN_EXE_duke3d-mapgen")
        .expect("CARGO_BIN_EXE_duke3d-mapgen should be set for integration tests")
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "duke3d-mapgen-tile-gallery-{}-{}-{}",
            std::process::id(),
            name,
            id
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct ArtSpec {
    width: i16,
    height: i16,
    picanm: u32,
    pixels: Vec<u8>,
}

fn art_file(tilestart: i32, tiles: &[ArtSpec]) -> Vec<u8> {
    let tileend = tilestart + tiles.len() as i32 - 1;
    let mut out = Vec::new();
    out.extend_from_slice(&1i32.to_le_bytes());
    out.extend_from_slice(&(tiles.len() as i32).to_le_bytes());
    out.extend_from_slice(&tilestart.to_le_bytes());
    out.extend_from_slice(&tileend.to_le_bytes());
    for tile in tiles {
        out.extend_from_slice(&tile.width.to_le_bytes());
    }
    for tile in tiles {
        out.extend_from_slice(&tile.height.to_le_bytes());
    }
    for tile in tiles {
        out.extend_from_slice(&tile.picanm.to_le_bytes());
    }
    for tile in tiles {
        out.extend_from_slice(&tile.pixels);
    }
    out
}

fn spec(width: i16, height: i16, picanm: u32, pixels: &[u8]) -> ArtSpec {
    ArtSpec {
        width,
        height,
        picanm,
        pixels: pixels.to_vec(),
    }
}

fn palette_file() -> Vec<u8> {
    let mut bytes = vec![0u8; 768];
    // index 1 = (1,2,3) -> scaled (4,8,12); index 4 = (10,20,30) -> (40,80,120)
    bytes[3..6].copy_from_slice(&[1, 2, 3]);
    bytes[12..15].copy_from_slice(&[10, 20, 30]);
    bytes[18..21].copy_from_slice(&[63, 0, 31]);
    bytes
}

fn grp_file(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"KenSilverman");
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for (name, data) in files {
        let mut raw = [0u8; 12];
        let bytes = name.as_bytes();
        assert!(bytes.len() <= 12, "test GRP name too long");
        raw[..bytes.len()].copy_from_slice(bytes);
        out.extend_from_slice(&raw);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    }
    for (_, data) in files {
        out.extend_from_slice(data);
    }
    out
}

/// Tiles: 10 (2x2, pixels list 1,2,3,255), 11 (empty), 12 (3x2, animated),
/// 13 (1x1 tiny). Empty count is 1.
fn sample_art() -> Vec<u8> {
    // picanm: speed 3 (bits 24-27), anim type forward (bits 6-7 = 2),
    // animate number 2 (3 frames total). 0x03000082.
    art_file(
        10,
        &[
            spec(2, 2, 0, &[1, 2, 3, 255]),
            spec(0, 0, 0, &[]),
            spec(3, 2, 0x0300_0082, &[4, 1, 255, 1, 4, 1]),
            spec(1, 1, 0, &[1]),
        ],
    )
}

fn run(args: &[String]) -> Output {
    Command::new(bin())
        .args(args)
        .output()
        .expect("spawn duke3d-mapgen")
}

fn arg(path: &Path) -> String {
    path.to_str().expect("test path is UTF-8").to_string()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn art_palette_generates_expected_cards_summary_and_deterministic_html() {
    let dir = TempDir::new("basic");
    let art = dir.join("TILES000.ART");
    let palette = dir.join("PALETTE.DAT");
    let names_h = dir.join("names.h");
    let out = dir.join("gallery.html");
    let out2 = dir.join("gallery2.html");

    fs::write(&art, sample_art()).unwrap();
    fs::write(&palette, palette_file()).unwrap();
    fs::write(
        &names_h,
        "#define PIXEL10 10\n#define PIXEL12 12\n// comment\n",
    )
    .unwrap();

    let output = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--names-h".into(),
        arg(&names_h),
        "--out".into(),
        arg(&out),
    ]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let summary = stdout(&output);
    assert!(summary.contains("tiles written: 3"), "{summary}");
    assert!(summary.contains("empty: 1"), "{summary}");
    assert!(summary.contains("filtered: 0"), "{summary}");
    assert!(summary.contains(&arg(&out)), "{summary}");
    assert!(
        summary.contains("must not be committed or redistributed"),
        "{summary}"
    );

    let html = fs::read_to_string(&out).unwrap();
    assert!(html.contains("data-picnum=\"10\""));
    assert!(html.contains("data-picnum=\"12\""));
    assert!(html.contains("data-picnum=\"13\""));
    assert!(!html.contains("data-picnum=\"11\""));
    assert!(html.contains("PIXEL10"));
    assert!(html.contains("PIXEL12"));
    assert!(html.contains("2 &times; 2 px"));
    assert!(html.contains("3 &times; 2 px"));
    assert!(html.contains("1 &times; 1 px"));
    assert!(html.contains("anim: 3 frames, forward, speed 3"));
    assert!(html.contains("loading=\"lazy\""));
    assert!(html.contains("image-rendering: pixelated"));
    assert!(html.contains("data:image/png;base64,"));
    assert!(html.contains("id=\"search\""));
    assert!(html.contains("id=\"named-only\""));
    assert!(!html.contains("id=\"catalog-only\""));
    assert!(html.contains("wall_tiles"));
    assert!(html.contains("floor_tiles"));
    assert!(html.contains("ceiling_tiles"));
    assert!(html.contains("door_tile"));
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(!html.contains("src=\"http"));

    // Same inputs, second output path: byte-identical HTML.
    let output2 = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--names-h".into(),
        arg(&names_h),
        "--out".into(),
        arg(&out2),
    ]);
    assert!(output2.status.success(), "stderr: {}", stderr(&output2));
    assert_eq!(fs::read(&out).unwrap(), fs::read(&out2).unwrap());
}

#[test]
fn range_min_size_filters_and_catalog_markers() {
    let dir = TempDir::new("filters");
    let art_dir = dir.join("art");
    fs::create_dir_all(&art_dir).unwrap();
    fs::write(art_dir.join("TILES000.ART"), sample_art()).unwrap();
    let palette = dir.join("PALETTE.DAT");
    fs::write(&palette, palette_file()).unwrap();

    let catalog = dir.join("catalog");
    fs::create_dir_all(&catalog).unwrap();
    // A hostile theme name verifies end-to-end escaping in catalog labels.
    fs::write(
        catalog.join("themes.toml"),
        r#"
[[theme]]
name = "evil <script>alert(1)</script> & \"q\""
wall_tiles = [{ picnum = 10, note = "wall" }]
floor_tiles = [{ picnum = 12, note = "floor" }]
ceiling_tiles = [{ picnum = 12, note = "ceiling" }]
door_tile = { picnum = 12, note = "door" }
"#,
    )
    .unwrap();
    fs::write(
        catalog.join("decor.toml"),
        "[[decor]]\nname = \"PIXEL12\"\ngroup = \"fixture\"\n",
    )
    .unwrap();
    fs::write(
        catalog.join("enemies.toml"),
        "[[enemy]]\nname = \"PIXEL10\"\n",
    )
    .unwrap();
    fs::write(
        catalog.join("pickups.toml"),
        "[[pickup]]\nname = \"PIXEL12\"\nkind = \"health\"\n",
    )
    .unwrap();
    fs::write(
        catalog.join("names.resolved.toml"),
        "[[name]]\nname = \"PIXEL10\"\npicnum = 10\n\n[[name]]\nname = \"PIXEL12\"\npicnum = 12\n",
    )
    .unwrap();

    // --range 10-10 keeps only tile 10.
    let out_range = dir.join("range.html");
    let output = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art_dir),
        "--palette".into(),
        arg(&palette),
        "--catalog".into(),
        arg(&catalog),
        "--range".into(),
        "10-10".into(),
        "--out".into(),
        arg(&out_range),
    ]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let summary = stdout(&output);
    assert!(summary.contains("tiles written: 1"), "{summary}");
    assert!(summary.contains("filtered: 2"), "{summary}");
    let html = fs::read_to_string(&out_range).unwrap();
    assert!(html.contains("data-picnum=\"10\""));
    assert!(!html.contains("data-picnum=\"12\""));
    assert!(!html.contains("data-picnum=\"13\""));
    assert!(html.contains("PIXEL10"));
    assert!(html.contains("id=\"catalog-only\""));
    assert!(html.contains("data-catalog=\"1\""));
    assert!(html.contains("themes.toml: theme `evil &lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;q&quot;` wall_tiles[0]"));
    assert!(html.contains("enemies.toml: enemy `PIXEL10`"));
    assert!(!html.contains("<script>alert(1)"));
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));

    // --min-size 2 keeps tiles 10 (2x2) and 12 (3x2), drops tiny tile 13 (1x1).
    let out_size = dir.join("size.html");
    let output = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art_dir),
        "--palette".into(),
        arg(&palette),
        "--catalog".into(),
        arg(&catalog),
        "--min-size".into(),
        "2".into(),
        "--range".into(),
        "0-30719".into(),
        "--out".into(),
        arg(&out_size),
    ]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let summary = stdout(&output);
    assert!(summary.contains("tiles written: 2"), "{summary}");
    assert!(summary.contains("filtered: 1"), "{summary}");
    let html = fs::read_to_string(&out_size).unwrap();
    assert!(html.contains("data-picnum=\"10\""));
    assert!(html.contains("data-picnum=\"12\""));
    assert!(!html.contains("data-picnum=\"13\""));
    // Catalog labels come from names.resolved.toml in --catalog, and the
    // card lists every catalog entry that references the tile.
    assert!(html.contains("PIXEL10"));
    assert!(html.contains("PIXEL12"));
    assert!(html.contains("floor_tiles[0]"));
    assert!(html.contains("ceiling_tiles[0]"));
    assert!(html.contains("door_tile"));
    assert!(html.contains("decor.toml: decor `PIXEL12` (group `fixture`)"));
    assert!(html.contains("pickups.toml: pickup `PIXEL12` (health)"));
}

#[test]
fn grp_input_is_case_insensitive_and_later_art_overrides_duplicate_picnums() {
    let dir = TempDir::new("grp");
    let grp_path = dir.join("DUKE3D.GRP");
    let out = dir.join("grp.html");

    // TILES000 has tile 10 as 2x2; TILES001 overrides tile 10 as 1x1. Both
    // the mixed-case GRP names and sorted ART order follow engine behavior.
    let art0 = art_file(10, &[spec(2, 2, 0, &[1, 2, 3, 255])]);
    let art1 = art_file(10, &[spec(1, 1, 0, &[4])]);
    fs::write(
        &grp_path,
        grp_file(&[
            ("tiles000.art", art0),
            ("palette.DAT", palette_file()),
            ("TILES001.ART", art1),
        ]),
    )
    .unwrap();

    let output = run(&[
        "tile-gallery".into(),
        "--grp".into(),
        arg(&grp_path),
        "--out".into(),
        arg(&out),
    ]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let html = fs::read_to_string(&out).unwrap();
    assert!(html.contains("data-picnum=\"10\""));
    assert!(html.contains("1 &times; 1 px"));
    assert!(!html.contains("2 &times; 2 px"));
}

#[test]
fn names_h_overrides_catalog_names_and_accepts_explicit_toml_table() {
    let dir = TempDir::new("names");
    let art = dir.join("TILES000.ART");
    let palette = dir.join("PALETTE.DAT");
    let catalog = dir.join("catalog");
    fs::create_dir_all(&catalog).unwrap();
    fs::write(&art, art_file(10, &[spec(1, 1, 0, &[1])])).unwrap();
    fs::write(&palette, palette_file()).unwrap();
    fs::write(
        catalog.join("themes.toml"),
        "[[theme]]\nname = \"fixture\"\nwall_tiles = [{ picnum = 10, note = \"w\" }]\n",
    )
    .unwrap();
    fs::write(
        catalog.join("names.resolved.toml"),
        "[[name]]\nname = \"CATALOG_NAME\"\npicnum = 10\n",
    )
    .unwrap();
    let names_h = dir.join("names.h");
    fs::write(&names_h, "#define HEADER_NAME 10\n").unwrap();

    let out = dir.join("override.html");
    let output = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--catalog".into(),
        arg(&catalog),
        "--names-h".into(),
        arg(&names_h),
        "--out".into(),
        arg(&out),
    ]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let html = fs::read_to_string(&out).unwrap();
    assert!(html.contains("HEADER_NAME"));
    assert!(!html.contains("CATALOG_NAME"));

    // Passing a names.resolved.toml directly to --names-h also works.
    let table = dir.join("table.toml");
    fs::write(&table, "[[name]]\nname = \"TOML_NAME\"\npicnum = 10\n").unwrap();
    let out2 = dir.join("toml.html");
    let output = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--names-h".into(),
        arg(&table),
        "--out".into(),
        arg(&out2),
    ]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let html = fs::read_to_string(&out2).unwrap();
    assert!(html.contains("TOML_NAME"));
}

#[test]
fn argument_validation_and_runtime_errors() {
    let dir = TempDir::new("validation");
    let art = dir.join("TILES000.ART");
    let palette = dir.join("PALETTE.DAT");
    let grp = dir.join("DUKE3D.GRP");
    let out = dir.join("out.html");
    fs::write(&art, sample_art()).unwrap();
    fs::write(&palette, palette_file()).unwrap();
    fs::write(
        &grp,
        grp_file(&[
            ("TILES000.ART", sample_art()),
            ("PALETTE.DAT", palette_file()),
        ]),
    )
    .unwrap();

    // --grp cannot be mixed with --art or --palette.
    let mixed = run(&[
        "tile-gallery".into(),
        "--grp".into(),
        arg(&grp),
        "--art".into(),
        arg(&art),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(mixed.status.code(), Some(1), "stderr: {}", stderr(&mixed));
    assert!(
        stderr(&mixed).contains("cannot be combined"),
        "{}",
        stderr(&mixed)
    );

    let mixed_palette = run(&[
        "tile-gallery".into(),
        "--grp".into(),
        arg(&grp),
        "--palette".into(),
        arg(&palette),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(mixed_palette.status.code(), Some(1));
    assert!(stderr(&mixed_palette).contains("cannot be combined"));

    // --art requires --palette; --palette requires --art.
    let no_palette = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(no_palette.status.code(), Some(1));
    assert!(stderr(&no_palette).contains("--art requires --palette"));

    let no_art = run(&[
        "tile-gallery".into(),
        "--palette".into(),
        arg(&palette),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(no_art.status.code(), Some(1));
    assert!(stderr(&no_art).contains("--palette requires --art"));

    let no_input = run(&["tile-gallery".into(), "--out".into(), arg(&out)]);
    assert_eq!(no_input.status.code(), Some(1));
    assert!(stderr(&no_input).contains("no tile input"));

    // Malformed or reversed ranges and invalid min-size are clap usage errors.
    let reversed = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--range".into(),
        "12-10".into(),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(
        reversed.status.code(),
        Some(2),
        "stderr: {}",
        stderr(&reversed)
    );
    assert!(
        stderr(&reversed).contains("greater than"),
        "{}",
        stderr(&reversed)
    );

    let malformed = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--range".into(),
        "oops".into(),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(malformed.status.code(), Some(2));
    assert!(stderr(&malformed).contains("<start>-<end>"));

    let bad_min = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--min-size".into(),
        "not-a-number".into(),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(bad_min.status.code(), Some(2));

    // Missing input files are clear runtime errors.
    let missing_art = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&dir.join("missing.ART")),
        "--palette".into(),
        arg(&palette),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(missing_art.status.code(), Some(1));
    assert!(
        stderr(&missing_art).contains("does not exist"),
        "{}",
        stderr(&missing_art)
    );

    let missing_grp = run(&[
        "tile-gallery".into(),
        "--grp".into(),
        arg(&dir.join("missing.grp")),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(missing_grp.status.code(), Some(1));
    assert!(stderr(&missing_grp).contains("could not read GRP"));

    // A GRP with no PALETTE.DAT or no TILES*.ART fails clearly.
    let grp_no_palette = dir.join("no-palette.grp");
    fs::write(&grp_no_palette, grp_file(&[("TILES000.ART", sample_art())])).unwrap();
    let no_pal = run(&[
        "tile-gallery".into(),
        "--grp".into(),
        arg(&grp_no_palette),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(no_pal.status.code(), Some(1));
    assert!(stderr(&no_pal).contains("does not contain PALETTE.DAT"));

    let grp_no_art = dir.join("no-art.grp");
    fs::write(&grp_no_art, grp_file(&[("PALETTE.DAT", palette_file())])).unwrap();
    let no_art_grp = run(&[
        "tile-gallery".into(),
        "--grp".into(),
        arg(&grp_no_art),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(no_art_grp.status.code(), Some(1));
    assert!(stderr(&no_art_grp).contains("contains no TILES*.ART"));

    // Existing output requires --force; --force overwrites.
    fs::write(&out, "keep me").unwrap();
    let no_force = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--out".into(),
        arg(&out),
    ]);
    assert_eq!(no_force.status.code(), Some(1));
    assert!(stderr(&no_force).contains("--force"));
    assert_eq!(fs::read_to_string(&out).unwrap(), "keep me");

    let forced = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--out".into(),
        arg(&out),
        "--force".into(),
    ]);
    assert!(forced.status.success(), "stderr: {}", stderr(&forced));
    assert!(fs::read_to_string(&out)
        .unwrap()
        .contains("<!DOCTYPE html>"));

    // A directory at --out is rejected even with --force.
    let out_dir = dir.join("outdir");
    fs::create_dir_all(&out_dir).unwrap();
    let dir_out = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--out".into(),
        arg(&out_dir),
        "--force".into(),
    ]);
    assert_eq!(dir_out.status.code(), Some(1));
    assert!(stderr(&dir_out).contains("is a directory"));
}

#[test]
fn catalog_with_con_defined_name_labels_the_tile_and_explicit_names_h_does_not_fail() {
    let dir = TempDir::new("con_name");
    let art = dir.join("TILES000.ART");
    let palette = dir.join("PALETTE.DAT");
    let catalog = dir.join("catalog");
    fs::create_dir_all(&catalog).unwrap();
    fs::write(&art, sample_art()).unwrap();
    fs::write(&palette, palette_file()).unwrap();
    fs::write(
        catalog.join("themes.toml"),
        "[[theme]]\nname = \"fixture\"\nwall_tiles = [{ picnum = 10, note = \"wall\" }]\n",
    )
    .unwrap();
    fs::write(
        catalog.join("enemies.toml"),
        "[[enemy]]\nname = \"ONFIRE\"\n",
    )
    .unwrap();
    fs::write(
        catalog.join("names.resolved.toml"),
        "[[name]]\nname = \"ONFIRE\"\npicnum = 10\nsource = \"con:DEFS.CON:751\"\n",
    )
    .unwrap();

    let out = dir.join("catalog.html");
    let output = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--catalog".into(),
        arg(&catalog),
        "--out".into(),
        arg(&out),
    ]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let html = fs::read_to_string(&out).unwrap();
    assert!(html.contains("ONFIRE"), "the CON name should label tile 10");
    assert!(html.contains("enemies.toml: enemy `ONFIRE`"));
    assert!(html.contains("data-catalog=\"1\""));

    // An older names.h that lacks the CON-defined name must still let the
    // gallery run; the unresolved sprite row is a warning, not an error.
    let names_h = dir.join("names.h");
    fs::write(&names_h, "#define HEADER_NAME 10\n").unwrap();
    let out2 = dir.join("header.html");
    let output2 = run(&[
        "tile-gallery".into(),
        "--art".into(),
        arg(&art),
        "--palette".into(),
        arg(&palette),
        "--catalog".into(),
        arg(&catalog),
        "--names-h".into(),
        arg(&names_h),
        "--out".into(),
        arg(&out2),
    ]);
    assert!(output2.status.success(), "stderr: {}", stderr(&output2));
    assert!(
        stderr(&output2).contains("ONFIRE"),
        "unresolved catalog name should warn: {}",
        stderr(&output2)
    );
    let html2 = fs::read_to_string(&out2).unwrap();
    assert!(html2.contains("HEADER_NAME"));
}
