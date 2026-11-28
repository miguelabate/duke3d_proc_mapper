//! Red-wall pairing and doorway splits.
//!
//! A portal is two walls that occupy the same segment and point at each other.
//! A doorway does not replace a whole room wall: Mapster32's `insertpoint`
//! (`source/build/src/build.cpp`) inserts a vertex and leaves the old wall
//! pointing at the new one. Two insertions turn one wall into three segments
//! in `point2` order: left, portal, right (SPEC.md section 4). The partner
//! wall walks the portal segment backwards.
//!
//! Pairing rules verified in `source/duke3d/src/m32common.cpp`
//! (`CheckMapCorruption` and `walls_are_consistent`): `nextwall` and
//! `nextsector` are both -1, or both set; a set `nextwall` lies in the partner
//! sector's wall range; the two walls are each other's `nextwall`; the
//! endpoints match in reverse (`wall[w2]` is `POINT2(w1)`, and the other way
//! around).

use crate::mapfile::Wall;
use crate::units::BuildXy;

/// `nextwall` / `nextsector` value meaning "no sector on the other side".
/// Ken's `buildinf.txt`: "Index to wall on other side of wall (-1 if there is no sector)".
pub const NO_WALL: i16 = -1;

/// Same sentinel as [`NO_WALL`], stored in `nextsector`.
pub const NO_SECTOR: i16 = -1;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PortalError {
    #[error(
        "wall {wall} has nextwall {nextwall} but nextsector {nextsector} (both must be set, or both -1)"
    )]
    SignMismatch {
        wall: usize,
        nextwall: i16,
        nextsector: i16,
    },
    #[error("wall {wall} nextwall {nextwall} is outside the wall array ({num_walls} walls)")]
    NextWallOutOfRange {
        wall: usize,
        nextwall: i16,
        num_walls: usize,
    },
    #[error(
        "wall {wall} nextsector {nextsector} is outside the sector array ({num_sectors} sectors)"
    )]
    NextSectorOutOfRange {
        wall: usize,
        nextsector: i16,
        num_sectors: usize,
    },
    #[error(
        "wall {wall} nextwall {nextwall} is not in sector {nextsector}'s wall range {range_start}..{range_end}"
    )]
    NextWallOutsideSector {
        wall: usize,
        nextwall: i16,
        nextsector: i16,
        range_start: i16,
        range_end: i16,
    },
    #[error(
        "wall {wall} points at wall {nextwall}, but that wall points back at {back} instead of {wall}"
    )]
    NotReciprocal {
        wall: usize,
        nextwall: i16,
        back: i16,
    },
    #[error("wall {wall} and its partner {nextwall} do not share the same reversed endpoints")]
    EndpointsDiffer { wall: usize, nextwall: i16 },
}

/// Every wall is either solid (`next*` = -1) or one half of a reciprocal portal.
///
/// `sector_wall_ranges[s]` is `(wallptr, wallptr + wallnum)` for sector `s`.
/// The caller has already rejected sectors whose ranges fall outside `walls`.
pub fn check_portals(walls: &[Wall], sector_wall_ranges: &[(i16, i16)]) -> Result<(), PortalError> {
    for (i, wall) in walls.iter().enumerate() {
        let nextwall = wall.nextwall;
        let nextsector = wall.nextsector;
        if (nextwall < 0) != (nextsector < 0) {
            return Err(PortalError::SignMismatch {
                wall: i,
                nextwall,
                nextsector,
            });
        }
        if nextwall < 0 {
            continue;
        }

        let partner = usize::try_from(nextwall).map_err(|_| PortalError::NextWallOutOfRange {
            wall: i,
            nextwall,
            num_walls: walls.len(),
        })?;
        if partner >= walls.len() {
            return Err(PortalError::NextWallOutOfRange {
                wall: i,
                nextwall,
                num_walls: walls.len(),
            });
        }
        let sector_index =
            usize::try_from(nextsector).map_err(|_| PortalError::NextSectorOutOfRange {
                wall: i,
                nextsector,
                num_sectors: sector_wall_ranges.len(),
            })?;
        let Some(&(range_start, range_end)) = sector_wall_ranges.get(sector_index) else {
            return Err(PortalError::NextSectorOutOfRange {
                wall: i,
                nextsector,
                num_sectors: sector_wall_ranges.len(),
            });
        };
        if nextwall < range_start || nextwall >= range_end {
            return Err(PortalError::NextWallOutsideSector {
                wall: i,
                nextwall,
                nextsector,
                range_start,
                range_end,
            });
        }

        let Ok(wall_index) = i16::try_from(i) else {
            // A v7 wall index fits in i16 (the limit is 8192). A larger index
            // cannot be a reciprocal partner of a 16-bit nextwall.
            return Err(PortalError::NotReciprocal {
                wall: i,
                nextwall,
                back: walls[partner].nextwall,
            });
        };
        let back = walls[partner].nextwall;
        if back != wall_index {
            return Err(PortalError::NotReciprocal {
                wall: i,
                nextwall,
                back,
            });
        }
        if !endpoints_reversed(walls, i, partner) {
            return Err(PortalError::EndpointsDiffer { wall: i, nextwall });
        }
    }
    Ok(())
}

