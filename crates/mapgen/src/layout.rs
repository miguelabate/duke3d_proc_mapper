//! BSP room placement and corridor generation (milestone 3).
//!
//! Mike chose BSP over a grid packer (`docs/decisions.md`). The flow is:
//!
//! 1. Size one square that can hold the requested rooms and still sit inside
//!    the ±65536 coordinate bound.
//! 2. Split that square recursively until there is one leaf per room. A split
//!    is kept only when both children can hold the room counts assigned to them.
//! 3. Place one axis-aligned rectangle in each leaf, inset by a margin so
//!    neighboring rooms do not touch.
//! 4. Walk the BSP. Each internal node connects one room from the low child to
//!    one room from the high child. That is a spanning tree: `rooms - 1`
//!    corridors, every room reachable, no cycle yet.
//! 5. Add `--loops` extra connections. The count is an integer, not the
//!    fraction in SPEC.md section 6. If that many non-overlapping corridors
//!    cannot be routed, generation fails instead of quietly adding fewer.
//! 6. Emit each room and each corridor rectangle as a sector. A doorway that
//!    is narrower than its wall is split with [`portals::split_axis_aligned_wall`]
//!    into left, portal, and right. Portal partners are the same segment
//!    reversed, because both loops are clockwise.
//! 7. The exit is a nuke button in the room farthest from the start on the
//!    room graph (corridors are not nodes). Ties take the smaller room index.
//!    The button is mounted on that room's solid wall farthest from the start.
//! 8. When a catalog is supplied (milestone 7), the population module places
//!    enemies, pickups, and decor in the same sectors and keeps the exit as
//!    sprite 0. Without a catalog this step does nothing and the RNG stream is
//!    unchanged, so the earlier golden maps stay byte-identical.
//! 9. The validator must pass before the map is returned. That requires
//!    reciprocal portals, every sector reachable from the start, a usable
//!    exit, and start-to-exit reachability. There is no key-before-lock check
//!    yet, and a failed layout is still a clean error (no derived-seed retry).
//!
//! Randomness is a `ChaCha8Rng` seeded from [`GenerateParams::seed`]. Draws
//! happen only while splitting, placing rooms, and shuffling loop candidates.
//! The spanning-tree pairing does not draw: given the rooms, the tree is fixed.
//! No `thread_rng`, and no `HashMap` iteration.

use rand::seq::SliceRandom;
use rand::Rng;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

use crate::catalog::{
    Catalog, DoorTile, KeyColor, PickupKind, RoomType, Shareware, SurfaceTile, Theme,
};
use crate::exit;
use crate::fixture::{
    ACCESSSWITCH, ACTIVATORLOCKED, BRICK, DOORTILE1, ST_CEILING_DOOR, ST_SECRET_ROOM,
};
use crate::mapfile::{
    Map, PlayerStart, Sector, Sprite, Wall, CSTAT_SPRITE_ALIGNMENT_WALL, CSTAT_SPRITE_ONE_SIDED,
    CSTAT_WALL_BLOCK, CSTAT_WALL_BLOCK_HITSCAN, EXTRA_NONE, MAP_VERSION,
};
use crate::params::{GenerateError, GenerateParams};
use crate::populate::{self, Area, BuildRect, Portal};
use crate::portals::{self, NO_SECTOR, NO_WALL};
use crate::room::{
    self, DEFAULT_HALF_HEIGHT_PIXELS, DEFAULT_ROOM_HEIGHT_PIXELS, EDITOR_YREPEAT,
    MAX_FLOOR_STEP_PIXELS, MIN_CLEARANCE_PIXELS, STANDING_OFFSET_PIXELS,
};
use crate::units::{BuildAngle, BuildXy, PicNum, ScaledZ, TILE_XY};
use crate::validate;

/// Doorway and corridor width, in tiles.
///
/// Milestone 2 verified that 2 tiles (2048 Build units) is wider than Duke's
/// `clipdist` of 164 (`premap.cpp` `P_ResetExtents`). See `docs/verify.md`.
const DOOR_TILES: i32 = 2;

/// Depth of each carved `ST_20` door sector along the passage, in Build units.
///
/// Measured from the stock E1 maps E1L1–E1L6 in the local DUKE3D.GRP (read-only
/// measurement, never committed): among the 83 four-wall lotag-20 door sectors,
/// depth values are 32 (22 doors), 45 (3), 60 (1), 64 (22), 91 (7), 128 (12),
/// 181 (4), 192 (1), 256 (8), 272 (1), 896 (1), and 1024 (1). The median and
/// one of the two modes is 64 Build units (1/16 tile). The M8 playtest reported
/// that 1-tile (1024-unit) doors were too thick, so this uses the common stock
/// 64-unit depth. The width across the passage stays 2 tiles. Recorded in
/// `docs/decisions.md`; the ST_20 open behavior in `vendor-ref/eduke32` does not
/// depend on sector depth (`docs/verify.md`).
///
/// Layout planning remains in whole tiles (`TileRect`); corridor ends and door
/// sectors carry a Build-unit [`BuildRect`] so this sub-tile depth has integer
/// wall coordinates while rooms and corridor routing stay tile-based.
pub const DOOR_DEPTH_UNITS: i32 = 64;

/// Tiles of solid wall kept on each side of a doorway.
///
/// [`portals::split_axis_aligned_wall`] rejects a portal that touches either
/// end of the wall, because that would drop the left or right piece. One tile
/// is the smallest shoulder that still leaves three positive lengths.
const SHOULDER_TILES: i32 = 1;

/// Inset of a room from every edge of its BSP leaf, in tiles.
///
/// This is the spacing margin from SPEC.md section 4. It is also the corridor
/// width, so the strip along a split (the gutter) can hold one corridor
/// without entering a room. Two rooms whose partitions share an edge, and
/// whose own projections overlap, are at least `2 * MARGIN_TILES` apart.
/// Rooms that only pass each other on a diagonal can be closer; they still
/// cannot overlap or share an edge, because each is inset from its own leaf.
const MARGIN_TILES: i32 = DOOR_TILES;

/// Inclusive x/y limit for generated walls, in Build units.
///
/// SPEC.md section 3 says about ±65536. Mapster32 clamps `editorgridextent` to
/// at least 65536 (`source/build/src/config.cpp`), and the 2D grid loop runs
/// to that value inclusive (`source/build/src/2d.cpp`). Staying inside it means
/// a generated map fits the editor grid without a config change. The hard cap
/// `BXY_MAX` is 524288; we do not use that extra range. See `docs/verify.md`.
const COORD_LIMIT: i32 = 65536;

/// `cstat` of an opening. Bit 0 would make `clipmove` treat the red wall as
/// solid; bit 4 would draw `overpicnum` as a mask. 0 is the editor's new-wall
/// default and the value Mapster32 paints red. Milestone 2, `docs/verify.md`.
const OPENING_CSTAT: u16 = 0;

/// Build a validated map from layout alone. Same params always return the same
/// bytes. No catalog sprites are placed; this is the path that keeps the
/// milestone 1-6 goldens byte-identical.
pub fn generate(params: &GenerateParams) -> Result<Map, GenerateError> {
    generate_impl(params, None)
}

/// Build a validated map and populate it with enemies, pickups, and decor
/// from a loaded catalog (milestone 7).
///
/// The same seed, params, and catalog always produce the same bytes. Without
/// a catalog, call [`generate`] instead so no population RNG draws are added.
pub fn generate_with_catalog(
    params: &GenerateParams,
    catalog: &Catalog,
) -> Result<Map, GenerateError> {
    generate_impl(params, Some(catalog))
}

fn generate_impl(params: &GenerateParams, catalog: Option<&Catalog>) -> Result<Map, GenerateError> {
    params.check()?;
    // `seed_from_u64` is the only place the seed enters. Later draws read this
    // generator and nothing else.
    let mut rng = ChaCha8Rng::seed_from_u64(params.seed);
    let mut layout = build_layout(params, &mut rng)?;
    let plan = plan_features(&mut layout, params, catalog, &mut rng)?;
    let map = emit_map(&layout, &plan, catalog, params, &mut rng)?;
    // Collect known ART heights from the catalog's decor rows. Entries without
    // `tile_height` use the same conservative fallback placement used
    // (`Decor::effective_tile_height`), so the validator enforces exactly what
    // placement planned for, including unknown-height decor.
    let tile_heights: Option<std::collections::BTreeMap<i16, u32>> =
        catalog.map(catalog_tile_heights);
    let key_picnums: Vec<i16> = catalog
        .map(|catalog| {
            let mut picnums: Vec<i16> = catalog
                .pickups
                .iter()
                .filter(|pickup| pickup.kind == PickupKind::Key)
                .map(|pickup| pickup.picnum.get())
                .collect();
            picnums.sort_unstable();
            picnums.dedup();
            picnums
        })
        .unwrap_or_default();
    let context = validate::ValidationContext {
        tile_heights: tile_heights.as_ref(),
        key_picnums: if key_picnums.is_empty() {
            None
        } else {
            Some(&key_picnums)
        },
    };
    validate::validate_with_context(&map, &context)?;
    Ok(map)
}

/// ART-height facts for the validator, keyed by sprite picnum.
///
/// This is the single source shared by placement and validation: each decor
/// row contributes `effective_tile_height()`, which is its reviewed ART
/// height or the conservative fallback when `tile_height` is absent. Keeping
/// the fallback in one place means an unknown-height decor entry cannot be
/// approved by placement and then ignored by the validator.
fn catalog_tile_heights(catalog: &Catalog) -> std::collections::BTreeMap<i16, u32> {
    let mut heights = std::collections::BTreeMap::new();
    for decor in &catalog.decor {
        heights
            .entry(decor.picnum.get())
            .or_insert_with(|| decor.effective_tile_height());
    }
    heights
}

fn build_layout(params: &GenerateParams, rng: &mut ChaCha8Rng) -> Result<Layout, GenerateError> {
    let (root, min_part) = root_square(params)?;
    let room_min =
        i32::try_from(params.room_size_min).map_err(|_| GenerateError::RoomSizeOverflow {
            which: "min",
            value: params.room_size_min,
        })?;
    let room_max =
        i32::try_from(params.room_size_max).map_err(|_| GenerateError::RoomSizeOverflow {
            which: "max",
            value: params.room_size_max,
        })?;
    let mut rooms = Vec::new();
    let tree = build_node(
        root,
        params.rooms,
        min_part,
        room_min,
        room_max,
        &mut rooms,
        rng,
    )?;
    let mut layout = Layout {
        rooms,
        corridors: Vec::new(),
        doors: Vec::new(),
        edges: Vec::new(),
        splits: Vec::new(),
        start: 0,
        next_portal: 0,
    };
    // Tree first, then loops. A loop corridor must not occupy a tile the tree
    // already claimed, so the tree is committed before any extra edge is tried.
    connect_tree(&mut layout, &tree)?;
    check_tree(&layout)?;
    place_loops(&mut layout, params.loops, rng)?;
    layout.start = choose_start(&layout.rooms);
    assign_heights(&mut layout, rng)?;
    Ok(layout)
}

/// Deterministic floor and ceiling variation (milestone 8, revised after the
/// M8 playtest).
///
/// Every room gets a floor offset in `-8..=8` editor pixels (in 4-pixel steps)
/// and a clearance of 192, 224, 256, 288, or 320 pixels. The start room stays
/// at the default 256-pixel height and base floor elevation, matching the
/// documented default and the hand-built maps. A corridor's floor is the
/// midpoint of its endpoint rooms' floors, so every portal step is at most 8
/// pixels: well under Duke's verified `autostep` of 20 pixels (`premap.cpp`
/// 681-682) and inside our conservative 16-pixel policy limit. Corridor
/// clearances vary from 192 to 256 pixels. Clearances never drop below
/// `192 << 8` (SPEC.md 11.8). See `docs/decisions.md`.
fn assign_heights(layout: &mut Layout, rng: &mut ChaCha8Rng) -> Result<(), GenerateError> {
    if layout.rooms.is_empty() {
        return Err(GenerateError::Internal("layout has no rooms".to_string()));
    }
    let base_floor = DEFAULT_HALF_HEIGHT_PIXELS;
    for (index, room) in layout.rooms.iter_mut().enumerate() {
        if index == layout.start {
            room.floor_pixels = base_floor;
            room.clearance_pixels = DEFAULT_ROOM_HEIGHT_PIXELS;
            continue;
        }
        // Two draws per non-start room: 4-pixel floor step and clearance.
        let floor_step = rng.gen_range(-2i32..=2);
        let floor_pixels = base_floor + floor_step * 4;
        let clearance_choices = [192i32, 224, 256, 288, 320];
        let clearance_pixels = clearance_choices[rng.gen_range(0..clearance_choices.len())];
        debug_assert!(clearance_pixels >= MIN_CLEARANCE_PIXELS);
        room.floor_pixels = floor_pixels;
        room.clearance_pixels = clearance_pixels;
    }
    for corridor in layout.corridors.iter_mut() {
        let a = layout.rooms[corridor.edge.0].floor_pixels;
        let b = layout.rooms[corridor.edge.1].floor_pixels;
        let floor_pixels = (a + b) / 2;
        if (floor_pixels - a).abs() > MAX_FLOOR_STEP_PIXELS
            || (floor_pixels - b).abs() > MAX_FLOOR_STEP_PIXELS
        {
            return Err(GenerateError::Internal(format!(
                "corridor floor step exceeds {MAX_FLOOR_STEP_PIXELS} pixels"
            )));
        }
        // Corridor clearances also vary but stay at or above the minimum.
        // Decor can be placed in corridors, so they get the same 192 px floor.
        let clearance_choices = [192i32, 224, 256];
        let clearance_pixels = clearance_choices[rng.gen_range(0..clearance_choices.len())];
        corridor.floor_pixels = floor_pixels;
        corridor.clearance_pixels = clearance_pixels;
    }
    // Guard the invariants the generator promises. If a future edit changes
    // the choice tables, this catches it before a map is emitted.
    for room in &layout.rooms {
        if room.clearance_pixels < MIN_CLEARANCE_PIXELS {
            return Err(GenerateError::Internal(format!(
                "room clearance {} is below the minimum {MIN_CLEARANCE_PIXELS} pixels",
                room.clearance_pixels
            )));
        }
    }
    for corridor in &layout.corridors {
        if corridor.clearance_pixels < MIN_CLEARANCE_PIXELS {
            return Err(GenerateError::Internal(format!(
                "corridor clearance {} is below the minimum {MIN_CLEARANCE_PIXELS} pixels",
                corridor.clearance_pixels
            )));
        }
    }
    Ok(())
}

