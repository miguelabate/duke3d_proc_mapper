//! Catalog-driven enemies, pickups, and decor (milestone 7).
//!
//! The layout module owns the sectors and doorways. This module receives plain
//! room/corridor rectangles and portal segments, assigns room types, chooses
//! catalog entries, and places sprites with the seeded RNG. It never fails the
//! whole map for lack of floor space: a candidate that cannot be placed is
//! skipped, and once the classic sprite limit would be reached placement stops
//! cleanly.
//!
//! Engine facts used here are recorded in `docs/verify.md`:
//!
//! * Duke hides an actor when `lotag > ud.player_skill` (`game.cpp` `A_Spawn`,
//!   around line 2103). `min_difficulty` is written to `lotag`, capped at 4
//!   because the stock game has four selectable skills (1..=4).
//! * `A_Spawn` gives ordinary enemies `xrepeat = yrepeat = 40`,
//!   `clipdist = 80`, and adds `cstat` 257 (block + hitscan block) at runtime.
//! * Map pickups get `xrepeat = yrepeat = 32`, `shade = -17`, `cstat = 0`, and
//!   `A_Fall` settles them on the floor.
//! * `TREE1` and other blocking decor get `cstat = 257`; non-blocking decor
//!   stays at the editor default `cstat = 0`. `cstat` bit 0 is
//!   `CSTAT_SPRITE_BLOCK`, bit 8 is `CSTAT_SPRITE_BLOCK_HITSCAN`
//!   (`buildtypes.h`).
//! * Editor `insert_sprite_common` defaults are `xrepeat = yrepeat = 64`,
//!   `ang = 1536`, `clipdist = 32`, `shade = 0`, `pal = 0`, `owner = -1`,
//!   `extra = -1`.
//!
//! Placement clearance numbers are generator policy, not engine constants; see
//! `docs/decisions.md`.

use std::collections::{BTreeMap, VecDeque};

use rand::seq::SliceRandom;
use rand::Rng;
use rand_chacha::ChaCha8Rng;

use crate::catalog::{
    default_room_budgets, Catalog, Decor, Enemy, KeyColor, Pickup, PickupKind, Placement,
    RoomBudget, RoomType,
};
use crate::mapfile::{
    Sprite, CSTAT_SPRITE_BLOCK, CSTAT_SPRITE_BLOCK_HITSCAN, EXTRA_NONE, MAX_SPRITES,
};
use crate::params::{GenerateError, GenerateParams};
use crate::units::{BuildXy, ScaledZ, TILE_XY};

/// Minimum distance between any two sprite centers, in Build x/y units.
///
/// This is the floor for the spacing rule; entries with a non-zero `clearance`
/// require the larger `r1 + r2` distance instead. SPEC.md section 7 asks for a
/// minimum spacing so sprites do not stack. Generator policy; see
/// `docs/decisions.md`.
pub const MIN_SPRITE_SPACING: i32 = 256;

/// Free radius used for pickups, whose schema has no `clearance` field.
/// A quarter tile keeps them off the wall without eating much floor.
pub const PICKUP_CLEARANCE: i32 = 256;

/// Extra margin, beyond the sprite's own clearance, kept from doorway
/// segments. Half a tile is 512 Build units, wide enough that a blocking
/// enemy or decor cannot plug a 2-tile (2048-unit) corridor.
pub const DOORWAY_CLEARANCE: i32 = 512;

/// Extra margin kept from the player start point, beyond the sprite radius.
pub const START_CLEARANCE: i32 = 512;

/// Extra margin kept from the nuke-button exit, beyond the sprite radius, so
/// nothing stands in front of the use ray.
pub const EXIT_CLEARANCE: i32 = 512;

/// Default pickup density when `--items` is omitted.
pub const DEFAULT_ITEM_DENSITY: f64 = 0.65;

/// Default decor density when `--decor` is omitted.
pub const DEFAULT_DECOR_DENSITY: f64 = 0.65;

/// Preferred pickup kinds get this weight multiplier in their room.
const PREFERRED_KIND_MULTIPLIER: f64 = 3.0;

/// Random scatter attempts per sprite before giving up on that slot.
const SCATTER_ATTEMPTS: usize = 96;

/// Editor default `xrepeat` / `yrepeat` for a new sprite (`insert_sprite_common`).
const EDITOR_SPRITE_REPEAT: u8 = 64;

/// Editor default `clipdist` for a new sprite (`insert_sprite_common`).
const EDITOR_SPRITE_CLIPDIST: u8 = 32;

/// Editor default angle for a new sprite (`insert_sprite_common`).
const EDITOR_SPRITE_ANGLE: i16 = 1536;

/// `A_Spawn` normal-enemy repeats (`game.cpp` `A_Spawn`).
const ENEMY_REPEAT: u8 = 40;

/// `A_Spawn` normal-enemy `clipdist`.
const ENEMY_CLIPDIST: u8 = 80;

/// `A_Spawn` pickup repeats (`game.cpp` `A_Spawn`).
const PICKUP_REPEAT: u8 = 32;

/// `A_Spawn` pickup shade (`game.cpp` `A_Spawn`).
const PICKUP_SHADE: i8 = -17;

/// Blocking sprites combine `CSTAT_SPRITE_BLOCK` and
/// `CSTAT_SPRITE_BLOCK_HITSCAN`. The engine's `cstat = 257` is those two bits.
pub const BLOCKING_SPRITE_CSTAT: u16 = CSTAT_SPRITE_BLOCK | CSTAT_SPRITE_BLOCK_HITSCAN;

/// A rectangle in Build x/y units, half-open: `[min_x, max_x) × [min_y, max_y)`.
///
/// Layout planning uses whole-tile rectangles, but a door sector must be
/// sub-tile (64 Build units deep), so emitted corridors and doors use this
/// Build-unit form. The maximum edges are wall lines, not interior points.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct BuildRect {
    pub min_x: BuildXy,
    pub min_y: BuildXy,
    pub max_x: BuildXy,
    pub max_y: BuildXy,
}

impl BuildRect {
    pub(crate) fn from_tiles(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            min_x: BuildXy::new(x * TILE_XY),
            min_y: BuildXy::new(y * TILE_XY),
            max_x: BuildXy::new((x + w) * TILE_XY),
            max_y: BuildXy::new((y + h) * TILE_XY),
        }
    }

    pub(crate) fn width(self) -> i32 {
        self.max_x.get() - self.min_x.get()
    }

    pub(crate) fn height(self) -> i32 {
        self.max_y.get() - self.min_y.get()
    }

    /// Center point in Build x/y units.
    ///
    /// Door and tile dimensions are even, so the midpoint stays an integer
    /// wall-safe point (for a 64-unit door it is 32 units from each face).
    pub(crate) fn center(self) -> (BuildXy, BuildXy) {
        (
            BuildXy::new(self.min_x.get() + self.width() / 2),
            BuildXy::new(self.min_y.get() + self.height() / 2),
        )
    }
}

/// One portal segment of a sector, in Build x/y units. Axis-aligned in v1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Portal {
    pub a: (BuildXy, BuildXy),
    pub b: (BuildXy, BuildXy),
}

