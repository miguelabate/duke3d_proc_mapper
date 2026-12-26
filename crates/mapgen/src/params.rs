//! Inputs for seeded layout generation.
//!
//! The library does not read the clock or the OS RNG. The CLI may draw one
//! `u64` from OS entropy when `--seed` is omitted, print it, and pass it here.
//! Everything after that comes from [`GenerateParams::seed`] via `ChaCha8Rng`.

use crate::mapfile::MAX_SECTORS;

/// Smallest room side this milestone will place, in tiles.
///
/// A doorway is 2 tiles (wider than Duke's `clipdist` of 164; see
/// `docs/verify.md`) and must sit strictly inside the wall, so each side of
/// the opening needs a 1-tile shoulder. 2 + 1 + 1 = 4.
pub const MIN_ROOM_TILES: u32 = 4;

/// CLI default when `--room-size` is omitted. Not a required library input:
/// callers pass an explicit range. Documented in `docs/decisions.md`.
pub const DEFAULT_ROOM_MIN: u32 = 6;

/// Upper end of the CLI default room-size range, in tiles.
pub const DEFAULT_ROOM_MAX: u32 = 10;

/// CLI default for `--difficulty` when omitted. The value is generator policy,
/// not an engine constant; see `docs/decisions.md`.
pub const DEFAULT_DIFFICULTY: u8 = 3;

/// Why generation refused a request before or during layout.
#[derive(Debug, thiserror::Error)]
pub enum GenerateError {
    #[error("rooms must be from 1 to {max} (the classic sector limit), got {rooms}")]
    RoomCount { rooms: u32, max: usize },
    #[error(
        "room size min {min} is below {MIN_ROOM_TILES} tiles (a 2-tile doorway needs a 1-tile shoulder on each side)"
    )]
    RoomTooNarrow { min: u32 },
    #[error("room size min {min} is greater than max {max}")]
    RoomSizeOrder { min: u32, max: u32 },
    #[error("room size {which} value {value} does not fit in a Build coordinate")]
    RoomSizeOverflow { which: &'static str, value: u32 },
    #[error(
        "a layout of {rooms} rooms of at least {room_min} tiles needs a {side}-tile square ({extent} Build units), which exceeds the ±{bound} coordinate bound"
    )]
    CoordinateBound {
        rooms: u32,
        room_min: u32,
        side: i32,
        extent: i32,
        bound: i32,
    },
    #[error(
        "could not partition space for {rooms} rooms (the root was sized to hold them; this is a generator bug)"
    )]
    CannotPartition { rooms: u32 },
    #[error(
        "requested {requested} extra loops but only {placed} could be routed without overlapping sectors"
    )]
    NotEnoughLoops { requested: u32, placed: u32 },
    #[error("could not route a spanning-tree corridor between rooms {low} and {high}")]
    TreeRoute { low: usize, high: usize },
    #[error("doorway split failed: {0}")]
    Split(#[from] crate::portals::SplitError),
    #[error("generated map failed validation: {0}")]
    Invalid(#[from] crate::validate::ValidationError),
    #[error("difficulty must be from 1 to 5, got {0}")]
    Difficulty(u8),
    #[error("{name} density must be between 0.0 and 1.0, got {value}")]
    Density { name: &'static str, value: f64 },
    #[error("--keys requires a catalog with a kind = \"key\" pickup entry")]
    KeysRequireCatalog,
    #[error("catalog has no kind = \"key\" pickup entry for --keys")]
    NoKeyPickups,
    #[error(
        "requested {requested} secret rooms but only {available} interior room(s) are available"
    )]
    TooManySecrets { requested: u32, available: u32 },
    #[error(
        "cannot place {keys} key rooms: only {available} room(s) are available before the locks"
    )]
    NotEnoughKeyRooms { keys: usize, available: usize },
    #[error(
        "cannot place {keys} locked doors: only {available} room connection(s) can take a door"
    )]
    NotEnoughLockedDoors { keys: usize, available: usize },
    #[error("could not place a key pickup in room {room}")]
    KeyPlacement { room: usize },
    #[error("internal layout error: {0}")]
    Internal(String),
}

fn check_density(name: &'static str, value: Option<f64>) -> Result<(), GenerateError> {
    if let Some(value) = value {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err(GenerateError::Density { name, value });
        }
    }
    Ok(())
}