/// Plan doors, optional keys/locked doors, secret rooms, and room types.
///
/// Door placement is deterministic from the layout geometry: every room
/// connection whose room-facing corridor end is a full 2-tile side and has at
/// least 2 tiles of passage length gets one door sector carved from that end.
/// Keys/locks only activate when `--keys` is set and a catalog supplies key
/// pickups. Locked doors are chosen on room-graph bottlenecks (bridges that
/// separate start and exit first), and keys are placed in rooms reachable
/// from the start without crossing any locked door. Secret rooms are chosen
/// from unused interior rooms. See `docs/decisions.md`.
fn plan_features(
    layout: &mut Layout,
    params: &GenerateParams,
    catalog: Option<&Catalog>,
    rng: &mut ChaCha8Rng,
) -> Result<FeaturePlan, GenerateError> {
    let room_count = layout.rooms.len();
    let exit_room = exit::farthest_room(room_count, &layout.edges, layout.start);
    let key_colors = catalog_key_colors(params.keys, catalog)?;

    // Collect every geometrically valid door candidate before mutating any
    // corridor. Each connection gets at most one door.
    let mut candidate_lists = collect_door_candidates(layout);
    for list in candidate_lists.values_mut() {
        list.sort_by_key(|candidate| (candidate.corridor_index, candidate.side.index()));
    }
    let eligible_connections: std::collections::BTreeSet<usize> =
        candidate_lists.keys().copied().collect();

    // Choose locked connections on bottlenecks. Bridges that separate start
    // and exit come first, then other bridges, then any remaining door-able
    // connection as a fallback. Each key color gets one locked door.
    let mut locked_connections: std::collections::BTreeMap<usize, (KeyColor, i16)> =
        std::collections::BTreeMap::new();
    if !key_colors.is_empty() {
        let distances_from_exit = room_graph_distances(room_count, &layout.edges, exit_room);
        let eligible_sorted = {
            let mut list: Vec<usize> = eligible_connections.iter().copied().collect();
            list.sort_by_key(|&connection| {
                let (a, b) = layout.edges[connection];
                (
                    distances_from_exit[a].min(distances_from_exit[b]),
                    connection,
                )
            });
            list
        };
        let mut ordered = Vec::new();
        let push_unique = |connections: &mut Vec<usize>, connection: usize| {
            if !connections.contains(&connection) {
                connections.push(connection);
            }
        };
        for &connection in &eligible_sorted {
            let reachable_without =
                graph_reachable(room_count, &layout.edges, layout.start, Some(connection));
            if !reachable_without[exit_room] {
                push_unique(&mut ordered, connection);
            }
        }
        for &connection in &eligible_sorted {
            let reachable_without =
                graph_reachable(room_count, &layout.edges, layout.start, Some(connection));
            if reachable_without.iter().any(|seen| !seen) {
                push_unique(&mut ordered, connection);
            }
        }
        for &connection in &eligible_sorted {
            push_unique(&mut ordered, connection);
        }
        if ordered.len() < key_colors.len() {
            return Err(GenerateError::NotEnoughLockedDoors {
                keys: key_colors.len(),
                available: ordered.len(),
            });
        }
        for (index, (&connection, &color)) in ordered.iter().zip(key_colors.iter()).enumerate() {
            let tag = 256i16
                .checked_add(
                    i16::try_from(index)
                        .map_err(|_| GenerateError::Internal("too many locks".to_string()))?,
                )
                .ok_or_else(|| GenerateError::Internal("door lock tag overflow".to_string()))?;
            locked_connections.insert(connection, (color, tag));
        }
    }

    // Rooms reachable from start without crossing any locked door. Keys go
    // here, so every key is reachable before its own lock.
    let locked_set: std::collections::BTreeSet<usize> =
        locked_connections.keys().copied().collect();
    let start_component =
        graph_reachable_excluding(room_count, &layout.edges, layout.start, &locked_set);
    let distances_from_start = room_graph_distances(room_count, &layout.edges, layout.start);

    let mut key_rooms = Vec::new();
    if !key_colors.is_empty() {
        let mut available: Vec<usize> = (0..room_count)
            .filter(|&room| {
                start_component[room]
                    && room != layout.start
                    && !(room_count > 1 && room == exit_room)
            })
            .collect();
        available.sort_by_key(|&room| (std::cmp::Reverse(distances_from_start[room]), room));
        if available.len() < key_colors.len() && start_component[layout.start] {
            available.push(layout.start);
        }
        if available.len() < key_colors.len() {
            return Err(GenerateError::NotEnoughKeyRooms {
                keys: key_colors.len(),
                available: available.len(),
            });
        }
        for (index, &color) in key_colors.iter().enumerate() {
            key_rooms.push((available[index], color));
        }
    }
    let key_room_indices: Vec<usize> = key_rooms.iter().map(|(room, _)| *room).collect();

    // Secret rooms: unused interior rooms (not start/exit/key room).
    let mut secret_available: Vec<usize> = (0..room_count)
        .filter(|&room| {
            room != layout.start
                && !(room_count > 1 && room == exit_room)
                && !key_room_indices.contains(&room)
        })
        .collect();
    if params.secrets as usize > secret_available.len() {
        return Err(GenerateError::TooManySecrets {
            requested: params.secrets,
            available: secret_available.len() as u32,
        });
    }
    secret_available.shuffle(rng);
    let secret_rooms: Vec<usize> = secret_available
        .into_iter()
        .take(params.secrets as usize)
        .collect();

    let room_types = populate::assign_room_types_planned(
        room_count,
        layout.start,
        exit_room,
        &key_room_indices,
        &secret_rooms,
        rng,
    );

    // Carve one door per connection that has a candidate. For a locked
    // connection, prefer the door end on the start side so its switch wall is
    // in the room the player approaches from.
    let connection_count = layout.edges.len();
    for connection in 0..connection_count {
        let Some(candidates) = candidate_lists.get(&connection) else {
            continue;
        };
        let chosen = if locked_connections.contains_key(&connection) {
            candidates
                .iter()
                .find(|candidate| start_component[candidate.room])
                .unwrap_or(&candidates[0])
                .clone()
        } else {
            candidates[0].clone()
        };
        let lock = locked_connections
            .get(&connection)
            .map(|&(color, tag)| (color, tag));
        carve_door(layout, &chosen, lock, &start_component)?;
    }

    Ok(FeaturePlan {
        room_types,
        key_rooms,
        secret_rooms,
    })
}

fn catalog_key_colors(
    keys_enabled: bool,
    catalog: Option<&Catalog>,
) -> Result<Vec<KeyColor>, GenerateError> {
    if !keys_enabled {
        return Ok(Vec::new());
    }
    let Some(catalog) = catalog else {
        return Err(GenerateError::KeysRequireCatalog);
    };
    let mut colors: std::collections::BTreeMap<u8, KeyColor> = std::collections::BTreeMap::new();
    for pickup in &catalog.pickups {
        if pickup.kind != PickupKind::Key {
            continue;
        }
        if let Some(color) = pickup.key_color {
            colors.entry(color.palette()).or_insert(color);
        }
    }
    if colors.is_empty() {
        return Err(GenerateError::NoKeyPickups);
    }
    Ok(colors.into_values().collect())
}

/// Full-side, >= 2 tile-long room-facing corridor ends that can donate a
/// thin door sector (carefully: the remaining corridor must stay at least one
/// tile long, which is why a 2-tile minimum passage is kept even though the
/// door itself is only 64 Build units deep).
fn collect_door_candidates(
    layout: &Layout,
) -> std::collections::BTreeMap<usize, Vec<DoorCandidate>> {
    let mut portal_room = std::collections::BTreeMap::new();
    for (room_index, room) in layout.rooms.iter().enumerate() {
        for side in Side::all() {
            for opening in &room.doors[side.index()] {
                portal_room.insert(opening.portal_id, room_index);
            }
        }
    }
    let mut by_connection: std::collections::BTreeMap<usize, Vec<DoorCandidate>> =
        std::collections::BTreeMap::new();
    for (corridor_index, corridor) in layout.corridors.iter().enumerate() {
        for side in Side::all() {
            let (low, high) = wall_bounds(corridor.plan_rect, side);
            let (perpendicular, passage) = match side {
                Side::North | Side::South => (corridor.plan_rect.w, corridor.plan_rect.h),
                Side::East | Side::West => (corridor.plan_rect.h, corridor.plan_rect.w),
            };
            if perpendicular < DOOR_TILES || passage < 2 {
                continue;
            }
            for opening in &corridor.openings[side.index()] {
                if opening.start != low || opening.end != high {
                    continue;
                }
                let Some(&room) = portal_room.get(&opening.portal_id) else {
                    continue;
                };
                by_connection
                    .entry(corridor.connection)
                    .or_default()
                    .push(DoorCandidate {
                        corridor_index,
                        side,
                        room,
                        portal_id: opening.portal_id,
                    });
            }
        }
    }
    by_connection
}

fn carve_door(
    layout: &mut Layout,
    candidate: &DoorCandidate,
    lock: Option<(KeyColor, i16)>,
    start_component: &[bool],
) -> Result<(), GenerateError> {
    let side = candidate.side;
    let corridor_index = candidate.corridor_index;
    let room_count = layout.rooms.len();

    let (opening, old_rect, floor_pixels, approach_sector, approach_floor_pixels) = {
        let corridor = layout.corridors.get(corridor_index).ok_or_else(|| {
            GenerateError::Internal("door candidate corridor index is out of range".to_string())
        })?;
        let side_openings = &corridor.openings[side.index()];
        let opening = side_openings
            .iter()
            .find(|opening| opening.portal_id == candidate.portal_id)
            .copied()
            .ok_or_else(|| {
                GenerateError::Internal("door candidate portal vanished before carving".to_string())
            })?;
        let floor_pixels = layout
            .rooms
            .get(candidate.room)
            .map_or(DEFAULT_HALF_HEIGHT_PIXELS, |room| room.floor_pixels);
        let corridor_floor_pixels = corridor.floor_pixels;
        let (approach_sector, approach_floor_pixels) = if start_component
            .get(candidate.room)
            .copied()
            .unwrap_or(false)
        {
            (
                room_sector(layout.start, room_count, candidate.room),
                floor_pixels,
            )
        } else {
            (
                i16::try_from(room_count + corridor_index).map_err(|_| {
                    GenerateError::Internal("too many sectors for an i16 index".to_string())
                })?,
                corridor_floor_pixels,
            )
        };
        (
            opening,
            corridor.emitted,
            floor_pixels,
            approach_sector,
            approach_floor_pixels,
        )
    };

    // Carve a Build-unit slice `DOOR_DEPTH_UNITS` deep from the corridor end.
    // The corridor's remaining emitted rectangle shrinks by the same amount;
    // its tile planning footprint stays unchanged because all layout planning
    // and overlap checks already ran. All coordinates stay integers.
    let (slice, new_rect) = match side {
        Side::West => (
            BuildRect {
                min_x: old_rect.min_x,
                min_y: old_rect.min_y,
                max_x: BuildXy::new(old_rect.min_x.get() + DOOR_DEPTH_UNITS),
                max_y: old_rect.max_y,
            },
            BuildRect {
                min_x: BuildXy::new(old_rect.min_x.get() + DOOR_DEPTH_UNITS),
                min_y: old_rect.min_y,
                max_x: old_rect.max_x,
                max_y: old_rect.max_y,
            },
        ),
        Side::East => (
            BuildRect {
                min_x: BuildXy::new(old_rect.max_x.get() - DOOR_DEPTH_UNITS),
                min_y: old_rect.min_y,
                max_x: old_rect.max_x,
                max_y: old_rect.max_y,
            },
            BuildRect {
                min_x: old_rect.min_x,
                min_y: old_rect.min_y,
                max_x: BuildXy::new(old_rect.max_x.get() - DOOR_DEPTH_UNITS),
                max_y: old_rect.max_y,
            },
        ),
        Side::North => (
            BuildRect {
                min_x: old_rect.min_x,
                min_y: old_rect.min_y,
                max_x: old_rect.max_x,
                max_y: BuildXy::new(old_rect.min_y.get() + DOOR_DEPTH_UNITS),
            },
            BuildRect {
                min_x: old_rect.min_x,
                min_y: BuildXy::new(old_rect.min_y.get() + DOOR_DEPTH_UNITS),
                max_x: old_rect.max_x,
                max_y: old_rect.max_y,
            },
        ),
        Side::South => (
            BuildRect {
                min_x: old_rect.min_x,
                min_y: BuildXy::new(old_rect.max_y.get() - DOOR_DEPTH_UNITS),
                max_x: old_rect.max_x,
                max_y: old_rect.max_y,
            },
            BuildRect {
                min_x: old_rect.min_x,
                min_y: old_rect.min_y,
                max_x: old_rect.max_x,
                max_y: BuildXy::new(old_rect.max_y.get() - DOOR_DEPTH_UNITS),
            },
        ),
    };
    if old_rect.width() <= DOOR_DEPTH_UNITS
        || old_rect.height() <= DOOR_DEPTH_UNITS
        || new_rect.width() <= 0
        || new_rect.height() <= 0
    {
        return Err(GenerateError::Internal(
            "carving a door left no corridor behind".to_string(),
        ));
    }
    let new_portal = layout.alloc_portal();
    {
        let corridor = &mut layout.corridors[corridor_index];
        corridor.emitted = new_rect;
        if let Some(entry) = corridor.openings[side.index()]
            .iter_mut()
            .find(|opening| opening.portal_id == candidate.portal_id)
        {
            entry.portal_id = new_portal;
        } else {
            return Err(GenerateError::Internal(
                "corridor opening disappeared while carving a door".to_string(),
            ));
        }
    }
    let far_side = side.opposite();
    let mut openings = no_openings();
    openings[side.index()].push(Opening {
        start: opening.start,
        end: opening.end,
        portal_id: opening.portal_id,
    });
    openings[far_side.index()].push(Opening {
        start: opening.start,
        end: opening.end,
        portal_id: new_portal,
    });
    let lock = lock.map(|(color, tag)| DoorLockInfo {
        color,
        tag,
        approach_sector,
        approach_floor_pixels,
    });
    layout.doors.push(Door {
        rect: slice,
        openings,
        floor_pixels,
        lock,
    });
    Ok(())
}

fn graph_reachable(
    room_count: usize,
    edges: &[(usize, usize)],
    start: usize,
    excluded_connection: Option<usize>,
) -> Vec<bool> {
    let mut excluded_set = std::collections::BTreeSet::new();
    if let Some(connection) = excluded_connection {
        excluded_set.insert(connection);
    }
    graph_reachable_excluding(room_count, edges, start, &excluded_set)
}