/// One rect sector that may receive catalog sprites.
#[derive(Clone, Debug)]
pub(crate) struct Area {
    pub sector: i16,
    pub rect: BuildRect,
    pub portals: Vec<Portal>,
    /// `Some(room index)` for a room; `None` for a corridor or door sector.
    pub room: Option<usize>,
    /// This sector's floor and ceiling, in stored z units.
    pub floor_z: ScaledZ,
    pub ceiling_z: ScaledZ,
    /// Door sectors are in the graph (so corridor reachability can cross them)
    /// but receive no catalog sprites and no decor.
    pub door: bool,
}

/// Assign a room type to every room.
///
/// Start is always `start` (safe, no enemies) and the exit room is `exit`.
/// Interior rooms are drawn from a seeded weighted table. We do not assign
/// `key_room` or `secret`: keys, locked doors, and secret sectors are
/// milestone 8 (`docs/decisions.md`). If a map has at least one interior room
/// and the draw gave no `monster_den`, the first interior room becomes one so
/// the enemy table always has a natural home.
#[cfg(test)]
pub(crate) fn assign_room_types(
    room_count: usize,
    start: usize,
    exit: usize,
    rng: &mut ChaCha8Rng,
) -> Vec<RoomType> {
    assign_room_types_planned(room_count, start, exit, &[], &[], rng)
}

/// Assign room types while honoring key rooms and secret rooms planned by the
/// layout. Forced rooms keep their type; the remaining interior rooms draw
/// from the weighted table in index order, exactly as before milestone 8.
pub(crate) fn assign_room_types_planned(
    room_count: usize,
    start: usize,
    exit: usize,
    key_rooms: &[usize],
    secret_rooms: &[usize],
    rng: &mut ChaCha8Rng,
) -> Vec<RoomType> {
    let mut types = vec![RoomType::Empty; room_count];
    if room_count == 0 {
        return types;
    }
    if start < room_count {
        types[start] = RoomType::Start;
    }
    if room_count > 1 && exit < room_count && exit != start {
        types[exit] = RoomType::Exit;
    }
    for &room in key_rooms {
        if room < room_count && types[room] == RoomType::Empty {
            types[room] = RoomType::KeyRoom;
        }
    }
    for &room in secret_rooms {
        if room < room_count && types[room] == RoomType::Empty {
            types[room] = RoomType::Secret;
        }
    }
    let choices = [
        (RoomType::MonsterDen, 4.0),
        (RoomType::Treasure, 3.0),
        (RoomType::Trap, 2.0),
        (RoomType::Empty, 3.0),
    ];
    let interior: Vec<usize> = (0..room_count)
        .filter(|&index| {
            index != start && (room_count == 1 || index != exit) && types[index] == RoomType::Empty
        })
        .collect();
    for &index in &interior {
        types[index] = choose_room_type(rng, &choices);
    }
    if !interior.is_empty() && !interior.iter().any(|&i| types[i] == RoomType::MonsterDen) {
        types[interior[0]] = RoomType::MonsterDen;
    }
    types
}

fn choose_room_type(rng: &mut ChaCha8Rng, choices: &[(RoomType, f64)]) -> RoomType {
    let weights: Vec<f64> = choices.iter().map(|(_, weight)| *weight).collect();
    match weighted_index(rng, &weights) {
        Some(index) => choices[index].0,
        None => RoomType::Empty,
    }
}

/// Enemy density implied by `--difficulty` when `--enemies` is omitted.
///
/// Difficulty 1 is 0.30 and difficulty 5 is 1.00, linearly. The value scales
/// each room's enemy budget range. See `docs/decisions.md`.
pub(crate) fn difficulty_enemy_density(difficulty: u8) -> f64 {
    let step = i32::from(difficulty.clamp(1, 5)) - 1;
    0.30 + 0.175 * f64::from(step)
}

/// Multiplier for pickups marked `scarcity_with_difficulty`.
///
/// 1.00 at difficulty 1 down to 0.40 at difficulty 5. It reduces both the
/// chance of a scarce entry and, when only scarce entries are available, the
/// number of pickup slots. See `docs/decisions.md`.
pub(crate) fn scarcity_factor(difficulty: u8) -> f64 {
    let step = i32::from(difficulty.clamp(1, 5)) - 1;
    1.0 - 0.15 * f64::from(step)
}

/// Scale a `[min, max]` budget by a density 0.0-1.0.
///
/// Zero density always yields zero, even when `min > 0`. Otherwise the result
/// is `round(min + (max - min) * density)`.
pub(crate) fn scaled_budget(range: (u32, u32), density: f64) -> u32 {
    if density <= 0.0 || range.1 == 0 {
        return 0;
    }
    let density = density.clamp(0.0, 1.0);
    let min = f64::from(range.0);
    let max = f64::from(range.1);
    (min + (max - min) * density).round().max(0.0) as u32
}

/// Continuous target tier for a room.
///
/// `room_fraction` is graph distance divided by the maximum finite distance
/// from the start. Farther rooms dominate the curve; difficulty nudges it up
/// everywhere. The result is in 1.0..=5.0.
pub(crate) fn target_tier(room_fraction: f64, difficulty: u8) -> f64 {
    let room_fraction = room_fraction.clamp(0.0, 1.0);
    let difficulty_fraction = (f64::from(difficulty.clamp(1, 5)) - 1.0) / 4.0;
    let curve = 0.70 * room_fraction + 0.30 * difficulty_fraction;
    1.0 + 4.0 * curve
}

/// Affinity of an enemy tier to the target tier. Highest at exact match.
pub(crate) fn tier_weight(tier: u8, target: f64) -> f64 {
    let delta = f64::from(tier) - target;
    1.0 / (1.0 + delta * delta)
}

/// Graph distances from `start` on the room graph. Unreachable rooms stay 0.
fn room_distances(room_count: usize, edges: &[(usize, usize)], start: usize) -> Vec<u32> {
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
    let mut dist = vec![0u32; room_count];
    let mut seen = vec![false; room_count];
    let mut queue = VecDeque::new();
    if start < room_count {
        seen[start] = true;
        queue.push_back(start);
    }
    while let Some(node) = queue.pop_front() {
        let next_dist = dist[node] + 1;
        for &next in &adj[node] {
            if !seen[next] {
                seen[next] = true;
                dist[next] = next_dist;
                queue.push_back(next);
            }
        }
    }
    dist
}

fn area_neighbors(areas: &[Area]) -> Vec<Vec<usize>> {
    // Match portal segments by their unordered endpoint pair. Reciprocal portal
    // walls are the same segment walked in opposite directions, so sorting the
    // two endpoints makes the key identical on both sides.
    let mut by_segment: BTreeMap<(i32, i32, i32, i32), Vec<usize>> = BTreeMap::new();
    for (index, area) in areas.iter().enumerate() {
        for portal in &area.portals {
            let (ax, ay) = (portal.a.0.get(), portal.a.1.get());
            let (bx, by) = (portal.b.0.get(), portal.b.1.get());
            let key = if (ax, ay) <= (bx, by) {
                (ax, ay, bx, by)
            } else {
                (bx, by, ax, ay)
            };
            by_segment.entry(key).or_default().push(index);
        }
    }
    let mut neighbors = vec![Vec::new(); areas.len()];
    for list in by_segment.values() {
        for &a in list {
            for &b in list {
                if a != b && !neighbors[a].contains(&b) {
                    neighbors[a].push(b);
                }
            }
        }
    }
    for list in &mut neighbors {
        list.sort_unstable();
    }
    neighbors
}

