//! Two rooms joined by a corridor (milestone 2).
//!
//! No RNG. The same function always returns the same bytes. Player 1's start
//! is the map header, inside the first room, facing +X toward the corridor.
//! There is no `APLAYER` sprite: Duke inserts that from the header
//! (`premap.cpp` `G_ResetAllPlayers`). The exit is a nuke button in the far
//! room, on the wall farthest from the start.
//!
//! Layout, in tiles (one tile = 1024 Build units). +X right, +Y down:
//!
//! ```text
//!   room 0 (start)          corridor           room 2
//!   x 0..8, y 0..8      x 8..12, y 3..5     x 12..20, y 0..8
//!   +--------+          +------+          +--------+
//!   |        |          |      |          |        |
//!   |   P >  +----------+      +----------+        |
//!   |        |          |      |          |        |
//!   +--------+          +------+          +--------+
//! ```
//!
//! The corridor is 4 tiles long, which is the spacing between the rooms. They
//! share no area. They meet only on the portal segments, and those segments
//! are the same line walked in opposite directions. Each room wall the
//! corridor joins is split into left, portal, and right.

use crate::exit::{self, PlaceError};
use crate::fixture::BRICK;
use crate::mapfile::{
    Map, PlayerStart, Sector, Wall, CSTAT_WALL_BLOCK, CSTAT_WALL_BLOCK_HITSCAN, EXTRA_NONE,
    MAP_VERSION,
};
use crate::portals::{self, SplitError, NO_SECTOR, NO_WALL};
use crate::room::{self, DEFAULT_HALF_HEIGHT_PIXELS, EDITOR_YREPEAT, STANDING_OFFSET_PIXELS};
use crate::units::{BuildAngle, BuildXy, PicNum, ScaledZ, TileCount};
use crate::validate::{self, ValidationError};

/// Side of each room, in tiles. Eight tiles matches the milestone 1 room, so a
/// full wall's `xrepeat` is still 64.
const ROOM_TILES: i32 = 8;

/// Length of the corridor, in tiles. This is the gap between the two rooms.
const CORRIDOR_LENGTH_TILES: i32 = 4;

/// Doorway width, in tiles. Narrower than the room wall, so the split has a
/// left piece, a portal, and a right piece, each of positive length.
const DOOR_TILES: i32 = 2;

/// Sector numbers follow the order loops are closed: start room, corridor, far room.
const START_SECTOR: i16 = 0;
const CORRIDOR_SECTOR: i16 = 1;
const FAR_SECTOR: i16 = 2;

/// `cstat` of an opening.
///
/// Bit 0 (`CSTAT_WALL_BLOCK`) makes `clipmove` treat a red wall as solid
/// (`source/build/src/clip.cpp`: `nextsector < 0 || cstat & dawalclipmask`).
/// Bit 6 blocks hitscan (`CLIPMASK1` is bit 6). Bit 4 (`CSTAT_WALL_MASKED`)
/// draws `overpicnum` as a see-through mask. 0 is also the editor's memset
/// default for a new wall (`build.cpp`). Mapster32 draws a non-blocking
/// two-sided wall in `editorcolors[4]`, which `vgapal16` defines as red
/// (`source/build/src/engine.cpp` and `source/build/src/2d.cpp`).
const OPENING_CSTAT: u16 = 0;