fn graph_reachable_excluding(
    room_count: usize,
    edges: &[(usize, usize)],
    start: usize,
    excluded_connections: &std::collections::BTreeSet<usize>,
) -> Vec<bool> {
    let mut adj = vec![Vec::new(); room_count];
    for (connection, &(a, b)) in edges.iter().enumerate() {
        if excluded_connections.contains(&connection) {
            continue;
        }
        if a < room_count && b < room_count && a != b {
            adj[a].push(b);
            adj[b].push(a);
        }
    }
    for neighbors in &mut adj {
        neighbors.sort_unstable();
        neighbors.dedup();
    }
    let mut seen = vec![false; room_count];
    if start >= room_count {
        return seen;
    }
    seen[start] = true;
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(start);
    while let Some(node) = queue.pop_front() {
        for &next in &adj[node] {
            if !seen[next] {
                seen[next] = true;
                queue.push_back(next);
            }
        }
    }
    seen
}

fn room_graph_distances(room_count: usize, edges: &[(usize, usize)], start: usize) -> Vec<u32> {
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
    let mut dist = vec![u32::MAX; room_count];
    if start >= room_count {
        return dist;
    }
    dist[start] = 0;
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(start);
    while let Some(node) = queue.pop_front() {
        let next_dist = dist[node].saturating_add(1);
        for &next in &adj[node] {
            if dist[next] == u32::MAX {
                dist[next] = next_dist;
                queue.push_back(next);
            }
        }
    }
    dist
}

/// Smallest square whose leaf capacity is at least `rooms`.
///
/// Capacity of a `side × side` square, with leaves at least `min_part` on both
/// axes, is `ceil(sqrt(rooms))^2`, which is at least `rooms`. The square starts
/// at the origin and grows toward +X/+Y, matching the milestone 2 map.
fn root_square(params: &GenerateParams) -> Result<(TileRect, i32), GenerateError> {
    let room_min =
        i32::try_from(params.room_size_min).map_err(|_| GenerateError::RoomSizeOverflow {
            which: "min",
            value: params.room_size_min,
        })?;
    let min_part = room_min + 2 * MARGIN_TILES;
    let n_side = ceil_sqrt(params.rooms);
    let side = n_side
        .checked_mul(min_part)
        .ok_or_else(|| GenerateError::Internal("partition side overflowed i32".to_string()))?;
    let extent = side
        .checked_mul(TILE_XY)
        .ok_or_else(|| GenerateError::Internal("root extent overflowed i32".to_string()))?;
    if extent > COORD_LIMIT {
        return Err(GenerateError::CoordinateBound {
            rooms: params.rooms,
            room_min: params.room_size_min,
            side,
            extent,
            bound: COORD_LIMIT,
        });
    }
    if capacity(
        TileRect {
            x: 0,
            y: 0,
            w: side,
            h: side,
        },
        min_part,
    ) < params.rooms
    {
        return Err(GenerateError::CannotPartition {
            rooms: params.rooms,
        });
    }
    Ok((
        TileRect {
            x: 0,
            y: 0,
            w: side,
            h: side,
        },
        min_part,
    ))
}

fn ceil_sqrt(n: u32) -> i32 {
    let mut side = 1i32;
    while (side as u32).saturating_mul(side as u32) < n {
        side += 1;
    }
    side
}

/// How many `min_part` leaves a rectangle can be carved into.
///
/// Each leaf needs both sides at least `min_part`, and leaves do not overlap,
/// so the count cannot exceed `floor(w / min_part) * floor(h / min_part)`.
/// Splitting on multiples of `min_part` achieves that count, which is why a
/// child that passes this check can actually be partitioned.
fn capacity(rect: TileRect, min_part: i32) -> u32 {
    if min_part <= 0 || rect.w < min_part || rect.h < min_part {
        return 0;
    }
    let nx = (rect.w / min_part) as u32;
    let ny = (rect.h / min_part) as u32;
    nx.saturating_mul(ny)
}

fn build_node(
    partition: TileRect,
    count: u32,
    min_part: i32,
    room_min: i32,
    room_max: i32,
    rooms: &mut Vec<Room>,
    rng: &mut ChaCha8Rng,
) -> Result<Node, GenerateError> {
    if count == 1 {
        let rect = place_room(partition, room_min, room_max, rng)?;
        let room = rooms.len();
        rooms.push(Room {
            rect,
            partition,
            doors: no_openings(),
            // Filled by `assign_heights` once the whole layout exists.
            floor_pixels: DEFAULT_HALF_HEIGHT_PIXELS,
            clearance_pixels: DEFAULT_ROOM_HEIGHT_PIXELS,
        });
        return Ok(Node::Leaf { room });
    }
    // The split consumes RNG before either child does, so the stream order is
    // "this split, then the whole low subtree, then the whole high subtree".
    let choice = choose_split(partition, count, min_part, rng)?;
    let (low, high) = divide(partition, choice.vertical, choice.at);
    let left = build_node(
        low,
        choice.left_count,
        min_part,
        room_min,
        room_max,
        rooms,
        rng,
    )?;
    let right = build_node(
        high,
        count - choice.left_count,
        min_part,
        room_min,
        room_max,
        rooms,
        rng,
    )?;
    Ok(Node::Branch {
        rect: partition,
        split_vertical: choice.vertical,
        split_at: choice.at,
        left: Box::new(left),
        right: Box::new(right),
    })
}

struct SplitChoice {
    vertical: bool,
    at: i32,
    left_count: u32,
}

fn choose_split(
    rect: TileRect,
    count: u32,
    min_part: i32,
    rng: &mut ChaCha8Rng,
) -> Result<SplitChoice, GenerateError> {
    // Longer axis first, so partitions stay closer to square. A square draws
    // one coin flip; that is the only axis randomness.
    let prefer_vertical = if rect.w == rect.h {
        rng.gen_range(0..2) == 0
    } else {
        rect.w > rect.h
    };
    let axes = if prefer_vertical {
        [true, false]
    } else {
        [false, true]
    };
    for vertical in axes {
        let options = feasible_splits(rect, count, min_part, vertical);
        if options.is_empty() {
            continue;
        }
        let offset = options[rng.gen_range(0..options.len())];
        let at = if vertical {
            rect.x + offset
        } else {
            rect.y + offset
        };
        let (low, high) = divide(rect, vertical, at);
        let left_count = choose_left_count(low, high, count, min_part, rng)?;
        return Ok(SplitChoice {
            vertical,
            at,
            left_count,
        });
    }
    Err(GenerateError::CannotPartition { rooms: count })
}

fn feasible_splits(rect: TileRect, count: u32, min_part: i32, vertical: bool) -> Vec<i32> {
    let length = if vertical { rect.w } else { rect.h };
    if length < 2 * min_part {
        return Vec::new();
    }
    let mut offsets = Vec::new();
    for offset in min_part..=length - min_part {
        let at = if vertical {
            rect.x + offset
        } else {
            rect.y + offset
        };
        let (low, high) = divide(rect, vertical, at);
        if can_share(low, high, count, min_part) {
            offsets.push(offset);
        }
    }
    offsets
}

fn can_share(low: TileRect, high: TileRect, count: u32, min_part: i32) -> bool {
    let low_cap = capacity(low, min_part);
    let high_cap = capacity(high, min_part);
    if low_cap < 1 || high_cap < 1 {
        return false;
    }
    let left_min = 1u32.max(count.saturating_sub(high_cap));
    let left_max = (count - 1).min(low_cap);
    left_min <= left_max
}

fn choose_left_count(
    low: TileRect,
    high: TileRect,
    count: u32,
    min_part: i32,
    rng: &mut ChaCha8Rng,
) -> Result<u32, GenerateError> {
    let low_cap = capacity(low, min_part);
    let high_cap = capacity(high, min_part);
    let left_min = 1u32.max(count.saturating_sub(high_cap));
    let left_max = (count - 1).min(low_cap);
    if left_min > left_max {
        return Err(GenerateError::CannotPartition { rooms: count });
    }
    Ok(rng.gen_range(left_min..=left_max))
}

fn divide(rect: TileRect, vertical: bool, at: i32) -> (TileRect, TileRect) {
    if vertical {
        let low = TileRect {
            x: rect.x,
            y: rect.y,
            w: at - rect.x,
            h: rect.h,
        };
        let high = TileRect {
            x: at,
            y: rect.y,
            w: rect.right() - at,
            h: rect.h,
        };
        (low, high)
    } else {
        let low = TileRect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: at - rect.y,
        };
        let high = TileRect {
            x: rect.x,
            y: at,
            w: rect.w,
            h: rect.bottom() - at,
        };
        (low, high)
    }
}

fn place_room(
    partition: TileRect,
    room_min: i32,
    room_max: i32,
    rng: &mut ChaCha8Rng,
) -> Result<TileRect, GenerateError> {
    let avail_w = partition.w - 2 * MARGIN_TILES;
    let avail_h = partition.h - 2 * MARGIN_TILES;
    if avail_w < room_min || avail_h < room_min {
        return Err(GenerateError::Internal(
            "leaf is smaller than the minimum room plus margins".to_string(),
        ));
    }
    // `room_max` is a cap. A small leaf clamps the room rather than failing:
    // the caller asked for a maximum, not a promise that every room hits it.
    let max_w = avail_w.min(room_max);
    let max_h = avail_h.min(room_max);
    let w = rng.gen_range(room_min..=max_w);
    let h = rng.gen_range(room_min..=max_h);
    let x = partition.x + MARGIN_TILES + rng.gen_range(0..=avail_w - w);
    let y = partition.y + MARGIN_TILES + rng.gen_range(0..=avail_h - h);
    Ok(TileRect { x, y, w, h })
}

fn connect_tree(layout: &mut Layout, node: &Node) -> Result<(), GenerateError> {
    let Node::Branch {
        rect,
        split_vertical,
        split_at,
        left,
        right,
    } = node
    else {
        return Ok(());
    };
    let low_rooms = bordering(layout, left, *split_vertical, *split_at, true);
    let high_rooms = bordering(layout, right, *split_vertical, *split_at, false);
    if low_rooms.is_empty() || high_rooms.is_empty() {
        return Err(GenerateError::Internal(
            "a split has no room bordering one side".to_string(),
        ));
    }
    let (low, high) = pick_tree_pair(layout, &low_rooms, &high_rooms, *split_vertical)
        .ok_or_else(|| GenerateError::Internal("split pair list was empty".to_string()))?;
    connect_across(layout, low, high, *split_vertical, *split_at, *rect)?;
    layout.splits.push(SplitRecord {
        vertical: *split_vertical,
        at: *split_at,
        parent: *rect,
        low: low_rooms,
        high: high_rooms,
    });
    connect_tree(layout, left)?;
    connect_tree(layout, right)?;
    Ok(())
}

fn bordering(
    layout: &Layout,
    node: &Node,
    split_vertical: bool,
    split_at: i32,
    low_side: bool,
) -> Vec<usize> {
    let mut rooms = leaves_in(node);
    rooms.retain(|&index| borders(&layout.rooms[index], split_vertical, split_at, low_side));
    rooms.sort();
    rooms
}

fn leaves_in(node: &Node) -> Vec<usize> {
    match node {
        Node::Leaf { room } => vec![*room],
        Node::Branch { left, right, .. } => {
            let mut rooms = leaves_in(left);
            rooms.extend(leaves_in(right));
            rooms
        }
    }
}

fn borders(room: &Room, split_vertical: bool, split_at: i32, low_side: bool) -> bool {
    if low_side {
        major_hi(&room.partition, split_vertical) == split_at
    } else {
        major_lo(&room.partition, split_vertical) == split_at
    }
}

/// Prefer a pair that can take a straight doorway (more shared door tiles
/// wins). Ties break on minor-axis distance, then on room index. No RNG: the
/// tree must be a function of the placed rooms.
fn pick_tree_pair(
    layout: &Layout,
    low: &[usize],
    high: &[usize],
    split_vertical: bool,
) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    let mut best_rank: Option<(i32, i32, usize, usize)> = None;
    for &a in low {
        for &b in high {
            let straight = common_door_count(layout, a, b, split_vertical);
            let dist = minor_distance(&layout.rooms[a].rect, &layout.rooms[b].rect, split_vertical);
            let rank = (-straight, dist, a, b);
            let replace = match best_rank {
                None => true,
                Some(current) => rank < current,
            };
            if replace {
                best_rank = Some(rank);
                best = Some((a, b));
            }
        }
    }
    best
}

fn common_door_count(layout: &Layout, low: usize, high: usize, split_vertical: bool) -> i32 {
    let low_doors = valid_door_starts(&layout.rooms[low], high_major_side(split_vertical));
    let high_doors = valid_door_starts(&layout.rooms[high], low_major_side(split_vertical));
    low_doors
        .iter()
        .filter(|door| high_doors.contains(*door))
        .count() as i32
}

fn minor_distance(a: &TileRect, b: &TileRect, split_vertical: bool) -> i32 {
    (minor_center(a, split_vertical) - minor_center(b, split_vertical)).abs()
}

fn minor_center(rect: &TileRect, split_vertical: bool) -> i32 {
    if split_vertical {
        rect.y + rect.h / 2
    } else {
        rect.x + rect.w / 2
    }
}

fn connect_across(
    layout: &mut Layout,
    low: usize,
    high: usize,
    split_vertical: bool,
    split_at: i32,
    parent: TileRect,
) -> Result<(), GenerateError> {
    if let Some(door) = try_straight(layout, low, high, split_vertical) {
        add_straight(layout, low, high, split_vertical, door);
        return Ok(());
    }
    // The rooms do not share a 2-tile run of wall, or that run is blocked.
    // The gutter along the split is free of rooms (every room is inset by
    // `MARGIN_TILES`), so a jog through it can still join them.
    if try_add_jog(layout, low, high, split_vertical, split_at, parent) {
        return Ok(());
    }
    Err(GenerateError::TreeRoute { low, high })
}

fn check_tree(layout: &Layout) -> Result<(), GenerateError> {
    let rooms = layout.rooms.len();
    if rooms == 0 {
        return Err(GenerateError::Internal("layout has no rooms".to_string()));
    }
    if rooms == 1 {
        if !layout.edges.is_empty() {
            return Err(GenerateError::Internal(
                "a single room should have no corridors".to_string(),
            ));
        }
        return Ok(());
    }
    if layout.edges.len() != rooms - 1 || !connected(layout) {
        return Err(GenerateError::Internal(
            "spanning tree is missing an edge or is disconnected".to_string(),
        ));
    }
    Ok(())
}

fn place_loops(
    layout: &mut Layout,
    requested: u32,
    rng: &mut ChaCha8Rng,
) -> Result<(), GenerateError> {
    if requested == 0 {
        return Ok(());
    }
    let n = layout.rooms.len();
    // Fresh pairs first, so an extra edge prefers a new cycle over a second
    // corridor between rooms the tree already joined. Within each group the
    // shuffle is the only randomness; door positions themselves are scanned
    // from low to high, not drawn.
    let mut fresh = Vec::new();
    let mut parallel = Vec::new();
    for i in 0..n {
        for j in (i + 1)..n {
            if layout.edges.contains(&(i, j)) {
                parallel.push((i, j));
            } else {
                fresh.push((i, j));
            }
        }
    }
    fresh.shuffle(rng);
    parallel.shuffle(rng);
    fresh.append(&mut parallel);

    let mut placed = 0u32;
    for (a, b) in fresh {
        if placed == requested {
            break;
        }
        if try_add_extra(layout, a, b) {
            placed += 1;
        }
    }
    if placed < requested {
        return Err(GenerateError::NotEnoughLoops { requested, placed });
    }
    Ok(())
}