/// Corridor enemies use the smallest room-graph distance of the rooms the
/// corridor can reach without crossing another room. A corridor is not a room
/// node, so it borrows the distance of its nearest endpoint room.
fn corridor_distance(
    area_index: usize,
    areas: &[Area],
    neighbors: &[Vec<usize>],
    distances: &[u32],
) -> u32 {
    let mut seen = vec![false; areas.len()];
    let mut queue = VecDeque::new();
    seen[area_index] = true;
    queue.push_back(area_index);
    let mut best: Option<u32> = None;
    while let Some(current) = queue.pop_front() {
        for &next in &neighbors[current] {
            if seen[next] {
                continue;
            }
            seen[next] = true;
            if let Some(room) = areas[next].room {
                let distance = distances.get(room).copied().unwrap_or(0);
                best = Some(best.map_or(distance, |current_best| current_best.min(distance)));
            } else {
                queue.push_back(next);
            }
        }
    }
    best.unwrap_or(0)
}

#[derive(Clone, Copy, Debug)]
struct Placed {
    x: i64,
    y: i64,
    radius: i64,
}

/// Place catalog sprites into the already-built areas.
///
/// Sprites are returned in placement order; the caller keeps the exit sprite
/// first so existing tests and goldens see the same sprite-0 exit. All draws
/// come from `rng`, which continues the seeded layout stream.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn populate(
    catalog: &Catalog,
    params: &GenerateParams,
    areas: &[Area],
    room_count: usize,
    start_room: usize,
    exit_room: usize,
    edges: &[(usize, usize)],
    start_point: (BuildXy, BuildXy),
    exit_point: (BuildXy, BuildXy),
    rng: &mut ChaCha8Rng,
) -> Vec<Sprite> {
    let room_types = assign_room_types(room_count, start_room, exit_room, rng);
    populate_planned(
        catalog,
        params,
        areas,
        &room_types,
        &[],
        start_room,
        edges,
        start_point,
        exit_point,
        rng,
    )
    .expect("default catalog population cannot fail")
}

/// Populate a map with pre-planned room types and key rooms.
///
/// Keys are placed first so they are never crowded out by other sprites.
/// `key_rooms` pairs a room index with the key color from the catalog; the
/// matching `kind = "key"` pickup is placed there with the key palette. Door
/// sectors (`Area::door`) receive no sprites.
#[allow(clippy::too_many_arguments)]
pub(crate) fn populate_planned(
    catalog: &Catalog,
    params: &GenerateParams,
    areas: &[Area],
    room_types: &[RoomType],
    key_rooms: &[(usize, KeyColor)],
    start_room: usize,
    edges: &[(usize, usize)],
    start_point: (BuildXy, BuildXy),
    exit_point: (BuildXy, BuildXy),
    rng: &mut ChaCha8Rng,
) -> Result<Vec<Sprite>, GenerateError> {
    let room_count = room_types.len();
    let distances = room_distances(room_count, edges, start_room);
    let max_distance = distances.iter().copied().max().unwrap_or(0);
    let neighbors = area_neighbors(areas);
    let allowed_groups: Option<&[String]> = catalog
        .effective_theme()
        .map(|theme| theme.decor_groups.as_slice())
        .filter(|groups| !groups.is_empty());

    let mut sprites = Vec::new();
    let mut placed = Vec::new();
    let mut enemy_counts = vec![0u32; catalog.enemies.len()];
    let mut pickup_used = vec![false; catalog.pickups.len()];
    let enemy_density = params
        .enemy_density
        .unwrap_or_else(|| difficulty_enemy_density(params.difficulty));
    let item_density = params.item_density.unwrap_or(DEFAULT_ITEM_DENSITY);
    let decor_density = params.decor_density.unwrap_or(DEFAULT_DECOR_DENSITY);

    // Keys first: progression-critical pickups get first choice of floor.
    for &(room, color) in key_rooms {
        let pickup_index = catalog
            .pickups
            .iter()
            .position(|pickup| pickup.kind == PickupKind::Key && pickup.key_color == Some(color))
            .ok_or(GenerateError::NoKeyPickups)?;
        let area = areas
            .iter()
            .find(|area| !area.door && area.room == Some(room))
            .ok_or_else(|| GenerateError::Internal(format!("key room {room} has no area")))?;
        let spot = find_spot(
            rng,
            area,
            Placement::Scatter,
            PICKUP_CLEARANCE,
            &placed,
            start_point,
            exit_point,
        )
        .or_else(|| {
            find_spot(
                rng,
                area,
                Placement::Center,
                PICKUP_CLEARANCE,
                &placed,
                start_point,
                exit_point,
            )
        })
        .or_else(|| {
            find_spot(
                rng,
                area,
                Placement::Corner,
                PICKUP_CLEARANCE,
                &placed,
                start_point,
                exit_point,
            )
        })
        .ok_or(GenerateError::KeyPlacement { room })?;
        let (x, y) = (BuildXy::new(spot.0), BuildXy::new(spot.1));
        let pickup = &catalog.pickups[pickup_index];
        sprites.push(pickup_sprite(pickup, x, y, area.floor_z, area.sector));
        placed.push(Placed {
            x: i64::from(x.get()),
            y: i64::from(y.get()),
            radius: i64::from(PICKUP_CLEARANCE),
        });
        pickup_used[pickup_index] = true;
    }

    for (area_index, area) in areas.iter().enumerate() {
        if area.door {
            continue;
        }
        debug_assert!(
            area.floor_z.get() - area.ceiling_z.get() >= 192 << 8,
            "walkable area clearance must stay >= 192 px"
        );
        let floor_z = area.floor_z;
        let is_corridor = area.room.is_none();
        let room_type = match area.room {
            Some(room) => room_types.get(room).copied().unwrap_or(RoomType::Empty),
            None => RoomType::Corridor,
        };
        let distance = if is_corridor {
            corridor_distance(area_index, areas, &neighbors, &distances)
        } else {
            area.room
                .and_then(|room| distances.get(room).copied())
                .unwrap_or(0)
        };
        let budget = room_budget(catalog, room_type);
        let room_fraction = if max_distance == 0 {
            0.0
        } else {
            f64::from(distance) / f64::from(max_distance)
        };

        // 1. Enemies. Placement is scatter; a room farther from the start gets
        // a higher target tier on the difficulty curve.
        let enemy_slots = scaled_budget(budget.enemy_budget, enemy_density);
        let target = target_tier(room_fraction, params.difficulty);
        for _ in 0..enemy_slots {
            if !has_capacity(&sprites) {
                break;
            }
            let candidate = select_enemy(
                catalog,
                &enemy_counts,
                room_type,
                params.difficulty,
                target,
                rng,
            );
            let Some(index) = candidate else {
                break;
            };
            let enemy = &catalog.enemies[index];
            if let Some((x, y)) = find_spot(
                rng,
                area,
                Placement::Scatter,
                enemy.clearance,
                &placed,
                start_point,
                exit_point,
            ) {
                let (x, y) = (BuildXy::new(x), BuildXy::new(y));
                sprites.push(enemy_sprite(enemy, x, y, floor_z, area.sector));
                placed.push(Placed {
                    x: i64::from(x.get()),
                    y: i64::from(y.get()),
                    radius: i64::from(enemy.clearance),
                });
                enemy_counts[index] += 1;
            }
        }

        // 2. Pickups. Keys are placed explicitly above when --keys is on;
        // the random pickup table never rolls extra keys.
        let pickup_slots = scaled_budget(budget.pickup_budget, item_density);
        place_pickups(
            catalog,
            &budget.preferred_kinds,
            room_type,
            params.difficulty,
            pickup_slots,
            area,
            &mut pickup_used,
            &mut placed,
            &mut sprites,
            start_point,
            exit_point,
            rng,
        );

        // 3. Decor, filtered by the selected theme's decor_groups when the
        // theme names any, by the optional decor room_types list, and by the
        // vertical ceiling fit (`rendered_height + 4 px <= clearance`).
        // Unfit entries are skipped so art proportions stay intact; we never
        // rescale yrepeat.
        let decor_slots = scaled_budget(budget.decor_budget, decor_density);
        let clearance_stored = i64::from(area.floor_z.get()) - i64::from(area.ceiling_z.get());
        for _ in 0..decor_slots {
            if !has_capacity(&sprites) {
                break;
            }
            let Some(index) =
                select_decor(catalog, room_type, allowed_groups, clearance_stored, rng)
            else {
                break;
            };
            let decor = &catalog.decor[index];
            if let Some((x, y)) = find_spot(
                rng,
                area,
                decor.placement,
                decor.clearance,
                &placed,
                start_point,
                exit_point,
            ) {
                let (x, y) = (BuildXy::new(x), BuildXy::new(y));
                sprites.push(decor_sprite(decor, x, y, floor_z, area.sector));
                placed.push(Placed {
                    x: i64::from(x.get()),
                    y: i64::from(y.get()),
                    radius: i64::from(decor.clearance),
                });
            }
        }
    }

    Ok(sprites)
}

