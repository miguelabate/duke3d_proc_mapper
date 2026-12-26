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

    // Door faces/jambs use the theme's distinct door tile (632 here);
    // ordinary walls use one of the theme wall tiles.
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
    let door_sectors: Vec<usize> = first
        .sectors
        .iter()
        .enumerate()
        .filter(|(_, sector)| (sector.lotag & 0xff) == 20)
        .map(|(index, _)| index)
        .collect();
    assert!(!door_sectors.is_empty(), "generated maps have doors");
    let mut door_face_walls = 0usize;
    for (sector_index, sector) in first.sectors.iter().enumerate() {
        let start = sector.wallptr as usize;
        let end = start + sector.wallnum as usize;
        for wall in &first.walls[start..end] {
            let touches_door = door_sectors.contains(&sector_index)
                || (wall.nextsector >= 0 && door_sectors.contains(&(wall.nextsector as usize)));
            if touches_door {
                assert_eq!(
                    wall.picnum.get(),
                    632,
                    "door faces and jambs must use the theme door_tile"
                );
                door_face_walls += 1;
            } else {
                assert!(
                    allowed_walls.contains(&wall.picnum.get()) && wall.picnum.get() != 632,
                    "non-door wall used unexpected picnum {}",
                    wall.picnum.get()
                );
            }
        }
    }
    assert!(
        door_face_walls >= 4,
        "both sides of each door use door_tile"
    );
    assert!(shades.len() > 1, "shade_range should vary per sector");
    assert_eq!(catalog.effective_theme().unwrap().name, "fixture");
}

#[test]
fn keys_locks_secrets_and_theme_validate_across_seeds_and_difficulties() {
    let catalog = shipped_catalog();
    for seed in 0..12u64 {
        for difficulty in 1..=5u8 {
            let params = GenerateParams::try_new_with_population(
                seed, 8, 0, 6, 10, difficulty, None, None, None,
            )
            .unwrap()
            .with_features(true, 1);
            let map = generate_with_catalog(&params, &catalog)
                .unwrap_or_else(|err| panic!("seed {seed} difficulty {difficulty}: {err}"));
            validate(&map).unwrap_or_else(|err| {
                panic!("seed {seed} difficulty {difficulty} failed validation: {err}")
            });
            assert!(
                map.sprites
                    .iter()
                    .any(|sprite| sprite.picnum.get() == 60 && sprite.pal == 0),
                "blue ACCESSCARD key is placed"
            );
            assert!(
                map.sprites.iter().any(|sprite| sprite.picnum.get() == 4),
                "locked door has an ACTIVATORLOCKED companion"
            );
            assert!(
                map.sprites.iter().any(|sprite| sprite.picnum.get() == 130
                    && sprite.pal == 0
                    && sprite.lotag != 0),
                "locked door has an ACCESSSWITCH sprite (130) with blue pal"
            );
            assert_eq!(
                map.sectors
                    .iter()
                    .filter(|sector| sector.lotag == 32767)
                    .count(),
                1,
                "one secret room sector lotag 32767"
            );
            assert!(
                map.sectors.iter().any(|sector| (sector.lotag & 0xff) == 20),
                "door sectors exist"
            );
            let again = generate_with_catalog(&params, &catalog).expect("repeat");
            assert_eq!(
                map.write_bytes().unwrap(),
                again.write_bytes().unwrap(),
                "same seed/params/catalog must be byte-identical"
            );
        }
    }
}

#[test]
fn multiple_key_colors_place_matching_keys_and_locked_switch_palettes() {
    use mapgen::catalog::KeyColor;

    let mut catalog = shipped_catalog();
    let blue = catalog
        .pickups
        .iter()
        .find(|pickup| pickup.kind == mapgen::catalog::PickupKind::Key)
        .expect("shipped blue key")
        .clone();
    for color in [KeyColor::Red, KeyColor::Yellow] {
        let mut key = blue.clone();
        key.key_color = Some(color);
        catalog.pickups.push(key);
    }
    let params = GenerateParams::try_new_with_population(1, 10, 0, 6, 10, 3, None, None, None)
        .unwrap()
        .with_features(true, 0);
    let map = generate_with_catalog(&params, &catalog).expect("three-color key layout");
    mapgen::validate(&map).expect("three-color keys validate");
    let key_pals: std::collections::BTreeSet<u8> = map
        .sprites
        .iter()
        .filter(|sprite| sprite.picnum.get() == 60)
        .map(|sprite| sprite.pal)
        .collect();
    assert_eq!(key_pals, [0, 21, 23].into_iter().collect());
    let switch_pals: std::collections::BTreeSet<u8> = map
        .sprites
        .iter()
        .filter(|sprite| sprite.picnum.get() == 130)
        .map(|sprite| sprite.pal)
        .collect();
    assert_eq!(switch_pals, [0, 21, 23].into_iter().collect());
    assert_eq!(
        map.sprites
            .iter()
            .filter(|sprite| sprite.picnum.get() == 4)
            .count(),
        3,
        "one locked-door activator per key color"
    );
}