fn try_add_extra(layout: &mut Layout, a: usize, b: usize) -> bool {
    if try_add_straight_either(layout, a, b) {
        return true;
    }
    // Clone the split record so the jog can mutably borrow the layout. The
    // record is small (two room-index lists).
    let split = layout
        .splits
        .iter()
        .find(|split| split.links(a, b))
        .cloned();
    if let Some(split) = split {
        let (low, high) = if split.low.contains(&a) {
            (a, b)
        } else {
            (b, a)
        };
        return try_add_jog(layout, low, high, split.vertical, split.at, split.parent);
    }
    false
}

fn try_add_straight_either(layout: &mut Layout, a: usize, b: usize) -> bool {
    // Horizontal gap first (corridor runs in +X), then vertical. Both orders
    // of the pair are tried so the caller does not have to know which room is
    // on the low side.
    let attempts = [(a, b, true), (b, a, true), (a, b, false), (b, a, false)];
    for (low, high, split_vertical) in attempts {
        if let Some(door) = try_straight(layout, low, high, split_vertical) {
            add_straight(layout, low, high, split_vertical, door);
            return true;
        }
    }
    false
}

/// A straight corridor: one rectangle from `low`'s facing wall to `high`'s,
/// 2 tiles thick, at a doorway that sits strictly inside both walls.
///
/// Returns the minor coordinate of the first free doorway, scanning upward
/// (or rightward). `None` if the rooms do not face each other with a positive
/// gap, or every candidate rectangle hits a room or an existing corridor.
fn try_straight(layout: &Layout, low: usize, high: usize, split_vertical: bool) -> Option<i32> {
    let low_face = major_hi(&layout.rooms[low].rect, split_vertical);
    let high_face = major_lo(&layout.rooms[high].rect, split_vertical);
    if low_face >= high_face {
        return None;
    }
    let low_doors = valid_door_starts(&layout.rooms[low], high_major_side(split_vertical));
    let high_doors = valid_door_starts(&layout.rooms[high], low_major_side(split_vertical));
    for door in low_doors {
        if !high_doors.contains(&door) {
            continue;
        }
        let rect = straight_rect(split_vertical, low_face, high_face, door);
        if pieces_free(layout, &[rect]) {
            return Some(door);
        }
    }
    None
}

fn straight_rect(split_vertical: bool, low_face: i32, high_face: i32, door: i32) -> TileRect {
    rect_on_axes(
        split_vertical,
        low_face,
        high_face - low_face,
        door,
        DOOR_TILES,
    )
}

fn add_straight(layout: &mut Layout, low: usize, high: usize, split_vertical: bool, door: i32) {
    let low_face = major_hi(&layout.rooms[low].rect, split_vertical);
    let high_face = major_lo(&layout.rooms[high].rect, split_vertical);
    let rect = straight_rect(split_vertical, low_face, high_face, door);
    let id_low = layout.alloc_portal();
    let id_high = layout.alloc_portal();
    // The room's facing wall and the corridor's near wall are the same segment
    // walked opposite ways, so they share a portal id. The far end is the
    // other room.
    push_door(
        &mut layout.rooms[low],
        high_major_side(split_vertical),
        door,
        id_low,
    );
    push_door(
        &mut layout.rooms[high],
        low_major_side(split_vertical),
        door,
        id_high,
    );
    let mut openings = no_openings();
    push_opening(&mut openings, low_major_side(split_vertical), door, id_low);
    push_opening(
        &mut openings,
        high_major_side(split_vertical),
        door,
        id_high,
    );
    let connection = layout.edges.len();
    layout.corridors.push(Corridor {
        plan_rect: rect,
        emitted: BuildRect::from_tiles(rect.x, rect.y, rect.w, rect.h),
        openings,
        edge: (low.min(high), low.max(high)),
        connection,
        floor_pixels: DEFAULT_HALF_HEIGHT_PIXELS,
        clearance_pixels: DEFAULT_ROOM_HEIGHT_PIXELS,
    });
    layout.edges.push((low.min(high), low.max(high)));
}

/// Jog through the gutter on the low side of a split.
///
/// ```text
///   low room          gutter         high room
///   +------+          |spine|        +------+
///   |      +----------+     |        |      |
///   |      | approach |     +--------+      |
///   +------+          |     |        +------+
///                     +-----+
/// ```
///
/// The spine is 2 tiles wide (the margin) and tall enough that each doorway
/// is strictly inside its side wall. Approaches are omitted when a room
/// already ends on the gutter, in which case the room portals straight into
/// the spine. The high approach always exists: the high room is inset by at
/// least the margin past the split.
fn try_add_jog(
    layout: &mut Layout,
    low: usize,
    high: usize,
    split_vertical: bool,
    split_at: i32,
    parent: TileRect,
) -> bool {
    let low_doors = valid_door_starts(&layout.rooms[low], high_major_side(split_vertical));
    let high_doors = valid_door_starts(&layout.rooms[high], low_major_side(split_vertical));
    for &door_low in &low_doors {
        for &door_high in &high_doors {
            let Some(pieces) = jog_pieces(
                &layout.rooms[low].rect,
                &layout.rooms[high].rect,
                split_vertical,
                split_at,
                parent,
                door_low,
                door_high,
            ) else {
                continue;
            };
            let rects = pieces.rects();
            if pieces_free(layout, &rects) && rects.iter().all(|rect| parent.contains(*rect)) {
                commit_jog(
                    layout,
                    low,
                    high,
                    split_vertical,
                    door_low,
                    door_high,
                    pieces,
                );
                return true;
            }
        }
    }
    false
}

struct JogPieces {
    approach_low: Option<TileRect>,
    spine: TileRect,
    approach_high: TileRect,
}

impl JogPieces {
    fn rects(&self) -> Vec<TileRect> {
        let mut rects = Vec::new();
        if let Some(rect) = self.approach_low {
            rects.push(rect);
        }
        rects.push(self.spine);
        rects.push(self.approach_high);
        rects
    }
}

fn jog_pieces(
    low_rect: &TileRect,
    high_rect: &TileRect,
    split_vertical: bool,
    split_at: i32,
    parent: TileRect,
    door_low: i32,
    door_high: i32,
) -> Option<JogPieces> {
    let spine_major = split_at - MARGIN_TILES;
    let low_face = major_hi(low_rect, split_vertical);
    let high_face = major_lo(high_rect, split_vertical);
    // The low room must end on or before the gutter. The high room must start
    // after the split, leaving room for the high approach.
    if low_face > spine_major || high_face <= split_at {
        return None;
    }
    // Extend one tile past each doorway so the spine's side portals are
    // strictly inside the spine wall. `split_axis_aligned_wall` requires that.
    let minor_lo = door_low.min(door_high) - SHOULDER_TILES;
    let minor_hi = door_low.max(door_high) + DOOR_TILES + SHOULDER_TILES;
    if minor_lo < minor_lo_of(&parent, split_vertical)
        || minor_hi > minor_hi_of(&parent, split_vertical)
    {
        return None;
    }
    let approach_low = if low_face < spine_major {
        Some(rect_on_axes(
            split_vertical,
            low_face,
            spine_major - low_face,
            door_low,
            DOOR_TILES,
        ))
    } else {
        None
    };
    let spine = rect_on_axes(
        split_vertical,
        spine_major,
        MARGIN_TILES,
        minor_lo,
        minor_hi - minor_lo,
    );
    let approach_high = rect_on_axes(
        split_vertical,
        split_at,
        high_face - split_at,
        door_high,
        DOOR_TILES,
    );
    Some(JogPieces {
        approach_low,
        spine,
        approach_high,
    })
}

fn commit_jog(
    layout: &mut Layout,
    low: usize,
    high: usize,
    split_vertical: bool,
    door_low: i32,
    door_high: i32,
    pieces: JogPieces,
) {
    let id_room_low = layout.alloc_portal();
    let id_room_high = layout.alloc_portal();
    let id_spine_high = layout.alloc_portal();
    // No low approach: the room and the spine share the doorway, so they
    // share the portal id. With an approach, that id stays on the room side
    // and a new id joins the approach to the spine.
    let id_spine_low = if pieces.approach_low.is_some() {
        layout.alloc_portal()
    } else {
        id_room_low
    };

    push_door(
        &mut layout.rooms[low],
        high_major_side(split_vertical),
        door_low,
        id_room_low,
    );
    push_door(
        &mut layout.rooms[high],
        low_major_side(split_vertical),
        door_high,
        id_room_high,
    );

    if let Some(rect) = pieces.approach_low {
        let mut openings = no_openings();
        push_opening(
            &mut openings,
            low_major_side(split_vertical),
            door_low,
            id_room_low,
        );
        push_opening(
            &mut openings,
            high_major_side(split_vertical),
            door_low,
            id_spine_low,
        );
        let connection = layout.edges.len();
        layout.corridors.push(Corridor {
            plan_rect: rect,
            emitted: BuildRect::from_tiles(rect.x, rect.y, rect.w, rect.h),
            openings,
            edge: (low.min(high), low.max(high)),
            connection,
            floor_pixels: DEFAULT_HALF_HEIGHT_PIXELS,
            clearance_pixels: DEFAULT_ROOM_HEIGHT_PIXELS,
        });
    }

    let mut spine_openings = no_openings();
    push_opening(
        &mut spine_openings,
        low_major_side(split_vertical),
        door_low,
        id_spine_low,
    );
    push_opening(
        &mut spine_openings,
        high_major_side(split_vertical),
        door_high,
        id_spine_high,
    );
    let connection = layout.edges.len();
    let spine_rect = pieces.spine;
    layout.corridors.push(Corridor {
        plan_rect: spine_rect,
        emitted: BuildRect::from_tiles(spine_rect.x, spine_rect.y, spine_rect.w, spine_rect.h),
        openings: spine_openings,
        edge: (low.min(high), low.max(high)),
        connection,
        floor_pixels: DEFAULT_HALF_HEIGHT_PIXELS,
        clearance_pixels: DEFAULT_ROOM_HEIGHT_PIXELS,
    });

    let mut high_openings = no_openings();
    push_opening(
        &mut high_openings,
        low_major_side(split_vertical),
        door_high,
        id_spine_high,
    );
    push_opening(
        &mut high_openings,
        high_major_side(split_vertical),
        door_high,
        id_room_high,
    );
    let approach_high = pieces.approach_high;
    layout.corridors.push(Corridor {
        plan_rect: approach_high,
        emitted: BuildRect::from_tiles(
            approach_high.x,
            approach_high.y,
            approach_high.w,
            approach_high.h,
        ),
        openings: high_openings,
        edge: (low.min(high), low.max(high)),
        connection,
        floor_pixels: DEFAULT_HALF_HEIGHT_PIXELS,
        clearance_pixels: DEFAULT_ROOM_HEIGHT_PIXELS,
    });

    layout.edges.push((low.min(high), low.max(high)));
}

fn pieces_free(layout: &Layout, pieces: &[TileRect]) -> bool {
    for (index, piece) in pieces.iter().enumerate() {
        if piece.w <= 0 || piece.h <= 0 {
            return false;
        }
        if layout
            .rooms
            .iter()
            .any(|room| piece.interior_overlaps(room.rect))
        {
            return false;
        }
        if layout
            .corridors
            .iter()
            .any(|corridor| piece.interior_overlaps(corridor.plan_rect))
        {
            return false;
        }
        if pieces[index + 1..]
            .iter()
            .any(|other| piece.interior_overlaps(*other))
        {
            return false;
        }
    }
    true
}

fn valid_door_starts(room: &Room, side: Side) -> Vec<i32> {
    let (low, high) = wall_bounds(room.rect, side);
    let mut starts = Vec::new();
    if high - low < DOOR_TILES + 2 * SHOULDER_TILES {
        return starts;
    }
    let last = high - SHOULDER_TILES - DOOR_TILES;
    for start in (low + SHOULDER_TILES)..=last {
        let end = start + DOOR_TILES;
        if door_clear(&room.doors[side.index()], start, end) {
            starts.push(start);
        }
    }
    starts
}

fn door_clear(existing: &[Opening], start: i32, end: i32) -> bool {
    existing
        .iter()
        .all(|door| end + SHOULDER_TILES <= door.start || start >= door.end + SHOULDER_TILES)
}

fn push_door(room: &mut Room, side: Side, start: i32, portal_id: u32) {
    room.doors[side.index()].push(Opening {
        start,
        end: start + DOOR_TILES,
        portal_id,
    });
}

fn push_opening(openings: &mut [Vec<Opening>; 4], side: Side, start: i32, portal_id: u32) {
    openings[side.index()].push(Opening {
        start,
        end: start + DOOR_TILES,
        portal_id,
    });
}

fn connected(layout: &Layout) -> bool {
    let n = layout.rooms.len();
    if n == 0 {
        return false;
    }
    let mut adj = vec![Vec::new(); n];
    for &(a, b) in &layout.edges {
        adj[a].push(b);
        adj[b].push(a);
    }
    // Sort so a later change cannot make a traversal depend on push order.
    for neighbors in &mut adj {
        neighbors.sort();
    }
    let mut seen = vec![false; n];
    let mut queue = std::collections::VecDeque::new();
    seen[0] = true;
    queue.push_back(0);
    while let Some(node) = queue.pop_front() {
        for &next in &adj[node] {
            if !seen[next] {
                seen[next] = true;
                queue.push_back(next);
            }
        }
    }
    seen.iter().all(|visited| *visited)
}

/// Top-left leaf in screen space (+Y down): smallest partition y, then x.
/// That room is emitted as sector 0 so the header start sector is 0, matching
/// the hand-built maps. The player stands at the room center, angle 0 (+X).
fn choose_start(rooms: &[Room]) -> usize {
    rooms
        .iter()
        .enumerate()
        .min_by_key(|(index, room)| (room.partition.y, room.partition.x, *index))
        .map(|(index, _)| index)
        .unwrap_or(0)
}