fn has_capacity(sprites: &[Sprite]) -> bool {
    // The exit already takes one slot in the caller's map.
    sprites.len() < MAX_SPRITES - 1
}

fn room_budget(catalog: &Catalog, room_type: RoomType) -> RoomBudget {
    catalog
        .rooms
        .iter()
        .find(|budget| budget.room_type == room_type)
        .cloned()
        .or_else(|| {
            default_room_budgets()
                .into_iter()
                .find(|budget| budget.room_type == room_type)
        })
        .unwrap_or(RoomBudget {
            room_type,
            enemy_budget: (0, 0),
            pickup_budget: (0, 0),
            decor_budget: (0, 0),
            preferred_kinds: Vec::new(),
        })
}

fn weighted_index(rng: &mut ChaCha8Rng, weights: &[f64]) -> Option<usize> {
    let total: f64 = weights
        .iter()
        .filter(|weight| weight.is_finite() && **weight > 0.0)
        .sum();
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let mut draw = rng.gen_range(0.0..total);
    let mut last_valid = None;
    for (index, &weight) in weights.iter().enumerate() {
        if !weight.is_finite() || weight <= 0.0 {
            continue;
        }
        last_valid = Some(index);
        if draw < weight {
            return Some(index);
        }
        draw -= weight;
    }
    last_valid
}

fn select_enemy(
    catalog: &Catalog,
    counts: &[u32],
    room_type: RoomType,
    difficulty: u8,
    target: f64,
    rng: &mut ChaCha8Rng,
) -> Option<usize> {
    let mut indices = Vec::new();
    let mut weights = Vec::new();
    for (index, enemy) in catalog.enemies.iter().enumerate() {
        if enemy.min_difficulty > difficulty {
            continue;
        }
        if !enemy.room_types.contains(&room_type) {
            continue;
        }
        let placed = counts.get(index).copied().unwrap_or(0);
        if enemy.max_per_map.is_some_and(|max| placed >= max) {
            continue;
        }
        indices.push(index);
        weights.push(enemy.weight * tier_weight(enemy.tier, target));
    }
    let chosen = weighted_index(rng, &weights)?;
    Some(indices[chosen])
}

/// SPEC.md section 7: a floor-anchored sprite's rendered height is
/// `tile_height * yrepeat * 4` stored z-units (`spriteheightofsptr`,
/// `engine.cpp` line 12590). We require 4 editor pixels of ceiling margin.
/// `clearance_stored` is `floor_z - ceiling_z` in stored z-units.
pub(crate) fn decor_fits(decor: &Decor, clearance_stored: i64) -> bool {
    let rendered_height =
        i64::from(decor.effective_tile_height()) * i64::from(EDITOR_SPRITE_REPEAT) * 4;
    rendered_height + i64::from(DECOR_CEILING_MARGIN_PIXELS << 8) <= clearance_stored
}

/// 4 editor pixels of headroom between the sprite top and the ceiling.
const DECOR_CEILING_MARGIN_PIXELS: i32 = 4;

fn select_decor(
    catalog: &Catalog,
    room_type: RoomType,
    allowed_groups: Option<&[String]>,
    clearance_stored: i64,
    rng: &mut ChaCha8Rng,
) -> Option<usize> {
    let mut indices = Vec::new();
    let mut weights = Vec::new();
    for (index, decor) in catalog.decor.iter().enumerate() {
        if let Some(groups) = allowed_groups {
            if !groups.iter().any(|group| group == &decor.group) {
                continue;
            }
        }
        if !decor.room_types.is_empty() && !decor.room_types.contains(&room_type) {
            continue;
        }
        if !decor_fits(decor, clearance_stored) {
            continue;
        }
        indices.push(index);
        weights.push(decor.weight);
    }
    let chosen = weighted_index(rng, &weights)?;
    Some(indices[chosen])
}

fn pickup_weight(pickup: &Pickup, preferred: &[PickupKind]) -> f64 {
    let bonus = if preferred.contains(&pickup.kind) {
        PREFERRED_KIND_MULTIPLIER
    } else {
        1.0
    };
    pickup.weight * bonus
}

