//! The milestone 1 map: one axis-aligned room and a header player start.
//!
//! No RNG. The same function always returns the same bytes. There is no
//! `APLAYER` sprite: Duke inserts that sprite from the header at level load
//! (`premap.cpp` `G_ResetAllPlayers`).

use crate::fixture::BRICK;
use crate::mapfile::{
    Map, PlayerStart, Sector, Wall, CSTAT_WALL_BLOCK, CSTAT_WALL_BLOCK_HITSCAN, EXTRA_NONE,
    MAP_VERSION,
};
use crate::portals::{NO_SECTOR, NO_WALL};
use crate::units::{BuildAngle, BuildXy, ScaledZ, TileCount};
use crate::validate::{self, ValidationError};

/// Editor `nullwall.yrepeat` (`build.cpp` `copy_some_wall_members`).
/// `fixrepeats` then sets `xrepeat` from the wall length and this value.
pub(crate) const EDITOR_YREPEAT: u8 = 8;

/// Half-height, in editor pixels, of a sector Mapster32 creates from scratch
/// (`ceilingz = -(32<<8)`, `floorz = (32<<8)` in `build.cpp`).
pub(crate) const EDITOR_HALF_HEIGHT_PIXELS: i32 = 32;

/// Duke's default `floorzoffset` (`premap.cpp` `P_ResetOffsets`: `40 << 8`).
/// The standing camera is this many pixels above the floor. `player.cpp`
/// treats `pos.z < floorZ - floorzoffset` as falling.
pub(crate) const STANDING_OFFSET_PIXELS: i32 = 40;

/// Side length of the room, in tiles. Eight tiles makes each wall 8192 units,
/// so the editor repeat formula yields `xrepeat` 64 exactly, and the player
/// (clipdist well under 1024) has room to turn around.
const ROOM_TILES: i32 = 8;

/// Build a validated single-room map.
///
/// The room is a square centered on the origin, wound clockwise in Build
/// screen space (+X right, +Y down). The player start is the header, at the
/// center, at standing eye height, facing +X (angle 0).
pub fn single_room() -> Result<Map, ValidationError> {
    let map = build_room();
    validate::validate(&map)?;
    Ok(map)
}

fn build_room() -> Map {
    let half = BuildXy::from_tiles(TileCount::new(ROOM_TILES / 2));
    let h = half.get();
    // Clockwise when +Y is down: top-left, top-right, bottom-right, bottom-left.
    //
    //   (-h, -h) ----> (+h, -h)
    //       ^              |
    //       |              v
    //   (-h, +h) <---- (+h, +h)
    let corners = [
        (BuildXy::new(-h), BuildXy::new(-h)),
        (BuildXy::new(h), BuildXy::new(-h)),
        (BuildXy::new(h), BuildXy::new(h)),
        (BuildXy::new(-h), BuildXy::new(h)),
    ];

    let mut walls = Vec::with_capacity(corners.len());
    for (index, (x, y)) in corners.iter().enumerate() {
        let next_index = (index + 1) % corners.len();
        let next = corners[next_index];
        let length = axis_length(*x, *y, next.0, next.1);
        walls.push(Wall {
            x: *x,
            y: *y,
            point2: next_index as i16,
            nextwall: NO_WALL,
            nextsector: NO_SECTOR,
            // Solid: movement and hitscan both stop. Bits from buildtypes.h.
            cstat: CSTAT_WALL_BLOCK | CSTAT_WALL_BLOCK_HITSCAN,
            picnum: BRICK,
            // Not displayed. A non-masked wall (cstat bit 4 clear) ignores
            // overpicnum. 0 is the editor's memset default, not a texture
            // we still need to pick. See docs/verify.md.
            overpicnum: crate::units::PicNum::new(0),
            shade: 0,
            pal: 0,
            xrepeat: editor_xrepeat(length, EDITOR_YREPEAT),
            yrepeat: EDITOR_YREPEAT,
            xpanning: 0,
            ypanning: 0,
            lotag: 0,
            hitag: 0,
            extra: EXTRA_NONE,
        });
    }

    let ceiling_z = ScaledZ::from_pixels(-EDITOR_HALF_HEIGHT_PIXELS);
    let floor_z = ScaledZ::from_pixels(EDITOR_HALF_HEIGHT_PIXELS);
    // Standing eye height: floor minus Duke's floorzoffset. With the editor
    // default floor at +32 pixels, that is -8 pixels, still above the ceiling.
    let start_z = ScaledZ::from_pixels(EDITOR_HALF_HEIGHT_PIXELS - STANDING_OFFSET_PIXELS);

    Map {
        version: MAP_VERSION,
        start: PlayerStart {
            x: BuildXy::new(0),
            y: BuildXy::new(0),
            z: start_z,
            // 0 faces +X. buildinf.txt: angles 0..2048, clockwise from the right.
            angle: BuildAngle::new(0),
            sector: 0,
        },
        sectors: vec![Sector {
            wallptr: 0,
            wallnum: walls.len() as i16,
            ceiling_z,
            floor_z,
            ceiling_stat: 0,
            floor_stat: 0,
            ceiling_picnum: BRICK,
            ceiling_heinum: 0,
            ceiling_shade: 0,
            ceiling_pal: 0,
            ceiling_xpanning: 0,
            ceiling_ypanning: 0,
            floor_picnum: BRICK,
            floor_heinum: 0,
            floor_shade: 0,
            floor_pal: 0,
            floor_xpanning: 0,
            floor_ypanning: 0,
            // 0 means "use global visibility", the editor's memset default.
            // engine.cpp only scales globvis when visibility != 0.
            visibility: 0,
            fog_pal: 0,
            lotag: 0,
            hitag: 0,
            extra: EXTRA_NONE,
        }],
        walls,
        sprites: Vec::new(),
    }
}