fn emit_map(
    layout: &Layout,
    plan: &FeaturePlan,
    catalog: Option<&Catalog>,
    params: &GenerateParams,
    rng: &mut ChaCha8Rng,
) -> Result<Map, GenerateError> {
    let mut draft = Vec::new();
    let mut ranges = Vec::new();
    let mut order = vec![layout.start];
    for index in 0..layout.rooms.len() {
        if index != layout.start {
            order.push(index);
        }
    }
    for &room_index in &order {
        let rect = checked_build_rect(layout.rooms[room_index].rect)?;
        let walls = emit_rect(rect, &layout.rooms[room_index].doors)?;
        push_sector(&mut draft, &mut ranges, &walls)?;
    }
    for corridor in &layout.corridors {
        // `emitted` is the exact Build-unit rectangle after any thin door was
        // carved from one corridor end; `plan_rect` stays whole-tile.
        let walls = emit_rect(corridor.emitted, &corridor.openings)?;
        push_sector(&mut draft, &mut ranges, &walls)?;
    }
    for door in &layout.doors {
        let walls = emit_rect(door.rect, &door.openings)?;
        push_sector(&mut draft, &mut ranges, &walls)?;
    }
    pair_portals(&mut draft)?;
    close_loops(&mut draft, &ranges)?;
    let walls = draft
        .iter()
        .map(|wall| wall_from_draft(&draft, wall))
        .collect::<Result<Vec<_>, _>>()?;

    // Gather each sector's height and lotag in emission order: start room,
    // the other rooms, corridors, then door sectors (closed, ceiling=floor).
    let mut sector_floors = Vec::with_capacity(ranges.len());
    let mut sector_lotags = Vec::with_capacity(ranges.len());
    for &room_index in &order {
        let room = &layout.rooms[room_index];
        sector_floors.push((room.floor_pixels, room.clearance_pixels));
        sector_lotags.push(if plan.secret_rooms.contains(&room_index) {
            ST_SECRET_ROOM
        } else {
            0
        });
    }
    for corridor in &layout.corridors {
        sector_floors.push((corridor.floor_pixels, corridor.clearance_pixels));
        sector_lotags.push(0);
    }
    let door_sector_start = layout.rooms.len() + layout.corridors.len();
    for door in &layout.doors {
        // Closed ST_20 door: ceilingz == floorz; it opens to the neighboring
        // ceiling when used (sector.cpp `ST_20_CEILING_DOOR`).
        sector_floors.push((door.floor_pixels, 0));
        sector_lotags.push(ST_CEILING_DOOR);
    }
    if sector_floors.len() != ranges.len() {
        return Err(GenerateError::Internal(
            "sector range order does not match room/corridor/door order".to_string(),
        ));
    }

    // Standing camera is always the start room's floor minus Duke's
    // floorzoffset (40 pixels), so it follows the start room's base height.
    let start_room = &layout.rooms[layout.start];
    let start_z = ScaledZ::from_pixels(start_room.floor_pixels - STANDING_OFFSET_PIXELS);
    let start_x = scale_tile(start_room.rect.x + start_room.rect.w / 2)?;
    let start_y = scale_tile(start_room.rect.y + start_room.rect.h / 2)?;
    // Room graph, not the portal graph. A corridor is a sector between rooms,
    // so portal distance would rank a jogged corridor as farther than a
    // straight one and could pick a corridor as the "farthest sector". The
    // exit belongs in a room. `farthest_room` breaks ties by the smaller index.
    let exit_room = exit::farthest_room(layout.rooms.len(), &layout.edges, layout.start);
    let exit_sector = room_sector(layout.start, layout.rooms.len(), exit_room);
    let exit_floor_pixels = layout.rooms[exit_room].floor_pixels;
    let exit_floor_z = ScaledZ::from_pixels(exit_floor_pixels);
    let range = &ranges[exit_sector as usize];
    let exit_sprite = exit::place_in_sector(
        &walls,
        range.wallptr,
        range.wallnum,
        exit_floor_z,
        exit_sector,
        (start_x, start_y),
        (1, 0),
    )
    .map_err(|err| GenerateError::Internal(err.to_string()))?;
    let mut sectors: Vec<Sector> = ranges
        .iter()
        .zip(sector_floors.iter())
        .zip(sector_lotags.iter())
        .map(|((range, &(floor_pixels, clearance_pixels)), &lotag)| {
            let floor_z = ScaledZ::from_pixels(floor_pixels);
            let ceiling_z = ScaledZ::from_pixels(floor_pixels - clearance_pixels);
            let mut sector = editor_sector(range, ceiling_z, floor_z);
            sector.lotag = lotag;
            sector
        })
        .collect();
    let mut walls = walls;

    // Resolve the theme: `--theme` selection, else the catalog's first theme,
    // else the verified BRICK fixture. The same RNG draw sequence runs for
    // every theme (including the one-tile fixture), so a fixture-equivalent
    // theme does not perturb geometry.
    let fixture = fixture_theme();
    let style = match catalog {
        Some(catalog) => catalog.effective_theme().unwrap_or(&fixture),
        None => &fixture,
    };
    apply_theme(
        style,
        &mut walls,
        &mut sectors,
        &ranges,
        door_sector_start,
        rng,
    )?;

    // Wire locked doors: one invisible ACTIVATORLOCKED sprite inside each
    // locked door sector, plus an ACCESSSWITCH wall on the approach side.
    let door_sprites = place_door_wiring(layout, &walls, &ranges, door_sector_start, &exit_sprite)?;

    // Population draws only when a catalog was supplied. Heights are stored
    // per area so each sprite sits on its own sector's floor.
    let populated = match catalog {
        Some(catalog) => {
            let areas = build_areas(layout)?;
            populate::populate_planned(
                catalog,
                params,
                &areas,
                &plan.room_types,
                &plan.key_rooms,
                layout.start,
                &layout.edges,
                (start_x, start_y),
                (exit_sprite.x, exit_sprite.y),
                rng,
            )?
        }
        None => Vec::new(),
    };

    let mut sprites = Vec::with_capacity(1 + door_sprites.len() + populated.len());
    // Keep the exit first: milestone 4 tests and the validator treat sprite 0
    // as the level exit in generated maps.
    sprites.push(exit_sprite);
    sprites.extend(door_sprites);
    sprites.extend(populated);

    Ok(Map {
        version: MAP_VERSION,
        start: PlayerStart {
            x: start_x,
            y: start_y,
            z: start_z,
            // 0 faces +X. buildinf.txt: 0..2048, clockwise from the right.
            angle: BuildAngle::new(0),
            sector: 0,
        },
        sectors,
        walls,
        sprites,
    })
}

/// Verified fixture used when no catalog is supplied (or its themes list is
/// empty): `BRICK` (626) on wall/floor/ceiling surfaces, shade 0, and the
/// stock `DOORTILE1` (152) on doors so they stand out from walls.
fn fixture_theme() -> Theme {
    let surface = || SurfaceTile {
        picnum: BRICK,
        note: "BRICK fixture".to_string(),
        weight: 1.0,
    };
    Theme {
        name: "fixture".to_string(),
        wall_tiles: vec![surface()],
        floor_tiles: vec![surface()],
        ceiling_tiles: vec![surface()],
        door_tile: Some(DoorTile {
            picnum: DOORTILE1,
            note: "DOORTILE1 stock door face".to_string(),
        }),
        shade_range: (0, 0),
        decor_groups: Vec::new(),
        shareware: Shareware::Unknown,
        reviewed: false,
        source: None,
    }
}

/// Apply theme textures, per-sector shade variation, and a modest visibility
/// value deterministically with `rng`.
///
/// Every sector makes the same five draws (floor tile, ceiling tile, wall
/// tile, shade, visibility), regardless of how many candidate tiles the theme
/// lists, so the RNG stream stays predictable. Shade comes from the theme's
/// ordered `shade_range`. Visibility is drawn from 0..=16: 0 means the engine
/// uses global visibility (`engine.cpp` around line 2817), and small non-zero
/// values slightly scale `globvis` for ambience. Generator policy; see
/// `docs/decisions.md`.
fn apply_theme(
    theme: &Theme,
    walls: &mut [Wall],
    sectors: &mut [Sector],
    ranges: &[SectorRange],
    door_sector_start: usize,
    rng: &mut ChaCha8Rng,
) -> Result<(), GenerateError> {
    if theme.wall_tiles.is_empty() || theme.floor_tiles.is_empty() || theme.ceiling_tiles.is_empty()
    {
        return Err(GenerateError::Internal(
            "a theme applied to geometry needs wall, floor, and ceiling tiles".to_string(),
        ));
    }
    // The theme's door tile wins when it is a real, distinguishable door
    // texture. If it equals every wall tile in the theme (the old shipped
    // fixture theme used BRICK for both), doors would be invisible against
    // the walls, so fall back to the verified stock `DOORTILE1` (152).
    let theme_door = theme
        .door_tile
        .as_ref()
        .map(|tile| tile.picnum)
        .unwrap_or(DOORTILE1);
    let door_tile = if theme
        .wall_tiles
        .iter()
        .all(|tile| tile.picnum == theme_door)
    {
        DOORTILE1
    } else {
        theme_door
    };
    let (shade_min, shade_max) = theme.shade_range;
    if shade_min > shade_max {
        return Err(GenerateError::Internal(
            "theme shade_range is not ordered".to_string(),
        ));
    }
    for (index, sector) in sectors.iter_mut().enumerate() {
        let floor = choose_surface(rng, &theme.floor_tiles)?;
        let ceiling = choose_surface(rng, &theme.ceiling_tiles)?;
        let wall_tile = choose_surface(rng, &theme.wall_tiles)?;
        let shade = rng.gen_range(i32::from(shade_min)..=i32::from(shade_max)) as i8;
        let visibility = rng.gen_range(0u8..=SECTOR_VISIBILITY_MAX);
        sector.floor_picnum = floor;
        sector.ceiling_picnum = ceiling;
        sector.floor_shade = shade;
        sector.ceiling_shade = shade;
        sector.floor_pal = 0;
        sector.ceiling_pal = 0;
        sector.visibility = visibility;
        let range = ranges.get(index).ok_or_else(|| {
            GenerateError::Internal("sector range missing during theme apply".to_string())
        })?;
        let start = range.wallptr as usize;
        let end = start + range.wallnum as usize;
        let in_door_sector = index >= door_sector_start;
        // Door faces are the portal walls touching a door sector. When the
        // door is closed (`ceilingz == floorz`) Build draws the front wall's
        // `picnum` above the neighbor ceiling (`engine.cpp` around line 4710),
        // so both sides of each door portal carry the door tile. The door
        // sector's solid side walls (the jamb faces) also carry it so the
        // whole doorway reads as one distinct frame; ordinary walls keep the
        // sector's theme wall tile.
        for wall in &mut walls[start..end] {
            let door_face = in_door_sector || wall.nextsector >= door_sector_start as i16;
            wall.picnum = if door_face { door_tile } else { wall_tile };
            wall.shade = shade;
            wall.pal = 0;
            // Keep the masked-wall texture unused (cstat bit 4 is clear).
            wall.overpicnum = PicNum::new(0);
        }
    }
    Ok(())
}

/// Add the locked-door companion wiring:
/// - `ACTIVATORLOCKED` (picnum 4, lotag = tag) inside each locked door sector;
///   `A_Spawn` ORs 16384 into that sector's lotag at level start.
/// - one `ACCESSSWITCH` wall-aligned sprite (picnum 130) 1 Build unit in
///   front of a solid wall in the start-side approach sector, with `pal`
///   matching the key color, `lotag` = tag, and `cstat` 80 (wall-aligned,
///   one-sided). Using it with the matching card toggles the activator's lock
///   bit.
///
/// Earlier builds painted picnum 130 onto the whole wall, which repeated the
/// switch texture across the entire segment; shipping maps overwhelmingly use
/// a sprite (69 access-switch sprites vs. 3 walls in the local DUKE3D maps)
/// and `P_ActivateSwitch` accepts `SWITCH_SPRITE` (`sector.cpp` 1276-1291).
/// The sprite geometry mirrors the verified nuke-button wall mount: midpoint
/// nudged 1 unit along the inward normal (`docs/verify.md`).
fn place_door_wiring(
    layout: &Layout,
    walls: &[Wall],
    ranges: &[SectorRange],
    door_sector_start: usize,
    exit_sprite: &Sprite,
) -> Result<Vec<Sprite>, GenerateError> {
    let mut sprites = Vec::new();
    for (door_index, door) in layout.doors.iter().enumerate() {
        let Some(lock) = &door.lock else {
            continue;
        };
        let door_sector = door_sector_start + door_index;
        let door_sector_i16 = i16::try_from(door_sector).map_err(|_| {
            GenerateError::Internal("too many sectors for an i16 index".to_string())
        })?;
        // Door rectangle is already in Build units (64 deep), so its exact
        // center is the midpoint 32 units from each face and inside the thin
        // sector. This keeps ACTIVATORLOCKED off every wall.
        let (center_x, center_y) = door.rect.center();
        let floor_z = ScaledZ::from_pixels(door.floor_pixels);
        // Invisible at spawn (`A_Spawn` sets cstat = 32768, statnum =
        // STAT_ACTIVATOR). Store editor defaults in the map file; the game
        // applies cstat/statnum on load.
        sprites.push(Sprite {
            x: center_x,
            y: center_y,
            z: floor_z,
            cstat: 0,
            picnum: ACTIVATORLOCKED,
            shade: 0,
            pal: 0,
            clipdist: 32,
            blend: 0,
            xrepeat: 64,
            yrepeat: 64,
            xoffset: 0,
            yoffset: 0,
            sectnum: door_sector_i16,
            statnum: 0,
            ang: 1536,
            owner: -1,
            xvel: 0,
            yvel: 0,
            zvel: 0,
            lotag: lock.tag,
            hitag: 0,
            extra: EXTRA_NONE,
        });

        // Choose the solid wall of the approach sector whose midpoint is
        // closest to the door, skipping a wall near the exit button so the
        // two use actions do not overlap.
        let approach = lock.approach_sector as usize;
        let range = ranges.get(approach).ok_or_else(|| {
            GenerateError::Internal("locked door approach sector is out of range".to_string())
        })?;
        let start = range.wallptr as usize;
        let end = start + range.wallnum as usize;
        let exit_x = i64::from(exit_sprite.x.get());
        let exit_y = i64::from(exit_sprite.y.get());
        let mut best: Option<(i64, usize)> = None;
        for index in start..end {
            let wall = &walls[index];
            if wall.nextsector >= 0 {
                continue;
            }
            let next = wall.point2 as usize;
            if next >= walls.len() {
                continue;
            }
            let x1 = i64::from(wall.x.get());
            let y1 = i64::from(wall.y.get());
            let x2 = i64::from(walls[next].x.get());
            let y2 = i64::from(walls[next].y.get());
            let mid_x = x1 + (x2 - x1) / 2;
            let mid_y = y1 + (y2 - y1) / 2;
            if (mid_x - exit_x).pow(2) + (mid_y - exit_y).pow(2) < 512 * 512 {
                continue;
            }
            let dx = mid_x - i64::from(center_x.get());
            let dy = mid_y - i64::from(center_y.get());
            let dist2 = dx * dx + dy * dy;
            if best.is_none_or(|(current, _)| dist2 < current) {
                best = Some((dist2, index));
            }
        }
        let Some((_, wall_index)) = best else {
            return Err(GenerateError::Internal(format!(
                "no solid wall for locked door switch in sector {approach}"
            )));
        };
        let wall = &walls[wall_index];
        let next = wall.point2 as usize;
        let dx = walls[next].x.get() - wall.x.get();
        let dy = walls[next].y.get() - wall.y.get();
        let (nx, ny, angle) = exit::inward_normal(dx, dy).ok_or_else(|| {
            GenerateError::Internal(format!("door switch wall {wall_index} is not axis-aligned"))
        })?;
        let mid_x = wall.x.get() + dx / 2;
        let mid_y = wall.y.get() + dy / 2;
        let mount_x = mid_x + nx * exit::EXIT_WALL_INSET;
        let mount_y = mid_y + ny * exit::EXIT_WALL_INSET;
        // Tile 130 is 64x32 ART pixels. With the editor repeat 64 that is a
        // 64x32 editor-pixel switch. Sitting its bottom 16 px above the floor
        // makes it span 16..48 px above the floor, covering the standing eye
        // ray (40 px) and the two shifted `neartag` rays (+8 and +16 px).
        sprites.push(Sprite {
            x: BuildXy::new(mount_x),
            y: BuildXy::new(mount_y),
            z: ScaledZ::from_pixels(lock.approach_floor_pixels - DOOR_SWITCH_ABOVE_FLOOR_PIXELS),
            cstat: CSTAT_SPRITE_ALIGNMENT_WALL | CSTAT_SPRITE_ONE_SIDED,
            picnum: ACCESSSWITCH,
            shade: 0,
            pal: lock.color.palette(),
            clipdist: 32,
            blend: 0,
            xrepeat: DOOR_SWITCH_REPEAT,
            yrepeat: DOOR_SWITCH_REPEAT,
            xoffset: 0,
            yoffset: 0,
            sectnum: lock.approach_sector,
            statnum: 0,
            ang: angle,
            owner: -1,
            xvel: 0,
            yvel: 0,
            zvel: 0,
            lotag: lock.tag,
            hitag: 0,
            extra: EXTRA_NONE,
        });
    }
    Ok(sprites)
}