/// Place pickups scaled for difficulty scarcity.
///
/// For a room with both scarce and non-scarce candidates, the expected number
/// of slots is `base * (W_non + factor * W_scarce) / (W_non + W_scarce)` and
/// the scarce share is proportional to `factor * W_scarce`. When every
/// candidate is scarce, the slot count itself becomes `base * factor`. That
/// makes ammo/health genuinely rarer at higher difficulty even in rooms whose
/// only eligible entries are scarce. The calculation is deterministic; only
/// entry choice within a category uses the RNG.
#[allow(clippy::too_many_arguments)]
fn place_pickups(
    catalog: &Catalog,
    preferred: &[PickupKind],
    room_type: RoomType,
    difficulty: u8,
    base_slots: u32,
    area: &Area,
    pickup_used: &mut [bool],
    placed: &mut Vec<Placed>,
    sprites: &mut Vec<Sprite>,
    start_point: (BuildXy, BuildXy),
    exit_point: (BuildXy, BuildXy),
    rng: &mut ChaCha8Rng,
) {
    if base_slots == 0 {
        return;
    }
    let factor = scarcity_factor(difficulty);
    let mut scarce = Vec::new();
    let mut regular = Vec::new();
    for (index, pickup) in catalog.pickups.iter().enumerate() {
        // Keys are placed deterministically in key rooms, not by this table.
        if pickup.kind == PickupKind::Key {
            continue;
        }
        if !pickup.room_types.contains(&room_type) {
            continue;
        }
        if pickup.unique_per_map && pickup_used.get(index).copied().unwrap_or(false) {
            continue;
        }
        if pickup.scarcity_with_difficulty {
            scarce.push(index);
        } else {
            regular.push(index);
        }
    }
    let sum_weights = |list: &[usize]| -> f64 {
        list.iter()
            .map(|&index| pickup_weight(&catalog.pickups[index], preferred))
            .sum()
    };
    let weight_scarce = sum_weights(&scarce);
    let weight_regular = sum_weights(&regular);
    if weight_scarce <= 0.0 && weight_regular <= 0.0 {
        return;
    }

    let (total_slots, scarce_slots) = if weight_regular <= 0.0 {
        let total = (f64::from(base_slots) * factor).round().max(0.0) as u32;
        (total, total)
    } else if weight_scarce <= 0.0 {
        (base_slots, 0)
    } else {
        let effective = weight_regular + factor * weight_scarce;
        let total = (f64::from(base_slots) * effective / (weight_regular + weight_scarce))
            .round()
            .max(0.0) as u32;
        let scarce_share = (factor * weight_scarce / effective).clamp(0.0, 1.0);
        let scarce_slots = (f64::from(total) * scarce_share).round().max(0.0) as u32;
        (total, scarce_slots.min(total))
    };

    let categories = [
        (&scarce, scarce_slots),
        (&regular, total_slots.saturating_sub(scarce_slots)),
    ];
    for (category, count) in categories {
        for _ in 0..count {
            if !has_capacity(sprites) {
                return;
            }
            let mut indices = Vec::new();
            let mut weights = Vec::new();
            for &index in category {
                let pickup = &catalog.pickups[index];
                if pickup.unique_per_map && pickup_used[index] {
                    continue;
                }
                indices.push(index);
                weights.push(pickup_weight(pickup, preferred));
            }
            let Some(chosen) = weighted_index(rng, &weights) else {
                break;
            };
            let index = indices[chosen];
            let pickup = &catalog.pickups[index];
            if let Some((x, y)) = find_spot(
                rng,
                area,
                Placement::Scatter,
                PICKUP_CLEARANCE,
                placed,
                start_point,
                exit_point,
            ) {
                let (x, y) = (BuildXy::new(x), BuildXy::new(y));
                sprites.push(pickup_sprite(pickup, x, y, area.floor_z, area.sector));
                placed.push(Placed {
                    x: i64::from(x.get()),
                    y: i64::from(y.get()),
                    radius: i64::from(PICKUP_CLEARANCE),
                });
                if pickup.unique_per_map {
                    pickup_used[index] = true;
                }
            } else {
                break;
            }
        }
    }
}

fn enemy_sprite(enemy: &Enemy, x: BuildXy, y: BuildXy, floor_z: ScaledZ, sectnum: i16) -> Sprite {
    Sprite {
        x,
        y,
        z: floor_z,
        // A_Spawn ORs 257 onto an enemy at level start; storing the same bits
        // makes the map preview and runtime agree.
        cstat: BLOCKING_SPRITE_CSTAT,
        picnum: enemy.picnum,
        shade: 0,
        pal: 0,
        clipdist: ENEMY_CLIPDIST,
        blend: 0,
        xrepeat: ENEMY_REPEAT,
        yrepeat: ENEMY_REPEAT,
        xoffset: 0,
        yoffset: 0,
        sectnum,
        statnum: 0,
        ang: EDITOR_SPRITE_ANGLE,
        owner: -1,
        xvel: 0,
        yvel: 0,
        zvel: 0,
        // Stock EDuke32 has four selectable skills (player_skill 1..=4) and
        // hides an actor when lotag > player_skill. min_difficulty 5 is capped
        // to 4 so it still appears at the hardest stock skill.
        lotag: i16::from(enemy.min_difficulty.min(4)),
        hitag: 0,
        extra: EXTRA_NONE,
    }
}

fn pickup_sprite(
    pickup: &Pickup,
    x: BuildXy,
    y: BuildXy,
    floor_z: ScaledZ,
    sectnum: i16,
) -> Sprite {
    Sprite {
        x,
        y,
        z: floor_z,
        cstat: 0,
        picnum: pickup.picnum,
        shade: PICKUP_SHADE,
        pal: pickup.key_color.map(KeyColor::palette).unwrap_or(0),
        clipdist: EDITOR_SPRITE_CLIPDIST,
        blend: 0,
        xrepeat: PICKUP_REPEAT,
        yrepeat: PICKUP_REPEAT,
        xoffset: 0,
        yoffset: 0,
        sectnum,
        statnum: 0,
        ang: EDITOR_SPRITE_ANGLE,
        owner: -1,
        xvel: 0,
        yvel: 0,
        zvel: 0,
        lotag: 0,
        hitag: 0,
        extra: EXTRA_NONE,
    }
}

fn decor_sprite(decor: &Decor, x: BuildXy, y: BuildXy, floor_z: ScaledZ, sectnum: i16) -> Sprite {
    Sprite {
        x,
        y,
        z: floor_z,
        cstat: if decor.blocking {
            BLOCKING_SPRITE_CSTAT
        } else {
            0
        },
        picnum: decor.picnum,
        shade: 0,
        pal: 0,
        clipdist: EDITOR_SPRITE_CLIPDIST,
        blend: 0,
        xrepeat: EDITOR_SPRITE_REPEAT,
        yrepeat: EDITOR_SPRITE_REPEAT,
        xoffset: 0,
        yoffset: 0,
        sectnum,
        statnum: 0,
        ang: EDITOR_SPRITE_ANGLE,
        owner: -1,
        xvel: 0,
        yvel: 0,
        zvel: 0,
        lotag: 0,
        hitag: 0,
        extra: EXTRA_NONE,
    }
}

fn floor_div(value: i64, divisor: i64) -> i64 {
    value.div_euclid(divisor)
}

/// Find one valid point for a placement mode, or `None` if the room is too
/// cramped or every candidate is blocked.
fn find_spot(
    rng: &mut ChaCha8Rng,
    area: &Area,
    placement: Placement,
    clearance: i32,
    placed: &[Placed],
    start_point: (BuildXy, BuildXy),
    exit_point: (BuildXy, BuildXy),
) -> Option<(i32, i32)> {
    let min_x = i64::from(area.rect.min_x.get());
    let min_y = i64::from(area.rect.min_y.get());
    let max_x = i64::from(area.rect.max_x.get());
    let max_y = i64::from(area.rect.max_y.get());
    let radius = i64::from(clearance);
    // Strictly inside: a zero-clearance sprite still needs at least one unit
    // from the wall so the validator's not-on-wall check passes.
    let margin = radius.max(1);
    if max_x - min_x <= 2 * margin || max_y - min_y <= 2 * margin {
        return None;
    }
    let inner_min_x = min_x + margin;
    let inner_max_x = max_x - margin;
    let inner_min_y = min_y + margin;
    let inner_max_y = max_y - margin;

    match placement {
        Placement::Corner => {
            let corners = [
                (inner_min_x, inner_min_y),
                (inner_max_x, inner_min_y),
                (inner_min_x, inner_max_y),
                (inner_max_x, inner_max_y),
            ];
            let mut candidates = corners.to_vec();
            candidates.shuffle(rng);
            candidates.into_iter().find_map(|(x, y)| {
                check_spot(x, y, radius, area, placed, start_point, exit_point)
                    .then_some((x as i32, y as i32))
            })
        }
        Placement::Wall => {
            let fractions = [1i64, 2, 3];
            let mut candidates = Vec::new();
            for &num in &fractions {
                let x = inner_min_x + (inner_max_x - inner_min_x) * num / 4;
                let y = inner_min_y + (inner_max_y - inner_min_y) * num / 4;
                candidates.push((x, inner_min_y));
                candidates.push((x, inner_max_y));
                candidates.push((inner_min_x, y));
                candidates.push((inner_max_x, y));
            }
            candidates.shuffle(rng);
            candidates.into_iter().find_map(|(x, y)| {
                check_spot(x, y, radius, area, placed, start_point, exit_point)
                    .then_some((x as i32, y as i32))
            })
        }
        Placement::Center => {
            let center_x = floor_div(min_x + max_x, 2);
            let center_y = floor_div(min_y + max_y, 2);
            let ring_x = ((max_x - min_x) / 8).max(1);
            let ring_y = ((max_y - min_y) / 8).max(1);
            let mut candidates = vec![
                (center_x, center_y),
                (center_x - ring_x, center_y),
                (center_x + ring_x, center_y),
                (center_x, center_y - ring_y),
                (center_x, center_y + ring_y),
            ];
            candidates.shuffle(rng);
            candidates.into_iter().find_map(|(x, y)| {
                check_spot(x, y, radius, area, placed, start_point, exit_point)
                    .then_some((x as i32, y as i32))
            })
        }
        Placement::Scatter => {
            for _ in 0..SCATTER_ATTEMPTS {
                let x = rng.gen_range(inner_min_x..=inner_max_x);
                let y = rng.gen_range(inner_min_y..=inner_max_y);
                if check_spot(x, y, radius, area, placed, start_point, exit_point) {
                    return Some((x as i32, y as i32));
                }
            }
            None
        }
    }
}

