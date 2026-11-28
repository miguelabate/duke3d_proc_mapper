//! Red-wall pairing.
//!
//! A portal is two walls that occupy the same segment and point at each other.
//! Milestone 1 only checks that pairing. Splitting a wall so a doorway can
//! join it (left / portal / right) is milestone 2.
//!
//! Rules verified in `source/duke3d/src/m32common.cpp` (`CheckMapCorruption`):
//! `nextwall` and `nextsector` are both -1, or both set; a set `nextwall` lies
//! in the partner sector's wall range; the two walls are each other's
//! `nextwall`. Endpoint coincidence is the geometry half of the same rule
//! (SPEC.md section 4): the segments must be the same line, reversed.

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
}
