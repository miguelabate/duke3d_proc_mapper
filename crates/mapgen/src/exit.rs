//! The level exit: Duke's nuke button, mounted on a wall.
//!
//! Single-player start stays the map header. The exit is a sprite. Pressing
//! Open (`gamefunc_Open` -> `SK_OPEN` in `player.cpp`) runs `neartag` with
//! tagsearch 1 (`sector.cpp` `P_CheckSectors`). That search only notices a
//! sprite whose lotag is non-zero (`engine.cpp` `neartag`). The button then
//! ends the level when `pal` is 0; a non-zero pal treats lotag as a secret
//! level number (`P_DoFist`). Sources are in `docs/verify.md`.
//!
//! Placement is deterministic. No RNG is drawn here. The caller picks the
//! sector (the farthest room). This module picks the solid wall of that
//! sector whose midpoint is farthest from the start, and sits the sprite
//! one unit in front of that wall so it is in the sector and not on the
//! segment (Mapster32's wall-ornament nudge).

use crate::fixture::NUKEBUTTON;
use crate::mapfile::{
    Sprite, Wall, CSTAT_SPRITE_ALIGNMENT_WALL, CSTAT_SPRITE_BLOCK, CSTAT_SPRITE_ONE_SIDED,
    EXTRA_NONE, MAX_STATUS,
};
use crate::units::{BuildAngle, BuildXy, ScaledZ, Z_PER_PIXEL};

/// `cstat` of a normal exit button.
///
/// Bit 4 is wall alignment, bit 6 is one-sided. Together they are 80, the
/// value on the normal (pal 0) buttons in the shipping maps. Bit 0 is clear:
/// `P_FindWall` hitscans with `CLIPMASK0`, whose sprite mask is bit 0, and
/// the button only arms when that hitscan hits a wall with `overpicnum` 0.
pub const EXIT_CSTAT: u16 = CSTAT_SPRITE_ALIGNMENT_WALL | CSTAT_SPRITE_ONE_SIDED;

/// Lotag on a normal exit. Non-zero, so `neartag` finds the sprite. `-1` is
/// what the shipping maps store for a pal-0 button. Pal stays 0, so this
/// value is not read as a secret level number.
pub const EXIT_LOTAG: i16 = -1;

/// `STAT_DEFAULT`. `A_Spawn` moves picnum 142 to `STAT_MISC`. The file stores
/// 0, which is what `insertsprite` writes and what the shipping maps store.
pub const EXIT_STATNUM: i16 = 0;

/// `insert_sprite_common` default (`build.cpp`).
pub const EXIT_CLIPDIST: u8 = 32;

/// xrepeat and yrepeat.
///
/// Tile 142 is 93 pixels tall (`TILES000.ART`). `spriteheightofsptr` turns
/// that into `(93 * yrepeat) << 2` stored units. A button 8 pixels above an
/// editor-default floor needs yrepeat 24 before that box covers the standing
/// use-ray (eye, eye+8, eye+16). 16, the most common shipping repeat, does
/// not. 24 is a repeat the shipping maps do use. See `docs/verify.md`.
pub const EXIT_REPEAT: u8 = 24;

/// How many editor pixels above the floor the sprite z sits.
///
/// Sprite z is the bottom of the tile unless bit 7 (y-center) is set. The
/// shipping buttons sit 8 pixels above the floor (E1L1, E1L3). Bit 7 is clear
/// in `EXIT_CSTAT`, so z is that bottom.
pub const EXIT_ABOVE_FLOOR_PIXELS: i32 = 8;