fn check_spot(
    x: i64,
    y: i64,
    radius: i64,
    area: &Area,
    placed: &[Placed],
    start_point: (BuildXy, BuildXy),
    exit_point: (BuildXy, BuildXy),
) -> bool {
    let min_x = i64::from(area.rect.min_x.get());
    let min_y = i64::from(area.rect.min_y.get());
    let max_x = i64::from(area.rect.max_x.get());
    let max_y = i64::from(area.rect.max_y.get());
    if x <= min_x || x >= max_x || y <= min_y || y >= max_y {
        return false;
    }
    if x - min_x < radius || max_x - x < radius || y - min_y < radius || max_y - y < radius {
        return false;
    }
    for portal in &area.portals {
        let distance = segment_distance_sq(x, y, portal);
        if distance < square(radius + i64::from(DOORWAY_CLEARANCE)) {
            return false;
        }
    }
    if distance_sq(
        x,
        y,
        i64::from(start_point.0.get()),
        i64::from(start_point.1.get()),
    ) < square(radius + i64::from(START_CLEARANCE))
    {
        return false;
    }
    if distance_sq(
        x,
        y,
        i64::from(exit_point.0.get()),
        i64::from(exit_point.1.get()),
    ) < square(radius + i64::from(EXIT_CLEARANCE))
    {
        return false;
    }
    for other in placed {
        let required = (radius + other.radius).max(i64::from(MIN_SPRITE_SPACING));
        if distance_sq(x, y, other.x, other.y) < square(required) {
            return false;
        }
    }
    true
}

fn distance_sq(x: i64, y: i64, ox: i64, oy: i64) -> i128 {
    let dx = i128::from(x - ox);
    let dy = i128::from(y - oy);
    dx * dx + dy * dy
}

fn square(value: i64) -> i128 {
    let value = i128::from(value);
    value * value
}

