//! Catalog schema, loader, and validation (SPEC.md section 14).
//!
//! The library does not open catalog paths. The CLI reads the TOML (and an
//! optional `names.h` or `names.resolved.toml`) and passes the text here.
//! [`load`] then:
//!
//! 1. Parses the name table, if one was given. Sprite entries use `names.h`
//!    names, not raw picnums. Textures may use a raw picnum plus a `note`.
//! 2. Parses each catalog file that is present. Unknown fields and bad types
//!    are errors. A missing `decor.toml` or `rooms.toml` is fine; those files
//!    are optional. `unclassified.toml` is not a loader input: `generate`
//!    ignores it (SPEC.md section 14.1).
//! 3. Checks ranges, name resolution, and the other rules that are errors in
//!    both modes (SPEC.md section 14.5).
//! 4. Applies the completeness and placeholder rules. Draft mode records them
//!    as warnings so an `init-catalog` draft can load. Strict mode, which
//!    `generate` uses, turns them into errors.
//! 5. If `--shareware` was requested, drops every entry that is not
//!    `shareware = true` and requires the strict rules to still hold.
//!
//! Every problem found in one load is returned together. A map is not built
//! here: `layout::generate_with_catalog` applies theme tiles and places
//! catalog sprites using the loaded [`Catalog`]. See `docs/decisions.md`.
//!
//! Tile 0 is a real ART tile (`MAXTILES` includes it). A draft texture uses
//! `placeholder = true` and omits `picnum`. `picnum = 0` is not a TODO marker.

mod check;
mod con;
mod init;
mod names;
mod parse;
mod patterns;

pub use init::{
    init_catalog, ArtTileSource, DraftCatalog, ExistingCatalog, HarvestedMap, InitCatalogError,
    InitCatalogRequest, InitSummary,
};

use std::fmt;

use crate::units::PicNum;

pub use names::{parse_names_h, parse_names_resolved, NameTable, ResolvedName};

/// File names inside a catalog directory. The CLI joins these onto `--catalog`.
pub const THEMES_FILE: &str = "themes.toml";
pub const ENEMIES_FILE: &str = "enemies.toml";
pub const PICKUPS_FILE: &str = "pickups.toml";
pub const DECOR_FILE: &str = "decor.toml";
pub const ROOMS_FILE: &str = "rooms.toml";
/// Written by `init-catalog`. [`load`] never reads it; the CLI must not pass it.
pub const UNCLASSIFIED_FILE: &str = "unclassified.toml";
/// Cached name -> picnum table. Used when `--names-h` is omitted.
pub const RESOLVED_NAMES_FILE: &str = "names.resolved.toml";

/// UTF-8 text the caller already read. `path` is only for error messages.
#[derive(Clone, Copy, Debug)]
pub struct CatalogText<'a> {
    pub path: &'a str,
    pub text: &'a str,
}

/// A catalog file that may be absent. `text` is `None` when the CLI did not
/// find the file. The library does not treat absence as an I/O error; the
/// completeness rules decide whether a missing file matters.
#[derive(Clone, Copy, Debug)]
pub struct OptionalFile<'a> {
    pub path: &'a str,
    pub text: Option<&'a str>,
}

impl<'a> OptionalFile<'a> {
    pub fn present(path: &'a str, text: &'a str) -> Self {
        Self {
            path,
            text: Some(text),
        }
    }

    pub fn absent(path: &'a str) -> Self {
        Self { path, text: None }
    }
}

/// Where sprite names are resolved. SPEC.md section 14.2: `--names-h`, or a
/// cached `names.resolved.toml`. The CLI resolves any config-file paths before
/// handing the text in; the library never opens paths.
#[derive(Clone, Copy, Debug)]
pub enum NameTableSource<'a> {
    NamesH(CatalogText<'a>),
    Resolved(CatalogText<'a>),
    /// An explicit names.h plus the catalog's cached names.resolved.toml as a
    /// fallback. names.h wins a name conflict; resolved rows whose names are
    /// absent from names.h (for example CON-defined actor tile names written
    /// by `init-catalog`) still resolve. This lets `generate --catalog DIR
    /// --names-h names.h` load a catalog drafted with an older names.h.
    NamesHWithResolved {
        names_h: CatalogText<'a>,
        resolved: CatalogText<'a>,
    },
    /// No table. A sprite name then fails resolution.
    None,
}

/// The five catalog files plus the name table. `unclassified.toml` is not here.
#[derive(Clone, Copy, Debug)]
pub struct CatalogFiles<'a> {
    pub themes: OptionalFile<'a>,
    pub enemies: OptionalFile<'a>,
    pub pickups: OptionalFile<'a>,
    pub decor: OptionalFile<'a>,
    pub rooms: OptionalFile<'a>,
    pub names: NameTableSource<'a>,
}