/// How far, in Build x/y units, the sprite sits in front of the wall.
///
/// Official maps put a pal-0 nuke button at distance 0 or 1. Mapster32's
/// `correct_ornamented_sprite` (`build.cpp`) places a wall-aligned ornament
/// at the hitscan point, then if `inside()` is not 1, nudges it one unit
/// along the inward normal (`x -= ksgn(dy)`, `y += ksgn(dx)`). `inside()`
/// only short-circuits on a wall *vertex* (`EXACTLY_ON_WALL_POINT`); a
/// midpoint on a horizontal edge of a rectangular sector is not inside, so
/// that nudge is required there.
///
/// Distance 0 sits on the segment. The validator rejects that, and a sprite
/// on the wall line can z-fight. 1 unit is the editor nudge, stays inside
/// the sector, and is visually flush (a tile is 1024 units). `neartag`'s
/// range is 1280 and Duke's `clipdist` is 164, so Open still reaches it.
/// `P_FindWall` still hits the wall behind the button because the sprite
/// does not set `CSTAT_SPRITE_BLOCK`.
pub const EXIT_WALL_INSET: i32 = 1;

/// Why a sector could not take an exit button.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PlaceError {
    #[error("sector {sector} has no solid wall to mount the exit on")]
    NoSolidWall { sector: i16 },
    #[error("wall {wall} is not axis-aligned, so the exit cannot be inset along its normal")]
    NotAxisAligned { wall: usize },
}

/// A nuke button at `(x, y)`, bottom `EXIT_ABOVE_FLOOR_PIXELS` above `floor_z`.
///
/// `angle` is the direction the flat sprite faces (into the room). It must
/// already be in 0..2048; the placement helper only produces those.
pub fn sprite_at(x: BuildXy, y: BuildXy, floor_z: ScaledZ, angle: i16, sectnum: i16) -> Sprite {
    Sprite {
        x,
        y,
        z: button_z(floor_z),
        cstat: EXIT_CSTAT,
        picnum: NUKEBUTTON,
        shade: 0,
        pal: 0,
        clipdist: EXIT_CLIPDIST,
        blend: 0,
        xrepeat: EXIT_REPEAT,
        yrepeat: EXIT_REPEAT,
        xoffset: 0,
        yoffset: 0,
        sectnum,
        statnum: EXIT_STATNUM,
        ang: angle,
        owner: -1,
        xvel: 0,
        yvel: 0,
        zvel: 0,
        lotag: EXIT_LOTAG,
        hitag: 0,
        extra: EXTRA_NONE,
    }
}

/// Stored z of the button bottom: floor minus 8 editor pixels.
pub fn button_z(floor_z: ScaledZ) -> ScaledZ {
    // Floor pixels are `floor_z / 256`. Subtracting before the shift keeps the
    // result on the same scale the editor uses (`<< 8`).
    ScaledZ::from_pixels(floor_z.get() / Z_PER_PIXEL - EXIT_ABOVE_FLOOR_PIXELS)
}

/// Why this sprite is not a usable normal exit, or `None` if the fields match
/// the fixture. Geometry (which sector, on a wall or not) is the validator's
/// job; this only looks at the fields the engine and the fixture require.
pub fn field_defect(sprite: &Sprite, floor_z: ScaledZ) -> Option<&'static str> {
    if sprite.picnum != NUKEBUTTON {
        return Some("picnum is not NUKEBUTTON");
    }
    // A non-zero pal makes `P_DoFist` warp to a secret level instead of ending.
    if sprite.pal != 0 {
        return Some("pal is not 0, so the button opens a secret level");
    }
    // tagsearch 1 ignores a sprite whose lotag is 0.
    if sprite.lotag == 0 {
        return Some("lotag is 0, so neartag will not find the button");
    }
    if sprite.lotag != EXIT_LOTAG {
        return Some("lotag is not the normal-exit value -1");
    }
    // Bit 0 stops `P_FindWall`'s hitscan on the sprite, and the arming check
    // then sees no wall.
    if sprite.cstat & CSTAT_SPRITE_BLOCK != 0 {
        return Some("cstat blocks hitscan, so the use key never arms the button");
    }
    if sprite.cstat != EXIT_CSTAT {
        return Some("cstat is not wall-aligned and one-sided");
    }
    if sprite.statnum != EXIT_STATNUM || sprite.statnum >= MAX_STATUS {
        return Some("statnum is not 0");
    }
    if sprite.xrepeat != EXIT_REPEAT || sprite.yrepeat != EXIT_REPEAT {
        return Some(
            "repeat is not 24, so the use-ray misses the button in an editor-default room",
        );
    }
    if sprite.z != button_z(floor_z) {
        return Some("z is not 8 pixels above the floor");
    }
    if !BuildAngle::new(sprite.ang).is_canonical() {
        return Some("angle is outside 0..2048");
    }
    if sprite.hitag != 0
        || sprite.extra != EXTRA_NONE
        || sprite.owner != -1
        || sprite.shade != 0
        || sprite.clipdist != EXIT_CLIPDIST
        || sprite.xoffset != 0
        || sprite.yoffset != 0
        || sprite.xvel != 0
        || sprite.yvel != 0
        || sprite.zvel != 0
        || sprite.blend != 0
    {
        return Some("a fixture field does not match the editor default");
    }
    None
}