/// Editor repeat for the one-piece access-switch wall sprite.
const DOOR_SWITCH_REPEAT: u8 = 64;

/// Bottom of the access-switch sprite above the approach floor, in editor
/// pixels. With the 32-pixel-tall `ACCESSSWITCH` tile at repeat 64 the sprite
/// covers the standing use rays (`floorzoffset` 40 px plus the 8/16 px
/// `neartag` offsets).
const DOOR_SWITCH_ABOVE_FLOOR_PIXELS: i32 = 16;

/// Maximum value drawn for sector visibility. 0 = engine global visibility;
/// small positive values (1..=16) are a gentle ambience range.
const SECTOR_VISIBILITY_MAX: u8 = 16;

fn choose_surface(rng: &mut ChaCha8Rng, tiles: &[SurfaceTile]) -> Result<PicNum, GenerateError> {
    let total: f64 = tiles
        .iter()
        .filter(|tile| tile.weight.is_finite() && tile.weight > 0.0)
        .map(|tile| tile.weight)
        .sum();
    if !total.is_finite() || total <= 0.0 {
        return Err(GenerateError::Internal(
            "theme tile list has no positive weight".to_string(),
        ));
    }
    let mut draw = rng.gen_range(0.0..total);
    let mut last = None;
    for tile in tiles {
        if !tile.weight.is_finite() || tile.weight <= 0.0 {
            continue;
        }
        last = Some(tile.picnum);
        if draw < tile.weight {
            return Ok(tile.picnum);
        }
        draw -= tile.weight;
    }
    last.ok_or_else(|| GenerateError::Internal("theme tile selection failed".to_string()))
}

/// Convert the private layout rectangles into the neutral geometry the
/// population module sees: Build-unit bounds and portal segments.
fn build_areas(layout: &Layout) -> Result<Vec<Area>, GenerateError> {
    let room_count = layout.rooms.len();
    let mut areas = Vec::with_capacity(room_count + layout.corridors.len() + layout.doors.len());
    for (room_index, room) in layout.rooms.iter().enumerate() {
        let sector = room_sector(layout.start, room_count, room_index);
        let rect = checked_build_rect(room.rect)?;
        let portals = opening_portals(rect, &room.doors)?;
        areas.push(Area {
            sector,
            rect,
            portals,
            room: Some(room_index),
            floor_z: ScaledZ::from_pixels(room.floor_pixels),
            ceiling_z: ScaledZ::from_pixels(room.floor_pixels - room.clearance_pixels),
            door: false,
        });
    }
    for (corridor_index, corridor) in layout.corridors.iter().enumerate() {
        let sector = i16::try_from(room_count + corridor_index).map_err(|_| {
            GenerateError::Internal("too many sectors for an i16 index".to_string())
        })?;
        let rect = corridor.emitted;
        let portals = opening_portals(rect, &corridor.openings)?;
        areas.push(Area {
            sector,
            rect,
            portals,
            room: None,
            floor_z: ScaledZ::from_pixels(corridor.floor_pixels),
            ceiling_z: ScaledZ::from_pixels(corridor.floor_pixels - corridor.clearance_pixels),
            door: false,
        });
    }
    // Door sectors are included in the graph (so corridors can reach rooms
    // through them for distance calculations) but receive no catalog sprites.
    for (door_index, door) in layout.doors.iter().enumerate() {
        let sector =
            i16::try_from(room_count + layout.corridors.len() + door_index).map_err(|_| {
                GenerateError::Internal("too many sectors for an i16 index".to_string())
            })?;
        let rect = door.rect;
        let portals = opening_portals(rect, &door.openings)?;
        let floor_z = ScaledZ::from_pixels(door.floor_pixels);
        areas.push(Area {
            sector,
            rect,
            portals,
            room: None,
            floor_z,
            ceiling_z: floor_z,
            door: true,
        });
    }
    Ok(areas)
}

fn opening_portals(
    rect: BuildRect,
    openings: &[Vec<Opening>; 4],
) -> Result<Vec<Portal>, GenerateError> {
    let mut portals = Vec::new();
    for side in Side::all() {
        for opening in &openings[side.index()] {
            let first = point_on_side(rect, side, scale_tile(opening.start)?);
            let second = point_on_side(rect, side, scale_tile(opening.end)?);
            portals.push(Portal {
                a: first,
                b: second,
            });
        }
    }
    Ok(portals)
}

/// Sector index of a room, matching the order [`emit_map`] writes sectors.
///
/// The start room is sector 0. Other rooms follow in index order. Corridors
/// come after every room, so a room's sector index is not shifted by them.
fn room_sector(start: usize, room_count: usize, room: usize) -> i16 {
    if room == start {
        return 0;
    }
    let mut sector = 1i16;
    for index in 0..room_count {
        if index == start {
            continue;
        }
        if index == room {
            return sector;
        }
        sector += 1;
    }
    0
}