/// Draft accepts an incomplete catalog and reports the gaps. Strict is what
/// `generate` uses: those gaps are errors.
///
/// Schema errors (unknown fields, bad types, unknown names, out-of-range
/// values) fail in both modes. SPEC.md section 14.5.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogMode {
    Draft,
    Strict,
}

/// Knobs that change which entries are usable. They do not change the schema.
#[derive(Clone, Copy, Debug)]
pub struct LoadOptions<'a> {
    pub mode: CatalogMode,
    /// Keep only `shareware = true`, then re-check the strict completeness
    /// rules. A gap after that filter is always an error, even in draft mode:
    /// SPEC.md says the filter must fail with a clear message.
    pub shareware_only: bool,
    /// Theme id from `--theme`. `None` does not pick a default theme.
    pub theme: Option<&'a str>,
    /// `--strict-catalog`: fail if a used entry is still `reviewed = false`.
    /// When false, that is one summary warning.
    pub require_reviewed: bool,
}

impl LoadOptions<'static> {
    /// Strict generate rules, no shareware filter, no theme, reviewed is a warning.
    pub fn strict() -> Self {
        Self {
            mode: CatalogMode::Strict,
            shareware_only: false,
            theme: None,
            require_reviewed: false,
        }
    }

    /// Same as [`LoadOptions::strict`], but completeness and placeholders warn.
    pub fn draft() -> Self {
        Self {
            mode: CatalogMode::Draft,
            ..Self::strict()
        }
    }
}

/// One problem, whether it failed the load or was recorded as a warning.
///
/// `path` is the catalog file the caller named. `line` is 1-based when the
/// parser could point at a span. `field` is the schema field when the problem
/// is about one. Tests and the CLI both read this; the [`Display`] impl is the
/// user-facing line.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogProblem {
    pub path: String,
    pub line: Option<u32>,
    pub field: Option<String>,
    pub message: String,
}

impl CatalogProblem {
    pub(crate) fn new(
        path: impl Into<String>,
        line: Option<u32>,
        field: Option<&str>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            path: path.into(),
            line,
            field: field.map(str::to_string),
            message: message.into(),
        }
    }
}

impl fmt::Display for CatalogProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.path)?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
        }
        if let Some(field) = &self.field {
            write!(f, ": field `{field}`")?;
        }
        write!(f, ": {}", self.message)
    }
}

/// Every problem from one load. The display lists them all, not just the first.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{message}")]
pub struct CatalogError {
    message: String,
    problems: Vec<CatalogProblem>,
}

impl CatalogError {
    pub(crate) fn from_problems(problems: Vec<CatalogProblem>) -> Self {
        let mut message = format!("catalog failed validation ({} problems):", problems.len());
        for problem in &problems {
            message.push('\n');
            message.push_str("  ");
            message.push_str(&problem.to_string());
        }
        Self { message, problems }
    }

    pub fn problems(&self) -> &[CatalogProblem] {
        &self.problems
    }
}

/// Whether the asset is in the shareware GRP.
///
/// `--shareware` keeps only [`Shareware::Yes`]. `"unknown"` is not evidence
/// either way (SPEC.md section 14.6), so it is excluded by that filter.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Shareware {
    Yes,
    No,
    #[default]
    Unknown,
}

impl Shareware {
    pub fn as_str(self) -> &'static str {
        match self {
            Shareware::Yes => "true",
            Shareware::No => "false",
            Shareware::Unknown => "\"unknown\"",
        }
    }
}