/// Mount a button on the solid wall of one sector farthest from `from`.
///
/// A solid wall is `nextsector < 0`. Portal segments are openings, not a
/// surface to mount on. Among solid walls, the winner is the greatest squared
/// distance from `from` to the wall midpoint. A tie prefers the wall most in
/// front of `facing` (the start angle, as a unit step), then the smallest
/// wall index. The sprite is the midpoint moved one unit (`EXIT_WALL_INSET`)
/// along the inward normal of a clockwise wall, matching Mapster32's nudge.
///
/// `facing` is an axis step such as `(1, 0)` for angle 0. It is only a
/// tie-break, so its length does not have to be 1, but it must not be zero
/// or every tie falls through to the wall index.
pub fn place_in_sector(
    walls: &[Wall],
    wallptr: i16,
    wallnum: i16,
    floor_z: ScaledZ,
    sectnum: i16,
    from: (BuildXy, BuildXy),
    facing: (i32, i32),
) -> Result<Sprite, PlaceError> {
    let start = wallptr as usize;
    let end = start + wallnum as usize;
    let mut best: Option<Mount> = None;

    for index in start..end {
        let wall = &walls[index];
        // An opening is not a wall the player can stand in front of. The
        // shoulders left by a doorway split stay solid and stay candidates.
        if wall.nextsector >= 0 {
            continue;
        }
        let next = wall.point2 as usize;
        let x1 = wall.x.get();
        let y1 = wall.y.get();
        let x2 = walls[next].x.get();
        let y2 = walls[next].y.get();
        let dx = x2 - x1;
        let dy = y2 - y1;
        let (nx, ny, angle) =
            inward_normal(dx, dy).ok_or(PlaceError::NotAxisAligned { wall: index })?;
        let mid_x = x1 + dx / 2;
        let mid_y = y1 + dy / 2;
        // Distance is to the midpoint, not the inset point, so the inset
        // cannot change which wall wins.
        let rel_x = i64::from(mid_x) - i64::from(from.0.get());
        let rel_y = i64::from(mid_y) - i64::from(from.1.get());
        let dist2 = rel_x * rel_x + rel_y * rel_y;
        let facing_dot = rel_x * i64::from(facing.0) + rel_y * i64::from(facing.1);
        let candidate = Mount {
            wall: index,
            dist2,
            facing_dot,
            x: mid_x + nx * EXIT_WALL_INSET,
            y: mid_y + ny * EXIT_WALL_INSET,
            angle,
        };
        if best.as_ref().is_none_or(|prev| candidate.wins_over(prev)) {
            best = Some(candidate);
        }
    }

    let mount = best.ok_or(PlaceError::NoSolidWall { sector: sectnum })?;
    Ok(sprite_at(
        BuildXy::new(mount.x),
        BuildXy::new(mount.y),
        floor_z,
        mount.angle,
        sectnum,
    ))
}

