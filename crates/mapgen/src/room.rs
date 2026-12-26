//! The milestone 1 map: one axis-aligned room and a header player start.
//!
//! No RNG. The same function always returns the same bytes. There is no
//! `APLAYER` sprite: Duke inserts that sprite from the header at level load
//! (`premap.cpp` `G_ResetAllPlayers`). The level exit is a nuke button on the
//! wall the start is facing. With one room, every wall is the same distance
//! from the center, and the facing tie-break picks the east wall.

use crate::exit::{self, PlaceError};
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

/// Default floor-to-ceiling room height, in editor pixels (milestone 8, revised
/// after the M8 playtest).
///
/// Milestones 1-7 used Mapster32's new-sector default (`±32<<8`, 64 pixels),
/// then PR #9 raised it to 128 pixels. The M8 playtest showed that 128 px was
/// still too low for tall decor (`TREE1` is 127 ART pixels tall plus its
/// `picanm.yofs` shift) once height variation lowered rooms and corridors.
/// SPEC.md section 11.8 now sets the default to `256 << 8` stored z-units
/// (256 editor pixels). The hand-built rooms are centered on z=0, so each half
/// is 128 editor pixels.
pub(crate) const DEFAULT_ROOM_HEIGHT_PIXELS: i32 = 256;

/// Half of [`DEFAULT_ROOM_HEIGHT_PIXELS`]: floor at `+128<<8`, ceiling at
/// `-128<<8`. Also the base floor elevation for generated height variation.
pub(crate) const DEFAULT_HALF_HEIGHT_PIXELS: i32 = DEFAULT_ROOM_HEIGHT_PIXELS / 2;

/// Smallest walkable floor-to-ceiling clearance allowed in any generated room
/// or corridor: `192 << 8` stored z-units (192 editor pixels). SPEC.md 11.8,
/// superseding the PR #9 80-pixel minimum after the M8 playtest. Duke stands
/// 38 pixels tall (`player.h` `PHEIGHT`) and `clipmove` receives a 4-pixel
/// ceiling tolerance (`player.cpp` around line 5773). 192 leaves room for the
/// tallest shipped decor (`TREE1`, 127 px + 1 px tile y-offset) plus the 4 px
/// ceiling margin and jumping.
pub(crate) const MIN_CLEARANCE_PIXELS: i32 = 192;

/// Conservative maximum floor step between adjacent sectors, in editor
/// pixels. Duke's standing `autostep` is `20 << 8` (`premap.cpp` lines
/// 681-682; `player.cpp` line 5062), so 16 pixels stays comfortably inside
/// the verified walk-up limit while still giving rooms visible elevation
/// variation. See `docs/verify.md`.
pub(crate) const MAX_FLOOR_STEP_PIXELS: i32 = 16;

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
    let map = build_room().map_err(|err| ValidationError::ExitPlacement(err.to_string()))?;
    validate::validate(&map)?;
    Ok(map)
}

fn build_room() -> Result<Map, PlaceError> {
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

    let ceiling_z = ScaledZ::from_pixels(-DEFAULT_HALF_HEIGHT_PIXELS);
    let floor_z = ScaledZ::from_pixels(DEFAULT_HALF_HEIGHT_PIXELS);
    // Standing eye height: floor minus Duke's floorzoffset. With the default
    // floor at +128 pixels, that is +88 pixels, well below the ceiling (-128).
    let start_z = ScaledZ::from_pixels(DEFAULT_HALF_HEIGHT_PIXELS - STANDING_OFFSET_PIXELS);
    // One room, so this is the exit room. Facing +X breaks the equal-distance
    // tie onto the east wall. The button faces back into the room.
    let exit = exit::place_in_sector(
        &walls,
        0,
        walls.len() as i16,
        floor_z,
        0,
        (BuildXy::new(0), BuildXy::new(0)),
        (1, 0),
    )?;

    Ok(Map {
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
        sprites: vec![exit],
    })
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
        assert_eq!(
            map.sprites.len(),
            1,
            "the exit is a sprite; the start is not"
        );
        assert_eq!(map.sprites[0].picnum, crate::fixture::NUKEBUTTON);
        assert_ne!(map.sprites[0].picnum.get(), 1405, "no APLAYER sprite");
        // East wall, inset 1, facing back into the room. The player at the
        // origin is looking at it (angle 0).
        assert_eq!(map.sprites[0].x.get(), 4096 - crate::exit::EXIT_WALL_INSET);
        assert_eq!(map.sprites[0].y.get(), 0);
        assert_eq!(map.sprites[0].ang, 1024);
        assert_eq!(map.sprites[0].sectnum, 0);
        assert_eq!(map.start.sector, 0);
        assert_eq!(map.start.x.get(), 0);
        assert_eq!(map.start.y.get(), 0);
        assert_eq!(map.start.angle.get(), 0);
        assert_eq!(map.start.z, ScaledZ::from_pixels(88));
        assert_eq!(map.sectors[0].ceiling_z, ScaledZ::from_pixels(-128));
        assert_eq!(map.sectors[0].floor_z, ScaledZ::from_pixels(128));
        assert_eq!(
            map.sectors[0].floor_z.get() - map.sectors[0].ceiling_z.get(),
            256 << 8,
            "default room height is 256 editor pixels"
        );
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
        // Header + count + sector + count + 4 walls + count + one exit sprite.
        let expected =
            HEADER_BYTES + 2 + SECTOR_BYTES + 2 + 4 * WALL_BYTES + 2 + crate::mapfile::SPRITE_BYTES;
        assert_eq!(first.len(), expected);
        assert_eq!(&first[0..4], &7i32.to_le_bytes());
        assert_eq!(
            &first[12..16],
            &ScaledZ::from_pixels(88).get().to_le_bytes()
        );
    }
}
