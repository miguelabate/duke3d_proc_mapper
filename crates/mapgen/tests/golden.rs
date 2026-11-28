//! Fixed input, byte-identical output.
//!
//! The hand-built room has no seed. `tests/golden/single_room.map` is the
//! file `generate-room` writes. It is our own synthetic map, not a game asset.

use mapgen::single_room;

#[test]
fn single_room_matches_golden_file() {
    let bytes = single_room()
        .expect("hand-built room")
        .write_bytes()
        .expect("serialize");
    let golden = include_bytes!("../../../tests/golden/single_room.map");
    assert_eq!(bytes, golden);
}