/// Squared distance from a point to an axis-aligned portal segment.
fn segment_distance_sq(x: i64, y: i64, portal: &Portal) -> i128 {
    let ax = i64::from(portal.a.0.get());
    let ay = i64::from(portal.a.1.get());
    let bx = i64::from(portal.b.0.get());
    let by = i64::from(portal.b.1.get());
    if ay == by {
        let lo = ax.min(bx);
        let hi = ax.max(bx);
        let nearest_x = x.clamp(lo, hi);
        distance_sq(x, y, nearest_x, ay)
    } else if ax == bx {
        let lo = ay.min(by);
        let hi = ay.max(by);
        let nearest_y = y.clamp(lo, hi);
        distance_sq(x, y, ax, nearest_y)
    } else {
        // v1 geometry is axis-aligned. If a future shape ever passes a
        // diagonal portal, falling back to the nearer endpoint is still safe
        // (conservative for clearance) and never panics.
        distance_sq(x, y, ax, ay).min(distance_sq(x, y, bx, by))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Catalog, Decor, Enemy, Pickup, PickupKind, Placement, RoomType};
    use crate::params::GenerateParams;
    use crate::units::PicNum;
    use rand::SeedableRng;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> BuildRect {
        BuildRect::from_tiles(x, y, w, h)
    }

    fn one_room_area(w: i32, h: i32) -> Area {
        Area {
            sector: 0,
            rect: rect(0, 0, w, h),
            portals: Vec::new(),
            room: Some(0),
            floor_z: ScaledZ::from_pixels(128),
            ceiling_z: ScaledZ::from_pixels(-128),
            door: false,
        }
    }

    fn enemy(name: &str, tier: u8) -> Enemy {
        Enemy {
            name: name.to_string(),
            picnum: PicNum::new(100 + i16::from(tier)),
            tier,
            min_difficulty: 1,
            weight: 1.0,
            clearance: 256,
            room_types: vec![RoomType::MonsterDen, RoomType::Trap, RoomType::Treasure],
            max_per_map: None,
            shareware: crate::catalog::Shareware::Unknown,
            reviewed: false,
            source: None,
        }
    }

    fn pickup(name: &str, kind: PickupKind, scarce: bool, unique: bool) -> Pickup {
        Pickup {
            name: name.to_string(),
            picnum: PicNum::new(200),
            kind,
            weight: 1.0,
            scarcity_with_difficulty: scarce,
            room_types: vec![
                RoomType::Treasure,
                RoomType::MonsterDen,
                RoomType::Empty,
                RoomType::Corridor,
                RoomType::Trap,
            ],
            key_color: None,
            unique_per_map: unique,
            shareware: crate::catalog::Shareware::Unknown,
            reviewed: false,
            source: None,
        }
    }

    fn decor(name: &str, placement: Placement, blocking: bool, room_types: Vec<RoomType>) -> Decor {
        Decor {
            name: name.to_string(),
            picnum: PicNum::new(300),
            group: "test".to_string(),
            placement,
            weight: 1.0,
            clearance: 256,
            blocking,
            tile_height: Some(64),
            room_types,
            shareware: crate::catalog::Shareware::Unknown,
            reviewed: false,
            source: None,
        }
    }

    fn catalog_with(enemies: Vec<Enemy>, pickups: Vec<Pickup>, decor: Vec<Decor>) -> Catalog {
        Catalog {
            themes: Vec::new(),
            enemies,
            pickups,
            decor,
            rooms: default_room_budgets(),
            warnings: Vec::new(),
            selected_theme: None,
        }
    }

    #[test]
    fn room_types_are_deterministic_and_keep_start_and_exit_fixed() {
        let mut rng_a = ChaCha8Rng::seed_from_u64(7);
        let mut rng_b = ChaCha8Rng::seed_from_u64(7);
        let types_a = assign_room_types(10, 0, 4, &mut rng_a);
        let types_b = assign_room_types(10, 0, 4, &mut rng_b);
        assert_eq!(types_a, types_b);
        assert_eq!(types_a[0], RoomType::Start);
        assert_eq!(types_a[4], RoomType::Exit);
        assert!(types_a[1..].contains(&RoomType::MonsterDen));
        assert!(!types_a.contains(&RoomType::KeyRoom));
        assert!(!types_a.contains(&RoomType::Secret));

        let one = assign_room_types(1, 0, 0, &mut rng_a);
        assert_eq!(one, vec![RoomType::Start]);
    }

    #[test]
    fn far_rooms_select_higher_tiers_than_close_rooms() {
        assert!(target_tier(1.0, 3) > target_tier(0.0, 3));
        assert!(target_tier(0.5, 5) > target_tier(0.5, 1));
        for distance_step in 1..5 {
            let closer = target_tier(f64::from(distance_step - 1) / 4.0, 3);
            let farther = target_tier(f64::from(distance_step) / 4.0, 3);
            assert!(farther > closer);
        }
        // Equal-weight synthetic tiers 1..5, sampled many times at near and
        // far targets. The far average tier must be higher.
        let enemies: Vec<Enemy> = (1..=5).map(|tier| enemy("E", tier)).collect();
        let catalog = catalog_with(enemies, Vec::new(), Vec::new());
        let counts = vec![0u32; 5];
        let mut rng = ChaCha8Rng::seed_from_u64(11);
        let sample =
            |catalog: &Catalog, counts: &[u32], target: f64, rng: &mut ChaCha8Rng| -> f64 {
                let mut sum = 0u32;
                for _ in 0..200 {
                    let index = select_enemy(catalog, counts, RoomType::MonsterDen, 3, target, rng)
                        .expect("enemy available");
                    sum += u32::from(catalog.enemies[index].tier);
                }
                f64::from(sum) / 200.0
            };
        let near_target = target_tier(0.0, 3);
        let far_target = target_tier(1.0, 3);
        let near = sample(&catalog, &counts, near_target, &mut rng);
        let far = sample(&catalog, &counts, far_target, &mut rng);
        assert!(
            far > near + 0.5,
            "far rooms should favor tougher tiers: near {near}, far {far}"
        );
        assert!(tier_weight(4, 4.0) > tier_weight(1, 4.0));
    }

    #[test]
    fn scarcity_factor_and_budget_scaling_move_in_the_expected_direction() {
        assert!(scarcity_factor(1) > scarcity_factor(5));
        assert_eq!(scarcity_factor(1), 1.0);
        assert!(difficulty_enemy_density(1) < difficulty_enemy_density(5));
        assert_eq!(scaled_budget((0, 4), 0.0), 0);
        assert_eq!(scaled_budget((1, 4), 0.0), 0);
        assert_eq!(scaled_budget((1, 4), 1.0), 4);
        assert!(scaled_budget((1, 4), 0.5) >= 2);
        assert_eq!(scaled_budget((3, 3), 0.2), 3);
    }

    #[test]
    fn max_per_map_and_unique_per_map_are_enforced() {
        let mut boss = enemy("BOSS", 3);
        boss.max_per_map = Some(1);
        let mut gun = pickup("GUN", PickupKind::Weapon, false, true);
        gun.picnum = PicNum::new(201);
        gun.room_types = vec![RoomType::Treasure];
        let mut ammo = pickup("AMMO", PickupKind::Ammo, true, false);
        ammo.picnum = PicNum::new(202);
        ammo.room_types = vec![RoomType::Treasure];
        let catalog = catalog_with(vec![boss.clone()], vec![gun, ammo.clone()], Vec::new());
        let mut rng = ChaCha8Rng::seed_from_u64(3);
        let counts = vec![1u32];
        assert!(select_enemy(
            &catalog,
            &counts,
            RoomType::MonsterDen,
            5,
            target_tier(1.0, 5),
            &mut rng
        )
        .is_none());

        // The boss's room type must allow it; MonsterDen was not in the helper.
        let mut rng = ChaCha8Rng::seed_from_u64(3);
        let mut catalog2 = catalog.clone();
        catalog2.enemies[0].room_types.push(RoomType::MonsterDen);
        assert!(select_enemy(
            &catalog2,
            &counts,
            RoomType::MonsterDen,
            5,
            target_tier(1.0, 5),
            &mut rng
        )
        .is_none());

        let area = one_room_area(8, 8);
        let mut sprites = Vec::new();
        let mut placed = Vec::new();
        let mut used = vec![false; catalog2.pickups.len()];
        let mut rng = ChaCha8Rng::seed_from_u64(5);
        place_pickups(
            &catalog2,
            &[],
            RoomType::Treasure,
            5,
            6,
            &area,
            &mut used,
            &mut placed,
            &mut sprites,
            (BuildXy::new(-1), BuildXy::new(-1)),
            (BuildXy::new(-1), BuildXy::new(-1)),
            &mut rng,
        );
        let unique_count = sprites
            .iter()
            .filter(|sprite| sprite.picnum == catalog2.pickups[0].picnum)
            .count();
        assert!(unique_count <= 1, "unique pickup must appear at most once");
    }

    #[test]
    fn placement_keeps_clear_of_walls_sprites_and_doorways() {
        let floor = ScaledZ::from_pixels(128);
        let mut area = one_room_area(8, 8);
        // Doorway on the west wall, 2 tiles centered: y 3..5.
        area.portals.push(Portal {
            a: (BuildXy::new(0), BuildXy::new(3 * TILE_XY)),
            b: (BuildXy::new(0), BuildXy::new(5 * TILE_XY)),
        });
        let far_start = (BuildXy::new(-10_000), BuildXy::new(-10_000));
        let far_exit = (BuildXy::new(90_000), BuildXy::new(90_000));
        let mut rng = ChaCha8Rng::seed_from_u64(9);
        let placed_sprites = populate(
            &catalog_with(
                Vec::new(),
                Vec::new(),
                vec![decor("D", Placement::Scatter, false, Vec::new())],
            ),
            &GenerateParams::try_new_with_population(1, 1, 0, 6, 10, 3, None, None, Some(1.0))
                .unwrap(),
            &[Area {
                room: Some(0),
                ..area.clone()
            }],
            1,
            0,
            0,
            &[],
            far_start,
            far_exit,
            &mut rng,
        );
        assert_eq!(placed_sprites.len(), 1, "scatter placed the decor");
        assert_eq!(placed_sprites[0].z, floor);
        let sprite = &placed_sprites[0];
        assert!(
            sprite.x.get() >= 768,
            "sprite must stay 512 beyond its 256 clearance from the doorway at x=0"
        );
        assert!(sprite.x.get() > 256 && sprite.x.get() < 8 * TILE_XY - 256);
        assert!(sprite.y.get() > 256 && sprite.y.get() < 8 * TILE_XY - 256);

        // Direct spot validation: wall margin, doorway margin, and spacing.
        let placed = vec![Placed {
            x: 4096,
            y: 4096,
            radius: 256,
        }];
        assert!(!check_spot(
            4096,
            4096 - 200,
            256,
            &area,
            &placed,
            far_start,
            far_exit
        ));
        assert!(!check_spot(255, 4096, 256, &area, &[], far_start, far_exit));
        assert!(
            !check_spot(700, 4096, 256, &area, &[], far_start, far_exit),
            "within doorway clearance"
        );
        assert!(check_spot(2048, 2048, 256, &area, &[], far_start, far_exit));
        // Start and exit exclusions.
        assert!(!check_spot(
            2048,
            2048,
            256,
            &area,
            &[],
            (BuildXy::new(2048), BuildXy::new(2048)),
            far_exit
        ));
        assert!(!check_spot(
            2048,
            2048,
            256,
            &area,
            &[],
            far_start,
            (BuildXy::new(2048), BuildXy::new(2048))
        ));
    }

    #[test]
    fn placement_modes_put_decor_in_the_expected_part_of_a_room() {
        let _floor = ScaledZ::from_pixels(64);
        let area = one_room_area(8, 8);
        let far = (BuildXy::new(-10_000), BuildXy::new(-10_000));
        let far2 = (BuildXy::new(-9000), BuildXy::new(-9000));
        let center_x = 4 * TILE_XY;
        let center_y = 4 * TILE_XY;

        for placement in [
            Placement::Corner,
            Placement::Wall,
            Placement::Center,
            Placement::Scatter,
        ] {
            let mut rng = ChaCha8Rng::seed_from_u64(17);
            let decor = decor("D", placement, false, Vec::new());
            let catalog = catalog_with(Vec::new(), Vec::new(), vec![decor]);
            // One decor slot in the start room, which is the only room here.
            let mut catalog = catalog;
            for budget in &mut catalog.rooms {
                if budget.room_type == RoomType::Start {
                    budget.decor_budget = (1, 1);
                }
            }
            let sprites = populate(
                &catalog,
                &GenerateParams::try_new_with_population(
                    1,
                    1,
                    0,
                    6,
                    10,
                    3,
                    None,
                    Some(0.0),
                    Some(1.0),
                )
                .unwrap(),
                &[Area {
                    room: Some(0),
                    ..area.clone()
                }],
                1,
                0,
                0,
                &[],
                far,
                far2,
                &mut rng,
            );
            let sprite = sprites
                .iter()
                .find(|sprite| sprite.picnum == PicNum::new(300))
                .expect("decor placed in the 8x8 room");
            let dx = (i64::from(sprite.x.get()) - i64::from(center_x)).abs();
            let dy = (i64::from(sprite.y.get()) - i64::from(center_y)).abs();
            let wall_distance = (i64::from(sprite.x.get()))
                .min(8 * i64::from(TILE_XY) - i64::from(sprite.x.get()))
                .min(i64::from(sprite.y.get()))
                .min(8 * i64::from(TILE_XY) - i64::from(sprite.y.get()));
            match placement {
                Placement::Corner => {
                    assert!(wall_distance <= 257, "corner should hug two walls");
                }
                Placement::Wall => {
                    assert!(wall_distance <= 257, "wall should hug a wall");
                    assert!(dx > 1000 || dy > 1000, "wall is not a corner");
                }
                Placement::Center => {
                    assert!(dx < 2000 && dy < 2000, "center near room center");
                }
                Placement::Scatter => {
                    // Scatter can be anywhere strictly inside with clearance.
                    assert!(wall_distance >= 256);
                }
            }
        }
    }

    #[test]
    fn decor_vertical_fit_requires_four_pixels_of_headroom() {
        let mut decor = decor("D", Placement::Scatter, false, Vec::new());
        let room_clearance = 128i64 << 8;
        decor.tile_height = Some(124);
        assert!(
            decor_fits(&decor, room_clearance),
            "124 px + 4 px margin fits in 128 px"
        );
        decor.tile_height = Some(125);
        assert!(!decor_fits(&decor, room_clearance), "125 + 4 > 128");
        // Omitted tile_height falls back to the conservative 512 px default,
        // which does not fit any generated room (max 320 px).
        decor.tile_height = None;
        assert_eq!(decor.effective_tile_height(), 512);
        assert!(decor_fits(&decor, 516i64 << 8));
        assert!(!decor_fits(&decor, 515i64 << 8));
        assert!(!decor_fits(&decor, 320i64 << 8));
    }

    #[test]
    fn decor_selection_skips_tall_entries_and_picks_a_smaller_eligible_one() {
        let mut tall = decor("TALL", Placement::Scatter, true, Vec::new());
        tall.tile_height = Some(200);
        tall.weight = 1000.0;
        let mut small = decor("SMALL", Placement::Scatter, true, Vec::new());
        small.picnum = PicNum::new(301);
        small.tile_height = Some(40);
        small.weight = 1.0;
        let catalog = catalog_with(Vec::new(), Vec::new(), vec![tall.clone(), small]);
        let clearance = 128i64 << 8;
        let mut rng = ChaCha8Rng::seed_from_u64(42);
        for _ in 0..50 {
            let picked = select_decor(&catalog, RoomType::MonsterDen, None, clearance, &mut rng)
                .expect("the small decor fits");
            assert_eq!(picked, 1, "the 200 px entry must always be skipped");
        }
        // With only the tall entry, no decor is eligible instead of rescaling.
        let tall_only = catalog_with(Vec::new(), Vec::new(), vec![tall]);
        assert!(
            select_decor(&tall_only, RoomType::MonsterDen, None, clearance, &mut rng).is_none()
        );
    }

    #[test]
    fn blocking_decor_sets_the_blocking_cstat_bits_and_others_do_not() {
        let floor = ScaledZ::from_pixels(32);
        let blocking = decor_sprite(
            &decor("BLOCK", Placement::Center, true, Vec::new()),
            BuildXy::new(1024),
            BuildXy::new(1024),
            floor,
            0,
        );
        assert_eq!(blocking.cstat, BLOCKING_SPRITE_CSTAT);
        assert_eq!(blocking.cstat, 257);
        assert_eq!(blocking.z, floor);
        let passable = decor_sprite(
            &decor("PASS", Placement::Scatter, false, Vec::new()),
            BuildXy::new(1024),
            BuildXy::new(1024),
            floor,
            0,
        );
        assert_eq!(passable.cstat, 0);
        let easy = enemy_sprite(
            &enemy("E", 1),
            BuildXy::new(1024),
            BuildXy::new(1024),
            floor,
            0,
        );
        assert_eq!(easy.xrepeat, 40);
        assert_eq!(easy.clipdist, 80);
        assert_eq!(easy.lotag, 1);
        let mut hard = enemy("H", 5);
        hard.min_difficulty = 5;
        let hard_sprite = enemy_sprite(&hard, BuildXy::new(1024), BuildXy::new(1024), floor, 0);
        assert_eq!(
            hard_sprite.lotag, 4,
            "min_difficulty 5 caps at stock skill 4"
        );
        let pickup_sprite = pickup_sprite(
            &pickup("P", PickupKind::Ammo, false, false),
            BuildXy::new(1024),
            BuildXy::new(1024),
            floor,
            0,
        );
        assert_eq!(pickup_sprite.xrepeat, 32);
        assert_eq!(pickup_sprite.shade, -17);
        assert_eq!(pickup_sprite.cstat, 0);
    }

    #[test]
    fn placement_stops_at_the_classic_sprite_limit() {
        // Sanity-check the capacity helper without allocating 4096 sprites.
        let sprites = vec![
            pickup_sprite(
                &pickup("A", PickupKind::Ammo, false, false),
                BuildXy::new(0),
                BuildXy::new(0),
                ScaledZ::new(0),
                0
            );
            MAX_SPRITES - 1
        ];
        assert!(!has_capacity(&sprites));
    }
}
