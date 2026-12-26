//! Incremental validator.
//!
//! SPEC.md section 8: a map is returned only if it passes the checks enabled
//! for the current milestone. Do not weaken a check once it is enabled.
//!
//! Milestone 1: closed loops, reciprocal portals, limits, winding, and a
//! consistent header start (sector index in range, start xy inside that
//! sector, start z between the floor and the ceiling).
//!
//! Milestone 2 keeps those checks and adds portal-graph reachability: every
//! sector must be reachable from the start sector by walking `nextsector`.
//! That is how both rooms of the corridor map are required to be reachable.
//! Key-before-lock is still milestone 8.
//!
//! Milestone 4 is the first one that places a sprite (the nuke-button exit),
//! so sprite checks turn on here: each sprite's `sectnum` is the sector that
//! contains its xy, the point is not on a wall segment, and z is inside the
//! sector's vertical span (on the floor is allowed, for later floor sprites;
//! above the ceiling or below the floor is not). A generated map must also
//! contain one usable normal exit, and the portal walk from the start must
//! reach that exit's sector. The all-sector walk is not removed.
//!
//! Struct sizes are asserted by the mapfile tests; this function checks the
//! counts and the geometry those bytes describe.

use std::collections::BTreeMap;

use crate::catalog::KeyColor;
use crate::exit;
use crate::fixture::{
    ACCESSCARD, ACCESSSWITCH, ACCESSSWITCH2, ACTIVATOR, ACTIVATORLOCKED, NUKEBUTTON,
    ST_CEILING_DOOR,
};
use crate::geometry::{clockdir, point_in_polygon, point_on_boundary, ClockDir};
use crate::mapfile::{
    Map, MAP_VERSION, MAX_SECTORS, MAX_SPRITES, MAX_STATUS, MAX_TILES, MAX_WALLS,
};
use crate::populate::MIN_SPRITE_SPACING;
use crate::portals::{self, PortalError};

/// Extra facts the validator needs that are not stored in a v7 map.
///
/// `tile_heights` maps a sprite picnum to its ART pixel height
/// (`tilesiz[picnum].y`). It lets the ceiling-clearance check know the
/// rendered height of decor without hardcoding game asset numbers. The
/// generator builds it from the loaded catalog's decor entries.
#[derive(Clone, Copy, Debug, Default)]
pub struct ValidationContext<'a> {
    pub tile_heights: Option<&'a BTreeMap<i16, u32>>,
    /// Picnums the loaded catalog uses for `kind = "key"` pickups. `None`
    /// recognizes the verified `ACCESSCARD` fixture picnum.
    pub key_picnums: Option<&'a [i16]>,
}

/// Why a map failed the milestone 1 checks.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ValidationError {
    #[error("map version {found} is not 7")]
    BadVersion { found: i32 },
    #[error("map has {count} {kind}, which exceeds the classic v7 limit of {limit}")]
    LimitExceeded {
        kind: &'static str,
        count: usize,
        limit: usize,
    },
    #[error("map has no sectors")]
    NoSectors,
    #[error(
        "sector {sector} wallptr {wallptr} is not packed at {expected} (walls must be contiguous from 0)"
    )]
    WallsNotPacked {
        sector: usize,
        wallptr: i16,
        expected: i16,
    },
    #[error("sector wall counts sum to {sum}, but the map has {num_walls} walls")]
    WallCountMismatch { sum: i32, num_walls: usize },
    #[error("sector {sector} has a negative wallptr or wallnum")]
    NegativeWallRange { sector: usize },
    #[error("sector {sector} wall range ends at {end}, past {num_walls} walls")]
    WallRangePastEnd {
        sector: usize,
        end: i32,
        num_walls: usize,
    },
    #[error("sector {sector} has ceiling z {ceiling_z} that is not above floor z {floor_z}")]
    CeilingNotAboveFloor {
        sector: usize,
        ceiling_z: i32,
        floor_z: i32,
    },
    #[error("sector {sector} wall {wall} point2 {point2} leaves the sector")]
    Point2OutOfRange {
        sector: usize,
        wall: usize,
        point2: i16,
    },
    #[error("sector {sector} wall loop is not a set of closed cycles")]
    OpenLoop { sector: usize },
    #[error("sector {sector} has a loop of {walls} walls (a closed loop needs at least 3)")]
    LoopTooSmall { sector: usize, walls: usize },
    #[error("sector {sector} has no clockwise outer loop")]
    NoOuterLoop { sector: usize },
    #[error("sector {sector} has more than one clockwise outer loop")]
    MultipleOuterLoops { sector: usize },
    #[error("sector {sector} outer loop is not clockwise in Build screen coordinates")]
    Winding { sector: usize },
    #[error(transparent)]
    Portal(#[from] PortalError),
    #[error("start sector {sector} is outside 0..{num_sectors}")]
    StartSectorOutOfRange { sector: i16, num_sectors: usize },
    #[error("start angle {angle} is outside 0..2048")]
    StartAngle { angle: i16 },
    #[error(
        "start z {z} is not strictly between ceiling {ceiling_z} and floor {floor_z} (z grows downward)"
    )]
    StartZ {
        z: i32,
        ceiling_z: i32,
        floor_z: i32,
    },
    #[error("start position ({x}, {y}) is outside sector {sector}")]
    StartOutside { x: i32, y: i32, sector: usize },
    #[error("sector {sector} is not reachable from start sector {start} through portals")]
    Unreachable { sector: usize, start: i16 },
    #[error("picnum {picnum} on {what} is outside 0..{max_tiles}")]
    PicNumOutOfRange {
        what: &'static str,
        picnum: i16,
        max_tiles: i32,
    },
    #[error("sprite {sprite} sectnum {sectnum} is outside 0..{num_sectors}")]
    SpriteSectorOutOfRange {
        sprite: usize,
        sectnum: i16,
        num_sectors: usize,
    },
    #[error("sprite {sprite} claims sector {claimed}, but its position is in sector {found}")]
    SpriteWrongSector {
        sprite: usize,
        claimed: i16,
        found: usize,
    },
    #[error("sprite {sprite} at ({x}, {y}) is outside every sector")]
    SpriteOutside { sprite: usize, x: i32, y: i32 },
    #[error("sprite {sprite} at ({x}, {y}) lies on a wall of sector {sector}")]
    SpriteOnWall {
        sprite: usize,
        x: i32,
        y: i32,
        sector: usize,
    },
    #[error(
        "sprite {sprite} z {z} is outside sector {sector} (ceiling {ceiling_z}, floor {floor_z}; z grows downward)"
    )]
    SpriteZ {
        sprite: usize,
        sector: usize,
        z: i32,
        ceiling_z: i32,
        floor_z: i32,
    },
    #[error("sprite {sprite} statnum {statnum} is outside 0..{max_status}")]
    SpriteStatnum {
        sprite: usize,
        statnum: i16,
        max_status: i16,
    },
    #[error("sprites {a} and {b} are closer than the minimum spacing of {min} Build units")]
    SpriteSpacing { a: usize, b: usize, min: i32 },
    #[error(
        "sprite {sprite} rendered top z {top} pokes above sector {sector} ceiling z {ceiling_z}"
    )]
    SpriteCeilingClearance {
        sprite: usize,
        sector: usize,
        top: i64,
        ceiling_z: i32,
    },
    #[error("map has no level exit (a NUKEBUTTON sprite the player can use)")]
    MissingExit,
    #[error("exit sprite {sprite} is not a usable nuke button: {reason}")]
    ExitMalformed { sprite: usize, reason: &'static str },
    #[error("exit in sector {sector} is not reachable from start sector {start} through portals")]
    ExitUnreachable { sector: usize, start: i16 },
    #[error(
        "exit sector {exit_sector} is not reachable from start sector {start} once locked doors require their keys"
    )]
    LockedExitUnreachable { exit_sector: usize, start: i16 },
    #[error(
        "key sprite {sprite} in sector {sector} (palette {palette}) is unreachable before its lock or at all"
    )]
    KeyUnreachable {
        sprite: usize,
        sector: usize,
        palette: u8,
    },
    #[error(
        "locked door sector {sector} needs palette {palette} but no matching key sprite exists"
    )]
    MissingKeyForLock { sector: usize, palette: u8 },
    #[error(
        "ACTIVATORLOCKED sprite {sprite} in sector {sector} has lotag {tag} with no matching ACCESSSWITCH wall/sprite"
    )]
    DoorLockWithoutSwitch {
        sprite: usize,
        sector: usize,
        tag: i16,
    },
    #[error("ACTIVATORLOCKED sprite {sprite} sits in sector {sector}, which is not a door sector")]
    ActivatorLockedOutsideDoor { sprite: usize, sector: usize },
    #[error("could not place the level exit: {0}")]
    ExitPlacement(String),
}