/// The two portal walls must be the same segment walked in opposite directions.
fn endpoints_reversed(walls: &[Wall], wall: usize, partner: usize) -> bool {
    let Some(wall_end) = point2_index(walls, wall) else {
        return false;
    };
    let Some(partner_end) = point2_index(walls, partner) else {
        return false;
    };
    same_point(
        walls[wall].x,
        walls[wall].y,
        walls[partner_end].x,
        walls[partner_end].y,
    ) && same_point(
        walls[wall_end].x,
        walls[wall_end].y,
        walls[partner].x,
        walls[partner].y,
    )
}

fn point2_index(walls: &[Wall], wall: usize) -> Option<usize> {
    let next = usize::try_from(walls[wall].point2).ok()?;
    (next < walls.len()).then_some(next)
}

fn same_point(ax: BuildXy, ay: BuildXy, bx: BuildXy, by: BuildXy) -> bool {
    ax == bx && ay == by
}

/// One piece of a wall after a doorway split, in `point2` order.
///
/// A Build wall stores only its start. The end is the next wall's start
/// (`buildinf.txt`: "get right side from next wall's left side").
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SplitSegment {
    pub start: (BuildXy, BuildXy),
    pub end: (BuildXy, BuildXy),
}

impl SplitSegment {
    /// The same segment walked the other way.
    ///
    /// The partner of a portal must use this. `walls_are_consistent` in
    /// `m32common.cpp` requires each wall's start to be the other's end.
    pub fn reversed(self) -> Self {
        Self {
            start: self.end,
            end: self.start,
        }
    }
}

/// A room wall split so a doorway can join it.
///
/// `left` / `portal` / `right` are in the original wall's direction, which is
/// what SPEC.md calls the three segments. "Left" is not screen-left: on a
/// wall walked upward, `left` is the piece encountered first.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WallSplit {
    pub left: SplitSegment,
    pub portal: SplitSegment,
    pub right: SplitSegment,
}

/// Why a doorway split was rejected. These are programmer/layout errors, not
/// bad map files: the points do not describe three positive axis-aligned pieces.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SplitError {
    #[error("wall from ({x0}, {y0}) to ({x1}, {y1}) is not a non-zero axis-aligned segment")]
    NotAxisAligned { x0: i32, y0: i32, x1: i32, y1: i32 },
    #[error("portal {which} endpoint ({x}, {y}) is not on the wall segment")]
    PortalOffWall { which: &'static str, x: i32, y: i32 },
    #[error("portal from ({x0}, {y0}) to ({x1}, {y1}) is backwards along the wall")]
    PortalReversed { x0: i32, y0: i32, x1: i32, y1: i32 },
    #[error(
        "portal from ({x0}, {y0}) to ({x1}, {y1}) does not sit strictly inside the wall (left, portal, and right must all have length)"
    )]
    PortalNotInterior { x0: i32, y0: i32, x1: i32, y1: i32 },
}