/// Seed and layout knobs. Construct with [`GenerateParams::try_new`] so a bad
/// range is an error, not a panic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GenerateParams {
    /// Seed for `ChaCha8Rng`. The only source of randomness inside generation.
    pub seed: u64,
    /// How many rectangular rooms to place. One per BSP leaf.
    pub rooms: u32,
    /// Extra room-to-room connections after the spanning tree. An integer
    /// count, not the 0.0–1.0 fraction in SPEC.md section 6. See
    /// `docs/decisions.md`.
    pub loops: u32,
    /// Minimum room side, in tiles. At least [`MIN_ROOM_TILES`].
    pub room_size_min: u32,
    /// Maximum room side, in tiles. A cap: a partition may force a smaller room.
    pub room_size_max: u32,
    /// Skill difficulty 1-5. It only affects catalog population; without a
    /// catalog the map is byte-identical to the fixture layout.
    pub difficulty: u8,
    /// Optional override for enemy density. `None` uses the difficulty curve.
    pub enemy_density: Option<f64>,
    /// Optional pickup density 0.0-1.0. `None` uses the built-in default.
    pub item_density: Option<f64>,
    /// Optional decorative sprite density 0.0-1.0. `None` uses the built-in default.
    pub decor_density: Option<f64>,
    /// Enable the key + locked-door system (milestone 8). Requires a catalog
    /// with key pickups. Default false.
    pub keys: bool,
    /// Number of secret rooms to tag with sector lotag 32767. Default 0.
    pub secrets: u32,
}

impl GenerateParams {
    /// Validate ranges. Does not generate a map. Uses the default difficulty
    /// and no density overrides, so callers without a catalog keep the
    /// milestone 1-6 bytes unchanged.
    pub fn try_new(
        seed: u64,
        rooms: u32,
        loops: u32,
        room_size_min: u32,
        room_size_max: u32,
    ) -> Result<Self, GenerateError> {
        Self::try_new_with_population(
            seed,
            rooms,
            loops,
            room_size_min,
            room_size_max,
            DEFAULT_DIFFICULTY,
            None,
            None,
            None,
        )
    }

    /// Validate ranges including the population knobs.
    #[allow(clippy::too_many_arguments)]
    pub fn try_new_with_population(
        seed: u64,
        rooms: u32,
        loops: u32,
        room_size_min: u32,
        room_size_max: u32,
        difficulty: u8,
        enemy_density: Option<f64>,
        item_density: Option<f64>,
        decor_density: Option<f64>,
    ) -> Result<Self, GenerateError> {
        let params = Self {
            seed,
            rooms,
            loops,
            room_size_min,
            room_size_max,
            difficulty,
            enemy_density,
            item_density,
            decor_density,
            keys: false,
            secrets: 0,
        };
        params.check()?;
        Ok(params)
    }

    /// Convenience builder for the milestone 8 feature flags. Callers still
    /// call [`GenerateParams::check`] or generation checks them.
    pub fn with_features(mut self, keys: bool, secrets: u32) -> Self {
        self.keys = keys;
        self.secrets = secrets;
        self
    }

    pub fn check(&self) -> Result<(), GenerateError> {
        if self.rooms < 1 || self.rooms as usize > MAX_SECTORS {
            return Err(GenerateError::RoomCount {
                rooms: self.rooms,
                max: MAX_SECTORS,
            });
        }
        if !(1..=5).contains(&self.difficulty) {
            return Err(GenerateError::Difficulty(self.difficulty));
        }
        check_density("enemies", self.enemy_density)?;
        check_density("items", self.item_density)?;
        check_density("decor", self.decor_density)?;
        if self.room_size_min < MIN_ROOM_TILES {
            return Err(GenerateError::RoomTooNarrow {
                min: self.room_size_min,
            });
        }
        if self.room_size_min > self.room_size_max {
            return Err(GenerateError::RoomSizeOrder {
                min: self.room_size_min,
                max: self.room_size_max,
            });
        }
        if i32::try_from(self.room_size_min).is_err() {
            return Err(GenerateError::RoomSizeOverflow {
                which: "min",
                value: self.room_size_min,
            });
        }
        if i32::try_from(self.room_size_max).is_err() {
            return Err(GenerateError::RoomSizeOverflow {
                which: "max",
                value: self.room_size_max,
            });
        }
        Ok(())
    }
}