/// Run the milestone 1 checks. Returns the same map only by not erroring;
/// callers that build maps should refuse to return one when this fails.
pub fn validate(map: &Map) -> Result<(), ValidationError> {
    validate_with_context(map, &ValidationContext::default())
}

/// Like [`validate`], with extra tile-height facts from a loaded catalog.
pub fn validate_with_context(
    map: &Map,
    context: &ValidationContext<'_>,
) -> Result<(), ValidationError> {
    if map.version != MAP_VERSION {
        return Err(ValidationError::BadVersion { found: map.version });
    }
    check_limit(map.sectors.len(), MAX_SECTORS, "sectors")?;
    check_limit(map.walls.len(), MAX_WALLS, "walls")?;
    check_limit(map.sprites.len(), MAX_SPRITES, "sprites")?;
    if map.sectors.is_empty() {
        return Err(ValidationError::NoSectors);
    }

    let mut expected_wallptr = 0i32;
    let mut ranges = Vec::with_capacity(map.sectors.len());
    for (index, sector) in map.sectors.iter().enumerate() {
        if sector.wallptr < 0 || sector.wallnum < 0 {
            return Err(ValidationError::NegativeWallRange { sector: index });
        }
        if i32::from(sector.wallptr) != expected_wallptr {
            return Err(ValidationError::WallsNotPacked {
                sector: index,
                wallptr: sector.wallptr,
                expected: expected_wallptr as i16,
            });
        }
        let end = expected_wallptr + i32::from(sector.wallnum);
        if end > i32::try_from(map.walls.len()).unwrap_or(i32::MAX) {
            return Err(ValidationError::WallRangePastEnd {
                sector: index,
                end,
                num_walls: map.walls.len(),
            });
        }
        // Build z grows downward, so a walkable sector has ceiling_z < floor_z.
        // A closed ST_20 ceiling door is the one structural exception: its
        // ceiling rests on the floor (`ceilingz == floorz`); it opens upward
        // when used. A door with ceiling below floor (inverted) still fails.
        let closed_door =
            is_door_lotag(sector.lotag) && sector.ceiling_z.get() == sector.floor_z.get();
        if sector.ceiling_z.get() > sector.floor_z.get()
            || (sector.ceiling_z.get() == sector.floor_z.get() && !closed_door)
        {
            return Err(ValidationError::CeilingNotAboveFloor {
                sector: index,
                ceiling_z: sector.ceiling_z.get(),
                floor_z: sector.floor_z.get(),
            });
        }
        check_picnum(sector.ceiling_picnum.get(), "ceiling")?;
        check_picnum(sector.floor_picnum.get(), "floor")?;
        ranges.push((sector.wallptr, end as i16));
        expected_wallptr = end;
    }
    if expected_wallptr as usize != map.walls.len() {
        return Err(ValidationError::WallCountMismatch {
            sum: expected_wallptr,
            num_walls: map.walls.len(),
        });
    }

    for (index, _) in map.sectors.iter().enumerate() {
        check_loops(map, index)?;
    }
    for wall in &map.walls {
        check_picnum(wall.picnum.get(), "wall")?;
        check_picnum(wall.overpicnum.get(), "wall overpic")?;
    }
    portals::check_portals(&map.walls, &ranges)?;
    check_start(map)?;
    // Sprites first, so a button sitting on a wall or in the wrong sector is
    // reported as that, not as a missing exit. The exit's sector is then the
    // target of the portal walk.
    check_sprites(map, context)?;
    let exit_sector = check_exit(map)?;
    // After portals and the start sector are known to be consistent. A sector
    // with no `nextsector` link back to the start cannot be walked into. The
    // exit check is the milestone 4 rule; the all-sector check stays.
    check_reachable(map, exit_sector)?;
    // Milestone 8: every key must be reachable before any door locked by that
    // key, and the exit must remain reachable once keys are collected.
    check_key_before_lock(map, exit_sector, context)?;
    Ok(())
}