impl fmt::Display for Shareware {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Room types from SPEC.md section 14.2. The names are the TOML spellings.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum RoomType {
    Start,
    Exit,
    Empty,
    Treasure,
    MonsterDen,
    KeyRoom,
    Trap,
    Secret,
    Corridor,
}

impl RoomType {
    pub const ALL: [RoomType; 9] = [
        RoomType::Start,
        RoomType::Exit,
        RoomType::Empty,
        RoomType::Treasure,
        RoomType::MonsterDen,
        RoomType::KeyRoom,
        RoomType::Trap,
        RoomType::Secret,
        RoomType::Corridor,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            RoomType::Start => "start",
            RoomType::Exit => "exit",
            RoomType::Empty => "empty",
            RoomType::Treasure => "treasure",
            RoomType::MonsterDen => "monster_den",
            RoomType::KeyRoom => "key_room",
            RoomType::Trap => "trap",
            RoomType::Secret => "secret",
            RoomType::Corridor => "corridor",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

impl fmt::Display for RoomType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Pickup categories. Every kind must have an entry or strict generation
/// could dead-end (SPEC.md section 14.5).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum PickupKind {
    Ammo,
    Weapon,
    Health,
    Armor,
    Key,
    Powerup,
}

impl PickupKind {
    pub const ALL: [PickupKind; 6] = [
        PickupKind::Ammo,
        PickupKind::Weapon,
        PickupKind::Health,
        PickupKind::Armor,
        PickupKind::Key,
        PickupKind::Powerup,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PickupKind::Ammo => "ammo",
            PickupKind::Weapon => "weapon",
            PickupKind::Health => "health",
            PickupKind::Armor => "armor",
            PickupKind::Key => "key",
            PickupKind::Powerup => "powerup",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

impl fmt::Display for PickupKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Lock color on a key pickup. The sprite is still `ACCESSCARD`; the color is
/// the palette. See [`KeyColor::palette`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyColor {
    Red,
    Blue,
    Yellow,
}

impl KeyColor {
    pub fn as_str(self) -> &'static str {
        match self {
            KeyColor::Red => "red",
            KeyColor::Blue => "blue",
            KeyColor::Yellow => "yellow",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "red" => Some(KeyColor::Red),
            "blue" => Some(KeyColor::Blue),
            "yellow" => Some(KeyColor::Yellow),
            _ => None,
        }
    }

    /// Sprite `pal` that grants this key, and that a matching switch uses.
    ///
    /// `sector.cpp` `P_ActivateSwitch` lists `key_switchpal` as `{ 0, 21, 23 }`
    /// next to `QUOTE_NEED_BLUE_KEY`, `QUOTE_NEED_RED_KEY`, `QUOTE_NEED_YELLOW_KEY`.
    /// `gameexec.cpp` `VM_AddInventory` (`GET_ACCESS`) sets `got_access` bit 0
    /// for pal 0, bit 1 for pal 21, and bit 2 for pal 23. Key pickups and
    /// locked-door switches use this palette. Recorded in `docs/verify.md`.
    pub const fn palette(self) -> u8 {
        match self {
            KeyColor::Blue => 0,
            KeyColor::Red => 21,
            KeyColor::Yellow => 23,
        }
    }
}

impl fmt::Display for KeyColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Conservative fallback when a decor entry omits `tile_height`.
///
/// The loader still warns so tall decor is flagged for review, but 512 ART
/// pixels is the tallest `tilesiz[picnum].y` observed in the local Duke3D
/// `TILES000..019.ART` files (tile 78, recorded in `docs/verify.md`). With the
/// largest generated room at 320 px, an unknown-height decor entry will not
/// fit any sector and is skipped instead of clipping through a ceiling.
/// Generator policy, recorded in `docs/decisions.md`.
pub const DEFAULT_DECOR_TILE_HEIGHT: u32 = 512;

/// Where a decor sprite is placed inside a room. The placement rules live in
/// `populate.rs`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Placement {
    Corner,
    Wall,
    Center,
    Scatter,
}

impl Placement {
    pub fn as_str(self) -> &'static str {
        match self {
            Placement::Corner => "corner",
            Placement::Wall => "wall",
            Placement::Center => "center",
            Placement::Scatter => "scatter",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "corner" => Some(Placement::Corner),
            "wall" => Some(Placement::Wall),
            "center" => Some(Placement::Center),
            "scatter" => Some(Placement::Scatter),
            _ => None,
        }
    }
}

impl fmt::Display for Placement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A wall, floor, or ceiling texture that has a real picnum.
///
/// `weight` defaults to 1 when the TOML omits it. It is always finite and > 0
/// on a tile that made it into this list.
#[derive(Clone, Debug)]
pub struct SurfaceTile {
    /// Raw Build tile number 0..=30719.
    pub picnum: PicNum,
    /// Required non-empty human note; metadata only.
    pub note: String,
    /// Relative selection weight within its surface list; finite and > 0,
    /// default 1.0 when omitted in TOML.
    pub weight: f64,
}

