//! Fixed input, byte-identical output.
//!
//! The hand-built maps have no seed. `tests/golden/single_room.map` is the
//! file `generate-room` writes. `tests/golden/two_rooms.map` is the file
//! `generate-two-rooms` writes. Both are our own synthetic maps, not game assets.

use mapgen::{single_room, two_rooms};

#[test]
fn single_room_matches_golden_file() {
    let bytes = single_room()
        .expect("hand-built room")
        .write_bytes()
        .expect("serialize");
    let golden = include_bytes!("../../../tests/golden/single_room.map");
    assert_eq!(bytes, golden);
}

#[test]
fn two_rooms_matches_golden_file() {
    let bytes = two_rooms()
        .expect("hand-built corridor")
        .write_bytes()
        .expect("serialize");
    let golden = include_bytes!("../../../tests/golden/two_rooms.map");
    assert_eq!(bytes, golden);
}