/// Inward unit step and the Build angle that faces that way.
///
/// A clockwise wall has the sector on its right in screen space (+Y down).
/// Rotating the wall direction 90 degrees clockwise is `(-dy, dx)`. The angle
/// is the engine's convention: 0 is +X, then clockwise, 512 per quarter turn
/// (`buildinf.txt`).
pub(crate) fn inward_normal(dx: i32, dy: i32) -> Option<(i32, i32, i16)> {
    if dx == 0 && dy == 0 {
        return None;
    }
    if dx != 0 && dy != 0 {
        return None;
    }
    // signum of a non-zero axis delta is -1 or 1. The other delta is 0.
    let nx = -dy.signum();
    let ny = dx.signum();
    let angle = match (nx, ny) {
        (1, 0) => 0,
        (0, 1) => 512,
        (-1, 0) => 1024,
        (0, -1) => 1536,
        _ => return None,
    };
    Some((nx, ny, angle))
}

struct Mount {
    wall: usize,
    dist2: i64,
    facing_dot: i64,
    x: i32,
    y: i32,
    angle: i16,
}

impl Mount {
    /// Farther midpoint wins. Then the wall more in front of the start facing.
    /// Then the smaller wall index, so a tie does not depend on scan order
    /// beyond the sector's own wall order, which is fixed.
    fn wins_over(&self, prev: &Mount) -> bool {
        self.dist2 > prev.dist2
            || (self.dist2 == prev.dist2 && self.facing_dot > prev.facing_dot)
            || (self.dist2 == prev.dist2
                && self.facing_dot == prev.facing_dot
                && self.wall < prev.wall)
    }
}