/// A door texture. The schema has no weight on `door_tile` (SPEC.md 14.3).
#[derive(Clone, Debug)]
pub struct DoorTile {
    /// Raw Build tile number 0..=30719.
    pub picnum: PicNum,
    /// Required non-empty human note; metadata only.
    pub note: String,
}

/// One theme. Placeholder tiles are not stored here; they become warnings or
/// errors instead, so a strict success has only real tiles.
#[derive(Clone, Debug)]
pub struct Theme {
    /// Unique non-empty theme id, selected by `--theme`.
    pub name: String,
    /// Weighted wall textures; at least one real tile in strict mode.
    pub wall_tiles: Vec<SurfaceTile>,
    /// Weighted floor textures; at least one real tile in strict mode.
    pub floor_tiles: Vec<SurfaceTile>,
    /// Weighted ceiling textures; at least one real tile in strict mode.
    pub ceiling_tiles: Vec<SurfaceTile>,
    /// Door tile applied to `ST_20` door faces/jambs; `None` only in drafts.
    pub door_tile: Option<DoorTile>,
    /// Inclusive shade pair. Both ends fit in the sector's `i8` shade field
    /// (-128..=127) and satisfy min <= max.
    pub shade_range: (i8, i8),
    /// Non-empty group names; when non-empty, restricts placed decor to rows
    /// whose `group` is listed. Empty allows all groups.
    pub decor_groups: Vec<String>,
    /// Shareware availability metadata/filter.
    pub shareware: Shareware,
    /// Human-review gate (`--strict-catalog` / warning summary).
    pub reviewed: bool,
    /// Optional provenance metadata; never affects generation.
    pub source: Option<String>,
}

/// One enemy. `picnum` is the resolved `names.h` value, not a number from the TOML.
#[derive(Clone, Debug)]
pub struct Enemy {
    /// Symbolic `names.h` name used for resolution and diagnostics.
    pub name: String,
    /// Resolved tile number 0..=30719.
    pub picnum: PicNum,
    /// 1 weak ... 5 boss. Tiers 1–3 must be coverable at every difficulty.
    pub tier: u8,
    /// Lowest `--difficulty` (1–5) where this enemy may appear; also written
    /// to sprite `lotag` capped at 4 for Duke's skill filter.
    pub min_difficulty: u8,
    /// Base relative selection weight; finite and > 0. Tier distance scales
    /// it in the difficulty curve.
    pub weight: f64,
    /// Free radius around the spawn, in Build x/y units. Not a tile count and
    /// not stored z. A generator hint; not an engine clipdist. See
    /// `docs/decisions.md`.
    pub clearance: i32,
    /// Room types where the enemy is eligible; empty means never eligible.
    pub room_types: Vec<RoomType>,
    /// Optional per-row cap per generated map; `None` means unlimited.
    pub max_per_map: Option<u32>,
    /// Shareware availability metadata/filter.
    pub shareware: Shareware,
    /// Human-review gate.
    pub reviewed: bool,
    /// Optional provenance metadata.
    pub source: Option<String>,
}

/// One pickup. Keys carry [`Pickup::key_color`]; other kinds do not.
#[derive(Clone, Debug)]
pub struct Pickup {
    /// Symbolic `names.h` name.
    pub name: String,
    /// Resolved tile number 0..=30719.
    pub picnum: PicNum,
    /// Pickup category; strict rules require every kind.
    pub kind: PickupKind,
    /// Relative selection weight; finite and > 0.
    pub weight: f64,
    /// When true, higher difficulty lowers expected spawn count.
    pub scarcity_with_difficulty: bool,
    /// Room types where the pickup is eligible; empty means never eligible.
    pub room_types: Vec<RoomType>,
    /// Key color for `kind = "key"`; required there and absent otherwise.
    pub key_color: Option<KeyColor>,
    /// At most one copy of this row per map when true.
    pub unique_per_map: bool,
    /// Shareware availability metadata/filter.
    pub shareware: Shareware,
    /// Human-review gate.
    pub reviewed: bool,
    /// Optional provenance metadata.
    pub source: Option<String>,
}