/// Split one axis-aligned wall into left, portal, and right.
///
/// v1 geometry is axis-aligned (SPEC.md section 4), so the doorway lies on a
/// horizontal or vertical segment. The portal endpoints must be on that
/// segment, in the same direction, and strictly between the wall's ends.
/// Touching an end would drop a piece; Mapster32 still inserts the point, but
/// a zero-length wall is not a doorway.
///
/// This is the geometry of two `insertpoint` calls (`build.cpp`
/// `do_insertpoint`): each call adds a vertex and leaves the previous wall's
/// `point2` aimed at it. The caller emits the three segments as three walls.
pub fn split_axis_aligned_wall(
    start: (BuildXy, BuildXy),
    end: (BuildXy, BuildXy),
    portal_start: (BuildXy, BuildXy),
    portal_end: (BuildXy, BuildXy),
) -> Result<WallSplit, SplitError> {
    let axis = wall_axis(start, end)?;
    let start_t = coord_on(axis, start);
    let end_t = coord_on(axis, end);
    let portal_start_t = portal_param(axis, start, end, portal_start, "start")?;
    let portal_end_t = portal_param(axis, start, end, portal_end, "end")?;

    if !same_direction(start_t, end_t, portal_start_t, portal_end_t) {
        return Err(SplitError::PortalReversed {
            x0: portal_start.0.get(),
            y0: portal_start.1.get(),
            x1: portal_end.0.get(),
            y1: portal_end.1.get(),
        });
    }
    // Strictly inside: each of the three pieces has a non-zero span. A portal
    // that starts on the wall's first point would make `left` zero-length.
    if !strictly_between(start_t, end_t, portal_start_t, portal_end_t) {
        return Err(SplitError::PortalNotInterior {
            x0: portal_start.0.get(),
            y0: portal_start.1.get(),
            x1: portal_end.0.get(),
            y1: portal_end.1.get(),
        });
    }

    Ok(WallSplit {
        left: SplitSegment {
            start,
            end: portal_start,
        },
        portal: SplitSegment {
            start: portal_start,
            end: portal_end,
        },
        right: SplitSegment {
            start: portal_end,
            end,
        },
    })
}

/// Which coordinate varies along an axis-aligned wall.
#[derive(Clone, Copy)]
enum Axis {
    /// Horizontal wall: x varies, y is constant.
    Horizontal,
    /// Vertical wall: y varies, x is constant.
    Vertical,
}

fn wall_axis(start: (BuildXy, BuildXy), end: (BuildXy, BuildXy)) -> Result<Axis, SplitError> {
    let dx = end.0.get() - start.0.get();
    let dy = end.1.get() - start.1.get();
    if dx != 0 && dy == 0 {
        Ok(Axis::Horizontal)
    } else if dy != 0 && dx == 0 {
        Ok(Axis::Vertical)
    } else {
        Err(SplitError::NotAxisAligned {
            x0: start.0.get(),
            y0: start.1.get(),
            x1: end.0.get(),
            y1: end.1.get(),
        })
    }
}

fn coord_on(axis: Axis, point: (BuildXy, BuildXy)) -> i32 {
    match axis {
        Axis::Horizontal => point.0.get(),
        Axis::Vertical => point.1.get(),
    }
}

fn constant_on(axis: Axis, point: (BuildXy, BuildXy)) -> i32 {
    match axis {
        Axis::Horizontal => point.1.get(),
        Axis::Vertical => point.0.get(),
    }
}

/// The portal point's varying coordinate, if it lies on the closed wall segment.
fn portal_param(
    axis: Axis,
    start: (BuildXy, BuildXy),
    end: (BuildXy, BuildXy),
    point: (BuildXy, BuildXy),
    which: &'static str,
) -> Result<i32, SplitError> {
    if constant_on(axis, point) != constant_on(axis, start) {
        return Err(SplitError::PortalOffWall {
            which,
            x: point.0.get(),
            y: point.1.get(),
        });
    }
    let t = coord_on(axis, point);
    let start_t = coord_on(axis, start);
    let end_t = coord_on(axis, end);
    let low = start_t.min(end_t);
    let high = start_t.max(end_t);
    if t < low || t > high {
        return Err(SplitError::PortalOffWall {
            which,
            x: point.0.get(),
            y: point.1.get(),
        });
    }
    Ok(t)
}

/// Both portal params are on the wall and ordered with the wall, not against it.
fn same_direction(start_t: i32, end_t: i32, portal_start_t: i32, portal_end_t: i32) -> bool {
    if end_t > start_t {
        portal_start_t <= portal_end_t
    } else {
        portal_start_t >= portal_end_t
    }
}