/// Every ST_20 door is `DOOR_DEPTH_UNITS` deep along the passage and still 2
/// tiles wide across it, whichever axis it is oriented on.
fn assert_thin_doors(map: &mapgen::Map, context: &str) -> usize {
    let door_width = 2 * mapgen::units::TILE_XY;
    let mut door_count = 0usize;
    for (index, sector) in map.sectors.iter().enumerate() {
        if (sector.lotag & 0xff) != 20 {
            continue;
        }
        door_count += 1;
        let start = sector.wallptr as usize;
        let end = start + sector.wallnum as usize;
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for wall in &map.walls[start..end] {
            min_x = min_x.min(wall.x.get());
            min_y = min_y.min(wall.y.get());
            max_x = max_x.max(wall.x.get());
            max_y = max_y.max(wall.y.get());
        }
        let w = max_x - min_x;
        let h = max_y - min_y;
        let depth = mapgen::layout::DOOR_DEPTH_UNITS;
        assert!(
            (w == depth && h == door_width) || (h == depth && w == door_width),
            "{context}: door sector {index} extent {w}x{h} is not {depth} deep x {door_width} wide"
        );
        assert_eq!(sector.ceiling_z, sector.floor_z, "{context}: closed ST_20");
    }
    assert!(door_count > 0, "{context}: map should contain doors");
    door_count
}

#[test]
fn door_depth_and_population_are_correct_with_catalog_keys_and_secrets() {
    let catalog = shipped_catalog();
    for seed in [0u64, 1, 2, 7, 42] {
        for (difficulty, keys, secrets) in [(1u8, false, 0u32), (3, true, 0), (5, true, 2)] {
            let params = GenerateParams::try_new_with_population(
                seed, 10, 2, 6, 10, difficulty, None, None, None,
            )
            .unwrap()
            .with_features(keys, secrets);
            let map = generate_with_catalog(&params, &catalog).unwrap_or_else(|err| {
                panic!("seed {seed} d{difficulty} keys {keys} secrets {secrets}: {err}")
            });
            validate(&map).expect("thin-door populated map validates");
            let context = format!("seed {seed} d{difficulty} keys {keys} secrets {secrets}");
            assert_thin_doors(&map, &context);

            let door_sectors: std::collections::BTreeSet<usize> = map
                .sectors
                .iter()
                .enumerate()
                .filter(|(_, sector)| (sector.lotag & 0xff) == 20)
                .map(|(index, _)| index)
                .collect();
            for (sprite_index, sprite) in map.sprites.iter().enumerate() {
                if door_sectors.contains(&(sprite.sectnum as usize)) {
                    assert_eq!(
                        sprite.picnum.get(),
                        mapgen::fixture::ACTIVATORLOCKED.get(),
                        "{context}: population sprite {sprite_index} (picnum {}) landed in a door sector",
                        sprite.picnum.get()
                    );
                }
            }
            if keys {
                // The lock companion must stay inside its thin door sector
                // while the approach switch stays outside it.
                assert!(map.sprites.iter().any(|sprite| {
                    sprite.picnum.get() == mapgen::fixture::ACTIVATORLOCKED.get()
                        && door_sectors.contains(&(sprite.sectnum as usize))
                }));
                assert!(map.sprites.iter().any(|sprite| {
                    sprite.picnum.get() == mapgen::fixture::ACCESSSWITCH.get()
                        && !door_sectors.contains(&(sprite.sectnum as usize))
                }));
            }
        }
    }
}

