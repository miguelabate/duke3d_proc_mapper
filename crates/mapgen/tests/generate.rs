//! Seeded layout: golden bytes, determinism, and property checks.
//!
//! The golden files are maps this generator wrote. They are not game assets.

use mapgen::{generate, validate, GenerateParams};

fn params(seed: u64, rooms: u32, loops: u32) -> GenerateParams {
    GenerateParams::try_new(seed, rooms, loops, 6, 10).expect("documented room size")
}

#[test]
fn seed_1_ten_rooms_two_loops_matches_the_golden_file() {
    let bytes = generate(&params(1, 10, 2))
        .expect("seed 1 with 2 loops")
        .write_bytes()
        .expect("serialize");
    let golden = include_bytes!("../../../tests/golden/generate_seed1_rooms10_loops2.map");
    assert_eq!(bytes, golden);
}

#[test]
fn seed_1_ten_rooms_no_loops_matches_the_golden_file() {
    // `--difficulty` is not a library input. The CLI command in AGENTS.md
    // passes it and still writes these bytes.
    let bytes = generate(&params(1, 10, 0))
        .expect("seed 1 spanning tree")
        .write_bytes()
        .expect("serialize");
    let golden = include_bytes!("../../../tests/golden/generate_seed1_rooms10.map");
    assert_eq!(bytes, golden);
}

#[test]
fn the_same_seed_and_params_are_byte_identical() {
    let first = generate(&params(42, 8, 1)).unwrap().write_bytes().unwrap();
    let second = generate(&params(42, 8, 1)).unwrap().write_bytes().unwrap();
    assert_eq!(first, second);
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(80))]
    #[test]
    fn generation_validates_or_fails_cleanly(
        seed in proptest::prelude::any::<u64>(),
        rooms in 1u32..13,
        loops in 0u32..4,
        room_min in 4u32..8,
        extra in 0u32..5,
    ) {
        let room_max = room_min + extra;
        let params = match GenerateParams::try_new(seed, rooms, loops, room_min, room_max) {
            Ok(params) => params,
            Err(err) => {
                assert!(!err.to_string().is_empty(), "param error must be readable");
                return Ok(());
            }
        };
        match generate(&params) {
            Ok(map) => {
                validate(&map).expect("a returned map must pass the validator");
                let exits = map
                    .sprites
                    .iter()
                    .filter(|sprite| sprite.picnum == mapgen::fixture::NUKEBUTTON)
                    .count();
                assert_eq!(exits, 1, "a returned map has one nuke-button exit");
                let again = generate(&params).expect("same params must succeed again");
                assert_eq!(
                    map.write_bytes().expect("serialize"),
                    again.write_bytes().expect("serialize"),
                    "same seed and params must be byte-identical"
                );
            }
            Err(err) => {
                let message = err.to_string();
                assert!(!message.is_empty(), "generation failure must be a readable error");
                assert!(
                    !message.contains("panic"),
                    "failure should be a structured error, not a panic report: {message}"
                );
            }
        }
    }
}