/// One decorative sprite.
#[derive(Clone, Debug)]
pub struct Decor {
    /// Symbolic `names.h` name.
    pub name: String,
    /// Resolved tile number 0..=30719.
    pub picnum: PicNum,
    /// Thematic group matched against theme `decor_groups`.
    pub group: String,
    /// Candidate placement strategy inside a room.
    pub placement: Placement,
    /// Relative selection weight among eligible, fitting decor; finite and > 0.
    pub weight: f64,
    /// Free radius around the spawn in Build x/y units.
    pub clearance: i32,
    /// True writes blocking `cstat` 257; false writes `cstat` 0.
    pub blocking: bool,
    /// ART pixel height (`tilesiz[picnum].y`, 1..=32767) for ceiling-fit
    /// checks. `None` means the loader warned and generation uses
    /// [`DEFAULT_DECOR_TILE_HEIGHT`] (512 px).
    pub tile_height: Option<u32>,
    /// Optional room-type restriction; empty (omitted) allows all types.
    pub room_types: Vec<RoomType>,
    /// Shareware availability metadata/filter.
    pub shareware: Shareware,
    /// Human-review gate.
    pub reviewed: bool,
    /// Optional provenance metadata.
    pub source: Option<String>,
}

impl Decor {
    /// Height in ART pixels, using the conservative documented default when
    /// `tile_height` is absent.
    pub fn effective_tile_height(&self) -> u32 {
        self.tile_height.unwrap_or(DEFAULT_DECOR_TILE_HEIGHT)
    }
}

/// Per-room-type budgets. Built-in defaults fill any type `rooms.toml` omits.
/// `generate_with_catalog` reads these to size enemy, pickup, and decor slots.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoomBudget {
    /// Which room type this row governs.
    pub room_type: RoomType,
    /// Enemy slot budget `[min, max]` per room before density scaling.
    pub enemy_budget: (u32, u32),
    /// Pickup slot budget `[min, max]` per room before density/scarcity scaling.
    pub pickup_budget: (u32, u32),
    /// Decor slot budget `[min, max]` per room before density scaling.
    pub decor_budget: (u32, u32),
    /// Pickup kinds that get a 3x selection-weight multiplier in this room.
    pub preferred_kinds: Vec<PickupKind>,
}

/// A catalog that passed the requested mode.
///
/// Lists are the entries generation may use. With `shareware_only`, anything
/// that is not `shareware = true` has already been removed, and the completeness
/// rules were checked again on what remained. `warnings` is empty in a strict
/// success except for the unreviewed summary, which is a warning unless
/// `--strict-catalog` turned it into an error.
#[derive(Clone, Debug)]
pub struct Catalog {
    pub themes: Vec<Theme>,
    pub enemies: Vec<Enemy>,
    pub pickups: Vec<Pickup>,
    pub decor: Vec<Decor>,
    pub rooms: Vec<RoomBudget>,
    pub warnings: Vec<CatalogProblem>,
    /// Set when [`LoadOptions::theme`] named a theme that survived the filter.
    pub selected_theme: Option<String>,
}

impl Catalog {
    pub fn theme(&self, name: &str) -> Option<&Theme> {
        self.themes.iter().find(|theme| theme.name == name)
    }

    /// Theme used by generation when a catalog is supplied.
    ///
    /// `--theme` sets `selected_theme`; when it is omitted, the catalog's
    /// first theme (file order) is the default. This rule is recorded in
    /// `docs/decisions.md`.
    pub fn effective_theme(&self) -> Option<&Theme> {
        self.selected_theme
            .as_deref()
            .and_then(|name| self.theme(name))
            .or_else(|| self.themes.first())
    }
}