fn editor_sector(range: &SectorRange, ceiling_z: ScaledZ, floor_z: ScaledZ) -> Sector {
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

fn wall_from_draft(draft: &[DraftWall], wall: &DraftWall) -> Result<Wall, GenerateError> {
    let next = usize::try_from(wall.point2).map_err(|_| {
        GenerateError::Internal("point2 was not assigned before repeat calculation".to_string())
    })?;
    let partner = draft.get(next).ok_or_else(|| {
        GenerateError::Internal("point2 points outside the wall array".to_string())
    })?;
    let length = (partner.x.get() - wall.x.get()).abs() + (partner.y.get() - wall.y.get()).abs();
    let opening = wall.portal_id.is_some();
    Ok(Wall {
        x: wall.x,
        y: wall.y,
        point2: wall.point2,
        nextwall: wall.nextwall,
        nextsector: wall.nextsector,
        cstat: if opening {
            OPENING_CSTAT
        } else {
            CSTAT_WALL_BLOCK | CSTAT_WALL_BLOCK_HITSCAN
        },
        picnum: BRICK,
        // Not displayed: cstat bit 4 is clear. 0 is the editor memset default,
        // not a texture still to be chosen. See docs/verify.md.
        overpicnum: PicNum::new(0),
        shade: 0,
        pal: 0,
        xrepeat: room::editor_xrepeat(length, EDITOR_YREPEAT),
        yrepeat: EDITOR_YREPEAT,
        xpanning: 0,
        ypanning: 0,
        lotag: 0,
        hitag: 0,
        extra: EXTRA_NONE,
    })
}

fn push_sector(
    draft: &mut Vec<DraftWall>,
    ranges: &mut Vec<SectorRange>,
    walls: &[WallSeed],
) -> Result<(), GenerateError> {
    if walls.len() < 3 {
        return Err(GenerateError::Internal(
            "a sector needs at least 3 walls".to_string(),
        ));
    }
    let sector = i16::try_from(ranges.len())
        .map_err(|_| GenerateError::Internal("too many sectors for an i16 index".to_string()))?;
    let wallptr = i16::try_from(draft.len())
        .map_err(|_| GenerateError::Internal("too many walls for an i16 index".to_string()))?;
    let wallnum = i16::try_from(walls.len())
        .map_err(|_| GenerateError::Internal("a sector has too many walls".to_string()))?;
    for wall in walls {
        draft.push(DraftWall {
            x: wall.at.0,
            y: wall.at.1,
            portal_id: wall.portal_id,
            sector,
            nextwall: NO_WALL,
            nextsector: NO_SECTOR,
            point2: NO_WALL,
        });
    }
    ranges.push(SectorRange { wallptr, wallnum });
    Ok(())
}

fn pair_portals(draft: &mut [DraftWall]) -> Result<(), GenerateError> {
    // BTreeMap, not HashMap: if a bug ever iterated this to build geometry,
    // the order would still follow portal id, which is assigned in route order.
    let mut by_id: std::collections::BTreeMap<u32, Vec<usize>> = std::collections::BTreeMap::new();
    for (index, wall) in draft.iter().enumerate() {
        if let Some(id) = wall.portal_id {
            by_id.entry(id).or_default().push(index);
        }
    }
    for (id, walls) in by_id {
        if walls.len() != 2 {
            return Err(GenerateError::Internal(format!(
                "portal {id} has {} walls, expected 2",
                walls.len()
            )));
        }
        let a = walls[0];
        let b = walls[1];
        let sector_b = draft[b].sector;
        let sector_a = draft[a].sector;
        draft[a].nextwall = i16::try_from(b).map_err(|_| {
            GenerateError::Internal("partner wall index does not fit i16".to_string())
        })?;
        draft[a].nextsector = sector_b;
        draft[b].nextwall = i16::try_from(a).map_err(|_| {
            GenerateError::Internal("partner wall index does not fit i16".to_string())
        })?;
        draft[b].nextsector = sector_a;
    }
    Ok(())
}

fn close_loops(draft: &mut [DraftWall], ranges: &[SectorRange]) -> Result<(), GenerateError> {
    for range in ranges {
        let first = usize::try_from(range.wallptr)
            .map_err(|_| GenerateError::Internal("negative wallptr".to_string()))?;
        let count = usize::try_from(range.wallnum)
            .map_err(|_| GenerateError::Internal("negative wallnum".to_string()))?;
        if count < 3 || first + count > draft.len() {
            return Err(GenerateError::Internal(
                "sector wall range is outside the draft".to_string(),
            ));
        }
        let last = first + count - 1;
        // Each wall points at the next start in the loop. The last wall points
        // back at the first, which is what `point2` means in buildinf.txt.
        for (point2, wall) in (range.wallptr + 1..).zip(draft[first..last].iter_mut()) {
            wall.point2 = point2;
        }
        draft[last].point2 = range.wallptr;
    }
    Ok(())
}

/// Walls of one clockwise rectangle, with doorways inserted.
///
/// The rectangle is in Build x/y units so room, corridor, and sub-tile door
/// sectors all share one emitter. A full-side opening (the corridor end that
/// *is* the doorway) stays one wall; a partial opening is split by
/// [`portals::split_axis_aligned_wall`], the same helper the milestone 2 map
/// uses, so left / portal / right stay in `point2` order. Opening endpoints
/// remain tile-based (the doorway width is always whole tiles) and are scaled
/// here.
fn emit_rect(
    rect: BuildRect,
    openings: &[Vec<Opening>; 4],
) -> Result<Vec<WallSeed>, GenerateError> {
    let mut walls = Vec::new();
    for side in Side::all() {
        walls.extend(emit_side(rect, side, &openings[side.index()])?);
    }
    if walls.len() < 3 {
        return Err(GenerateError::Internal(
            "rectangle emitted fewer than 3 walls".to_string(),
        ));
    }
    Ok(walls)
}

fn emit_side(
    rect: BuildRect,
    side: Side,
    openings: &[Opening],
) -> Result<Vec<WallSeed>, GenerateError> {
    let (start, end) = side_endpoints(rect, side);
    let (low, high) = unit_wall_bounds(rect, side);
    if openings.is_empty() {
        return Ok(vec![WallSeed {
            at: start,
            portal_id: None,
        }]);
    }

    let mut ordered = openings.to_vec();
    sort_in_walk_order(&mut ordered, side);
    if ordered.len() == 1 {
        let opening_start = scale_tile(ordered[0].start)?;
        let opening_end = scale_tile(ordered[0].end)?;
        if opening_start == low && opening_end == high {
            return Ok(vec![WallSeed {
                at: start,
                portal_id: Some(ordered[0].portal_id),
            }]);
        }
    }

    let mut points = Vec::new();
    let mut cursor = start;
    for opening in &ordered {
        let opening_start = scale_tile(opening.start)?;
        let opening_end = scale_tile(opening.end)?;
        if opening_start.get() <= low.get()
            || opening_end.get() >= high.get()
            || opening_start.get() >= opening_end.get()
        {
            return Err(GenerateError::Internal(format!(
                "opening {}..{} is not strictly inside wall {}..{}",
                opening_start.get(),
                opening_end.get(),
                low.get(),
                high.get()
            )));
        }
        let first = if walk_increases(side) {
            opening_start
        } else {
            opening_end
        };
        let second = if walk_increases(side) {
            opening_end
        } else {
            opening_start
        };
        let split = portals::split_axis_aligned_wall(
            cursor,
            end,
            point_on_side(rect, side, first),
            point_on_side(rect, side, second),
        )?;
        points.push(WallSeed {
            at: cursor,
            portal_id: None,
        });
        points.push(WallSeed {
            at: split.portal.start,
            portal_id: Some(opening.portal_id),
        });
        cursor = split.right.start;
    }
    points.push(WallSeed {
        at: cursor,
        portal_id: None,
    });
    Ok(points)
}

fn sort_in_walk_order(openings: &mut [Opening], side: Side) {
    if walk_increases(side) {
        openings.sort_by_key(|opening| opening.start);
    } else {
        // South and west are walked toward decreasing coordinates, so the
        // opening whose far end is encountered first comes first.
        openings.sort_by_key(|opening| std::cmp::Reverse(opening.end));
    }
}

fn walk_increases(side: Side) -> bool {
    matches!(side, Side::North | Side::East)
}

fn side_endpoints(rect: BuildRect, side: Side) -> ((BuildXy, BuildXy), (BuildXy, BuildXy)) {
    match side {
        Side::North => ((rect.min_x, rect.min_y), (rect.max_x, rect.min_y)),
        Side::East => ((rect.max_x, rect.min_y), (rect.max_x, rect.max_y)),
        Side::South => ((rect.max_x, rect.max_y), (rect.min_x, rect.max_y)),
        Side::West => ((rect.min_x, rect.max_y), (rect.min_x, rect.min_y)),
    }
}

fn point_on_side(rect: BuildRect, side: Side, varying: BuildXy) -> (BuildXy, BuildXy) {
    match side {
        Side::North => (varying, rect.min_y),
        Side::East => (rect.max_x, varying),
        Side::South => (varying, rect.max_y),
        Side::West => (rect.min_x, varying),
    }
}

fn unit_wall_bounds(rect: BuildRect, side: Side) -> (BuildXy, BuildXy) {
    match side {
        Side::North | Side::South => (rect.min_x, rect.max_x),
        Side::East | Side::West => (rect.min_y, rect.max_y),
    }
}

/// Tile-space wall bounds used during planning before any door is carved.
fn wall_bounds(rect: TileRect, side: Side) -> (i32, i32) {
    match side {
        Side::North | Side::South => (rect.x, rect.right()),
        Side::East | Side::West => (rect.y, rect.bottom()),
    }
}

fn checked_build_rect(rect: TileRect) -> Result<BuildRect, GenerateError> {
    Ok(BuildRect {
        min_x: scale_tile(rect.x)?,
        min_y: scale_tile(rect.y)?,
        max_x: scale_tile(rect.right())?,
        max_y: scale_tile(rect.bottom())?,
    })
}

fn scale_tile(tile: i32) -> Result<BuildXy, GenerateError> {
    if tile < 0 {
        return Err(GenerateError::Internal(format!(
            "negative tile coordinate {tile}"
        )));
    }
    let units = tile
        .checked_mul(TILE_XY)
        .ok_or_else(|| GenerateError::Internal(format!("tile {tile} overflowed Build units")))?;
    if units > COORD_LIMIT {
        return Err(GenerateError::CoordinateBound {
            rooms: 0,
            room_min: 0,
            side: tile,
            extent: units,
            bound: COORD_LIMIT,
        });
    }
    Ok(BuildXy::new(units))
}

/// A rectangle in tile space. Half-open: `[x, x+w) × [y, y+h)`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TileRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl TileRect {
    fn right(self) -> i32 {
        self.x + self.w
    }

    fn bottom(self) -> i32 {
        self.y + self.h
    }

    fn interior_overlaps(self, other: Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    fn contains(self, inner: Self) -> bool {
        inner.x >= self.x
            && inner.y >= self.y
            && inner.right() <= self.right()
            && inner.bottom() <= self.bottom()
    }
}

/// Major axis runs perpendicular to the split (the direction a straight
/// corridor travels). Minor axis runs along the split.
fn major_lo(rect: &TileRect, split_vertical: bool) -> i32 {
    if split_vertical {
        rect.x
    } else {
        rect.y
    }
}

fn major_hi(rect: &TileRect, split_vertical: bool) -> i32 {
    if split_vertical {
        rect.right()
    } else {
        rect.bottom()
    }
}

fn minor_lo_of(rect: &TileRect, split_vertical: bool) -> i32 {
    if split_vertical {
        rect.y
    } else {
        rect.x
    }
}

fn minor_hi_of(rect: &TileRect, split_vertical: bool) -> i32 {
    if split_vertical {
        rect.bottom()
    } else {
        rect.right()
    }
}

fn rect_on_axes(
    split_vertical: bool,
    major: i32,
    major_len: i32,
    minor: i32,
    minor_len: i32,
) -> TileRect {
    if split_vertical {
        TileRect {
            x: major,
            y: minor,
            w: major_len,
            h: minor_len,
        }
    } else {
        TileRect {
            x: minor,
            y: major,
            w: minor_len,
            h: major_len,
        }
    }
}

/// Side a room on the low half of a split presents to the split (east or south).
fn high_major_side(split_vertical: bool) -> Side {
    if split_vertical {
        Side::East
    } else {
        Side::South
    }
}

/// Side a room on the high half presents to the split (west or north).
fn low_major_side(split_vertical: bool) -> Side {
    if split_vertical {
        Side::West
    } else {
        Side::North
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Side {
    North,
    East,
    South,
    West,
}

impl Side {
    fn index(self) -> usize {
        match self {
            Side::North => 0,
            Side::East => 1,
            Side::South => 2,
            Side::West => 3,
        }
    }

    fn all() -> [Side; 4] {
        [Side::North, Side::East, Side::South, Side::West]
    }

    fn opposite(self) -> Self {
        match self {
            Side::North => Side::South,
            Side::East => Side::West,
            Side::South => Side::North,
            Side::West => Side::East,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Opening {
    start: i32,
    end: i32,
    portal_id: u32,
}

fn no_openings() -> [Vec<Opening>; 4] {
    [Vec::new(), Vec::new(), Vec::new(), Vec::new()]
}

struct Room {
    rect: TileRect,
    partition: TileRect,
    doors: [Vec<Opening>; 4],
    /// Floor elevation in editor pixels (z = this << 8). Base is 64.
    floor_pixels: i32,
    /// Floor-to-ceiling clearance in editor pixels. Always >= 80.
    clearance_pixels: i32,
}

struct Corridor {
    /// Whole-tile planning footprint, used for layout checks before carving.
    plan_rect: TileRect,
    /// Exact Build-unit footprint written to the map. Starts tile-aligned and
    /// loses `DOOR_DEPTH_UNITS` from the end where a thin door is carved.
    emitted: BuildRect,
    openings: [Vec<Opening>; 4],
    /// The room pair this corridor connects. Used for height blending and
    /// door/key planning.
    edge: (usize, usize),
    /// Index into `Layout::edges` for the connection this corridor belongs
    /// to. A jog has several corridor pieces sharing one connection.
    connection: usize,
    floor_pixels: i32,
    clearance_pixels: i32,
}

/// One door sector carved from a corridor end at a room connection.
///
/// Stored in Build units because its depth is `DOOR_DEPTH_UNITS` (64), a
/// sub-tile slice; the width across the passage remains 2 tiles.
struct Door {
    rect: BuildRect,
    openings: [Vec<Opening>; 4],
    floor_pixels: i32,
    lock: Option<DoorLockInfo>,
}

/// A locked door's runtime wiring.
///
/// The door sector stores lotag 20; an `ACTIVATORLOCKED` sprite inside it
/// (lotag = `tag`) makes `A_Spawn` OR the 16384 lock bit into the sector at
/// load. An `ACCESSSWITCH` wall in `approach_sector` with the same `lotag`
/// and `pal = color.palette()` unlocks it when the matching key is held.
struct DoorLockInfo {
    color: KeyColor,
    tag: i16,
    approach_sector: i16,
    /// Floor elevation of `approach_sector`, used to place the switch sprite.
    approach_floor_pixels: i32,
}

#[derive(Clone)]
struct DoorCandidate {
    corridor_index: usize,
    side: Side,
    room: usize,
    portal_id: u32,
}

/// Features planned after the room graph exists and before map emission.
struct FeaturePlan {
    room_types: Vec<RoomType>,
    key_rooms: Vec<(usize, KeyColor)>,
    secret_rooms: Vec<usize>,
}

struct Layout {
    rooms: Vec<Room>,
    corridors: Vec<Corridor>,
    doors: Vec<Door>,
    /// Undirected room pairs, smaller index first. A parallel corridor is a
    /// second copy of the same pair: that still counts as one extra loop.
    edges: Vec<(usize, usize)>,
    splits: Vec<SplitRecord>,
    start: usize,
    next_portal: u32,
}

impl Layout {
    fn alloc_portal(&mut self) -> u32 {
        let id = self.next_portal;
        self.next_portal += 1;
        id
    }
}

#[derive(Clone, Debug)]
struct SplitRecord {
    vertical: bool,
    at: i32,
    parent: TileRect,
    low: Vec<usize>,
    high: Vec<usize>,
}

impl SplitRecord {
    fn links(&self, a: usize, b: usize) -> bool {
        (self.low.contains(&a) && self.high.contains(&b))
            || (self.low.contains(&b) && self.high.contains(&a))
    }
}

enum Node {
    Leaf {
        room: usize,
    },
    Branch {
        rect: TileRect,
        split_vertical: bool,
        split_at: i32,
        left: Box<Node>,
        right: Box<Node>,
    },
}

struct WallSeed {
    at: (BuildXy, BuildXy),
    portal_id: Option<u32>,
}

struct DraftWall {
    x: BuildXy,
    y: BuildXy,
    portal_id: Option<u32>,
    sector: i16,
    nextwall: i16,
    nextsector: i16,
    point2: i16,
}

struct SectorRange {
    wallptr: i16,
    wallnum: i16,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{clockdir, point_in_polygon, signed_area, ClockDir};
    use crate::mapfile::CSTAT_WALL_MASKED;
    use crate::params::{GenerateParams, MIN_ROOM_TILES};

    fn params(seed: u64, rooms: u32, loops: u32, min: u32, max: u32) -> GenerateParams {
        GenerateParams::try_new(seed, rooms, loops, min, max).expect("test params")
    }

    fn layout_of(seed: u64, rooms: u32, loops: u32) -> Layout {
        let params = params(seed, rooms, loops, 6, 10);
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        build_layout(&params, &mut rng)
            .unwrap_or_else(|err| panic!("seed {seed} rooms {rooms} loops {loops} failed: {err}"))
    }

    fn share_edge(a: TileRect, b: TileRect) -> bool {
        let x_overlap = a.x < b.right() && b.x < a.right();
        let y_overlap = a.y < b.bottom() && b.y < a.bottom();
        let x_touch = a.right() == b.x || b.right() == a.x;
        let y_touch = a.bottom() == b.y || b.bottom() == a.y;
        (x_overlap && y_touch) || (y_overlap && x_touch)
    }

    /// Gap on the axis that separates two rooms whose projections overlap.
    /// `None` when they do not face (diagonal, or overlapping).
    fn facing_gap(a: TileRect, b: TileRect) -> Option<i32> {
        let x_overlap = a.x < b.right() && b.x < a.right();
        let y_overlap = a.y < b.bottom() && b.y < a.bottom();
        if x_overlap && !y_overlap {
            let gap = if a.bottom() <= b.y {
                b.y - a.bottom()
            } else {
                a.y - b.bottom()
            };
            Some(gap)
        } else if y_overlap && !x_overlap {
            let gap = if a.right() <= b.x {
                b.x - a.right()
            } else {
                a.x - b.right()
            };
            Some(gap)
        } else {
            None
        }
    }

    #[test]
    fn rooms_do_not_overlap_and_keep_the_margin() {
        for seed in [1u64, 2, 7, 99] {
            let layout = layout_of(seed, 10, 0);
            assert_eq!(layout.rooms.len(), 10);
            for (index, room) in layout.rooms.iter().enumerate() {
                assert!(room.rect.x >= 0 && room.rect.y >= 0);
                assert!(room.rect.right() * TILE_XY <= COORD_LIMIT);
                assert!(room.rect.bottom() * TILE_XY <= COORD_LIMIT);
                assert!(room.partition.contains(room.rect));
                // Inset is at least the margin on every side of the leaf.
                assert!(room.rect.x >= room.partition.x + MARGIN_TILES);
                assert!(room.rect.y >= room.partition.y + MARGIN_TILES);
                assert!(room.rect.right() <= room.partition.right() - MARGIN_TILES);
                assert!(room.rect.bottom() <= room.partition.bottom() - MARGIN_TILES);
                for other in &layout.rooms[index + 1..] {
                    assert!(
                        !room.rect.interior_overlaps(other.rect),
                        "seed {seed}: rooms {index} overlap"
                    );
                    assert!(
                        !room.partition.interior_overlaps(other.partition),
                        "seed {seed}: leaves overlap"
                    );
                    assert!(
                        !share_edge(room.rect, other.rect),
                        "seed {seed}: rooms {index} share an edge without a portal"
                    );
                    // Facing rooms are separated by the inset on both sides of the
                    // partition edge between them. Diagonal rooms are not required
                    // to keep that full gap; they only have to stay disjoint.
                    if let Some(separation) = facing_gap(room.rect, other.rect) {
                        assert!(
                        separation >= 2 * MARGIN_TILES,
                        "seed {seed}: facing rooms closer than the spacing margin ({separation})"
                    );
                    }
                }
            }
        }
    }

    #[test]
    fn a_spanning_tree_connects_every_room_and_loops_add_exactly_that_many_edges() {
        let tree = layout_of(1, 10, 0);
        assert_eq!(tree.edges.len(), 9);
        assert!(connected(&tree));
        assert_eq!(
            tree.edges.len(),
            tree.edges
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            "a pure tree has no parallel edges"
        );

        let with_loops = layout_of(1, 10, 2);
        assert_eq!(with_loops.edges.len(), 11, "9 tree edges + 2 loops");
        assert!(connected(&with_loops));
        for corridor in &with_loops.corridors {
            assert!(corridor.plan_rect.w == DOOR_TILES || corridor.plan_rect.h == DOOR_TILES);
            for room in &with_loops.rooms {
                assert!(!corridor.plan_rect.interior_overlaps(room.rect));
            }
        }
        for (index, corridor) in with_loops.corridors.iter().enumerate() {
            for other in &with_loops.corridors[index + 1..] {
                assert!(!corridor.plan_rect.interior_overlaps(other.plan_rect));
            }
        }
    }

    #[test]
    fn one_room_has_no_corridor_and_a_second_loop_is_an_error_when_it_cannot_fit() {
        let alone = layout_of(3, 1, 0);
        assert_eq!(alone.rooms.len(), 1);
        assert!(alone.edges.is_empty());
        assert!(alone.corridors.is_empty());

        let params = params(3, 1, 1, 6, 10);
        let mut rng = ChaCha8Rng::seed_from_u64(3);
        match build_layout(&params, &mut rng) {
            Err(GenerateError::NotEnoughLoops {
                requested: 1,
                placed: 0,
            }) => {}
            Err(err) => panic!("expected NotEnoughLoops, got {err}"),
            Ok(_) => panic!("one room cannot loop"),
        }
    }

    #[test]
    fn the_exit_is_in_the_farthest_room_on_the_room_graph() {
        let layout = layout_of(1, 10, 2);
        let exit_room = exit::farthest_room(layout.rooms.len(), &layout.edges, layout.start);
        let map = generate(&params(1, 10, 2, 6, 10)).expect("seed 1");
        let expected = room_sector(layout.start, layout.rooms.len(), exit_room);
        assert_eq!(map.sprites[0].sectnum, expected);
        // The start room is sector 0. Ten rooms have somewhere farther to go.
        assert_ne!(expected, 0);
        assert!(
            exit::field_defect(&map.sprites[0], map.sectors[expected as usize].floor_z).is_none()
        );
    }

    #[test]
    fn generated_rooms_and_corridors_have_varied_heights_within_bounds() {
        let map = generate(&params(1, 10, 2, 6, 10)).expect("seed 1");
        let mut floor_values = std::collections::BTreeSet::new();
        let mut clearance_values = std::collections::BTreeSet::new();
        for sector in &map.sectors {
            let is_door = (sector.lotag & 0xff) == ST_CEILING_DOOR;
            let clearance = sector.floor_z.get() - sector.ceiling_z.get();
            if is_door {
                assert_eq!(clearance, 0, "a closed ST_20 door has ceilingz == floorz");
            } else {
                assert!(
                    clearance >= 192 << 8,
                    "clearance {clearance} is below the 192 << 8 minimum"
                );
                clearance_values.insert(clearance);
            }
            floor_values.insert(sector.floor_z.get());
        }
        assert!(
            floor_values.len() > 1,
            "seed 1 should vary floor elevations"
        );
        assert!(
            clearance_values.len() > 1,
            "seed 1 should vary ceiling heights"
        );
        // Portal steps are checked directly from the sector graph.
        for (index, sector) in map.sectors.iter().enumerate() {
            let start = sector.wallptr as usize;
            let end = start + sector.wallnum as usize;
            for wall in &map.walls[start..end] {
                if wall.nextsector < 0 {
                    continue;
                }
                let other = &map.sectors[wall.nextsector as usize];
                let step = (sector.floor_z.get() - other.floor_z.get()).abs();
                assert!(
                    step <= (MAX_FLOOR_STEP_PIXELS << 8),
                    "sector {index} to {} floor step {step} exceeds {} editor pixels",
                    wall.nextsector,
                    MAX_FLOOR_STEP_PIXELS
                );
            }
        }
    }

    #[test]
    fn generated_maps_have_closed_st20_door_sectors_with_two_portals() {
        let map = generate(&params(1, 10, 0, 6, 10)).expect("seed 1");
        let doors: Vec<usize> = map
            .sectors
            .iter()
            .enumerate()
            .filter(|(_, sector)| (sector.lotag & 0xff) == ST_CEILING_DOOR)
            .map(|(index, _)| index)
            .collect();
        assert!(!doors.is_empty(), "connections should place door sectors");
        for &index in &doors {
            let sector = &map.sectors[index];
            assert_eq!(sector.lotag, ST_CEILING_DOOR);
            assert_eq!(sector.ceiling_z, sector.floor_z);
            let start = sector.wallptr as usize;
            let end = start + sector.wallnum as usize;
            let portal_walls = map.walls[start..end]
                .iter()
                .filter(|wall| wall.nextsector >= 0)
                .count();
            assert_eq!(portal_walls, 2, "a door sector connects two neighbors");
            for wall_index in start..end {
                let wall = &map.walls[wall_index];
                if wall.nextsector >= 0 {
                    let partner = &map.walls[wall.nextwall as usize];
                    assert_eq!(partner.nextwall as usize, wall_index);
                    assert_eq!(partner.nextsector as usize, index);
                }
            }
        }
    }

    #[test]
    fn generated_maps_keep_milestone_2_portal_rules() {
        let map = generate(&params(1, 8, 1, 6, 10)).expect("seed 1");
        assert_eq!(
            map.sprites.len(),
            1,
            "the exit is a sprite; the start is not"
        );
        assert_eq!(map.sprites[0].picnum, crate::fixture::NUKEBUTTON);
        assert_ne!(map.sprites[0].picnum.get(), 1405, "no APLAYER sprite");
        assert_eq!(map.start.sector, 0);
        assert_eq!(map.start.angle.get(), 0);
        // The start room stays at the default 256-pixel height and base floor.
        assert_eq!(map.start.z, ScaledZ::from_pixels(88));
        let start_sector = &map.sectors[0];
        let points = (start_sector.wallptr as usize
            ..start_sector.wallptr as usize + start_sector.wallnum as usize)
            .map(|index| (map.walls[index].x, map.walls[index].y))
            .collect::<Vec<_>>();
        assert!(point_in_polygon(map.start.x, map.start.y, &points));

        let door_sectors: std::collections::BTreeSet<usize> = map
            .sectors
            .iter()
            .enumerate()
            .filter(|(_, sector)| (sector.lotag & 0xff) == ST_CEILING_DOOR)
            .map(|(index, _)| index)
            .collect();
        assert!(!door_sectors.is_empty(), "generated maps have doors");
        // A wall is a door face or jamb when its own sector is a door sector
        // or when it is a portal into one.
        let mut door_walls = vec![false; map.walls.len()];
        for (sector_index, sector) in map.sectors.iter().enumerate() {
            let start = sector.wallptr as usize;
            let end = start + sector.wallnum as usize;
            for (offset, wall) in map.walls[start..end].iter().enumerate() {
                let wall_index = start + offset;
                let faces_door_sector =
                    wall.nextsector >= 0 && door_sectors.contains(&(wall.nextsector as usize));
                door_walls[wall_index] = door_sectors.contains(&sector_index) || faces_door_sector;
            }
        }
        for sector in &map.sectors {
            let is_door = (sector.lotag & 0xff) == ST_CEILING_DOOR;
            let clearance = sector.floor_z.get() - sector.ceiling_z.get();
            if is_door {
                assert_eq!(sector.lotag, ST_CEILING_DOOR);
                assert_eq!(clearance, 0);
            } else {
                assert!(
                    clearance >= 192 << 8,
                    "walkable clearance must stay >= 192 px, got {clearance}"
                );
                assert_eq!(sector.lotag, 0);
            }
            assert_eq!(sector.ceiling_picnum, BRICK);
            assert_eq!(sector.floor_picnum, BRICK);
            assert_eq!(sector.hitag, 0);
            let loop_points = (sector.wallptr as usize
                ..sector.wallptr as usize + sector.wallnum as usize)
                .map(|index| (map.walls[index].x, map.walls[index].y))
                .collect::<Vec<_>>();
            assert_eq!(clockdir(&loop_points), Some(ClockDir::Cw));
            assert!(signed_area(&loop_points) > 0);
        }

        let mut portal_count = 0usize;
        let mut door_wall_count = 0usize;
        for (wall_index, wall) in map.walls.iter().enumerate() {
            if door_walls[wall_index] {
                assert_eq!(
                    wall.picnum, DOORTILE1,
                    "door faces and jambs use the stock door tile"
                );
                door_wall_count += 1;
            } else {
                assert_eq!(
                    wall.picnum, BRICK,
                    "ordinary walls keep the BRICK fixture tile"
                );
            }
            assert_eq!(wall.lotag, 0);
            assert_eq!(wall.hitag, 0);
            assert_eq!(wall.cstat & CSTAT_WALL_MASKED, 0, "no see-through mask");
            if wall.nextwall >= 0 {
                portal_count += 1;
                assert_eq!(wall.cstat, OPENING_CSTAT);
            } else {
                assert_eq!(wall.cstat, CSTAT_WALL_BLOCK | CSTAT_WALL_BLOCK_HITSCAN);
            }
        }
        assert!(portal_count >= 2, "at least one doorway pair");
        assert_eq!(portal_count % 2, 0);
        assert!(door_wall_count >= 4, "at least one door has textured faces");

        // Sector bounding boxes may touch at a portal but must not overlap.
        let boxes: Vec<_> = map
            .sectors
            .iter()
            .map(|sector| {
                let pts = (sector.wallptr as usize
                    ..sector.wallptr as usize + sector.wallnum as usize)
                    .map(|index| (map.walls[index].x.get(), map.walls[index].y.get()));
                let (mut min_x, mut min_y, mut max_x, mut max_y) =
                    (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
                for (x, y) in pts {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
                (min_x, min_y, max_x, max_y)
            })
            .collect();
        for (index, a) in boxes.iter().enumerate() {
            for b in &boxes[index + 1..] {
                let overlaps = a.0.max(b.0) < a.2.min(b.2) && a.1.max(b.1) < a.3.min(b.3);
                assert!(!overlaps, "sector interiors overlap");
            }
        }
    }

    #[test]
    fn the_same_seed_and_params_are_byte_identical_and_another_seed_is_not() {
        let first = generate(&params(1, 10, 2, 6, 10))
            .unwrap()
            .write_bytes()
            .unwrap();
        let second = generate(&params(1, 10, 2, 6, 10))
            .unwrap()
            .write_bytes()
            .unwrap();
        assert_eq!(first, second);
        let other = generate(&params(2, 10, 2, 6, 10))
            .unwrap()
            .write_bytes()
            .unwrap();
        assert_ne!(first, other, "seed 2 should not collide with seed 1");
        // Difficulty is not a library input. The bytes above are the map the
        // CLI writes for seed 1 / 10 rooms / 2 loops / default room size.
        let _ = MIN_ROOM_TILES;
    }

    #[test]
    fn catalog_tile_heights_includes_the_unknown_decor_fallback() {
        use crate::catalog::{Decor, Placement, Shareware};
        use crate::units::PicNum;

        let catalog = Catalog {
            themes: Vec::new(),
            enemies: Vec::new(),
            pickups: Vec::new(),
            decor: vec![Decor {
                name: "UNKNOWN".to_string(),
                picnum: PicNum::new(900),
                group: "test".to_string(),
                placement: Placement::Scatter,
                weight: 1.0,
                clearance: 256,
                blocking: false,
                tile_height: None,
                room_types: Vec::new(),
                shareware: Shareware::Unknown,
                reviewed: false,
                source: None,
            }],
            rooms: crate::catalog::default_room_budgets(),
            warnings: Vec::new(),
            selected_theme: None,
        };
        let heights = catalog_tile_heights(&catalog);
        assert_eq!(
            heights.get(&900),
            Some(&crate::catalog::DEFAULT_DECOR_TILE_HEIGHT),
            "the validator must receive the same fallback placement used"
        );
        assert_eq!(
            crate::catalog::DEFAULT_DECOR_TILE_HEIGHT,
            512,
            "unknown-height decor must not fit any generated room (max 320 px)"
        );
    }

    #[test]
    fn a_narrow_room_range_is_rejected_before_placement() {
        let err = GenerateParams::try_new(1, 4, 0, 2, 8).unwrap_err();
        assert!(matches!(err, GenerateError::RoomTooNarrow { min: 2 }));
        let err = GenerateParams::try_new(1, 0, 0, 6, 10).unwrap_err();
        assert!(matches!(err, GenerateError::RoomCount { rooms: 0, .. }));
        let err = GenerateParams::try_new(1, 4, 0, 8, 4).unwrap_err();
        assert!(matches!(
            err,
            GenerateError::RoomSizeOrder { min: 8, max: 4 }
        ));
    }

    #[test]
    fn documented_params_succeed_for_many_seeds() {
        let mut failed = 0u32;
        for seed in 0..40u64 {
            let params = params(seed, 10, 2, 6, 10);
            if generate(&params).is_err() {
                failed += 1;
            }
        }
        assert_eq!(
            failed, 0,
            "{failed} of 40 seeds failed for 10 rooms and 2 loops"
        );
    }

    #[test]
    fn an_east_door_reuses_the_three_piece_split() {
        let rect = BuildRect::from_tiles(0, 0, 8, 8);
        let mut openings = no_openings();
        openings[Side::East.index()].push(Opening {
            start: 3,
            end: 5,
            portal_id: 7,
        });
        let walls = emit_rect(rect, &openings).unwrap();
        // Four sides, and the east side grows from 1 wall to 3.
        assert_eq!(walls.len(), 6);
        assert_eq!(walls[2].portal_id, Some(7));
        assert_eq!(walls[2].at.0.get(), 8 * TILE_XY);
        assert_eq!(walls[2].at.1.get(), 3 * TILE_XY);
        assert!(walls[1].portal_id.is_none());
        assert!(walls[3].portal_id.is_none());
    }

    /// Bounding box width/height of a sector in Build units.
    fn sector_extent(map: &Map, sector_index: usize) -> (i32, i32) {
        let sector = &map.sectors[sector_index];
        let start = sector.wallptr as usize;
        let end = start + sector.wallnum as usize;
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        for wall in &map.walls[start..end] {
            min_x = min_x.min(wall.x.get());
            min_y = min_y.min(wall.y.get());
            max_x = max_x.max(wall.x.get());
            max_y = max_y.max(wall.y.get());
        }
        (max_x - min_x, max_y - min_y)
    }

    fn assert_thin_doors(map: &Map, context: &str) {
        let door_tiles = DOOR_TILES * TILE_XY;
        let mut doors = 0usize;
        for (index, sector) in map.sectors.iter().enumerate() {
            if (sector.lotag & 0xff) != ST_CEILING_DOOR {
                continue;
            }
            doors += 1;
            let (w, h) = sector_extent(map, index);
            assert!(
                (w == DOOR_DEPTH_UNITS && h == door_tiles)
                    || (h == DOOR_DEPTH_UNITS && w == door_tiles),
                "{context}: door sector {index} extent {w}x{h} is not {DOOR_DEPTH_UNITS} deep x {door_tiles} wide"
            );
            // Every wall stays a positive integer Build-coordinate segment.
            let start = sector.wallptr as usize;
            let end = start + sector.wallnum as usize;
            for wall_index in start..end {
                let wall = &map.walls[wall_index];
                let next = &map.walls[wall.point2 as usize];
                let length =
                    (next.x.get() - wall.x.get()).abs() + (next.y.get() - wall.y.get()).abs();
                assert!(
                    length > 0,
                    "{context}: door wall {wall_index} has zero length"
                );
            }
        }
        assert!(doors > 0, "{context}: generated map must contain doors");
    }

    #[test]
    fn every_generated_door_is_thin_across_seeds() {
        for seed in [0u64, 1, 2, 7, 42, 99] {
            for loops in [0u32, 2] {
                let map = generate(&params(seed, 10, loops, 6, 10))
                    .unwrap_or_else(|err| panic!("seed {seed} loops {loops}: {err}"));
                assert_thin_doors(&map, &format!("seed {seed} loops {loops}"));
            }
        }
    }
}