/// Why the hand-built two-room map was not returned.
#[derive(Debug, thiserror::Error)]
pub enum TwoRoomsError {
    #[error(transparent)]
    Split(#[from] SplitError),
    #[error(transparent)]
    Exit(#[from] PlaceError),
    #[error(transparent)]
    Validation(#[from] ValidationError),
}

/// Build a validated map of two rooms joined by a corridor.
///
/// The map is returned only after [`validate`](crate::validate::validate)
/// passes, including reciprocal portals and reachability of every sector from
/// the start room.
pub fn two_rooms() -> Result<Map, TwoRoomsError> {
    let map = build_two_rooms()?;
    validate::validate(&map)?;
    Ok(map)
}

fn build_two_rooms() -> Result<Map, TwoRoomsError> {
    let x_room_a = 0;
    let x_join_a = ROOM_TILES;
    let x_join_b = ROOM_TILES + CORRIDOR_LENGTH_TILES;
    let x_room_b_far = x_join_b + ROOM_TILES;
    let y_top = 0;
    let y_bottom = ROOM_TILES;
    // Center the doorway on the room wall. 8 and 2 are both even, so the
    // inset is an integer tile and the three pieces are 3, 2, and 3 tiles.
    let door_inset = (ROOM_TILES - DOOR_TILES) / 2;
    let y_door_top = door_inset;
    let y_door_bottom = door_inset + DOOR_TILES;

    // Room A's right wall is walked downward (+Y). The split's portal is the
    // segment the corridor must reverse.
    let split_a = portals::split_axis_aligned_wall(
        at(x_join_a, y_top),
        at(x_join_a, y_bottom),
        at(x_join_a, y_door_top),
        at(x_join_a, y_door_bottom),
    )?;
    // Room B's left wall is walked upward, because a clockwise loop goes up
    // the left side. The portal is still the doorway, just encountered from
    // the bottom.
    let split_b = portals::split_axis_aligned_wall(
        at(x_join_b, y_bottom),
        at(x_join_b, y_top),
        at(x_join_b, y_door_bottom),
        at(x_join_b, y_door_top),
    )?;
    let back_a = split_a.portal.reversed();
    let back_b = split_b.portal.reversed();

    let mut draft = Draft::default();

    // Sector 0: start room. Clockwise from the top-left corner.
    draft.push(at(x_room_a, y_top), false);
    draft.push(split_a.left.start, false);
    let room_a_portal = draft.push(split_a.portal.start, true);
    draft.push(split_a.right.start, false);
    draft.push(at(x_join_a, y_bottom), false);
    draft.push(at(x_room_a, y_bottom), false);
    let sector_a = draft.close_loop();

    // Sector 1: corridor. Clockwise, starting at the doorway and walking +X
    // into the gap. The right-hand wall is room B's portal reversed; the
    // closing wall is room A's portal reversed.
    draft.push(at(x_join_a, y_door_top), false);
    let corridor_to_b = draft.push(back_b.start, true);
    draft.push(at(x_join_b, y_door_bottom), false);
    let corridor_to_a = draft.push(back_a.start, true);
    let sector_corridor = draft.close_loop();

    // Sector 2: far room. Same clockwise rectangle, with the left wall split.
    draft.push(at(x_join_b, y_top), false);
    draft.push(at(x_room_b_far, y_top), false);
    draft.push(at(x_room_b_far, y_bottom), false);
    draft.push(split_b.left.start, false);
    let room_b_portal = draft.push(split_b.portal.start, true);
    draft.push(split_b.right.start, false);
    let sector_b = draft.close_loop();

    draft.pair(room_a_portal, corridor_to_a, CORRIDOR_SECTOR, START_SECTOR);
    draft.pair(room_b_portal, corridor_to_b, CORRIDOR_SECTOR, FAR_SECTOR);
    draft.assign_repeats();

    let ceiling_z = ScaledZ::from_pixels(-DEFAULT_HALF_HEIGHT_PIXELS);
    let floor_z = ScaledZ::from_pixels(DEFAULT_HALF_HEIGHT_PIXELS);
    // Same standing camera as the milestone 1 room: floor minus Duke's
    // floorzoffset. All three sectors share the 256-pixel default height, so
    // the step across a portal is 0. Height variation across rooms/corridors
    // is applied by the seeded layout generator, not this hand-built map.
    let start_z = ScaledZ::from_pixels(DEFAULT_HALF_HEIGHT_PIXELS - STANDING_OFFSET_PIXELS);
    let start_xy = (
        BuildXy::from_tiles(TileCount::new(ROOM_TILES / 2)),
        BuildXy::from_tiles(TileCount::new(ROOM_TILES / 2)),
    );
    // The far room is one corridor away, so it is the farthest room. Mount
    // the button on that sector's solid wall farthest from the start. The
    // east wall wins; the doorway on the west side is a portal and is skipped.
    let exit = exit::place_in_sector(
        &draft.walls,
        sector_b.wallptr,
        sector_b.wallnum,
        floor_z,
        FAR_SECTOR,
        start_xy,
        (1, 0),
    )?;

    let sectors = vec![
        editor_sector(sector_a, ceiling_z, floor_z),
        editor_sector(sector_corridor, ceiling_z, floor_z),
        editor_sector(sector_b, ceiling_z, floor_z),
    ];

    Ok(Map {
        version: MAP_VERSION,
        start: PlayerStart {
            // Center of the start room, not on a wall and not in the corridor.
            x: start_xy.0,
            y: start_xy.1,
            z: start_z,
            // 0 faces +X, toward the corridor. buildinf.txt: 0..2048, clockwise from the right.
            angle: BuildAngle::new(0),
            sector: START_SECTOR,
        },
        sectors,
        walls: draft.walls,
        sprites: vec![exit],
    })
}

/// A sector range recorded when a loop is closed: `wallptr` and `wallnum`.
struct SectorRange {
    wallptr: i16,
    wallnum: i16,
}

/// Walls accumulated in sector order. `point2` is filled when a loop closes,
/// because a wall's end is the next wall's start, not a field of its own.
#[derive(Default)]
struct Draft {
    walls: Vec<Wall>,
    loop_start: Option<usize>,
}

impl Draft {
    fn push(&mut self, point: (BuildXy, BuildXy), opening: bool) -> usize {
        if self.loop_start.is_none() {
            self.loop_start = Some(self.walls.len());
        }
        let index = self.walls.len();
        self.walls.push(Wall {
            x: point.0,
            y: point.1,
            // Filled by `close_loop`. 0 would be a real wall index, so leave
            // the sentinel until the loop exists.
            point2: NO_WALL,
            nextwall: NO_WALL,
            nextsector: NO_SECTOR,
            cstat: if opening {
                OPENING_CSTAT
            } else {
                CSTAT_WALL_BLOCK | CSTAT_WALL_BLOCK_HITSCAN
            },
            picnum: BRICK,
            // Not displayed on a non-masked wall. 0 is the editor default.
            overpicnum: PicNum::new(0),
            shade: 0,
            pal: 0,
            xrepeat: EDITOR_YREPEAT,
            yrepeat: EDITOR_YREPEAT,
            xpanning: 0,
            ypanning: 0,
            lotag: 0,
            hitag: 0,
            extra: EXTRA_NONE,
        });
        index
    }

    /// Point each wall of the loop at the next, and the last back at the first.
    fn close_loop(&mut self) -> SectorRange {
        let first = self.loop_start.take().expect("close_loop without a push");
        let last = self.walls.len() - 1;
        // Walk the walls of this loop except the last one; each points at the
        // wall that follows it. `index` is the wall's position in `self.walls`.
        for (index, wall) in self.walls.iter_mut().enumerate().take(last).skip(first) {
            wall.point2 = (index + 1) as i16;
        }
        self.walls[last].point2 = first as i16;
        SectorRange {
            wallptr: first as i16,
            wallnum: (self.walls.len() - first) as i16,
        }
    }

    /// Make `a` and `b` one portal. `sector_of_b` is what `a.nextsector` stores.
    fn pair(&mut self, a: usize, b: usize, sector_of_b: i16, sector_of_a: i16) {
        self.walls[a].nextwall = b as i16;
        self.walls[a].nextsector = sector_of_b;
        self.walls[b].nextwall = a as i16;
        self.walls[b].nextsector = sector_of_a;
    }

    /// `fixrepeats` needs the real segment length, which is only known once
    /// `point2` exists.
    fn assign_repeats(&mut self) {
        let count = self.walls.len();
        for index in 0..count {
            let next = self.walls[index].point2 as usize;
            let length = axis_length(
                (self.walls[index].x, self.walls[index].y),
                (self.walls[next].x, self.walls[next].y),
            );
            self.walls[index].xrepeat = room::editor_xrepeat(length, EDITOR_YREPEAT);
        }
    }
}

fn editor_sector(range: SectorRange, ceiling_z: ScaledZ, floor_z: ScaledZ) -> Sector {
    Sector {
        wallptr: range.wallptr,
        wallnum: range.wallnum,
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
        visibility: 0,
        fog_pal: 0,
        lotag: 0,
        hitag: 0,
        extra: EXTRA_NONE,
    }
}

fn at(x_tiles: i32, y_tiles: i32) -> (BuildXy, BuildXy) {
    (
        BuildXy::from_tiles(TileCount::new(x_tiles)),
        BuildXy::from_tiles(TileCount::new(y_tiles)),
    )
}

/// Length of an axis-aligned segment. Equals `wallength` (`engine.cpp`) when
/// one delta is zero, because the integer hypotenuse is then the other delta.
fn axis_length(start: (BuildXy, BuildXy), end: (BuildXy, BuildXy)) -> i32 {
    (end.0.get() - start.0.get()).abs() + (end.1.get() - start.1.get()).abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{clockdir, point_in_polygon, signed_area, ClockDir};
    use crate::mapfile::{Map, CSTAT_WALL_MASKED, HEADER_BYTES, SECTOR_BYTES, WALL_BYTES};

    #[test]
    fn two_rooms_is_three_clockwise_sectors_with_two_portals() {
        let map = two_rooms().expect("hand-built corridor must validate");
        assert_eq!(map.sectors.len(), 3);
        assert_eq!(map.walls.len(), 16);
        assert_eq!(
            map.sprites.len(),
            1,
            "the exit is a sprite; the start is not"
        );
        assert_eq!(map.sprites[0].picnum, crate::fixture::NUKEBUTTON);
        assert_eq!(map.sprites[0].sectnum, FAR_SECTOR);
        assert_ne!(map.sprites[0].picnum.get(), 1405, "no APLAYER sprite");
        assert_eq!(map.start.sector, 0);
        assert_eq!(map.start.x.get(), 4096);
        assert_eq!(map.start.y.get(), 4096);
        assert_eq!(map.start.angle.get(), 0);
        assert_eq!(map.start.z, ScaledZ::from_pixels(88));

        assert_eq!(map.sectors[0].wallptr, 0);
        assert_eq!(map.sectors[0].wallnum, 6);
        assert_eq!(map.sectors[1].wallptr, 6);
        assert_eq!(map.sectors[1].wallnum, 4);
        assert_eq!(map.sectors[2].wallptr, 10);
        assert_eq!(map.sectors[2].wallnum, 6);

        for sector in &map.sectors {
            assert_eq!(sector.ceiling_z, ScaledZ::from_pixels(-128));
            assert_eq!(sector.floor_z, ScaledZ::from_pixels(128));
            assert_eq!(
                sector.floor_z.get() - sector.ceiling_z.get(),
                256 << 8,
                "default room height is 256 editor pixels"
            );
            assert_eq!(sector.ceiling_picnum, BRICK);
            assert_eq!(sector.floor_picnum, BRICK);
            assert_eq!(sector.lotag, 0);
            assert_eq!(sector.hitag, 0);
            let points = loop_points(&map, sector.wallptr as usize, sector.wallnum as usize);
            assert_eq!(clockdir(&points), Some(ClockDir::Cw));
            assert!(signed_area(&points) > 0, "spec signed-area check");
        }

        // Red walls are exactly the two doorway pairs. Solid walls stay one-sided.
        let portals: Vec<_> = map
            .walls
            .iter()
            .enumerate()
            .filter(|(_, wall)| wall.nextwall >= 0)
            .map(|(index, _)| index)
            .collect();
        assert_eq!(portals, vec![2, 7, 9, 14]);
        assert_eq!(map.walls[2].nextwall, 9);
        assert_eq!(map.walls[2].nextsector, 1);
        assert_eq!(map.walls[9].nextwall, 2);
        assert_eq!(map.walls[9].nextsector, 0);
        assert_eq!(map.walls[7].nextwall, 14);
        assert_eq!(map.walls[7].nextsector, 2);
        assert_eq!(map.walls[14].nextwall, 7);
        assert_eq!(map.walls[14].nextsector, 1);

        for index in [2, 7, 9, 14] {
            let wall = &map.walls[index];
            assert_eq!(wall.cstat & CSTAT_WALL_BLOCK, 0);
            assert_eq!(wall.cstat & CSTAT_WALL_BLOCK_HITSCAN, 0);
            assert_eq!(wall.cstat & CSTAT_WALL_MASKED, 0);
            let partner = wall.nextwall as usize;
            let wall_end = map.walls[wall.point2 as usize];
            let partner_end = map.walls[map.walls[partner].point2 as usize];
            assert_eq!((wall.x, wall.y), (partner_end.x, partner_end.y));
            assert_eq!(
                (wall_end.x, wall_end.y),
                (map.walls[partner].x, map.walls[partner].y)
            );
        }
        for (index, wall) in map.walls.iter().enumerate() {
            assert_eq!(wall.picnum, BRICK);
            assert_eq!(wall.lotag, 0);
            assert_eq!(wall.hitag, 0);
            if !portals.contains(&index) {
                assert_eq!(wall.nextwall, NO_WALL);
                assert_eq!(wall.nextsector, NO_SECTOR);
                assert_eq!(wall.cstat, CSTAT_WALL_BLOCK | CSTAT_WALL_BLOCK_HITSCAN);
            }
        }
    }

    #[test]
    fn the_doorway_is_a_three_piece_split_and_rooms_do_not_overlap() {
        let map = two_rooms().unwrap();
        // Room A right side: (8192, 0) -> (8192, 3072) -> (8192, 5120) -> (8192, 8192).
        assert_eq!(map.walls[1].x.get(), 8192);
        assert_eq!(map.walls[1].y.get(), 0);
        assert_eq!(map.walls[2].y.get(), 3072);
        assert_eq!(map.walls[3].y.get(), 5120);
        assert_eq!(map.walls[4].y.get(), 8192);
        // 3 tiles, 2 tiles, 3 tiles. (3072 * 8) >> 10 = 24, (2048 * 8) >> 10 = 16.
        assert_eq!(map.walls[1].xrepeat, 24);
        assert_eq!(map.walls[2].xrepeat, 16);
        assert_eq!(map.walls[3].xrepeat, 24);
        // Corridor length is 4 tiles: (4096 * 8) >> 10 = 32.
        assert_eq!(map.walls[6].xrepeat, 32);

        let room_a = bounds(&map, 0);
        let corridor = bounds(&map, 1);
        let room_b = bounds(&map, 2);
        assert!(!interiors_overlap(room_a, corridor));
        assert!(!interiors_overlap(corridor, room_b));
        assert!(!interiors_overlap(room_a, room_b));
        // Four tiles of corridor between the room interiors.
        assert_eq!(room_b.0 - room_a.2, 4096);

        let start_points = loop_points(&map, 0, 6);
        assert!(point_in_polygon(map.start.x, map.start.y, &start_points));
        assert!(!point_in_polygon(
            map.start.x,
            map.start.y,
            &loop_points(&map, 6, 4)
        ));
        assert!(!point_in_polygon(
            map.start.x,
            map.start.y,
            &loop_points(&map, 10, 6)
        ));
        // A point in the far room is inside that sector and not the start room.
        let far = BuildXy::new(16384);
        let mid_y = BuildXy::new(4096);
        assert!(point_in_polygon(far, mid_y, &loop_points(&map, 10, 6)));
        assert!(!point_in_polygon(far, mid_y, &start_points));
    }

    #[test]
    fn two_rooms_round_trips_and_is_stable() {
        let map = two_rooms().unwrap();
        let bytes = map.write_bytes().unwrap();
        let again = Map::read_bytes(&bytes).unwrap();
        assert_eq!(again, map);
        assert_eq!(again.write_bytes().unwrap(), bytes);
        let second = two_rooms().unwrap().write_bytes().unwrap();
        assert_eq!(bytes, second);
        let expected = HEADER_BYTES
            + 2
            + 3 * SECTOR_BYTES
            + 2
            + 16 * WALL_BYTES
            + 2
            + crate::mapfile::SPRITE_BYTES;
        assert_eq!(bytes.len(), expected);
    }

    fn loop_points(map: &Map, start: usize, count: usize) -> Vec<(BuildXy, BuildXy)> {
        (start..start + count)
            .map(|index| (map.walls[index].x, map.walls[index].y))
            .collect()
    }

    /// (min x, min y, max x, max y) of a sector's wall points.
    fn bounds(map: &Map, sector: usize) -> (i32, i32, i32, i32) {
        let range = &map.sectors[sector];
        let points = loop_points(map, range.wallptr as usize, range.wallnum as usize);
        let min_x = points.iter().map(|point| point.0.get()).min().unwrap();
        let min_y = points.iter().map(|point| point.1.get()).min().unwrap();
        let max_x = points.iter().map(|point| point.0.get()).max().unwrap();
        let max_y = points.iter().map(|point| point.1.get()).max().unwrap();
        (min_x, min_y, max_x, max_y)
    }

    fn interiors_overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
        a.0.max(b.0) < a.2.min(b.2) && a.1.max(b.1) < a.3.min(b.3)
    }
}