/// Length of an axis-aligned wall. v1 geometry is axis-aligned, so this is
/// the engine's `wallength` (integer Euclidean length) for every wall we emit.
fn axis_length(x0: BuildXy, y0: BuildXy, x1: BuildXy, y1: BuildXy) -> i32 {
    let dx = (x1.get() - x0.get()).abs();
    let dy = (y1.get() - y0.get()).abs();
    dx + dy
}

/// Mapster32 `fixrepeats`: `xrepeat = clamp((length * yrepeat) >> 10, 1, 255)`.
///
/// `mulscale10(a, b)` is `(a * b) >> 10` (`source/build/src/build.cpp`).
pub(crate) fn editor_xrepeat(length: i32, yrepeat: u8) -> u8 {
    let scaled = (i64::from(length) * i64::from(yrepeat)) >> 10;
    scaled.clamp(1, 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{clockdir, point_in_polygon, ClockDir};
    use crate::mapfile::{HEADER_BYTES, SECTOR_BYTES, WALL_BYTES};

    #[test]
    fn editor_repeat_matches_fixrepeats() {
        // 8 tiles * 1024 = 8192. (8192 * 8) >> 10 = 64.
        assert_eq!(editor_xrepeat(8192, 8), 64);
        assert_eq!(editor_xrepeat(0, 8), 1);
        assert_eq!(editor_xrepeat(1_000_000, 8), 255);
    }

    #[test]
    fn single_room_is_one_clockwise_square_with_a_header_start() {
        let map = single_room().expect("hand-built room must validate");
        assert_eq!(map.version, MAP_VERSION);
        assert_eq!(map.sectors.len(), 1);
        assert_eq!(map.walls.len(), 4);
        assert!(
            map.sprites.is_empty(),
            "single-player start is the header, not a sprite"
        );
        assert_eq!(map.start.sector, 0);
        assert_eq!(map.start.x.get(), 0);
        assert_eq!(map.start.y.get(), 0);
        assert_eq!(map.start.angle.get(), 0);
        assert_eq!(map.start.z, ScaledZ::from_pixels(-8));
        assert_eq!(map.sectors[0].ceiling_z, ScaledZ::from_pixels(-32));
        assert_eq!(map.sectors[0].floor_z, ScaledZ::from_pixels(32));
        assert_eq!(map.sectors[0].ceiling_picnum, BRICK);
        assert_eq!(map.sectors[0].floor_picnum, BRICK);
        assert_eq!(map.sectors[0].lotag, 0);
        assert_eq!(map.sectors[0].hitag, 0);

        let points: Vec<_> = map.walls.iter().map(|wall| (wall.x, wall.y)).collect();
        assert_eq!(clockdir(&points), Some(ClockDir::Cw));
        assert!(point_in_polygon(map.start.x, map.start.y, &points));
        assert_eq!(map.walls[0].point2, 1);
        assert_eq!(map.walls[3].point2, 0);
        for wall in &map.walls {
            assert_eq!(wall.picnum, BRICK);
            assert_eq!(wall.nextwall, NO_WALL);
            assert_eq!(wall.nextsector, NO_SECTOR);
            assert_eq!(wall.xrepeat, 64);
            assert_eq!(wall.yrepeat, EDITOR_YREPEAT);
            assert_eq!(wall.lotag, 0);
            assert_eq!(wall.hitag, 0);
        }
    }

    #[test]
    fn single_room_bytes_are_stable() {
        let first = single_room().unwrap().write_bytes().unwrap();
        let second = single_room().unwrap().write_bytes().unwrap();
        assert_eq!(first, second);
        // Header + count + sector + count + 4 walls + count + no sprites.
        let expected = HEADER_BYTES + 2 + SECTOR_BYTES + 2 + 4 * WALL_BYTES + 2;
        assert_eq!(first.len(), expected);
        assert_eq!(&first[0..4], &7i32.to_le_bytes());
        assert_eq!(
            &first[12..16],
            &ScaledZ::from_pixels(-8).get().to_le_bytes()
        );
    }
}