/// Room farthest from `start` on the room graph.
///
/// An edge is one room-to-room connection (a corridor is not a node). Distance
/// is the number of edges. A tie goes to the smaller room index. A room the
/// walk never reaches cannot win; the spanning tree makes that unreachable
/// state a bug in the caller, and the start room is the fallback.
pub fn farthest_room(room_count: usize, edges: &[(usize, usize)], start: usize) -> usize {
    if room_count == 0 || start >= room_count {
        return 0;
    }
    let mut adj = vec![Vec::new(); room_count];
    for &(a, b) in edges {
        if a < room_count && b < room_count && a != b {
            adj[a].push(b);
            adj[b].push(a);
        }
    }
    for neighbors in &mut adj {
        neighbors.sort_unstable();
        neighbors.dedup();
    }

    let mut dist = vec![None; room_count];
    let mut queue = std::collections::VecDeque::new();
    dist[start] = Some(0u32);
    queue.push_back(start);
    while let Some(node) = queue.pop_front() {
        let next_dist = dist[node].unwrap_or(0) + 1;
        for &next in &adj[node] {
            if dist[next].is_none() {
                dist[next] = Some(next_dist);
                queue.push_back(next);
            }
        }
    }

    let mut best = start;
    let mut best_dist = 0u32;
    for (index, reached) in dist.iter().enumerate() {
        let Some(d) = reached else {
            continue;
        };
        if *d > best_dist || (*d == best_dist && index < best) {
            best = index;
            best_dist = *d;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapfile::CSTAT_WALL_BLOCK;
    use crate::units::PicNum;

    fn solid(x: i32, y: i32, point2: i16) -> Wall {
        Wall {
            x: BuildXy::new(x),
            y: BuildXy::new(y),
            point2,
            nextwall: -1,
            nextsector: -1,
            cstat: CSTAT_WALL_BLOCK,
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
            extra: EXTRA_NONE,
        }
    }

    /// Clockwise square, 0..10. Wall 1 is the east side.
    fn square() -> Vec<Wall> {
        vec![
            solid(0, 0, 1),
            solid(10, 0, 2),
            solid(10, 10, 3),
            solid(0, 10, 0),
        ]
    }

    #[test]
    fn a_centered_start_facing_plus_x_mounts_the_button_on_the_east_wall() {
        let walls = square();
        let floor = ScaledZ::from_pixels(32);
        let sprite = place_in_sector(
            &walls,
            0,
            4,
            floor,
            0,
            (BuildXy::new(5), BuildXy::new(5)),
            (1, 0),
        )
        .expect("square has solid walls");
        // East midpoint is (10, 5). Inward normal is -X, so the inset moves
        // left and the sprite faces west (1024), toward the player.
        // 1 unit is flush (Mapster32's nudge). 128 floated in playtest.
        assert_eq!(EXIT_WALL_INSET, 1);
        assert_eq!(sprite.x.get(), 10 - EXIT_WALL_INSET);
        assert_eq!(sprite.y.get(), 5);
        assert_eq!(sprite.ang, 1024);
        assert_eq!(sprite.sectnum, 0);
        assert_eq!(sprite.z, button_z(floor));
        assert!(field_defect(&sprite, floor).is_none());
        assert_eq!(sprite.picnum, NUKEBUTTON);
        assert_eq!(sprite.cstat, EXIT_CSTAT);
        assert_eq!(sprite.lotag, -1);
        assert_eq!(sprite.pal, 0);
    }

    #[test]
    fn a_portal_is_not_a_mount_and_the_next_solid_wall_is() {
        let mut walls = square();
        walls[1].nextsector = 1;
        walls[1].nextwall = 4;
        let sprite = place_in_sector(
            &walls,
            0,
            4,
            ScaledZ::from_pixels(32),
            0,
            (BuildXy::new(5), BuildXy::new(5)),
            (1, 0),
        )
        .expect("three solid walls remain");
        // East is a portal. The remaining midpoints are equidistant, and the
        // facing tie-break no longer has an east wall, so the smaller index
        // among the zero-dot walls (north, wall 0) wins over south.
        assert_eq!(sprite.ang, 512, "north wall faces +Y, into the room");
        assert_eq!(sprite.x.get(), 5);
        assert_eq!(sprite.y.get(), EXIT_WALL_INSET);
    }

    #[test]
    fn a_sector_with_only_portals_has_nowhere_to_mount() {
        let mut walls = square();
        for wall in &mut walls {
            wall.nextsector = 1;
            wall.nextwall = 0;
        }
        assert!(matches!(
            place_in_sector(
                &walls,
                0,
                4,
                ScaledZ::from_pixels(32),
                0,
                (BuildXy::new(5), BuildXy::new(5)),
                (1, 0),
            ),
            Err(PlaceError::NoSolidWall { sector: 0 })
        ));
    }

    #[test]
    fn lotag_zero_and_a_nonzero_pal_are_not_a_normal_exit() {
        let floor = ScaledZ::from_pixels(32);
        let mut sprite = sprite_at(BuildXy::new(0), BuildXy::new(0), floor, 0, 0);
        assert!(field_defect(&sprite, floor).is_none());
        sprite.lotag = 0;
        assert_eq!(
            field_defect(&sprite, floor),
            Some("lotag is 0, so neartag will not find the button")
        );
        sprite.lotag = -1;
        sprite.pal = 14;
        assert_eq!(
            field_defect(&sprite, floor),
            Some("pal is not 0, so the button opens a secret level")
        );
    }

    #[test]
    fn farthest_room_follows_graph_distance_and_breaks_ties_by_index() {
        assert_eq!(farthest_room(1, &[], 0), 0);
        // 0 — 1 — 2. Start at 0. The end of the chain wins.
        assert_eq!(farthest_room(3, &[(0, 1), (1, 2)], 0), 2);
        // Start in the middle. Both ends are distance 1; the smaller index wins.
        assert_eq!(farthest_room(3, &[(0, 1), (1, 2)], 1), 0);
        // A star. Every leaf is distance 1. Index 1 beats 2.
        assert_eq!(farthest_room(3, &[(0, 1), (0, 2)], 0), 1);
        // Edge order does not matter, and a repeated edge does not add distance.
        assert_eq!(farthest_room(3, &[(2, 1), (1, 0), (1, 0)], 0), 2);
    }
}
