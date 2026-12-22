//! Milestone 7: shipped catalog population validates across seeds and difficulties.
//!
//! The catalog text is compiled into the test from the repo's data files; the
//! library itself still does no filesystem I/O.

use mapgen::catalog::{
    self, CatalogFiles, CatalogMode, CatalogText, LoadOptions, NameTableSource, OptionalFile,
};
use mapgen::{generate, generate_with_catalog, validate, GenerateParams};

fn shipped_catalog() -> mapgen::catalog::Catalog {
    let themes = include_str!("../../../catalogs/themes.toml");
    let enemies = include_str!("../../../catalogs/enemies.toml");
    let pickups = include_str!("../../../catalogs/pickups.toml");
    let decor = include_str!("../../../catalogs/decor.toml");
    let names = include_str!("../../../catalogs/names.resolved.toml");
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
    let options = LoadOptions {
        mode: CatalogMode::Strict,
        shareware_only: false,
        theme: None,
        require_reviewed: false,
    };
    catalog::load(&files, &options).expect("shipped catalog is strict-valid")
}

fn params(seed: u64, difficulty: u8) -> GenerateParams {
    GenerateParams::try_new_with_population(seed, 8, 0, 6, 10, difficulty, None, None, None)
        .expect("valid params")
}

#[test]
fn many_seeds_and_difficulties_with_the_shipped_catalog_validate() {
    let catalog = shipped_catalog();
    for seed in 0..12u64 {
        for difficulty in 1..=5u8 {
            let params = params(seed, difficulty);
            let map = generate_with_catalog(&params, &catalog)
                .unwrap_or_else(|err| panic!("seed {seed} difficulty {difficulty}: {err}"));
            validate(&map).unwrap_or_else(|err| {
                panic!("seed {seed} difficulty {difficulty} failed validation: {err}")
            });
            assert!(map.sprites.len() > 1, "catalog population placed sprites");
            let again = generate_with_catalog(&params, &catalog).expect("repeat generation");
            assert_eq!(
                map.write_bytes().expect("serialize"),
                again.write_bytes().expect("serialize"),
                "same seed, params and catalog must be byte-identical"
            );
        }
    }
}

#[test]
fn different_seeds_and_difficulties_change_populated_output() {
    let catalog = shipped_catalog();
    let a = generate_with_catalog(&params(1, 3), &catalog).unwrap();
    let b = generate_with_catalog(&params(2, 3), &catalog).unwrap();
    assert_ne!(
        a.write_bytes().unwrap(),
        b.write_bytes().unwrap(),
        "a different seed changes populated output"
    );
    let easy = generate_with_catalog(&params(1, 1), &catalog).unwrap();
    let hard = generate_with_catalog(&params(1, 5), &catalog).unwrap();
    assert_ne!(easy.write_bytes().unwrap(), hard.write_bytes().unwrap());
}

#[test]
fn theme_application_is_deterministic_and_applies_tiles_shade_and_visibility() {
    use mapgen::catalog::{DoorTile, SurfaceTile};
    use mapgen::units::PicNum;

    let mut catalog = shipped_catalog();
    let theme = &mut catalog.themes[0];
    theme.wall_tiles = vec![
        SurfaceTile {
            picnum: PicNum::new(626),
            note: "wall a".to_string(),
            weight: 1.0,
        },
        SurfaceTile {
            picnum: PicNum::new(627),
            note: "wall b".to_string(),
            weight: 1.0,
        },
    ];
    theme.floor_tiles = vec![
        SurfaceTile {
            picnum: PicNum::new(628),
            note: "floor a".to_string(),
            weight: 1.0,
        },
        SurfaceTile {
            picnum: PicNum::new(629),
            note: "floor b".to_string(),
            weight: 1.0,
        },
    ];
    theme.ceiling_tiles = vec![
        SurfaceTile {
            picnum: PicNum::new(630),
            note: "ceil a".to_string(),
            weight: 1.0,
        },
        SurfaceTile {
            picnum: PicNum::new(631),
            note: "ceil b".to_string(),
            weight: 1.0,
        },
    ];
    theme.door_tile = Some(DoorTile {
        picnum: PicNum::new(632),
        note: "door".to_string(),
    });
    theme.shade_range = (-6, 10);

    let params = params(3, 3);
    let first = generate_with_catalog(&params, &catalog).unwrap();
    let second = generate_with_catalog(&params, &catalog).unwrap();
    assert_eq!(first.write_bytes().unwrap(), second.write_bytes().unwrap());

    let allowed_walls: std::collections::BTreeSet<i16> = [626, 627, 632].into_iter().collect();
    let allowed_floors: std::collections::BTreeSet<i16> = [628, 629].into_iter().collect();
    let allowed_ceilings: std::collections::BTreeSet<i16> = [630, 631].into_iter().collect();
    let mut shades = std::collections::BTreeSet::new();
    for sector in &first.sectors {
        assert!(allowed_floors.contains(&sector.floor_picnum.get()));
        assert!(allowed_ceilings.contains(&sector.ceiling_picnum.get()));
        assert!(sector.floor_shade >= -6 && sector.floor_shade <= 10);
        assert_eq!(sector.floor_shade, sector.ceiling_shade);
        assert!(sector.visibility <= 16);
        shades.insert(sector.floor_shade);
    }
    for wall in &first.walls {
        assert!(allowed_walls.contains(&wall.picnum.get()));
    }
    assert!(shades.len() > 1, "shade_range should vary per sector");
    assert_eq!(catalog.effective_theme().unwrap().name, "fixture");
}

#[test]
fn catalog_population_does_not_change_the_no_catalog_path() {
    let catalog = shipped_catalog();
    let plain = generate(&params(1, 3)).unwrap();
    assert_eq!(plain.sprites.len(), 1, "no catalog means only the exit");
    let populated = generate_with_catalog(&params(1, 3), &catalog).unwrap();
    assert!(populated.sprites.len() > 1);
    // Geometry is untouched by population: same sector and wall arrays.
    assert_eq!(plain.sectors, populated.sectors);
    assert_eq!(plain.walls, populated.walls);
}