/// Conservative room budgets used when `rooms.toml` is absent or omits a type.
///
/// These are generator policy, not engine constants. A start room gets no
/// enemies, matching the maps milestones 1–4 already emit. `generate_with_catalog`
/// uses these unless `rooms.toml` overrides the row. Recorded in
/// `docs/decisions.md`.
pub fn default_room_budgets() -> Vec<RoomBudget> {
    fn row(
        room_type: RoomType,
        enemy_budget: (u32, u32),
        pickup_budget: (u32, u32),
        decor_budget: (u32, u32),
        preferred_kinds: &[PickupKind],
    ) -> RoomBudget {
        RoomBudget {
            room_type,
            enemy_budget,
            pickup_budget,
            decor_budget,
            preferred_kinds: preferred_kinds.to_vec(),
        }
    }

    vec![
        row(RoomType::Start, (0, 0), (0, 0), (0, 1), &[]),
        row(RoomType::Exit, (0, 0), (0, 1), (0, 1), &[]),
        row(RoomType::Empty, (0, 0), (0, 1), (0, 2), &[]),
        row(
            RoomType::Treasure,
            (0, 1),
            (1, 3),
            (0, 2),
            &[PickupKind::Ammo, PickupKind::Health, PickupKind::Armor],
        ),
        row(
            RoomType::MonsterDen,
            (1, 4),
            (0, 1),
            (0, 1),
            &[PickupKind::Ammo],
        ),
        row(
            RoomType::KeyRoom,
            (0, 2),
            (1, 1),
            (0, 1),
            &[PickupKind::Key],
        ),
        row(RoomType::Trap, (1, 3), (0, 1), (0, 1), &[]),
        row(
            RoomType::Secret,
            (0, 1),
            (1, 2),
            (0, 2),
            &[PickupKind::Health, PickupKind::Ammo],
        ),
        row(
            RoomType::Corridor,
            (0, 1),
            (0, 1),
            (0, 1),
            &[PickupKind::Ammo],
        ),
    ]
}

/// Parse and validate a catalog from in-memory text.
///
/// Does not read the filesystem. Does not generate a map. Same text and
/// options always produce the same problems and the same entry order (file
/// order, not `HashMap` order).
pub fn load(files: &CatalogFiles<'_>, options: &LoadOptions<'_>) -> Result<Catalog, CatalogError> {
    let mut sink = check::Sink::new();

    // The name table is shared by every sprite file. A broken table is one
    // problem (or several, if several defines are bad). Resolution still runs
    // against whatever names parsed, so a catalog typo is reported too.
    let names = match &files.names {
        NameTableSource::NamesH(text) => names::parse_names_h_inner(text, &mut sink),
        NameTableSource::Resolved(text) => names::parse_resolved_inner(text, &mut sink),
        NameTableSource::NamesHWithResolved { names_h, resolved } => {
            let mut table = names::parse_names_h_inner(names_h, &mut sink);
            let fallback = names::parse_resolved_inner(resolved, &mut sink);
            for (name, resolved) in fallback.iter() {
                table.insert_missing(name.to_string(), resolved.clone());
            }
            table
        }
        NameTableSource::None => NameTable::empty(),
    };
    let names_origin = match &files.names {
        NameTableSource::NamesH(_) | NameTableSource::NamesHWithResolved { .. } => {
            names::NameOrigin::NamesH
        }
        NameTableSource::Resolved(_) => names::NameOrigin::Resolved,
        NameTableSource::None => names::NameOrigin::None,
    };

    let themes = parse_optional(&files.themes, parse::parse_themes, &mut sink);
    let enemies = parse_optional(&files.enemies, parse::parse_enemies, &mut sink);
    let pickups = parse_optional(&files.pickups, parse::parse_pickups, &mut sink);
    let decor = parse_optional(&files.decor, parse::parse_decor, &mut sink);
    let rooms = parse_optional(&files.rooms, parse::parse_rooms, &mut sink);

    let built = check::validate(
        &check::ParsedCatalog {
            themes,
            enemies,
            pickups,
            decor,
            rooms,
            names: &names,
            names_origin,
        },
        options,
        &mut sink,
    );

    sink.finish(built)
}

fn parse_optional<T>(
    file: &OptionalFile<'_>,
    parse: fn(&CatalogText<'_>) -> Result<T, CatalogProblem>,
    sink: &mut check::Sink,
) -> check::InputFile<T> {
    let Some(text) = file.text else {
        return check::InputFile::absent(file.path);
    };
    let named = CatalogText {
        path: file.path,
        text,
    };
    match parse(&named) {
        Ok(value) => check::InputFile::parsed(file.path, value),
        Err(problem) => {
            sink.error(problem);
            check::InputFile::failed(file.path)
        }
    }
}

/// 1-based line of a byte offset. A span that starts at 0 is line 1.
pub(crate) fn line_number(text: &str, byte_offset: usize) -> u32 {
    let end = byte_offset.min(text.len());
    let breaks = text[..end].bytes().filter(|byte| *byte == b'\n').count();
    u32::try_from(breaks).unwrap_or(u32::MAX).saturating_add(1)
}

#[cfg(test)]
mod tests;