fn is_door_lotag(lotag: i16) -> bool {
    (lotag & 0xff) == ST_CEILING_DOOR
}

fn key_color_from_palette(pal: u8) -> Option<KeyColor> {
    [KeyColor::Blue, KeyColor::Red, KeyColor::Yellow]
        .into_iter()
        .find(|color| color.palette() == pal)
}

/// Key-before-lock validation (SPEC.md section 8.4).
///
/// Door locks are discovered from the engine wiring we generate: a door
/// sector containing an `ACTIVATORLOCKED` sprite whose `lotag` matches an
/// `ACCESSSWITCH` wall/sprite, whose `pal` names the key color. Keys are
/// sprites with a catalog key picnum and a valid key palette. A progressive
/// graph search from the player start may cross a locked door only after a
/// key of its color has been reached; it must reach every key and the exit.
fn check_key_before_lock(
    map: &Map,
    exit_sector: usize,
    context: &ValidationContext<'_>,
) -> Result<(), ValidationError> {
    let default_key_picnums = [ACCESSCARD.get()];
    let key_picnums: &[i16] = context.key_picnums.unwrap_or(&default_key_picnums);

    // tag -> key color from ACCESSSWITCH walls and sprites.
    let mut switch_colors: BTreeMap<i16, KeyColor> = BTreeMap::new();
    for wall in &map.walls {
        if (wall.picnum == ACCESSSWITCH || wall.picnum == ACCESSSWITCH2) && wall.lotag != 0 {
            if let Some(color) = key_color_from_palette(wall.pal) {
                switch_colors.entry(wall.lotag).or_insert(color);
            }
        }
    }
    for sprite in &map.sprites {
        if (sprite.picnum == ACCESSSWITCH || sprite.picnum == ACCESSSWITCH2) && sprite.lotag != 0 {
            if let Some(color) = key_color_from_palette(sprite.pal) {
                switch_colors.entry(sprite.lotag).or_insert(color);
            }
        }
    }

    // Door sector -> lock color via ACTIVATORLOCKED sprites.
    let mut door_locks: BTreeMap<usize, KeyColor> = BTreeMap::new();
    for (index, sprite) in map.sprites.iter().enumerate() {
        if sprite.picnum != ACTIVATORLOCKED {
            continue;
        }
        let sector = sprite.sectnum as usize;
        if !is_door_lotag(map.sectors[sector].lotag) {
            return Err(ValidationError::ActivatorLockedOutsideDoor {
                sprite: index,
                sector,
            });
        }
        let Some(&color) = switch_colors.get(&sprite.lotag) else {
            return Err(ValidationError::DoorLockWithoutSwitch {
                sprite: index,
                sector,
                tag: sprite.lotag,
            });
        };
        door_locks.insert(sector, color);
    }

    struct KeySprite {
        sprite: usize,
        sector: usize,
        color: KeyColor,
    }
    let mut keys = Vec::new();
    for (index, sprite) in map.sprites.iter().enumerate() {
        if !key_picnums.contains(&sprite.picnum.get()) {
            continue;
        }
        if let Some(color) = key_color_from_palette(sprite.pal) {
            keys.push(KeySprite {
                sprite: index,
                sector: sprite.sectnum as usize,
                color,
            });
        }
    }

    if door_locks.is_empty() && keys.is_empty() {
        return Ok(());
    }
    // A locked door with no key of its color anywhere is malformed even if
    // an alternate route reaches the exit.
    for (&sector, &color) in &door_locks {
        if !keys.iter().any(|key| key.color == color) {
            return Err(ValidationError::MissingKeyForLock {
                sector,
                palette: color.palette(),
            });
        }
    }

    let reachable_with = |collected: &[KeyColor]| -> Vec<bool> {
        let sector_count = map.sectors.len();
        let start = map.start.sector as usize;
        let mut seen = vec![false; sector_count];
        if start >= sector_count {
            return seen;
        }
        seen[start] = true;
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(start);
        while let Some(sector_index) = queue.pop_front() {
            let sector = &map.sectors[sector_index];
            let begin = sector.wallptr as usize;
            let end = begin + sector.wallnum as usize;
            for wall in &map.walls[begin..end] {
                if wall.nextsector < 0 {
                    continue;
                }
                let next = wall.nextsector as usize;
                if next >= sector_count || seen[next] {
                    continue;
                }
                if let Some(lock_color) = door_locks.get(&next) {
                    if !collected.contains(lock_color) {
                        continue;
                    }
                }
                seen[next] = true;
                queue.push_back(next);
            }
        }
        seen
    };

    let mut collected: Vec<KeyColor> = Vec::new();
    loop {
        let reachable = reachable_with(&collected);
        let mut changed = false;
        for key in &keys {
            if !collected.contains(&key.color) && reachable[key.sector] {
                collected.push(key.color);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let reachable = reachable_with(&collected);
    if exit_sector >= reachable.len() || !reachable[exit_sector] {
        return Err(ValidationError::LockedExitUnreachable {
            exit_sector,
            start: map.start.sector,
        });
    }
    for key in &keys {
        if !reachable[key.sector] {
            return Err(ValidationError::KeyUnreachable {
                sprite: key.sprite,
                sector: key.sector,
                palette: key.color.palette(),
            });
        }
    }
    Ok(())
}

fn check_limit(count: usize, limit: usize, kind: &'static str) -> Result<(), ValidationError> {
    if count > limit {
        Err(ValidationError::LimitExceeded { kind, count, limit })
    } else {
        Ok(())
    }
}

fn check_picnum(picnum: i16, what: &'static str) -> Result<(), ValidationError> {
    // `check_sprite` rejects `(unsigned)picnum >= MAXTILES`, so negatives fail too.
    if picnum < 0 || i32::from(picnum) >= MAX_TILES {
        Err(ValidationError::PicNumOutOfRange {
            what,
            picnum,
            max_tiles: MAX_TILES,
        })
    } else {
        Ok(())
    }
}

/// Wall loops inside one sector.
///
/// Each wall's `point2` stays in the sector, and following it forms disjoint
/// cycles of at least 3 walls. Mapster32's `determine_outer_loop` requires
/// exactly one clockwise cycle; that cycle is the outer boundary.
fn check_loops(map: &Map, sector_index: usize) -> Result<(), ValidationError> {
    let sector = &map.sectors[sector_index];
    let start = sector.wallptr as usize;
    let count = sector.wallnum as usize;
    let end = start + count;
    let mut seen = vec![false; count];
    let mut clockwise_loops = 0usize;

    for offset in 0..count {
        if seen[offset] {
            continue;
        }
        let cycle_start = start + offset;
        let mut index = cycle_start;
        let mut points = Vec::new();
        loop {
            let local = index - start;
            if seen[local] {
                if index != cycle_start {
                    return Err(ValidationError::OpenLoop {
                        sector: sector_index,
                    });
                }
                break;
            }
            seen[local] = true;
            points.push((map.walls[index].x, map.walls[index].y));
            let next = map.walls[index].point2;
            if next < sector.wallptr || next >= end as i16 {
                return Err(ValidationError::Point2OutOfRange {
                    sector: sector_index,
                    wall: index,
                    point2: next,
                });
            }
            index = next as usize;
            if points.len() > count {
                return Err(ValidationError::OpenLoop {
                    sector: sector_index,
                });
            }
        }
        if points.len() < 3 {
            return Err(ValidationError::LoopTooSmall {
                sector: sector_index,
                walls: points.len(),
            });
        }
        match clockdir(&points) {
            Some(ClockDir::Cw) => clockwise_loops += 1,
            Some(ClockDir::Ccw) => {}
            None => {
                return Err(ValidationError::LoopTooSmall {
                    sector: sector_index,
                    walls: points.len(),
                });
            }
        }
    }

    match clockwise_loops {
        0 => Err(ValidationError::NoOuterLoop {
            sector: sector_index,
        }),
        1 => Ok(()),
        _ => Err(ValidationError::MultipleOuterLoops {
            sector: sector_index,
        }),
    }
}

fn check_start(map: &Map) -> Result<(), ValidationError> {
    if map.start.sector < 0 || map.start.sector as usize >= map.sectors.len() {
        return Err(ValidationError::StartSectorOutOfRange {
            sector: map.start.sector,
            num_sectors: map.sectors.len(),
        });
    }
    if !map.start.angle.is_canonical() {
        return Err(ValidationError::StartAngle {
            angle: map.start.angle.get(),
        });
    }
    let sector_index = map.start.sector as usize;
    let sector = &map.sectors[sector_index];
    let ceiling_z = sector.ceiling_z.get();
    let floor_z = sector.floor_z.get();
    let z = map.start.z.get();
    // Strictly between: a start on the floor or ceiling plane is embedded in it.
    // Duke's standing camera sits `floorzoffset` above the floor, not on it.
    if z <= ceiling_z || z >= floor_z {
        return Err(ValidationError::StartZ {
            z,
            ceiling_z,
            floor_z,
        });
    }

    let points = outer_loop_points(map, sector_index);
    if clockdir(&points) != Some(ClockDir::Cw) {
        return Err(ValidationError::Winding {
            sector: sector_index,
        });
    }
    if !point_in_polygon(map.start.x, map.start.y, &points) {
        return Err(ValidationError::StartOutside {
            x: map.start.x.get(),
            y: map.start.y.get(),
            sector: sector_index,
        });
    }
    Ok(())
}

/// Every sprite is in the sector it names, and not embedded in a wall.
///
/// `inside()` counts a point on a wall as inside. That is not a place to
/// stand a sprite: the validator treats the segment as the wall and rejects
/// it. z may sit on the floor (`SPEC.md` section 4, for later floor sprites)
/// but not past either plane. The exit button sits above the floor; that
/// stricter offset is [`exit::field_defect`], not this check, so a later
/// floor sprite does not have to weaken it.
fn check_sprites(map: &Map, context: &ValidationContext<'_>) -> Result<(), ValidationError> {
    for (index, sprite) in map.sprites.iter().enumerate() {
        check_picnum(sprite.picnum.get(), "sprite")?;
        if sprite.statnum < 0 || sprite.statnum >= MAX_STATUS {
            return Err(ValidationError::SpriteStatnum {
                sprite: index,
                statnum: sprite.statnum,
                max_status: MAX_STATUS,
            });
        }
        if sprite.sectnum < 0 || sprite.sectnum as usize >= map.sectors.len() {
            return Err(ValidationError::SpriteSectorOutOfRange {
                sprite: index,
                sectnum: sprite.sectnum,
                num_sectors: map.sectors.len(),
            });
        }
        let claimed = sprite.sectnum as usize;
        let points = outer_loop_points(map, claimed);
        // On the segment first. `point_in_polygon` would otherwise accept it.
        if point_on_boundary(sprite.x, sprite.y, &points) {
            return Err(ValidationError::SpriteOnWall {
                sprite: index,
                x: sprite.x.get(),
                y: sprite.y.get(),
                sector: claimed,
            });
        }
        if !point_in_polygon(sprite.x, sprite.y, &points) {
            if let Some(found) = sector_containing(map, sprite.x, sprite.y) {
                return Err(ValidationError::SpriteWrongSector {
                    sprite: index,
                    claimed: sprite.sectnum,
                    found,
                });
            }
            return Err(ValidationError::SpriteOutside {
                sprite: index,
                x: sprite.x.get(),
                y: sprite.y.get(),
            });
        }
        let sector = &map.sectors[claimed];
        let z = sprite.z.get();
        let ceiling_z = sector.ceiling_z.get();
        let floor_z = sector.floor_z.get();
        // z grows downward. On the floor is inside; past the floor, or on
        // or above the ceiling, is not. An invisible ACTIVATORLOCKED companion
        // lives inside a zero-height closed door sector at floor z; allow
        // exactly that structural case.
        let closed_door_companion = is_door_lotag(sector.lotag)
            && ceiling_z == floor_z
            && z == floor_z
            && (sprite.picnum == ACTIVATOR || sprite.picnum == ACTIVATORLOCKED);
        if (z <= ceiling_z || z > floor_z) && !closed_door_companion {
            return Err(ValidationError::SpriteZ {
                sprite: index,
                sector: claimed,
                z,
                ceiling_z,
                floor_z,
            });
        }
        // SPEC.md section 8.2: with a known tile height, the rendered sprite
        // top (spriteheightofsptr, engine.cpp:12590) must not poke above the
        // sector ceiling. `cstat & 128` centers the sprite vertically, so its
        // top is half the rendered height above z; otherwise the full height
        // is above z.
        if let Some(heights) = context.tile_heights {
            if let Some(&tile_height) = heights.get(&sprite.picnum.get()) {
                let rendered_height = i64::from(tile_height) * i64::from(sprite.yrepeat) * 4;
                let z_i64 = i64::from(z);
                let top = if sprite.cstat & 128 != 0 {
                    z_i64 - rendered_height / 2
                } else {
                    z_i64 - rendered_height
                };
                if top < i64::from(ceiling_z) {
                    return Err(ValidationError::SpriteCeilingClearance {
                        sprite: index,
                        sector: claimed,
                        top,
                        ceiling_z,
                    });
                }
            }
        }
    }
    check_sprite_spacing(map)?;
    Ok(())
}

/// SPEC.md section 7 requires minimum spacing between placed sprites. The
/// population module uses per-entry clearance radii; the validator enforces
/// the global floor from [`MIN_SPRITE_SPACING`] so a placement bug cannot
/// silently stack sprites. This runs after the per-sprite geometry checks.
fn check_sprite_spacing(map: &Map) -> Result<(), ValidationError> {
    let min = i64::from(MIN_SPRITE_SPACING);
    let min_sq = min * min;
    for a in 0..map.sprites.len() {
        for b in (a + 1)..map.sprites.len() {
            let dx = i64::from(map.sprites[a].x.get()) - i64::from(map.sprites[b].x.get());
            let dy = i64::from(map.sprites[a].y.get()) - i64::from(map.sprites[b].y.get());
            if dx * dx + dy * dy < min_sq {
                return Err(ValidationError::SpriteSpacing {
                    a,
                    b,
                    min: MIN_SPRITE_SPACING,
                });
            }
        }
    }
    Ok(())
}

/// Index of a sector whose outer loop contains `(x, y)`, if any.
///
/// Sectors are scanned in index order. v1 sectors meet only on portal
/// segments, and a point on a segment is rejected before this is called, so
/// the first hit is the only hit.
fn sector_containing(
    map: &Map,
    x: crate::units::BuildXy,
    y: crate::units::BuildXy,
) -> Option<usize> {
    (0..map.sectors.len()).find(|&index| {
        let points = outer_loop_points(map, index);
        point_in_polygon(x, y, &points) && !point_on_boundary(x, y, &points)
    })
}

/// The sector of the first usable normal exit.
///
/// A sprite with picnum [`NUKEBUTTON`] that fails [`exit::field_defect`] is
/// not an exit. If every such sprite fails, the first failure (sprite index
/// order) is the error, so the message does not depend on hash order. No
/// nuke button at all is [`ValidationError::MissingExit`].
fn check_exit(map: &Map) -> Result<usize, ValidationError> {
    let mut first_defect: Option<(usize, &'static str)> = None;
    for (index, sprite) in map.sprites.iter().enumerate() {
        if sprite.picnum != NUKEBUTTON {
            continue;
        }
        let floor_z = map.sectors[sprite.sectnum as usize].floor_z;
        if let Some(reason) = exit::field_defect(sprite, floor_z) {
            if first_defect.is_none() {
                first_defect = Some((index, reason));
            }
            continue;
        }
        return Ok(sprite.sectnum as usize);
    }
    if let Some((sprite, reason)) = first_defect {
        return Err(ValidationError::ExitMalformed { sprite, reason });
    }
    Err(ValidationError::MissingExit)
}

/// Every sector is reachable from the header start by crossing portals, and
/// the exit's sector is on that walk.
///
/// The graph edge is a wall whose `nextsector` is set. `check_portals` has
/// already required that link to be reciprocal and to share endpoints, so a
/// visited sector can actually be entered from the previous one. An unvisited
/// exit sector is reported on its own, before the first other missing sector,
/// so a sealed-off exit is not buried in the generic unreachable error.
fn check_reachable(map: &Map, exit_sector: usize) -> Result<(), ValidationError> {
    let sector_count = map.sectors.len();
    let start = map.start.sector as usize;
    let mut seen = vec![false; sector_count];
    let mut queue = std::collections::VecDeque::new();
    seen[start] = true;
    queue.push_back(start);

    while let Some(sector_index) = queue.pop_front() {
        let sector = &map.sectors[sector_index];
        let begin = sector.wallptr as usize;
        let end = begin + sector.wallnum as usize;
        for wall in &map.walls[begin..end] {
            if wall.nextsector < 0 {
                continue;
            }
            let next = wall.nextsector as usize;
            if next >= sector_count || seen[next] {
                continue;
            }
            seen[next] = true;
            queue.push_back(next);
        }
    }

    if exit_sector >= sector_count || !seen[exit_sector] {
        return Err(ValidationError::ExitUnreachable {
            sector: exit_sector,
            start: map.start.sector,
        });
    }
    if let Some(sector) = seen.iter().position(|visited| !visited) {
        return Err(ValidationError::Unreachable {
            sector,
            start: map.start.sector,
        });
    }
    Ok(())
}

/// Points of the sector's clockwise loop, which Mapster32 treats as the outer one.
fn outer_loop_points(
    map: &Map,
    sector_index: usize,
) -> Vec<(crate::units::BuildXy, crate::units::BuildXy)> {
    let sector = &map.sectors[sector_index];
    let start = sector.wallptr as usize;
    let end = start + sector.wallnum as usize;
    let mut seen = vec![false; sector.wallnum as usize];
    let mut index = start;
    // Find each cycle; return the clockwise one. `check_loops` already proved there is one.
    while index < end {
        if seen[index - start] {
            index += 1;
            continue;
        }
        let cycle_start = index;
        let mut points = Vec::new();
        let mut cursor = cycle_start;
        loop {
            if seen[cursor - start] {
                break;
            }
            seen[cursor - start] = true;
            points.push((map.walls[cursor].x, map.walls[cursor].y));
            cursor = map.walls[cursor].point2 as usize;
        }
        if clockdir(&points) == Some(ClockDir::Cw) {
            return points;
        }
        index += 1;
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapfile::{PlayerStart, Sector, Wall, CSTAT_WALL_BLOCK, EXTRA_NONE};
    use crate::units::{BuildAngle, BuildXy, PicNum, ScaledZ};

    fn wall(x: i32, y: i32, point2: i16) -> Wall {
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

    fn sector(wallnum: i16) -> Sector {
        Sector {
            wallptr: 0,
            wallnum,
            ceiling_z: ScaledZ::from_pixels(-32),
            floor_z: ScaledZ::from_pixels(32),
            ceiling_stat: 0,
            floor_stat: 0,
            ceiling_picnum: PicNum::new(1),
            ceiling_heinum: 0,
            ceiling_shade: 0,
            ceiling_pal: 0,
            ceiling_xpanning: 0,
            ceiling_ypanning: 0,
            floor_picnum: PicNum::new(1),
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

    fn clockwise_room() -> Map {
        Map {
            version: MAP_VERSION,
            start: PlayerStart {
                x: BuildXy::new(5),
                y: BuildXy::new(5),
                z: ScaledZ::new(0),
                angle: BuildAngle::canonical(0).unwrap(),
                sector: 0,
            },
            sectors: vec![sector(4)],
            walls: vec![
                wall(0, 0, 1),
                wall(10, 0, 2),
                wall(10, 10, 3),
                wall(0, 10, 0),
            ],
            // Center of the square: inside, not on a wall. The exit fields
            // are the fixture, so the passing tests are not testing placement.
            sprites: vec![exit::sprite_at(
                BuildXy::new(5),
                BuildXy::new(5),
                ScaledZ::from_pixels(32),
                0,
                0,
            )],
        }
    }

    #[test]
    fn a_clockwise_room_with_an_interior_start_passes() {
        assert!(validate(&clockwise_room()).is_ok());
    }

    #[test]
    fn counter_clockwise_winding_fails() {
        let mut map = clockwise_room();
        map.walls = vec![
            wall(0, 0, 1),
            wall(0, 10, 2),
            wall(10, 10, 3),
            wall(10, 0, 0),
        ];
        assert!(matches!(
            validate(&map),
            Err(ValidationError::NoOuterLoop { sector: 0 })
        ));
    }

    #[test]
    fn an_open_loop_fails() {
        let mut map = clockwise_room();
        map.walls[3].point2 = 2;
        assert!(matches!(
            validate(&map),
            Err(ValidationError::OpenLoop { .. } | ValidationError::Point2OutOfRange { .. })
        ));
    }

    #[test]
    fn a_start_outside_the_room_fails() {
        let mut map = clockwise_room();
        map.start.x = BuildXy::new(100);
        assert!(matches!(
            validate(&map),
            Err(ValidationError::StartOutside { .. })
        ));
    }

    #[test]
    fn a_start_on_the_floor_plane_fails() {
        let mut map = clockwise_room();
        map.start.z = map.sectors[0].floor_z;
        assert!(matches!(
            validate(&map),
            Err(ValidationError::StartZ { .. })
        ));
    }

    /// Two squares sharing the edge x=10. The shared walls are a reciprocal
    /// portal, so both sectors are reachable from a start in sector 0.
    fn two_squares(linked: bool) -> Map {
        // Wall 1 (sector 0's right side) pairs with wall 4 (sector 1's left side).
        let (next_a, sector_a, next_b, sector_b) = if linked {
            (4, 1, 1, 0)
        } else {
            (-1, -1, -1, -1)
        };
        let mut right = wall(10, 0, 2);
        right.nextwall = next_a;
        right.nextsector = sector_a;
        // point2 is the next wall in sector 1 (index 5), not this wall.
        let mut back = wall(10, 10, 5);
        back.nextwall = next_b;
        back.nextsector = sector_b;
        let mut far = sector(4);
        far.wallptr = 4;
        Map {
            version: MAP_VERSION,
            start: PlayerStart {
                x: BuildXy::new(5),
                y: BuildXy::new(5),
                z: ScaledZ::new(0),
                angle: BuildAngle::canonical(0).unwrap(),
                sector: 0,
            },
            sectors: vec![sector(4), far],
            walls: vec![
                wall(0, 0, 1),
                right,
                wall(10, 10, 3),
                wall(0, 10, 0),
                back,
                wall(10, 0, 6),
                wall(20, 0, 7),
                wall(20, 10, 4),
            ],
            // In sector 0, so an unlinked sector 1 is still the generic
            // unreachable error rather than an unreachable exit.
            sprites: vec![exit::sprite_at(
                BuildXy::new(5),
                BuildXy::new(5),
                ScaledZ::from_pixels(32),
                0,
                0,
            )],
        }
    }

    #[test]
    fn a_portal_makes_the_second_sector_reachable() {
        assert!(validate(&two_squares(true)).is_ok());
    }

    #[test]
    fn a_sector_with_no_portal_from_the_start_fails() {
        assert!(matches!(
            validate(&two_squares(false)),
            Err(ValidationError::Unreachable {
                sector: 1,
                start: 0
            })
        ));
    }

    #[test]
    fn a_map_without_an_exit_fails() {
        let mut map = clockwise_room();
        map.sprites.clear();
        assert!(matches!(validate(&map), Err(ValidationError::MissingExit)));
    }

    #[test]
    fn an_exit_the_start_cannot_reach_fails() {
        let mut map = two_squares(false);
        // Move the button into the sealed sector. The walk never enters it.
        map.sprites[0].x = BuildXy::new(15);
        map.sprites[0].sectnum = 1;
        assert!(matches!(
            validate(&map),
            Err(ValidationError::ExitUnreachable {
                sector: 1,
                start: 0
            })
        ));
    }

    #[test]
    fn a_sprite_claiming_the_wrong_sector_fails() {
        let mut map = two_squares(true);
        // (5, 5) is in sector 0. Naming sector 1 is a lie.
        map.sprites[0].sectnum = 1;
        assert!(matches!(
            validate(&map),
            Err(ValidationError::SpriteWrongSector {
                sprite: 0,
                claimed: 1,
                found: 0
            })
        ));
    }

    #[test]
    fn a_sprite_on_a_wall_fails() {
        let mut map = clockwise_room();
        // East edge. `inside()` counts this as in the sector; it is still the wall.
        map.sprites[0].x = BuildXy::new(10);
        assert!(matches!(
            validate(&map),
            Err(ValidationError::SpriteOnWall {
                sprite: 0,
                x: 10,
                y: 5,
                sector: 0
            })
        ));
    }

    #[test]
    fn a_nuke_button_with_lotag_zero_is_not_an_exit() {
        let mut map = clockwise_room();
        map.sprites[0].lotag = 0;
        assert!(matches!(
            validate(&map),
            Err(ValidationError::ExitMalformed {
                reason: "lotag is 0, so neartag will not find the button",
                ..
            })
        ));
    }

    #[test]
    fn a_sprite_below_the_floor_fails() {
        let mut map = clockwise_room();
        map.sprites[0].z = ScaledZ::from_pixels(40);
        // The floor check in field_defect also rejects this z, but geometry
        // runs first, so the error is the vertical span, not the fixture.
        assert!(matches!(
            validate(&map),
            Err(ValidationError::SpriteZ { sprite: 0, .. })
        ));
    }

    #[test]
    fn a_sprite_poking_above_the_ceiling_fails_and_a_fitting_one_passes() {
        // A 1024x1024 room gives the extra sprite enough spacing (>= 256
        // Build units) from the exit sprite at the center.
        let floor_z = ScaledZ::from_pixels(32);
        let mut map = Map {
            version: MAP_VERSION,
            start: PlayerStart {
                x: BuildXy::new(512),
                y: BuildXy::new(512),
                z: ScaledZ::new(0),
                angle: BuildAngle::canonical(0).unwrap(),
                sector: 0,
            },
            sectors: vec![sector(4)],
            walls: vec![
                wall(0, 0, 1),
                wall(1024, 0, 2),
                wall(1024, 1024, 3),
                wall(0, 1024, 0),
            ],
            sprites: vec![exit::sprite_at(
                BuildXy::new(512),
                BuildXy::new(512),
                floor_z,
                0,
                0,
            )],
        };
        let mut sprite = map.sprites[0];
        sprite.x = BuildXy::new(200);
        sprite.y = BuildXy::new(200);
        sprite.picnum = PicNum::new(1);
        sprite.cstat = 0;
        sprite.yrepeat = 64;
        sprite.z = floor_z;
        map.sprites.push(sprite);
        let mut heights = BTreeMap::new();
        // 100 px * yrepeat 64 * 4 = 25,600 stored; room clearance is 64 px
        // (16,384 stored), so the rendered top is above the ceiling.
        heights.insert(1i16, 100u32);
        let context = ValidationContext {
            tile_heights: Some(&heights),
            ..ValidationContext::default()
        };
        assert!(matches!(
            validate_with_context(&map, &context),
            Err(ValidationError::SpriteCeilingClearance {
                sprite: 1,
                sector: 0,
                ..
            })
        ));

        // 50 px fits inside the 64 px room clearance.
        heights.insert(1i16, 50u32);
        let context = ValidationContext {
            tile_heights: Some(&heights),
            ..ValidationContext::default()
        };
        assert!(validate_with_context(&map, &context).is_ok());

        // With cstat bit 7 (128), the sprite is centered on z: half height is
        // above z. 100 px (50 px above z) still fits in the 64 px room.
        heights.insert(1i16, 100u32);
        map.sprites[1].cstat = 128;
        let context = ValidationContext {
            tile_heights: Some(&heights),
            ..ValidationContext::default()
        };
        assert!(validate_with_context(&map, &context).is_ok());

        // Make it clearly taller than the centered space allows.
        heights.insert(1i16, 200u32);
        let context = ValidationContext {
            tile_heights: Some(&heights),
            ..ValidationContext::default()
        };
        assert!(matches!(
            validate_with_context(&map, &context),
            Err(ValidationError::SpriteCeilingClearance { sprite: 1, .. })
        ));
    }

    #[test]
    fn unknown_height_fallback_rejects_a_clipping_decor_sprite() {
        // Same 1024x1024 room as the clearance test. A decor sprite whose
        // catalog row omitted tile_height gets the 512 px fallback in both
        // placement and validation; with yrepeat 64 it cannot fit a 64 px
        // room, so the validator must reject it.
        let floor_z = ScaledZ::from_pixels(32);
        let mut map = Map {
            version: MAP_VERSION,
            start: PlayerStart {
                x: BuildXy::new(512),
                y: BuildXy::new(512),
                z: ScaledZ::new(0),
                angle: BuildAngle::canonical(0).unwrap(),
                sector: 0,
            },
            sectors: vec![sector(4)],
            walls: vec![
                wall(0, 0, 1),
                wall(1024, 0, 2),
                wall(1024, 1024, 3),
                wall(0, 1024, 0),
            ],
            sprites: vec![exit::sprite_at(
                BuildXy::new(512),
                BuildXy::new(512),
                floor_z,
                0,
                0,
            )],
        };
        let mut decor = map.sprites[0];
        decor.x = BuildXy::new(200);
        decor.y = BuildXy::new(200);
        decor.picnum = PicNum::new(908);
        decor.cstat = 0;
        decor.yrepeat = 64;
        decor.z = floor_z;
        map.sprites.push(decor);
        let mut heights = BTreeMap::new();
        heights.insert(908i16, crate::catalog::DEFAULT_DECOR_TILE_HEIGHT);
        let context = ValidationContext {
            tile_heights: Some(&heights),
            ..ValidationContext::default()
        };
        assert!(matches!(
            validate_with_context(&map, &context),
            Err(ValidationError::SpriteCeilingClearance { sprite: 1, .. })
        ));
    }

    fn locked_door_map(key_in_start: bool, exit_in_start_room: bool) -> Map {
        let floor = ScaledZ::from_pixels(32);
        let ceiling = ScaledZ::from_pixels(-32);
        let mut room0 = sector(4);
        room0.ceiling_z = ceiling;
        room0.floor_z = floor;
        let mut door_sector = sector(4);
        door_sector.wallptr = 4;
        door_sector.ceiling_z = floor;
        door_sector.floor_z = floor;
        door_sector.lotag = crate::fixture::ST_CEILING_DOOR;
        let mut room2 = sector(4);
        room2.wallptr = 8;
        room2.ceiling_z = ceiling;
        room2.floor_z = floor;

        let mut walls = vec![
            wall(0, 0, 1),
            wall(1024, 0, 2),
            wall(1024, 1024, 3),
            wall(0, 1024, 0),
            wall(1024, 0, 5),
            wall(2048, 0, 6),
            wall(2048, 1024, 7),
            wall(1024, 1024, 4),
            wall(2048, 0, 9),
            wall(3072, 0, 10),
            wall(3072, 1024, 11),
            wall(2048, 1024, 8),
        ];
        // Portals: room0 east w1 <-> door west w7, door east w5 <-> room2 west w11.
        walls[1].nextwall = 7;
        walls[1].nextsector = 1;
        walls[7].nextwall = 1;
        walls[7].nextsector = 0;
        walls[5].nextwall = 11;
        walls[5].nextsector = 2;
        walls[11].nextwall = 5;
        walls[11].nextsector = 1;
        // Access switch wall in room0 with blue key pal (0) and tag 10.
        walls[3].picnum = ACCESSSWITCH;
        walls[3].pal = 0;
        walls[3].lotag = 10;

        let exit_sector = if exit_in_start_room { 0 } else { 2 };
        let exit_xy = if exit_in_start_room {
            (BuildXy::new(800), BuildXy::new(800))
        } else {
            (BuildXy::new(2560), BuildXy::new(512))
        };
        let mut sprites = vec![exit::sprite_at(exit_xy.0, exit_xy.1, floor, 0, exit_sector)];
        // ACTIVATORLOCKED companion inside the door sector (z on the closed
        // door's floor/ceiling plane is the structural allowance).
        let mut activator = sprites[0];
        activator.x = BuildXy::new(1536);
        activator.y = BuildXy::new(512);
        activator.z = floor;
        activator.picnum = ACTIVATORLOCKED;
        activator.cstat = 0;
        activator.lotag = 10;
        activator.sectnum = 1;
        sprites.push(activator);
        // Blue keycard.
        let mut key = sprites[0];
        key.z = floor;
        key.picnum = ACCESSCARD;
        key.pal = 0;
        key.cstat = 0;
        key.lotag = 0;
        if key_in_start {
            key.x = BuildXy::new(300);
            key.y = BuildXy::new(300);
            key.sectnum = 0;
        } else {
            key.x = BuildXy::new(2300);
            key.y = BuildXy::new(300);
            key.sectnum = 2;
        }
        sprites.push(key);

        Map {
            version: MAP_VERSION,
            start: PlayerStart {
                x: BuildXy::new(512),
                y: BuildXy::new(512),
                z: ScaledZ::new(0),
                angle: BuildAngle::canonical(0).unwrap(),
                sector: 0,
            },
            sectors: vec![room0, door_sector, room2],
            walls,
            sprites,
        }
    }

    #[test]
    fn key_before_lock_passes_when_the_key_is_reachable_before_the_door() {
        let map = locked_door_map(true, false);
        assert!(validate(&map).is_ok(), "{:?}", validate(&map));
    }

    #[test]
    fn an_unreachable_key_behind_its_own_lock_fails() {
        let map = locked_door_map(false, false);
        assert!(matches!(
            validate(&map),
            Err(ValidationError::LockedExitUnreachable { .. })
        ));
        // If the exit is in the start room, the key behind the lock is still
        // reported as unreachable.
        let map = locked_door_map(false, true);
        assert!(matches!(
            validate(&map),
            Err(ValidationError::KeyUnreachable {
                sector: 2,
                palette: 0,
                ..
            })
        ));
    }

    #[test]
    fn a_lock_without_a_key_or_switch_fails() {
        let mut map = locked_door_map(true, false);
        map.sprites.retain(|sprite| sprite.picnum != ACCESSCARD);
        assert!(matches!(
            validate(&map),
            Err(ValidationError::MissingKeyForLock {
                sector: 1,
                palette: 0
            })
        ));

        let mut map = locked_door_map(true, false);
        map.walls[3].lotag = 0;
        assert!(matches!(
            validate(&map),
            Err(ValidationError::DoorLockWithoutSwitch {
                sprite: 1,
                sector: 1,
                tag: 10
            })
        ));
    }

    #[test]
    fn stacked_sprites_fail_the_minimum_spacing_check() {
        let mut map = clockwise_room();
        let mut stacked = map.sprites[0];
        // Same position as the exit, but not a second exit picnum so the
        // spacing check, not field_defect, reports it.
        stacked.picnum = PicNum::new(1);
        stacked.x = map.sprites[0].x;
        stacked.y = map.sprites[0].y;
        map.sprites.push(stacked);
        assert!(matches!(
            validate(&map),
            Err(ValidationError::SpriteSpacing { a: 0, b: 1, .. })
        ));
    }
}