fn strictly_between(start_t: i32, end_t: i32, portal_start_t: i32, portal_end_t: i32) -> bool {
    if end_t > start_t {
        start_t < portal_start_t && portal_start_t < portal_end_t && portal_end_t < end_t
    } else {
        start_t > portal_start_t && portal_start_t > portal_end_t && portal_end_t > end_t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::{BuildXy, PicNum};

    fn wall(x: i32, y: i32, point2: i16, nextwall: i16, nextsector: i16) -> Wall {
        Wall {
            x: BuildXy::new(x),
            y: BuildXy::new(y),
            point2,
            nextwall,
            nextsector,
            cstat: 0,
            picnum: PicNum::new(1),
            overpicnum: PicNum::new(0),
            shade: 0,
            pal: 0,
            xrepeat: 8,
            yrepeat: 8,
            xpanning: 0,
            ypanning: 0,
            lotag: 0,
            hitag: 0,
            extra: -1,
        }
    }

    #[test]
    fn solid_walls_are_paired() {
        let walls = vec![
            wall(0, 0, 1, NO_WALL, NO_SECTOR),
            wall(10, 0, 0, NO_WALL, NO_SECTOR),
        ];
        assert_eq!(check_portals(&walls, &[(0, 2)]), Ok(()));
    }

    #[test]
    fn a_portal_must_point_back_along_the_same_segment() {
        // Two sectors sharing the edge x=10. Wall 1 is (10,0)->(10,10);
        // wall 4 is (10,10)->(10,0). Same segment, opposite directions.
        let mut walls = vec![
            wall(0, 0, 1, NO_WALL, NO_SECTOR),
            wall(10, 0, 2, 4, 1),
            wall(10, 10, 3, NO_WALL, NO_SECTOR),
            wall(0, 10, 0, NO_WALL, NO_SECTOR),
            wall(10, 10, 5, 1, 0),
            wall(10, 0, 6, NO_WALL, NO_SECTOR),
            wall(20, 0, 7, NO_WALL, NO_SECTOR),
            wall(20, 10, 4, NO_WALL, NO_SECTOR),
        ];
        let ranges = [(0, 4), (4, 8)];
        assert_eq!(check_portals(&walls, &ranges), Ok(()));

        walls[1].nextwall = NO_WALL;
        assert!(matches!(
            check_portals(&walls, &ranges),
            Err(PortalError::SignMismatch { wall: 1, .. })
        ));
    }

    #[test]
    fn a_one_sided_pointer_is_rejected() {
        let walls = vec![wall(0, 0, 0, 0, NO_SECTOR)];
        assert!(matches!(
            check_portals(&walls, &[(0, 1)]),
            Err(PortalError::SignMismatch { .. })
        ));
    }

    fn xy(x: i32, y: i32) -> (BuildXy, BuildXy) {
        (BuildXy::new(x), BuildXy::new(y))
    }

    #[test]
    fn a_downward_wall_splits_into_left_portal_right() {
        // Wall walked +Y (down the screen). Portal sits strictly inside it.
        let split = split_axis_aligned_wall(xy(10, 0), xy(10, 10), xy(10, 3), xy(10, 7))
            .expect("interior doorway");
        assert_eq!(
            split.left,
            SplitSegment {
                start: xy(10, 0),
                end: xy(10, 3)
            }
        );
        assert_eq!(
            split.portal,
            SplitSegment {
                start: xy(10, 3),
                end: xy(10, 7)
            }
        );
        assert_eq!(
            split.right,
            SplitSegment {
                start: xy(10, 7),
                end: xy(10, 10)
            }
        );
        // The partner walks the portal backwards, which is what `nextwall` needs.
        assert_eq!(
            split.portal.reversed(),
            SplitSegment {
                start: xy(10, 7),
                end: xy(10, 3)
            }
        );
    }

    #[test]
    fn an_upward_wall_splits_in_wall_order_not_screen_order() {
        // Clockwise left side of a room: the wall is walked upward, so the
        // first piece is the lower one. "Left" means first in `point2` order.
        let split = split_axis_aligned_wall(xy(12, 8), xy(12, 0), xy(12, 5), xy(12, 3))
            .expect("upward doorway");
        assert_eq!(split.left.start, xy(12, 8));
        assert_eq!(split.left.end, xy(12, 5));
        assert_eq!(split.portal.start, xy(12, 5));
        assert_eq!(split.portal.end, xy(12, 3));
        assert_eq!(split.right.start, xy(12, 3));
        assert_eq!(split.right.end, xy(12, 0));
    }

    #[test]
    fn a_horizontal_wall_splits_the_same_way() {
        let split = split_axis_aligned_wall(xy(0, 4), xy(10, 4), xy(2, 4), xy(6, 4))
            .expect("horizontal doorway");
        assert_eq!(split.left.end, split.portal.start);
        assert_eq!(split.portal.end, split.right.start);
        assert_eq!(split.portal.reversed().start, xy(6, 4));
    }

    #[test]
    fn a_split_portal_pairs_with_its_reverse() {
        let split = split_axis_aligned_wall(xy(10, 0), xy(10, 10), xy(10, 3), xy(10, 7)).unwrap();
        let back = split.portal.reversed();
        // Sector 0 is the split wall plus the rest of a rectangle. Sector 1 is
        // a clockwise box on the far side; its last wall is the reversed portal.
        // `point2` of that wall is the box's first wall, whose x/y is the
        // portal's start, so the two segments coincide.
        let walls = paired_from_split(&split, &back);
        assert_eq!(check_portals(&walls, &[(0, 6), (6, 10)]), Ok(()));
        assert_eq!(walls[2].nextwall, 9);
        assert_eq!(walls[9].nextwall, 2);
        assert_eq!(walls[9].x, back.start.0);
        assert_eq!(walls[9].y, back.start.1);
        assert_eq!(walls[walls[9].point2 as usize].x, back.end.0);
        assert_eq!(walls[walls[9].point2 as usize].y, back.end.1);
    }

    #[test]
    fn a_portal_off_the_wall_or_not_strictly_inside_is_rejected() {
        let start = xy(10, 0);
        let end = xy(10, 10);
        assert!(matches!(
            split_axis_aligned_wall(start, end, xy(11, 3), xy(11, 7)),
            Err(SplitError::PortalOffWall { which: "start", .. })
        ));
        assert!(matches!(
            split_axis_aligned_wall(start, end, xy(10, 3), xy(10, 12)),
            Err(SplitError::PortalOffWall { which: "end", .. })
        ));
        assert!(matches!(
            split_axis_aligned_wall(start, end, xy(10, 7), xy(10, 3)),
            Err(SplitError::PortalReversed { .. })
        ));
        // Touching the wall's start drops the left piece.
        assert!(matches!(
            split_axis_aligned_wall(start, end, xy(10, 0), xy(10, 4)),
            Err(SplitError::PortalNotInterior { .. })
        ));
        assert!(matches!(
            split_axis_aligned_wall(start, end, xy(10, 4), xy(10, 4)),
            Err(SplitError::PortalNotInterior { .. })
        ));
        assert!(matches!(
            split_axis_aligned_wall(xy(0, 0), xy(1, 1), xy(0, 0), xy(1, 1)),
            Err(SplitError::NotAxisAligned { .. })
        ));
        assert!(matches!(
            split_axis_aligned_wall(xy(0, 0), xy(0, 0), xy(0, 0), xy(0, 0)),
            Err(SplitError::NotAxisAligned { .. })
        ));
    }

    /// Two sectors sharing the split portal. Sector 0 is a 10x10 square with
    /// the right wall split. Sector 1 is a clockwise box on the far side; its
    /// last wall starts at the reversed portal and ends at the portal start.
    fn paired_from_split(split: &WallSplit, back: &SplitSegment) -> Vec<Wall> {
        vec![
            wall(0, 0, 1, NO_WALL, NO_SECTOR),
            wall(
                split.left.start.0.get(),
                split.left.start.1.get(),
                2,
                NO_WALL,
                NO_SECTOR,
            ),
            wall(
                split.portal.start.0.get(),
                split.portal.start.1.get(),
                3,
                9,
                1,
            ),
            wall(
                split.right.start.0.get(),
                split.right.start.1.get(),
                4,
                NO_WALL,
                NO_SECTOR,
            ),
            wall(10, 10, 5, NO_WALL, NO_SECTOR),
            wall(0, 10, 0, NO_WALL, NO_SECTOR),
            // Far box, clockwise: (10,3) -> (14,3) -> (14,7) -> (10,7) -> (10,3).
            wall(back.end.0.get(), back.end.1.get(), 7, NO_WALL, NO_SECTOR),
            wall(14, 3, 8, NO_WALL, NO_SECTOR),
            wall(14, 7, 9, NO_WALL, NO_SECTOR),
            wall(back.start.0.get(), back.start.1.get(), 6, 2, 0),
        ]
    }
}