#[test]
fn too_many_secret_rooms_is_a_clean_error() {
    let catalog = shipped_catalog();
    let params = GenerateParams::try_new_with_population(1, 4, 0, 6, 10, 3, None, None, None)
        .unwrap()
        .with_features(false, 3);
    let err = generate_with_catalog(&params, &catalog).expect_err("only two interiors");
    assert!(matches!(
        err,
        mapgen::GenerateError::TooManySecrets {
            requested: 3,
            available: 2
        }
    ));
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

/// Regression for the M8 playtest: TREE1 clipped through ceilings because the
/// catalog had no `tile_height` and the 64 px fallback approved it in short
/// rooms/corridors. TREE1's real ART size is 118x127 (`TILES000.ART`, local
/// DUKE3D.GRP, recorded in docs/verify.md) with `picanm.yofs = 1`; at the
/// editor yrepeat 64 its rendered top is `z - (127 + 1) * 64 * 4` stored
/// units (`spriteheightofsptr` + `setup_globals_sprite1`).
#[test]
fn placed_decor_never_pokes_above_its_sector_ceiling_with_the_shipped_catalog() {
    const TREE1: i16 = 908;
    const TREE1_HEIGHT_PX: i64 = 127;
    const TREE1_YOFS: i64 = 1;

    let catalog = shipped_catalog();
    let decor_picnums: std::collections::BTreeSet<i16> = catalog
        .decor
        .iter()
        .map(|decor| decor.picnum.get())
        .collect();
    let mut placed_decor = 0usize;
    for seed in 0..6u64 {
        for difficulty in 1..=5u8 {
            let params = GenerateParams::try_new_with_population(
                seed, 10, 2, 6, 10, difficulty, None, None, None,
            )
            .expect("valid params")
            .with_features(true, 1);
            let map = generate_with_catalog(&params, &catalog)
                .unwrap_or_else(|err| panic!("seed {seed} d{difficulty}: {err}"));
            for sprite in &map.sprites {
                if !decor_picnums.contains(&sprite.picnum.get()) {
                    continue;
                }
                assert_eq!(
                    sprite.picnum.get(),
                    TREE1,
                    "shipped catalog only has TREE1 decor"
                );
                assert_eq!(sprite.cstat & 128, 0, "decor is floor-anchored");
                let rendered = (TREE1_HEIGHT_PX + TREE1_YOFS) * i64::from(sprite.yrepeat) * 4;
                let top = i64::from(sprite.z.get()) - rendered;
                let sector = &map.sectors[sprite.sectnum as usize];
                assert!(
                    top >= i64::from(sector.ceiling_z.get()),
                    "seed {seed} d{difficulty}: decor top {top} pokes above ceiling {} in sector {}",
                    sector.ceiling_z.get(),
                    sprite.sectnum
                );
                placed_decor += 1;
            }
        }
    }
    assert!(
        placed_decor > 0,
        "the regression must actually exercise decor"
    );
}

#[test]
fn missing_decor_tile_height_uses_the_safe_fallback_and_never_clips() {
    let mut catalog = shipped_catalog();
    catalog.decor[0].tile_height = None;
    assert_eq!(
        catalog.decor[0].effective_tile_height(),
        mapgen::catalog::DEFAULT_DECOR_TILE_HEIGHT
    );
    let params = GenerateParams::try_new_with_population(1, 10, 2, 6, 10, 3, None, None, Some(1.0))
        .unwrap()
        .with_features(true, 1);
    let map = generate_with_catalog(&params, &catalog).expect("unknown decor is skipped");
    assert!(
        map.sprites.iter().all(|sprite| sprite.picnum.get() != 908),
        "unknown-height TREE1 must not be placed while the fallback cannot fit"
    );
    validate(&map).expect("map still validates");
}

fn assert_door_tile_distinct(map: &mapgen::Map, expected_door: i16, expected_wall: i16) {
    let door_sectors: std::collections::BTreeSet<usize> = map
        .sectors
        .iter()
        .enumerate()
        .filter(|(_, sector)| (sector.lotag & 0xff) == 20)
        .map(|(index, _)| index)
        .collect();
    assert!(!door_sectors.is_empty(), "map has doors");
    assert_ne!(
        expected_door, expected_wall,
        "door tile must differ from wall tile"
    );
    let mut door_walls = 0usize;
    for (sector_index, sector) in map.sectors.iter().enumerate() {
        let start = sector.wallptr as usize;
        let end = start + sector.wallnum as usize;
        for wall in &map.walls[start..end] {
            let touches_door = door_sectors.contains(&sector_index)
                || (wall.nextsector >= 0 && door_sectors.contains(&(wall.nextsector as usize)));
            if touches_door {
                assert_eq!(wall.picnum.get(), expected_door);
                door_walls += 1;
            } else {
                assert_eq!(
                    wall.picnum.get(),
                    expected_wall,
                    "ordinary walls keep the wall tile"
                );
            }
        }
    }
    assert!(door_walls >= 4);
}

#[test]
fn doors_use_the_stock_door_tile_without_a_catalog() {
    let map = generate(&params(1, 3)).unwrap();
    assert_door_tile_distinct(&map, 152, 626);
}

#[test]
fn shipped_catalog_uses_the_distinct_stock_door_tile_and_keeps_brick_walls() {
    let catalog = shipped_catalog();
    let map = generate_with_catalog(&params(1, 3), &catalog).unwrap();
    assert_door_tile_distinct(&map, 152, 626);
}

#[test]
fn theme_door_tile_equal_to_the_only_wall_tile_falls_back_to_the_stock_door_tile() {
    use mapgen::catalog::DoorTile;
    use mapgen::units::PicNum;

    let mut catalog = shipped_catalog();
    // Simulate an older fixture theme whose door_tile was the same BRICK tile
    // as its walls.
    catalog.themes[0].door_tile = Some(DoorTile {
        picnum: PicNum::new(626),
        note: "BRICK same as wall".to_string(),
    });
    let map = generate_with_catalog(&params(1, 3), &catalog).unwrap();
    assert_door_tile_distinct(&map, 152, 626);
}

#[test]
fn each_lock_has_exactly_one_switch_sized_wall_sprite_and_no_switch_wall() {
    let catalog = shipped_catalog();
    for seed in 0..12u64 {
        for difficulty in [1u8, 3, 5] {
            let params = GenerateParams::try_new_with_population(
                seed, 10, 2, 6, 10, difficulty, None, None, None,
            )
            .unwrap()
            .with_features(true, 1);
            let map = generate_with_catalog(&params, &catalog)
                .unwrap_or_else(|err| panic!("seed {seed} d{difficulty}: {err}"));
            // The lock must not be painted onto a wall (that tiled the switch
            // texture along the whole wall segment in the M8 playtest).
            assert!(
                map.walls.iter().all(|wall| wall.picnum.get() != 130),
                "ACCESSSWITCH must not be a wall texture"
            );
            let activators: Vec<&mapgen::mapfile::Sprite> = map
                .sprites
                .iter()
                .filter(|sprite| sprite.picnum.get() == 4)
                .collect();
            assert!(!activators.is_empty(), "lock has its ACTIVATORLOCKED");
            let switches: Vec<&mapgen::mapfile::Sprite> = map
                .sprites
                .iter()
                .filter(|sprite| sprite.picnum.get() == 130)
                .collect();
            assert_eq!(
                switches.len(),
                activators.len(),
                "one switch per locked door"
            );
            for activator in &activators {
                let matches: Vec<_> = switches
                    .iter()
                    .filter(|switch| switch.lotag == activator.lotag)
                    .collect();
                assert_eq!(
                    matches.len(),
                    1,
                    "lock tag {} has exactly one matching switch",
                    activator.lotag
                );
                let switch = matches[0];
                assert_eq!(switch.cstat, 80, "wall-aligned and one-sided");
                assert_eq!((switch.xrepeat, switch.yrepeat), (64, 64));
                assert!(switch.xrepeat > 0 && switch.xrepeat <= 64);
                assert!(switch.yrepeat > 0 && switch.yrepeat <= 64);
                assert_eq!(switch.xoffset, 0);
                assert_eq!(switch.yoffset, 0);
                assert_eq!(switch.statnum, 0);
                assert_eq!(switch.clipdist, 32);
                assert!(switch.ang >= 0 && switch.ang < 2048);

                // The switch stays in the approach sector next to its door,
                // mounted 1 Build unit off a solid wall. Thinning the door
                // must not move it into the door sector or off the wall.
                let approach = switch.sectnum as usize;
                let door = activator.sectnum as usize;
                assert_ne!(approach, door, "switch sits outside the door sector");
                let approach_sector = &map.sectors[approach];
                let wall_start = approach_sector.wallptr as usize;
                let wall_end = wall_start + approach_sector.wallnum as usize;
                assert!(
                    map.walls[wall_start..wall_end]
                        .iter()
                        .any(|wall| wall.nextsector == door as i16),
                    "switch approach sector must portal into its door"
                );
                let mut flush_on_solid_wall = false;
                for wall in &map.walls[wall_start..wall_end] {
                    if wall.nextsector >= 0 {
                        continue;
                    }
                    let next = &map.walls[wall.point2 as usize];
                    let (x1, y1) = (wall.x.get(), wall.y.get());
                    let (x2, y2) = (next.x.get(), next.y.get());
                    let (sx, sy) = (switch.x.get(), switch.y.get());
                    let distance = if x1 == x2 && sy >= y1.min(y2) && sy <= y1.max(y2) {
                        Some((sx - x1).abs())
                    } else if y1 == y2 && sx >= x1.min(x2) && sx <= x1.max(x2) {
                        Some((sy - y1).abs())
                    } else {
                        None
                    };
                    if distance == Some(1) {
                        flush_on_solid_wall = true;
                        break;
                    }
                }
                assert!(
                    flush_on_solid_wall,
                    "switch lotag {} should sit 1 unit off an approach solid wall",
                    switch.lotag
                );
            }
        }
    }
}
