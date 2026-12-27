//! Loader tests. Catalog text is built here; nothing in these tests opens a
//! catalog directory. The pinned `names.h` is read only when that checkout is
//! present, and the test returns without failing when it is not.

use super::*;

fn names_h() -> &'static str {
    "\
#define LIZTROOP 1680
#define PIGCOP 2000
#define LIZMAN 2120
#define SHOTGUNAMMO 49
#define SHOTGUNSPRITE 28
#define COLA 51
#define SHIELD 54
#define ACCESSCARD 60
#define STEROIDS 55
#define TREE1 908
"
}

fn themes(extra: &str) -> String {
    format!(
        "\
[[theme]]
name = \"fixture\"
wall_tiles = [{{ picnum = 626, note = \"BRICK names.h:207\" }}]
floor_tiles = [{{ picnum = 626, note = \"BRICK names.h:207\" }}]
ceiling_tiles = [{{ picnum = 626, note = \"BRICK names.h:207\" }}]
door_tile = {{ picnum = 626, note = \"BRICK names.h:207\" }}
shade_range = [0, 0]
{extra}
"
    )
}

fn enemy(name: &str, tier: u8, extra: &str) -> String {
    format!(
        "\
[[enemy]]
name = \"{name}\"
tier = {tier}
min_difficulty = 1
weight = 1
clearance = 512
room_types = [\"monster_den\"]
{extra}
"
    )
}

fn enemies_ok() -> String {
    format!(
        "{}{}{}",
        enemy("LIZTROOP", 1, "reviewed = true\n"),
        enemy("PIGCOP", 2, "reviewed = true\n"),
        enemy("LIZMAN", 3, "reviewed = true\n"),
    )
}

fn pickup(name: &str, kind: &str, extra: &str) -> String {
    format!(
        "\
[[pickup]]
name = \"{name}\"
kind = \"{kind}\"
weight = 1
room_types = [\"treasure\"]
reviewed = true
{extra}
"
    )
}

fn pickups_ok() -> String {
    format!(
        "{}{}{}{}{}{}",
        pickup("SHOTGUNAMMO", "ammo", ""),
        pickup("SHOTGUNSPRITE", "weapon", ""),
        pickup("COLA", "health", ""),
        pickup("SHIELD", "armor", ""),
        pickup("ACCESSCARD", "key", "key_color = \"blue\"\n"),
        pickup("STEROIDS", "powerup", ""),
    )
}

fn decor_ok() -> &'static str {
    "\
[[decor]]
name = \"TREE1\"
group = \"fixture\"
placement = \"scatter\"
weight = 1
clearance = 256
blocking = true
tile_height = 64
reviewed = true
"
}

struct Texts {
    themes: String,
    enemies: String,
    pickups: String,
    decor: String,
    rooms: Option<String>,
    names: String,
    resolved: bool,
}

fn load_texts(texts: &Texts, options: &LoadOptions<'_>) -> Result<Catalog, CatalogError> {
    let names = if texts.resolved {
        NameTableSource::Resolved(CatalogText {
            path: "names.resolved.toml",
            text: &texts.names,
        })
    } else {
        NameTableSource::NamesH(CatalogText {
            path: "names.h",
            text: &texts.names,
        })
    };
    let files = CatalogFiles {
        themes: OptionalFile::present("themes.toml", &texts.themes),
        enemies: OptionalFile::present("enemies.toml", &texts.enemies),
        pickups: OptionalFile::present("pickups.toml", &texts.pickups),
        decor: OptionalFile::present("decor.toml", &texts.decor),
        rooms: match &texts.rooms {
            Some(text) => OptionalFile::present("rooms.toml", text),
            None => OptionalFile::absent("rooms.toml"),
        },
        names,
    };
    load(&files, options)
}

fn ok_texts() -> Texts {
    Texts {
        themes: themes("reviewed = true\n"),
        enemies: enemies_ok(),
        pickups: pickups_ok(),
        decor: decor_ok().to_string(),
        rooms: None,
        names: names_h().to_string(),
        resolved: false,
    }
}

fn shown(err: &CatalogError) -> String {
    err.to_string()
}

fn assert_names_file_and_field(err: &CatalogError, file: &str, field: &str) {
    let text = shown(err);
    assert!(text.contains(file), "error should name {file}: {text}");
    assert!(
        err.problems().iter().any(|problem| {
            problem.path.contains(file)
                && (problem.field.as_deref() == Some(field)
                    || problem.message.contains(field)
                    || text.contains(&format!("field `{field}`")))
        }) || text.contains(field),
        "error should name field `{field}`: {text}"
    );
}

#[test]
fn strict_catalog_resolves_names_and_keeps_file_order() {
    let catalog = load_texts(&ok_texts(), &LoadOptions::strict()).expect("strict catalog");
    assert!(catalog.warnings.is_empty(), "{:?}", catalog.warnings);
    assert_eq!(catalog.themes.len(), 1);
    assert_eq!(catalog.themes[0].wall_tiles[0].picnum.get(), 626);
    assert_eq!(catalog.themes[0].wall_tiles[0].weight, 1.0);
    assert_eq!(
        catalog.themes[0].door_tile.as_ref().unwrap().picnum.get(),
        626
    );
    assert_eq!(catalog.themes[0].shade_range, (0, 0));
    assert_eq!(catalog.enemies.len(), 3);
    assert_eq!(catalog.enemies[0].name, "LIZTROOP");
    assert_eq!(catalog.enemies[0].picnum.get(), 1680);
    assert_eq!(catalog.enemies[1].picnum.get(), 2000);
    assert_eq!(catalog.enemies[2].picnum.get(), 2120);
    assert_eq!(catalog.pickups.len(), 6);
    assert_eq!(catalog.pickups[4].key_color, Some(KeyColor::Blue));
    assert_eq!(KeyColor::Blue.palette(), 0);
    assert_eq!(KeyColor::Red.palette(), 21);
    assert_eq!(KeyColor::Yellow.palette(), 23);
    assert_eq!(catalog.decor[0].picnum.get(), 908);
    assert!(catalog.decor[0].blocking);
    assert_eq!(catalog.rooms.len(), RoomType::ALL.len());
    assert_eq!(
        catalog
            .rooms
            .iter()
            .find(|room| room.room_type == RoomType::Start)
            .unwrap()
            .enemy_budget,
        (0, 0)
    );
    assert!(catalog.selected_theme.is_none());
    assert_eq!(catalog.effective_theme().unwrap().name, "fixture");
}

#[test]
fn omitted_weight_defaults_to_one_and_picnum_zero_is_a_real_tile() {
    let mut texts = ok_texts();
    texts.themes = "\
[[theme]]
name = \"fixture\"
wall_tiles = [{ picnum = 0, note = \"tile 0 is a real ART tile\" }]
floor_tiles = [{ picnum = 626, note = \"BRICK\" }]
ceiling_tiles = [{ picnum = 626, note = \"BRICK\" }]
door_tile = { picnum = 626, note = \"BRICK\" }
shade_range = [0, 0]
reviewed = true
"
    .to_string();
    let catalog = load_texts(&texts, &LoadOptions::strict()).expect("picnum 0");
    assert_eq!(catalog.themes[0].wall_tiles[0].picnum.get(), 0);
    assert_eq!(catalog.themes[0].floor_tiles[0].weight, 1.0);
}

#[test]
fn draft_placeholders_warn_and_strict_rejects_them() {
    let mut texts = ok_texts();
    texts.themes = "\
[[theme]]
name = \"fixture\"
wall_tiles = [{ placeholder = true, note = \"TODO brick\" }]
floor_tiles = [{ picnum = 626, note = \"BRICK\" }]
ceiling_tiles = [{ picnum = 626, note = \"BRICK\" }]
door_tile = { placeholder = true, note = \"TODO door\" }
shade_range = [0, 0]
reviewed = true
"
    .to_string();

    let draft = load_texts(&texts, &LoadOptions::draft()).expect("draft should load");
    let warnings = draft
        .warnings
        .iter()
        .map(|problem| problem.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(warnings.contains("themes.toml"), "{warnings}");
    assert!(warnings.contains("placeholder"), "{warnings}");
    assert!(warnings.contains("wall_tiles"), "{warnings}");
    assert!(warnings.contains("door_tile"), "{warnings}");
    assert!(draft.themes[0].wall_tiles.is_empty());
    assert!(draft.themes[0].door_tile.is_none());

    let err = load_texts(&texts, &LoadOptions::strict()).expect_err("strict refuses placeholders");
    let text = shown(&err);
    assert!(text.contains("themes.toml"), "{text}");
    assert!(text.contains("placeholder"), "{text}");
    assert!(text.contains("wall_tiles"), "{text}");
    assert!(text.contains("door_tile"), "{text}");
    assert!(
        err.problems()
            .iter()
            .filter(|problem| problem.message.contains("placeholder"))
            .count()
            >= 2,
        "both placeholders should be reported: {text}"
    );
}

#[test]
fn missing_tile_lists_are_unfilled() {
    let mut texts = ok_texts();
    texts.themes = "\
[[theme]]
name = \"bare\"
shade_range = [8, -4]
reviewed = true
"
    .to_string();
    let err = load_texts(&texts, &LoadOptions::strict()).expect_err("missing tiles");
    let text = shown(&err);
    for field in [
        "wall_tiles",
        "floor_tiles",
        "ceiling_tiles",
        "door_tile",
        "shade_range",
    ] {
        assert!(text.contains(field), "missing `{field}` in {text}");
    }
    assert!(text.contains("themes.toml"), "{text}");
    assert!(text.contains("ordered"), "{text}");

    let draft = load_texts(&texts, &LoadOptions::draft()).expect_err("shade is always an error");
    let draft_text = shown(&draft);
    assert!(draft_text.contains("shade_range"), "{draft_text}");
    assert!(
        draft_text.contains("warning:"),
        "missing tiles are warnings in draft mode: {draft_text}"
    );
}

#[test]
fn unknown_field_names_the_file_and_the_field() {
    let mut texts = ok_texts();
    texts.enemies = "\
[[enemy]]
name = \"LIZTROOP\"
tier = 1
min_difficulty = 1
weight = 1
clearance = 0
room_types = [\"empty\"]
not_a_field = 1
"
    .to_string();
    let err = load_texts(&texts, &LoadOptions::strict()).expect_err("unknown field");
    let text = shown(&err);
    assert!(text.contains("enemies.toml"), "{text}");
    assert!(text.contains("not_a_field"), "{text}");
    assert!(
        err.problems().iter().any(|problem| problem.line.is_some()),
        "unknown-field error should include a line: {text}"
    );
}

#[test]
fn unknown_name_names_the_file_and_the_entry() {
    let mut texts = ok_texts();
    texts.enemies = format!(
        "{}{}",
        enemy("NOT_A_SPRITE", 1, "reviewed = true\n"),
        enemies_ok()
    );
    let err = load_texts(&texts, &LoadOptions::strict()).expect_err("unknown name");
    assert_names_file_and_field(&err, "enemies.toml", "name");
    let text = shown(&err);
    assert!(text.contains("NOT_A_SPRITE"), "{text}");
    assert!(
        err.problems()
            .iter()
            .any(|problem| problem.field.as_deref() == Some("name") && problem.line.is_some()),
        "{text}"
    );
}

#[test]
fn a_missing_name_table_is_a_hard_error() {
    let texts = ok_texts();
    let files = CatalogFiles {
        themes: OptionalFile::present("themes.toml", &texts.themes),
        enemies: OptionalFile::present("enemies.toml", &texts.enemies),
        pickups: OptionalFile::present("pickups.toml", &texts.pickups),
        decor: OptionalFile::present("decor.toml", &texts.decor),
        rooms: OptionalFile::absent("rooms.toml"),
        names: NameTableSource::None,
    };
    let err = load(&files, &LoadOptions::strict()).expect_err("no name table");
    let text = shown(&err);
    assert!(text.contains("cannot be resolved"), "{text}");
    assert!(text.contains("enemies.toml"), "{text}");
    assert!(text.contains("LIZTROOP"), "{text}");
}

#[test]
fn several_bad_fields_and_files_are_reported_together() {
    let mut texts = ok_texts();
    texts.enemies = format!(
        "\
[[enemy]]
name = \"LIZTROOP\"
tier = 9
min_difficulty = 0
weight = 0
clearance = -3
room_types = [\"nope\"]
reviewed = true

{}",
        enemies_ok()
    );
    texts.themes = "\
[[theme]]
name = \"fixture\"
wall_tiles = [{ picnum = 99999, note = \"too big\" }]
floor_tiles = [{ picnum = 626, note = \"BRICK\" }]
ceiling_tiles = [{ picnum = 626, note = \"BRICK\" }]
door_tile = { picnum = 626, note = \"BRICK\" }
shade_range = [0, 200]
reviewed = true
"
    .to_string();
    let err = load_texts(&texts, &LoadOptions::strict()).expect_err("many problems");
    let text = shown(&err);
    for needle in [
        "enemies.toml",
        "themes.toml",
        "tier",
        "min_difficulty",
        "weight",
        "clearance",
        "room_types",
        "picnum",
        "shade_range",
        "weight",
    ] {
        assert!(text.contains(needle), "missing `{needle}` in {text}");
    }
    assert!(
        err.problems().len() >= 6,
        "expected several problems, got {}: {text}",
        err.problems().len()
    );
    assert!(
        err.problems().iter().any(|problem| {
            problem.path.contains("enemies.toml")
                && problem.field.as_deref() == Some("weight")
                && problem.line == Some(5)
        }),
        "weight should be on line 5: {text}"
    );
}

#[test]
fn shareware_filter_fails_when_the_strict_set_is_empty() {
    let mut options = LoadOptions::strict();
    options.shareware_only = true;
    let err = load_texts(&ok_texts(), &options).expect_err("nothing is shareware = true");
    let text = shown(&err);
    assert!(text.contains("after --shareware"), "{text}");
    assert!(text.contains("tier 1"), "{text}");
    assert!(text.contains("ammo"), "{text}");
    assert!(text.contains("themes.toml"), "{text}");
}

#[test]
fn shareware_true_subset_passes_strict_rules() {
    let mut texts = ok_texts();
    texts.themes = themes("reviewed = true\nshareware = true\n");
    texts.enemies = format!(
        "{}{}{}",
        enemy("LIZTROOP", 1, "reviewed = true\nshareware = true\n"),
        enemy("PIGCOP", 2, "reviewed = true\nshareware = true\n"),
        enemy("LIZMAN", 3, "reviewed = true\nshareware = true\n"),
    );
    texts.pickups = format!(
        "{}{}{}{}{}{}",
        pickup("SHOTGUNAMMO", "ammo", "shareware = true\n"),
        pickup("SHOTGUNSPRITE", "weapon", "shareware = true\n"),
        pickup("COLA", "health", "shareware = true\n"),
        pickup("SHIELD", "armor", "shareware = true\n"),
        pickup(
            "ACCESSCARD",
            "key",
            "key_color = \"blue\"\nshareware = true\n"
        ),
        pickup("STEROIDS", "powerup", "shareware = true\n"),
    );
    texts.decor = "\
[[decor]]
name = \"TREE1\"
group = \"fixture\"
placement = \"scatter\"
weight = 1
clearance = 256
blocking = true
reviewed = true
shareware = false
"
    .to_string();
    let mut options = LoadOptions::strict();
    options.shareware_only = true;
    let catalog = load_texts(&texts, &options).expect("shareware subset");
    assert!(
        catalog.decor.is_empty(),
        "shareware = false decor is dropped"
    );
    assert_eq!(catalog.enemies.len(), 3);
    assert!(catalog
        .themes
        .iter()
        .all(|theme| theme.shareware == Shareware::Yes));
}

#[test]
fn unreviewed_entries_warn_unless_strict_catalog_is_set() {
    let mut texts = ok_texts();
    texts.enemies = format!(
        "{}{}{}",
        enemy("LIZTROOP", 1, ""),
        enemy("PIGCOP", 2, "reviewed = true\n"),
        enemy("LIZMAN", 3, "reviewed = true\n"),
    );
    let catalog = load_texts(&texts, &LoadOptions::strict()).expect("warning is not a failure");
    let warnings = catalog
        .warnings
        .iter()
        .map(|problem| problem.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(warnings.contains("reviewed"), "{warnings}");
    assert!(warnings.contains("enemies.toml"), "{warnings}");
    assert!(warnings.contains("--strict-catalog"), "{warnings}");

    let mut options = LoadOptions::strict();
    options.require_reviewed = true;
    let err = load_texts(&texts, &options).expect_err("strict-catalog");
    assert_names_file_and_field(&err, "enemies.toml", "reviewed");
    assert!(shown(&err).contains("LIZTROOP"), "{}", shown(&err));
}

#[test]
fn theme_flag_selects_or_rejects() {
    let texts = ok_texts();
    let mut options = LoadOptions::strict();
    options.theme = Some("fixture");
    let catalog = load_texts(&texts, &options).expect("known theme");
    assert_eq!(catalog.selected_theme.as_deref(), Some("fixture"));
    assert_eq!(catalog.effective_theme().unwrap().name, "fixture");

    options.theme = Some("dungeon");
    let err = load_texts(&texts, &options).expect_err("unknown theme");
    let text = shown(&err);
    assert!(text.contains("unknown theme `dungeon`"), "{text}");
    assert!(text.contains("fixture"), "{text}");
    assert!(text.contains("themes.toml"), "{text}");
}

#[test]
fn key_color_is_required_only_on_keys() {
    let mut texts = ok_texts();
    texts.pickups = format!(
        "{}{}",
        pickup("COLA", "health", "key_color = \"red\"\n"),
        pickups_ok()
    );
    let err = load_texts(&texts, &LoadOptions::strict()).expect_err("color on health");
    assert_names_file_and_field(&err, "pickups.toml", "key_color");

    texts.pickups = format!("{}{}", pickup("ACCESSCARD", "key", ""), pickups_ok());
    let err = load_texts(&texts, &LoadOptions::strict()).expect_err("key without color");
    let text = shown(&err);
    assert!(text.contains("key_color"), "{text}");
    assert!(text.contains("pickups.toml"), "{text}");
}

#[test]
fn rooms_file_overrides_one_type_and_keeps_the_rest() {
    let mut texts = ok_texts();
    texts.rooms = Some(
        "\
[[room_type]]
name = \"treasure\"
enemy_budget = [2, 4]
pickup_budget = [0, 1]
decor_budget = [1, 1]
preferred_kinds = [\"key\"]
"
        .to_string(),
    );
    let catalog = load_texts(&texts, &LoadOptions::strict()).expect("rooms");
    let treasure = catalog
        .rooms
        .iter()
        .find(|room| room.room_type == RoomType::Treasure)
        .unwrap();
    assert_eq!(treasure.enemy_budget, (2, 4));
    assert_eq!(treasure.preferred_kinds, vec![PickupKind::Key]);
    let start = catalog
        .rooms
        .iter()
        .find(|room| room.room_type == RoomType::Start)
        .unwrap();
    assert_eq!(start.enemy_budget, (0, 0));
}

#[test]
fn rooms_file_reports_an_unknown_type_and_a_bad_budget() {
    let mut texts = ok_texts();
    texts.rooms = Some(
        "\
[[room_type]]
name = \"lobby\"
enemy_budget = [3, 1]
pickup_budget = [0, 0]
decor_budget = [-1, 2]
"
        .to_string(),
    );
    let err = load_texts(&texts, &LoadOptions::strict()).expect_err("bad rooms");
    let text = shown(&err);
    assert!(text.contains("rooms.toml"), "{text}");
    assert!(text.contains("lobby"), "{text}");
    assert!(text.contains("enemy_budget"), "{text}");
    assert!(text.contains("decor_budget"), "{text}");
}

#[test]
fn names_h_accepts_the_pinned_line_shape() {
    let text = "\
/*
header
*/
// a comment
#define BRICK 626
#define NUKEBUTTON 142 // trailing note
#define TILEZERO 0
";
    let table = parse_names_h(&CatalogText {
        path: "names.h",
        text,
    })
    .expect("names.h");
    assert_eq!(table.get("BRICK").unwrap().picnum.get(), 626);
    assert_eq!(table.get("BRICK").unwrap().line, 5);
    assert_eq!(table.get("NUKEBUTTON").unwrap().picnum.get(), 142);
    assert_eq!(table.get("TILEZERO").unwrap().picnum.get(), 0);
    assert_eq!(
        table.get("BRICK").unwrap().source.as_deref(),
        Some("names.h:5")
    );
}

#[test]
fn names_h_rejects_non_decimal_and_duplicates() {
    let err = parse_names_h(&CatalogText {
        path: "names.h",
        text: "#define FOO 0x10\n",
    })
    .expect_err("hex");
    let text = shown(&err);
    assert!(text.contains("names.h:1"), "{text}");
    assert!(text.contains("decimal"), "{text}");

    let err = parse_names_h(&CatalogText {
        path: "names.h",
        text: "#define HUGE 99999\n",
    })
    .expect_err("range");
    let text = shown(&err);
    assert!(text.contains("MAXTILES"), "{text}");
    assert!(text.contains("names.h"), "{text}");

    let err = parse_names_h(&CatalogText {
        path: "names.h",
        text: "#define FOO 1\n#define FOO 2\n",
    })
    .expect_err("duplicate");
    assert!(shown(&err).contains("twice"), "{}", shown(&err));

    let err = parse_names_h(&CatalogText {
        path: "names.h",
        text: "#include <names.h>\n",
    })
    .expect_err("directive");
    assert!(shown(&err).contains("names.h:1"), "{}", shown(&err));
}

#[test]
fn resolved_toml_is_an_alternate_name_table() {
    let mut texts = ok_texts();
    texts.resolved = true;
    texts.names = "\
[[name]]
name = \"LIZTROOP\"
picnum = 1680
source = \"names.h:428\"

[[name]]
name = \"PIGCOP\"
picnum = 2000

[[name]]
name = \"LIZMAN\"
picnum = 2120

[[name]]
name = \"SHOTGUNAMMO\"
picnum = 49

[[name]]
name = \"SHOTGUNSPRITE\"
picnum = 28

[[name]]
name = \"COLA\"
picnum = 51

[[name]]
name = \"SHIELD\"
picnum = 54

[[name]]
name = \"ACCESSCARD\"
picnum = 60

[[name]]
name = \"STEROIDS\"
picnum = 55

[[name]]
name = \"TREE1\"
picnum = 908
"
    .to_string();
    let catalog = load_texts(&texts, &LoadOptions::strict()).expect("resolved table");
    assert_eq!(catalog.enemies[0].picnum.get(), 1680);
}

#[test]
fn names_h_with_resolved_fills_missing_names_and_names_h_wins_conflicts() {
    let texts = ok_texts();
    let names_h_text = names_h()
        .replace("#define PIGCOP 2000\n", "")
        .replace("#define LIZMAN 2120\n", "");
    let resolved_text = "\
[[name]]
name = \"LIZTROOP\"
picnum = 9999

[[name]]
name = \"PIGCOP\"
picnum = 2000

[[name]]
name = \"LIZMAN\"
picnum = 2120
";
    let files = CatalogFiles {
        themes: OptionalFile::present("themes.toml", &texts.themes),
        enemies: OptionalFile::present("enemies.toml", &texts.enemies),
        pickups: OptionalFile::present("pickups.toml", &texts.pickups),
        decor: OptionalFile::present("decor.toml", &texts.decor),
        rooms: OptionalFile::absent("rooms.toml"),
        names: NameTableSource::NamesHWithResolved {
            names_h: CatalogText {
                path: "names.h",
                text: &names_h_text,
            },
            resolved: CatalogText {
                path: "names.resolved.toml",
                text: resolved_text,
            },
        },
    };
    let catalog = load(&files, &LoadOptions::strict()).expect("combined name tables");
    let picnum_of = |name: &str| {
        catalog
            .enemies
            .iter()
            .find(|enemy| enemy.name == name)
            .map(|enemy| enemy.picnum.get())
    };
    assert_eq!(picnum_of("LIZTROOP"), Some(1680), "names.h wins a conflict");
    assert_eq!(picnum_of("PIGCOP"), Some(2000), "resolved fills a gap");
    assert_eq!(picnum_of("LIZMAN"), Some(2120), "resolved fills a gap");
}

#[test]
fn pinned_names_h_parses_when_the_checkout_is_present() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendor-ref/eduke32/source/duke3d/src/names.h");
    if !path.is_file() {
        eprintln!("skipped: {} is absent", path.display());
        return;
    }
    let text = std::fs::read_to_string(&path).unwrap_or_else(|err| {
        panic!("could not read {}: {err}", path.display());
    });
    let table = parse_names_h(&CatalogText {
        path: "names.h",
        text: &text,
    })
    .unwrap_or_else(|err| panic!("pinned names.h failed to parse: {err}"));
    assert_eq!(table.get("BRICK").unwrap().picnum.get(), 626);
    assert_eq!(table.get("NUKEBUTTON").unwrap().picnum.get(), 142);
    assert_eq!(table.get("LIZTROOP").unwrap().picnum.get(), 1680);
    assert_eq!(table.get("TREE1").unwrap().picnum.get(), 908);
    assert!(table.len() > 100);
}

#[test]
fn shipped_catalog_loads_strict_and_warns_that_it_is_unreviewed() {
    // Embedded at compile time. The library still does not open the directory.
    let themes = include_str!("../../../../catalogs/themes.toml");
    let enemies = include_str!("../../../../catalogs/enemies.toml");
    let pickups = include_str!("../../../../catalogs/pickups.toml");
    let decor = include_str!("../../../../catalogs/decor.toml");
    let names = include_str!("../../../../catalogs/names.resolved.toml");
    let files = CatalogFiles {
        themes: OptionalFile::present("catalogs/themes.toml", themes),
        enemies: OptionalFile::present("catalogs/enemies.toml", enemies),
        pickups: OptionalFile::present("catalogs/pickups.toml", pickups),
        decor: OptionalFile::present("catalogs/decor.toml", decor),
        rooms: OptionalFile::absent("catalogs/rooms.toml"),
        names: NameTableSource::Resolved(CatalogText {
            path: "catalogs/names.resolved.toml",
            text: names,
        }),
    };
    let catalog = load(&files, &LoadOptions::strict()).expect("shipped catalog");
    assert_eq!(catalog.themes.len(), 1);
    assert_eq!(catalog.themes[0].name, "fixture");
    assert_eq!(catalog.themes[0].wall_tiles[0].picnum.get(), 626);
    assert_eq!(catalog.enemies.len(), 3);
    assert_eq!(catalog.pickups.len(), 6);
    assert_eq!(catalog.decor.len(), 1);
    assert_eq!(catalog.decor[0].picnum.get(), 908);
    assert!(catalog.decor[0].blocking);
    let warnings = catalog
        .warnings
        .iter()
        .map(|problem| problem.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(warnings.contains("reviewed"), "{warnings}");

    let mut options = LoadOptions::strict();
    options.shareware_only = true;
    let err = load(&files, &options).expect_err("shareware is unknown");
    assert!(shown(&err).contains("after --shareware"), "{}", shown(&err));
}

#[test]
fn missing_decor_tile_height_warns_and_uses_the_512px_fallback() {
    let mut texts = ok_texts();
    texts.decor = "\
[[decor]]
name = \"TREE1\"
group = \"fixture\"
placement = \"scatter\"
weight = 1
clearance = 256
blocking = true
reviewed = true
"
    .to_string();
    let catalog = load_texts(&texts, &LoadOptions::strict()).expect("missing tile_height warns");
    let decor = &catalog.decor[0];
    assert_eq!(decor.tile_height, None);
    assert_eq!(decor.effective_tile_height(), DEFAULT_DECOR_TILE_HEIGHT);
    assert_eq!(decor.effective_tile_height(), 512);
    let warnings = catalog
        .warnings
        .iter()
        .map(|problem| problem.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(warnings.contains("tile_height"), "{warnings}");
    assert!(warnings.contains("TREE1"), "{warnings}");
    assert!(warnings.contains("512"), "{warnings}");
}

#[test]
fn invalid_decor_tile_height_is_rejected() {
    let mut texts = ok_texts();
    for bad in ["0", "-3", "40000"] {
        texts.decor = format!(
            "\
[[decor]]
name = \"TREE1\"
group = \"fixture\"
placement = \"scatter\"
weight = 1
clearance = 256
blocking = true
tile_height = {bad}
reviewed = true
"
        );
        let err = load_texts(&texts, &LoadOptions::strict()).expect_err("bad tile_height");
        assert_names_file_and_field(&err, "decor.toml", "tile_height");
    }
}

#[test]
fn explicit_decor_tile_height_is_kept() {
    let mut texts = ok_texts();
    texts.decor = "\
[[decor]]
name = \"TREE1\"
group = \"fixture\"
placement = \"scatter\"
weight = 1
clearance = 256
blocking = true
tile_height = 132
reviewed = true
"
    .to_string();
    let catalog = load_texts(&texts, &LoadOptions::strict()).expect("explicit height");
    assert_eq!(catalog.decor[0].tile_height, Some(132));
    assert_eq!(catalog.decor[0].effective_tile_height(), 132);
    assert!(
        !catalog
            .warnings
            .iter()
            .any(|warning| warning.field.as_deref() == Some("tile_height")),
        "explicit tile_height should not warn"
    );
}

proptest::proptest! {
    #[test]
    fn corrupt_enemies_file_does_not_panic(text in "\\PC{0,40}") {
        let mut texts = ok_texts();
        texts.enemies = text;
        let result = load_texts(&texts, &LoadOptions::strict());
        if let Err(err) = result {
            let shown = err.to_string();
            proptest::prop_assert!(
                shown.contains("enemies.toml"),
                "error should name the file: {shown}"
            );
        }
    }
}
