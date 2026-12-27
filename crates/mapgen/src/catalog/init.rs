//! Draft a catalog from `names.h`, optional CON text, a pattern table, and
//! maps the caller already parsed.
//!
//! SPEC.md section 14.6. The library does not open paths. The CLI reads the
//! files and writes the texts this module returns. Flow:
//!
//! 1. Parse `names.h` (every `#define` is a name, with its line as provenance).
//! 2. Parse CON. `useractor` types that set `SFLAG_BADGUY` are enemies. A
//!    classic `actor` is not. Strength, when it is a decimal or a `define`,
//!    picks the tier. Otherwise the tier is 2. Actor tile tokens may be
//!    names.h names, CON `define` names, or decimal picnums; a CON define
//!    whose picnum no names.h name owns becomes the tile's name and is cached
//!    in `names.resolved.toml` with `con:<file>:<line>` provenance.
//! 3. Walk the pattern table for pickups and decor. First match wins.
//! 4. Anything left goes to `unclassified.toml`. Nothing is guessed into a
//!    category.
//! 5. Harvested maps add one theme per map (textures weighted by how often
//!    they are used) and set sprite weights. A shareware map marks picnums it
//!    actually contains `shareware = true`. A picnum that was not seen stays
//!    `"unknown"`.
//! 6. Without harvested textures, the named theme is a placeholder skeleton.
//!    `picnum` is omitted. Tile 0 is not used as a TODO.
//!
//! Every drafted entry is `reviewed = false`. Output is sorted by name, then
//! picnum, and the header has no date. Same inputs produce the same bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::mapfile::{Map, MAX_TILES};
use crate::units::PicNum;

use super::con::{self, ActorKind, ConActor, DefineSource};
use super::names::{self, picnum_in_range, NameTable, ResolvedName};
use super::patterns::{self, Class, Pattern};
use super::{
    CatalogError, CatalogProblem, CatalogText, KeyColor, PickupKind, Placement, Shareware,
    DECOR_FILE, ENEMIES_FILE, PICKUPS_FILE, RESOLVED_NAMES_FILE, THEMES_FILE, UNCLASSIFIED_FILE,
};

/// What the caller already read. Paths are labels for `source` and the header,
/// not files this function opens.
pub struct InitCatalogRequest<'a> {
    pub names_h: CatalogText<'a>,
    pub con_files: &'a [CatalogText<'a>],
    pub patterns: CatalogText<'a>,
    /// Parsed maps. Order does not matter; themes are sorted by [`HarvestedMap::label`].
    pub harvest_maps: &'a [HarvestedMap<'a>],
    /// User-supplied ART headers, already parsed by the caller with
    /// [`crate::art::parse_art_v1`]. Later sources override duplicate picnums,
    /// matching EDuke32's sequential ART loading.
    pub art: &'a [ArtTileSource<'a>],
    /// Theme id used when no harvested map has that label. Default is the CLI's job.
    pub theme_name: &'a str,
    /// Written into the header. Not a clock.
    pub tool_version: &'a str,
    /// Set only for `--merge`. Reviewed and other existing rows are kept as
    /// original text; new names are appended. `None` is a fresh catalog.
    pub existing: Option<ExistingCatalog<'a>>,
}

/// One parsed ART file's tile-height table, with its path for the header.
pub struct ArtTileSource<'a> {
    pub path: &'a str,
    pub heights: &'a BTreeMap<i16, u16>,
}

/// One map the caller parsed with [`Map::read_bytes`] or [`Map::read_from`].
pub struct HarvestedMap<'a> {
    /// File stem. Becomes the theme name and the `harvest:` source label.
    pub label: &'a str,
    pub map: &'a Map,
    /// True when this map was passed as `--shareware-maps` (or both lists).
    pub shareware: bool,
}

/// Existing catalog texts for `--merge`. A missing file is `None` and is created.
pub struct ExistingCatalog<'a> {
    pub themes: Option<CatalogText<'a>>,
    pub enemies: Option<CatalogText<'a>>,
    pub pickups: Option<CatalogText<'a>>,
    pub decor: Option<CatalogText<'a>>,
    pub unclassified: Option<CatalogText<'a>>,
    pub names_resolved: Option<CatalogText<'a>>,
}

/// The six files `init-catalog` writes, plus the summary the CLI prints.
#[derive(Clone, Debug)]
pub struct DraftCatalog {
    pub themes: String,
    pub enemies: String,
    pub pickups: String,
    pub decor: String,
    pub unclassified: String,
    pub names_resolved: String,
    pub summary: InitSummary,
    pub warnings: Vec<String>,
}

impl DraftCatalog {
    /// File name and body, in the order the CLI writes them.
    pub fn files(&self) -> [(&str, &str); 6] {
        [
            (THEMES_FILE, self.themes.as_str()),
            (ENEMIES_FILE, self.enemies.as_str()),
            (PICKUPS_FILE, self.pickups.as_str()),
            (DECOR_FILE, self.decor.as_str()),
            (UNCLASSIFIED_FILE, self.unclassified.as_str()),
            (RESOLVED_NAMES_FILE, self.names_resolved.as_str()),
        ]
    }
}

/// Counts the CLI prints. `appended` and `kept_reviewed` are zero unless this
/// run was a merge.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InitSummary {
    pub enemies: usize,
    pub pickups: usize,
    pub decor: usize,
    pub themes: usize,
    pub placeholders: usize,
    pub unclassified: usize,
    pub merged: bool,
    pub appended: usize,
    pub kept_reviewed: usize,
    pub next_steps: &'static str,
}

/// Shown after the counts. Date-free, so a golden summary does not drift.
pub const NEXT_STEPS: &str = "Review each drafted entry in Mapster32's tile selector, correct tiers and flags, set shareware (\"unknown\" is not proof it is missing), set reviewed = true, and replace placeholder textures. generate refuses this catalog until placeholders are filled and the strict rules pass. Enemies come from CON useractor enemy/enemystayput; pass --con if enemies.toml is empty. Names that matched nothing are in unclassified.toml.";

impl fmt::Display for InitSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "init-catalog summary")?;
        writeln!(f, "  enemies: {}", self.enemies)?;
        writeln!(f, "  pickups: {}", self.pickups)?;
        writeln!(f, "  decor: {}", self.decor)?;
        writeln!(f, "  themes: {}", self.themes)?;
        writeln!(f, "  placeholders: {}", self.placeholders)?;
        writeln!(f, "  unclassified: {}", self.unclassified)?;
        if self.merged {
            writeln!(f, "  appended: {}", self.appended)?;
            writeln!(f, "  kept_reviewed: {}", self.kept_reviewed)?;
        }
        write!(f, "next: {}", self.next_steps)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum InitCatalogError {
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error("{0}")]
    Message(String),
}

/// Half a tile of generator clearance. Not Duke's `clipdist` (that value is
/// 164 for the player, and 80 for the actors `game.cpp` sets it on). The
/// catalog field is a spacing hint. Recorded in `docs/decisions.md`.
const ENEMY_CLEARANCE: i32 = 512;
const DECOR_CLEARANCE_BLOCKING: i32 = 512;
const DECOR_CLEARANCE_OPEN: i32 = 256;

/// Spec example shade pair. Both ends fit in the sector `i8` shade field.
/// Generator policy, not an engine constant.
const SKELETON_SHADE: (i8, i8) = (-4, 8);

const ENEMY_ROOMS: &[&str] = &["monster_den", "trap"];

/// Build the draft. Does not write files. Fails with every parse problem it
/// found rather than emitting a partial catalog.
pub fn init_catalog(request: &InitCatalogRequest<'_>) -> Result<DraftCatalog, InitCatalogError> {
    check_label(request.theme_name, "theme name")?;
    if request.tool_version.is_empty() || request.tool_version.chars().any(char::is_control) {
        return Err(InitCatalogError::Message(
            "tool version is empty or contains a control character".to_string(),
        ));
    }

    let names = names::parse_names_h(&request.names_h)?;
    if names.is_empty() {
        return Err(InitCatalogError::Message(format!(
            "{} defines no names",
            request.names_h.path
        )));
    }
    let patterns = patterns::parse_patterns(&request.patterns)?;
    // All --con files are parsed as one pool so a define in any of them can
    // satisfy a reference in another, regardless of --con order.
    let bundle = con::parse_con_files(request.con_files)?;
    let mut warnings = bundle.warnings;
    let by_picnum = picnum_index(&names)?;
    let actor_resolution = resolve_actors(
        &bundle.actors,
        &names,
        &bundle.defines,
        &bundle.define_sources,
        &by_picnum,
        &mut warnings,
    )?;

    // Actor tiles named only by a CON define (or a bare decimal) become
    // synthetic name-table rows for this run. Merging them into the effective
    // table lets classification draft those names and writes the picnum into
    // names.resolved.toml so generate/tile-gallery can resolve them later.
    let mut effective_names = names.clone();
    for (name, extra) in &actor_resolution.extra_names {
        effective_names.insert_missing(
            name.clone(),
            ResolvedName {
                picnum: extra.picnum,
                source: Some(extra.source.clone()),
                line: extra.line,
            },
        );
    }
    let enemies_from_con = actor_resolution.actors;

    let mut drafts = classify(
        &effective_names,
        &patterns,
        &enemies_from_con,
        request.names_h.path,
    );
    apply_art(request.art, &mut drafts, &mut warnings)?;
    let themes = apply_harvest(request, &mut drafts)?;
    let resolved_rows = resolved_rows(&effective_names, None);

    let header = file_header(request);
    let fresh = FreshFiles {
        themes: emit_themes(&header, THEMES_FILE, &themes),
        enemies: emit_named(
            &header,
            ENEMIES_FILE,
            drafts.enemies.values().map(emit_enemy),
        ),
        pickups: emit_named(
            &header,
            PICKUPS_FILE,
            drafts.pickups.values().map(emit_pickup),
        ),
        decor: emit_named(&header, DECOR_FILE, drafts.decor.values().map(emit_decor)),
        unclassified: emit_named(
            &header,
            UNCLASSIFIED_FILE,
            drafts.unclassified.values().map(emit_unclassified),
        ),
        names_resolved: emit_resolved(&header, &resolved_rows),
    };

    let (files, appended, kept_reviewed) = match &request.existing {
        None => (fresh, 0, 0),
        Some(existing) => {
            merge_existing(existing, &drafts, &themes, &effective_names, &header, fresh)?
        }
    };

    let summary = InitSummary {
        enemies: count_tables(&files.enemies, "enemy"),
        pickups: count_tables(&files.pickups, "pickup"),
        decor: count_tables(&files.decor, "decor"),
        themes: count_tables(&files.themes, "theme"),
        // The header mentions the phrase. Count tile syntax only, so a
        // comment does not inflate the number the user is asked to fill.
        placeholders: files.themes.matches("{ placeholder = true").count(),
        unclassified: count_tables(&files.unclassified, "unclassified"),
        merged: request.existing.is_some(),
        appended,
        kept_reviewed,
        next_steps: NEXT_STEPS,
    };

    Ok(DraftCatalog {
        themes: files.themes,
        enemies: files.enemies,
        pickups: files.pickups,
        decor: files.decor,
        unclassified: files.unclassified,
        names_resolved: files.names_resolved,
        summary,
        warnings,
    })
}

struct FreshFiles {
    themes: String,
    enemies: String,
    pickups: String,
    decor: String,
    unclassified: String,
    names_resolved: String,
}

struct Drafts {
    enemies: BTreeMap<String, EnemyDraft>,
    pickups: BTreeMap<String, PickupDraft>,
    decor: BTreeMap<String, DecorDraft>,
    unclassified: BTreeMap<String, UnclassifiedDraft>,
}

struct EnemyDraft {
    name: String,
    picnum: i16,
    tier: u8,
    min_difficulty: u8,
    weight: u64,
    clearance: i32,
    max_per_map: Option<u32>,
    shareware: Shareware,
    source: String,
}

struct PickupDraft {
    name: String,
    picnum: i16,
    kind: PickupKind,
    weight: u64,
    scarcity: bool,
    rooms: &'static [&'static str],
    key_color: Option<KeyColor>,
    unique: bool,
    shareware: Shareware,
    source: String,
}

struct DecorDraft {
    name: String,
    picnum: i16,
    group: String,
    placement: Placement,
    weight: u64,
    clearance: i32,
    blocking: bool,
    tile_height: Option<u32>,
    shareware: Shareware,
    source: String,
}

struct UnclassifiedDraft {
    name: String,
    picnum: i16,
    shareware: Shareware,
    source: String,
}

struct ThemeDraft {
    name: String,
    walls: Vec<SurfaceDraft>,
    floors: Vec<SurfaceDraft>,
    ceilings: Vec<SurfaceDraft>,
    door_note: String,
    shareware: Shareware,
    source: String,
}

struct SurfaceDraft {
    picnum: Option<i16>,
    note: String,
    weight: Option<u64>,
}

struct ResolvedActor {
    enemy: bool,
    strength: Option<i32>,
    source: String,
}

fn picnum_index(names: &NameTable) -> Result<BTreeMap<i16, String>, InitCatalogError> {
    let mut index: BTreeMap<i16, Vec<&str>> = BTreeMap::new();
    for (name, resolved) in names.iter() {
        index.entry(resolved.picnum.get()).or_default().push(name);
    }
    let mut unique = BTreeMap::new();
    for (picnum, owners) in index {
        if owners.len() != 1 {
            return Err(InitCatalogError::Message(format!(
                "picnum {picnum} is used by more than one name ({}); an actor that uses the number cannot be resolved",
                owners.join(", ")
            )));
        }
        unique.insert(picnum, owners[0].to_string());
    }
    Ok(unique)
}

/// A name that exists only because a CON actor tile used a `define` (or, as a
/// last resort, a bare decimal picnum) that has no names.h name. It is added
/// to names.resolved.toml and to the effective name table for classification.
struct ExtraName {
    picnum: PicNum,
    source: String,
    line: u32,
}

struct ActorResolution {
    actors: BTreeMap<String, ResolvedActor>,
    extra_names: BTreeMap<String, ExtraName>,
}

/// The unresolved tile token classification from pass 1. Keep the token's
/// category separate from its eventual name because CON-defined names are
/// registered before bare decimals, so a define always wins a shared picnum.
enum PendingTile {
    Named { name: String },
    Define { name: String, picnum: PicNum },
    Number { picnum: PicNum },
}

struct PendingActor {
    path: String,
    line: u32,
    kind: ActorKind,
    strength: Option<i32>,
    tile: PendingTile,
}

fn resolve_actors(
    actors: &[(String, ConActor)],
    names: &NameTable,
    defines: &BTreeMap<String, i32>,
    define_sources: &BTreeMap<String, DefineSource>,
    by_picnum: &BTreeMap<i16, String>,
    warnings: &mut Vec<String>,
) -> Result<ActorResolution, InitCatalogError> {
    let mut pending = Vec::with_capacity(actors.len());
    let mut problems = Vec::new();

    // Pass 1: classify every actor tile token and validate its range. A token
    // that is a names.h name wins even if CON also defines that identifier;
    // a differing CON value is a warning, never a silent switch. A names.h
    // name never fails because of a CON define.
    for (path, actor) in actors {
        let token = &actor.tile_token;
        if let Some(resolved) = names.get(token) {
            if let Some(value) = defines.get(token) {
                if i64::from(*value) != i64::from(resolved.picnum.get()) {
                    warnings.push(format!(
                        "{path}:{}: actor tile `{token}` is defined by names.h as picnum {} and by CON as {value}; using names.h",
                        actor.line,
                        resolved.picnum.get()
                    ));
                }
            }
            pending.push(PendingActor {
                path: path.clone(),
                line: actor.line,
                kind: actor.kind,
                strength: actor.strength,
                tile: PendingTile::Named {
                    name: token.clone(),
                },
            });
            continue;
        }
        if let Some(value) = defines.get(token) {
            let number = i64::from(*value);
            if let Some(picnum) = picnum_in_range(number) {
                pending.push(PendingActor {
                    path: path.clone(),
                    line: actor.line,
                    kind: actor.kind,
                    strength: actor.strength,
                    tile: PendingTile::Define {
                        name: token.clone(),
                        picnum,
                    },
                });
            } else {
                problems.push(CatalogProblem::new(
                    path,
                    Some(actor.line),
                    Some("name"),
                    format!(
                        "actor tile `{token}` resolves to {number}, which is outside 0..{MAX_TILES}"
                    ),
                ));
            }
            continue;
        }
        if let Some(number) = parse_i64(token) {
            if let Some(picnum) = picnum_in_range(number) {
                pending.push(PendingActor {
                    path: path.clone(),
                    line: actor.line,
                    kind: actor.kind,
                    strength: actor.strength,
                    tile: PendingTile::Number { picnum },
                });
            } else {
                problems.push(CatalogProblem::new(
                    path,
                    Some(actor.line),
                    Some("name"),
                    format!(
                        "actor tile `{token}` resolves to {number}, which is outside 0..{MAX_TILES}"
                    ),
                ));
            }
            continue;
        }
        problems.push(CatalogProblem::new(
            path,
            Some(actor.line),
            Some("name"),
            format!("actor tile `{token}` is not a names.h name, a decimal picnum, or a define"),
        ));
    }
    if !problems.is_empty() {
        return Err(CatalogError::from_problems(problems).into());
    }

    // Pass 2: register CON define names for picnums names.h does not name.
    // The first actor in --con/file order names the picnum; a later define
    // naming the same picnum warns and reuses that canonical name, mirroring
    // the existing "one name per picnum" rule without making it fatal.
    let mut con_owners: BTreeMap<i16, String> = BTreeMap::new();
    let mut extra_names = BTreeMap::new();
    for entry in &pending {
        let PendingTile::Define { name, picnum } = &entry.tile else {
            continue;
        };
        let key = picnum.get();
        if by_picnum.contains_key(&key) {
            // Names.h already owns this picnum; the actor will use that name.
            continue;
        }
        if let Some(existing) = con_owners.get(&key) {
            if existing != name {
                warnings.push(format!(
                    "{}:{}: actor tile `{name}` resolves to picnum {key}, which is already named `{existing}` by another CON define; using `{existing}`",
                    entry.path, entry.line
                ));
            }
            continue;
        }
        con_owners.insert(key, name.clone());
        let (source, line) = define_source(name, define_sources, &entry.path, entry.line);
        extra_names.insert(
            name.clone(),
            ExtraName {
                picnum: *picnum,
                source,
                line,
            },
        );
    }

    // Pass 3: choose the resolved name for every actor. Define names take
    // priority over bare decimals for a shared picnum because pass 2 already
    // registered every define. A bare decimal with no name at all uses its
    // normalized decimal spelling as the name (for example "5152"); that
    // string is recorded in names.resolved.toml like any other name, so the
    // draft no longer fails and remains resolvable. It is deterministic and
    // cannot collide with a names.h identifier, which cannot start with a
    // digit.
    let mut resolved_names = Vec::with_capacity(pending.len());
    for entry in &pending {
        let name = match &entry.tile {
            PendingTile::Named { name, .. } => name.clone(),
            PendingTile::Define { picnum, .. } => {
                let key = picnum.get();
                if let Some(owner) = by_picnum.get(&key) {
                    owner.clone()
                } else {
                    con_owners
                        .get(&key)
                        .cloned()
                        .expect("pass 2 registered every CON define picnum")
                }
            }
            PendingTile::Number { picnum } => {
                let key = picnum.get();
                if let Some(owner) = by_picnum.get(&key) {
                    owner.clone()
                } else if let Some(owner) = con_owners.get(&key) {
                    owner.clone()
                } else {
                    let name = key.to_string();
                    con_owners.insert(key, name.clone());
                    extra_names.insert(
                        name.clone(),
                        ExtraName {
                            picnum: *picnum,
                            source: format!("con:{}:{}", entry.path, entry.line),
                            line: entry.line,
                        },
                    );
                    name
                }
            }
        };
        resolved_names.push(name);
    }

    // Pass 4: build the actor map in input order. Duplicate names keep the
    // first block, as before.
    let mut resolved = BTreeMap::new();
    for (entry, name) in pending.iter().zip(resolved_names) {
        if resolved.contains_key(&name) {
            warnings.push(format!(
                "{}:{}: `{name}` already has an actor block; the first one is kept",
                entry.path, entry.line
            ));
            continue;
        }
        let enemy = entry.kind.is_enemy();
        let stayput = matches!(entry.kind, ActorKind::User { stayput: true, .. });
        resolved.insert(
            name,
            ResolvedActor {
                enemy,
                strength: entry.strength,
                source: format!(
                    "con:{}:{}{}",
                    entry.path,
                    entry.line,
                    if stayput { " (enemystayput)" } else { "" }
                ),
            },
        );
    }

    Ok(ActorResolution {
        actors: resolved,
        extra_names,
    })
}

/// Provenance for a CON-only tile name: the winning `define` line when it is
/// known, otherwise the actor line that referenced the define.
fn define_source(
    name: &str,
    define_sources: &BTreeMap<String, DefineSource>,
    fallback_path: &str,
    fallback_line: u32,
) -> (String, u32) {
    match define_sources.get(name) {
        Some(source) => (format!("con:{}:{}", source.path, source.line), source.line),
        None => (
            format!("con:{fallback_path}:{fallback_line}"),
            fallback_line,
        ),
    }
}

fn parse_i64(token: &str) -> Option<i64> {
    let digits = token.strip_prefix('-').unwrap_or(token);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    token.parse().ok()
}

fn classify(
    names: &NameTable,
    patterns: &[Pattern],
    enemies_from_con: &BTreeMap<String, ResolvedActor>,
    names_path: &str,
) -> Drafts {
    let mut drafts = Drafts {
        enemies: BTreeMap::new(),
        pickups: BTreeMap::new(),
        decor: BTreeMap::new(),
        unclassified: BTreeMap::new(),
    };
    for (name, resolved) in names.iter() {
        let picnum = resolved.picnum.get();
        let names_source = resolved
            .source
            .clone()
            .unwrap_or_else(|| format!("{names_path}:{}", resolved.line));
        if let Some(actor) = enemies_from_con.get(name) {
            if actor.enemy {
                let tier = tier_from_strength(actor.strength);
                drafts.enemies.insert(
                    name.to_string(),
                    EnemyDraft {
                        name: name.to_string(),
                        picnum,
                        tier,
                        min_difficulty: min_difficulty(tier),
                        weight: 1,
                        clearance: ENEMY_CLEARANCE,
                        max_per_map: (tier == 5).then_some(1),
                        shareware: Shareware::Unknown,
                        source: actor.source.clone(),
                    },
                );
                continue;
            }
        }
        if let Some(pattern) = patterns.iter().find(|pattern| pattern.matches(name)) {
            match &pattern.class {
                Class::Pickup { kind, key_color } => {
                    let (scarcity, unique, rooms) = pickup_defaults(*kind);
                    drafts.pickups.insert(
                        name.to_string(),
                        PickupDraft {
                            name: name.to_string(),
                            picnum,
                            kind: *kind,
                            weight: 1,
                            scarcity,
                            rooms,
                            key_color: *key_color,
                            unique,
                            shareware: Shareware::Unknown,
                            source: names_source,
                        },
                    );
                }
                Class::Decor {
                    group,
                    placement,
                    blocking,
                } => {
                    drafts.decor.insert(
                        name.to_string(),
                        DecorDraft {
                            name: name.to_string(),
                            picnum,
                            group: group.clone(),
                            placement: *placement,
                            weight: 1,
                            clearance: if *blocking {
                                DECOR_CLEARANCE_BLOCKING
                            } else {
                                DECOR_CLEARANCE_OPEN
                            },
                            blocking: *blocking,
                            tile_height: None,
                            shareware: Shareware::Unknown,
                            source: names_source,
                        },
                    );
                }
            }
            continue;
        }
        drafts.unclassified.insert(
            name.to_string(),
            UnclassifiedDraft {
                name: name.to_string(),
                picnum,
                shareware: Shareware::Unknown,
                source: names_source,
            },
        );
    }
    drafts
}

/// Strength is the actor's starting `extra` (the header slot `game.cpp` calls
/// strength). The buckets are generator policy: GAME.CON is not in this
/// checkout, so these are not copied from real actor health. Unknown strength
/// is tier 2, as SPEC.md section 14.6 asks.
fn tier_from_strength(strength: Option<i32>) -> u8 {
    match strength {
        None => 2,
        Some(value) if value <= 40 => 1,
        Some(value) if value <= 80 => 2,
        Some(value) if value <= 150 => 3,
        Some(value) if value <= 400 => 4,
        Some(_) => 5,
    }
}

/// A weak or unknown enemy may appear at difficulty 1. A tier 3+ enemy does
/// not, so a draft does not place a boss on the easiest skill. Policy, not
/// the engine skill filter (`lotag > ud.player_skill` in `game.cpp`).
fn min_difficulty(tier: u8) -> u8 {
    if tier <= 2 {
        1
    } else {
        tier
    }
}

fn pickup_defaults(kind: PickupKind) -> (bool, bool, &'static [&'static str]) {
    match kind {
        PickupKind::Ammo | PickupKind::Health | PickupKind::Armor => {
            (true, false, &["treasure", "monster_den"])
        }
        PickupKind::Weapon => (false, true, &["treasure"]),
        PickupKind::Key => (false, true, &["key_room"]),
        PickupKind::Powerup => (false, false, &["treasure", "secret"]),
    }
}

/// Apply `--art` heights to drafted decor entries. Unmatched decor entries
/// remain `tile_height = None` and will be warned about on load.
fn apply_art(
    art: &[ArtTileSource<'_>],
    drafts: &mut Drafts,
    warnings: &mut Vec<String>,
) -> Result<(), InitCatalogError> {
    if art.is_empty() {
        return Ok(());
    }
    let mut heights: BTreeMap<i16, u16> = BTreeMap::new();
    for source in art {
        for (picnum, height) in source.heights {
            heights.insert(*picnum, *height);
        }
    }
    for draft in drafts.decor.values_mut() {
        match heights.get(&draft.picnum) {
            Some(&height) => draft.tile_height = Some(u32::from(height)),
            None => warnings.push(format!(
                "decor `{}` (picnum {}) has no height in the supplied ART files; tile_height is omitted",
                draft.name, draft.picnum
            )),
        }
    }
    Ok(())
}

struct PicUse {
    total: u64,
    best_label: String,
    best_count: u64,
    shareware: bool,
}

fn apply_harvest(
    request: &InitCatalogRequest<'_>,
    drafts: &mut Drafts,
) -> Result<BTreeMap<String, ThemeDraft>, InitCatalogError> {
    let mut maps: Vec<&HarvestedMap<'_>> = request.harvest_maps.iter().collect();
    maps.sort_by(|left, right| {
        left.label
            .cmp(right.label)
            .then(left.shareware.cmp(&right.shareware))
    });
    let mut seen = BTreeSet::new();
    for map in &maps {
        check_label(map.label, "harvest map label")?;
        if !seen.insert(map.label) {
            return Err(InitCatalogError::Message(format!(
                "two harvested maps use the theme name `{}`; rename one so the themes stay unique",
                map.label
            )));
        }
    }

    let mut uses: BTreeMap<i16, PicUse> = BTreeMap::new();
    let mut themes = BTreeMap::new();
    for map in &maps {
        let surfaces = count_surfaces(map)?;
        let sprites = count_sprites(map)?;
        for (picnum, count) in sprites {
            let entry = uses.entry(picnum).or_insert_with(|| PicUse {
                total: 0,
                best_label: map.label.to_string(),
                best_count: 0,
                shareware: false,
            });
            entry.total = entry.total.saturating_add(count);
            if count > entry.best_count {
                entry.best_count = count;
                entry.best_label = map.label.to_string();
            }
            if map.shareware {
                entry.shareware = true;
            }
        }
        // Surface picnums are assets too. A shareware floor marks that picnum
        // even when no sprite uses it, so a later catalog entry with the same
        // number can be flagged. Theme tiles themselves have no per-tile
        // shareware field; the theme flag covers the set.
        for picnum in surfaces
            .walls
            .keys()
            .chain(surfaces.floors.keys())
            .chain(surfaces.ceilings.keys())
        {
            if map.shareware {
                uses.entry(*picnum)
                    .or_insert_with(|| PicUse {
                        total: 0,
                        best_label: map.label.to_string(),
                        best_count: 0,
                        shareware: false,
                    })
                    .shareware = true;
            }
        }
        themes.insert(map.label.to_string(), theme_from_map(map, &surfaces));
    }

    apply_uses(&mut drafts.enemies, &uses, |draft| {
        (
            &draft.picnum,
            &mut draft.weight,
            &mut draft.shareware,
            &mut draft.source,
        )
    });
    apply_uses(&mut drafts.pickups, &uses, |draft| {
        (
            &draft.picnum,
            &mut draft.weight,
            &mut draft.shareware,
            &mut draft.source,
        )
    });
    apply_uses(&mut drafts.decor, &uses, |draft| {
        (
            &draft.picnum,
            &mut draft.weight,
            &mut draft.shareware,
            &mut draft.source,
        )
    });
    // Unclassified rows have no weight. A seen picnum still gets the harvest
    // source and, when a shareware map contained it, shareware = true.
    apply_unclassified_uses(&mut drafts.unclassified, &uses);

    if !themes.contains_key(request.theme_name) {
        themes.insert(
            request.theme_name.to_string(),
            skeleton_theme(request.theme_name),
        );
    }
    Ok(themes)
}

fn apply_unclassified_uses(
    drafts: &mut BTreeMap<String, UnclassifiedDraft>,
    uses: &BTreeMap<i16, PicUse>,
) {
    for draft in drafts.values_mut() {
        if let Some(use_info) = uses.get(&draft.picnum) {
            if use_info.shareware {
                draft.shareware = Shareware::Yes;
            }
            if use_info.total > 0 {
                draft.source = format!("harvest:{}", use_info.best_label);
            }
        }
    }
}

fn apply_uses<T>(
    drafts: &mut BTreeMap<String, T>,
    uses: &BTreeMap<i16, PicUse>,
    fields: impl Fn(&mut T) -> (&i16, &mut u64, &mut Shareware, &mut String),
) {
    for draft in drafts.values_mut() {
        let (picnum, weight, shareware, source) = fields(draft);
        if let Some(use_info) = uses.get(picnum) {
            if use_info.total > 0 {
                *weight = use_info.total;
                *source = format!("harvest:{}", use_info.best_label);
            }
            if use_info.shareware {
                *shareware = Shareware::Yes;
            }
        }
    }
}

struct SurfaceCounts {
    walls: BTreeMap<i16, u64>,
    floors: BTreeMap<i16, u64>,
    ceilings: BTreeMap<i16, u64>,
}

fn count_surfaces(map: &HarvestedMap<'_>) -> Result<SurfaceCounts, InitCatalogError> {
    let mut counts = SurfaceCounts {
        walls: BTreeMap::new(),
        floors: BTreeMap::new(),
        ceilings: BTreeMap::new(),
    };
    for wall in &map.map.walls {
        add_surface(&mut counts.walls, wall.picnum, map.label, "wall")?;
        // overpicnum 0 is the editor's unused masked texture (docs/verify.md).
        // Counting it would mark tile 0 as used on every solid wall.
        if wall.overpicnum.get() != 0 {
            add_surface(
                &mut counts.walls,
                wall.overpicnum,
                map.label,
                "wall overpicnum",
            )?;
        }
    }
    for sector in &map.map.sectors {
        add_surface(&mut counts.floors, sector.floor_picnum, map.label, "floor")?;
        add_surface(
            &mut counts.ceilings,
            sector.ceiling_picnum,
            map.label,
            "ceiling",
        )?;
    }
    Ok(counts)
}

fn count_sprites(map: &HarvestedMap<'_>) -> Result<BTreeMap<i16, u64>, InitCatalogError> {
    let mut counts = BTreeMap::new();
    for sprite in &map.map.sprites {
        add_surface(&mut counts, sprite.picnum, map.label, "sprite")?;
    }
    Ok(counts)
}

fn add_surface(
    counts: &mut BTreeMap<i16, u64>,
    picnum: PicNum,
    label: &str,
    what: &str,
) -> Result<(), InitCatalogError> {
    let value = picnum.get();
    if picnum_in_range(i64::from(value)).is_none() {
        return Err(InitCatalogError::Message(format!(
            "harvest map `{label}` has {what} picnum {value}, which is outside 0..{MAX_TILES}"
        )));
    }
    *counts.entry(value).or_default() += 1;
    Ok(())
}

fn theme_from_map(map: &HarvestedMap<'_>, surfaces: &SurfaceCounts) -> ThemeDraft {
    ThemeDraft {
        name: map.label.to_string(),
        walls: surface_tiles(&surfaces.walls, "wall"),
        floors: surface_tiles(&surfaces.floors, "floor"),
        ceilings: surface_tiles(&surfaces.ceilings, "ceiling"),
        // Door lotags are milestone 8 and are not guessed from a wall picnum.
        door_note: "TODO door texture (harvest does not guess a door lotag)".to_string(),
        shareware: if map.shareware {
            Shareware::Yes
        } else {
            Shareware::Unknown
        },
        source: format!("harvest:{}", map.label),
    }
}

fn surface_tiles(counts: &BTreeMap<i16, u64>, kind: &str) -> Vec<SurfaceDraft> {
    if counts.is_empty() {
        return vec![SurfaceDraft {
            picnum: None,
            note: format!("TODO {kind} texture (the harvested map has no {kind} picnum)"),
            weight: None,
        }];
    }
    counts
        .iter()
        .map(|(picnum, weight)| SurfaceDraft {
            picnum: Some(*picnum),
            note: format!("harvested {kind} picnum {picnum}"),
            weight: Some(*weight),
        })
        .collect()
}

fn skeleton_theme(name: &str) -> ThemeDraft {
    let placeholder = |kind: &str| {
        SurfaceDraft {
        picnum: None,
        note: format!(
            "TODO {kind} texture (names.h does not name a {kind} set; fill this or pass --harvest-maps)"
        ),
        weight: None,
    }
    };
    ThemeDraft {
        name: name.to_string(),
        walls: vec![placeholder("wall")],
        floors: vec![placeholder("floor")],
        ceilings: vec![placeholder("ceiling")],
        door_note: "TODO door texture".to_string(),
        shareware: Shareware::Unknown,
        source: "init-catalog:skeleton".to_string(),
    }
}

fn file_header(request: &InitCatalogRequest<'_>) -> String {
    let con = quote_list(
        &request
            .con_files
            .iter()
            .map(|file| file.path.to_string())
            .collect::<Vec<_>>(),
    );
    let mut harvest = request
        .harvest_maps
        .iter()
        .map(|map| map.label.to_string())
        .collect::<Vec<_>>();
    harvest.sort();
    harvest.dedup();
    let mut shareware = request
        .harvest_maps
        .iter()
        .filter(|map| map.shareware)
        .map(|map| map.label.to_string())
        .collect::<Vec<_>>();
    shareware.sort();
    shareware.dedup();
    // `--art` inputs are only named when supplied, so no-art drafts keep the
    // milestone 6 header/goldens byte-identical.
    let art = if request.art.is_empty() {
        String::new()
    } else {
        let paths: Vec<String> = request
            .art
            .iter()
            .map(|source| source.path.to_string())
            .collect();
        format!("; art={}", quote_list(&paths))
    };
    format!(
        "\
# Draft catalog written by duke3d-mapgen init-catalog.
# tool-version: {version}
# inputs: names.h={names}; con={con}; patterns={patterns}; harvest={harvest}; shareware={shareware}; theme={theme}{art}
# provenance: names.h #define lines; CON actor/useractor (gamedef.cpp); name-pattern table. Date-free: no clock and no entropy.
# Drafted entries are reviewed = false. shareware is \"unknown\" unless a shareware map contained the picnum.
# Do not use picnum = 0 as a TODO. Placeholder textures omit picnum and set placeholder = true.
# generate applies the strict catalog rules and refuses placeholders until they are filled.
",
        version = request.tool_version,
        names = toml_string(request.names_h.path),
        con = con,
        patterns = toml_string(request.patterns.path),
        harvest = quote_list(&harvest),
        shareware = quote_list(&shareware),
        theme = toml_string(request.theme_name),
        art = art,
    )
}

fn quote_list(items: &[String]) -> String {
    if items.is_empty() {
        "(none)".to_string()
    } else {
        items
            .iter()
            .map(|item| toml_string(item))
            .collect::<Vec<_>>()
            .join(",")
    }
}

fn emit_themes(header: &str, file: &str, themes: &BTreeMap<String, ThemeDraft>) -> String {
    let body = themes.values().map(emit_theme).collect::<Vec<_>>();
    emit_named_blocks(header, file, body)
}

fn emit_named(header: &str, file: &str, blocks: impl Iterator<Item = String>) -> String {
    emit_named_blocks(header, file, blocks.collect())
}

/// Shared provenance, plus a `file:` line so each output names itself.
/// The shared header's first line is kept; the file name is the second line.
fn emit_named_blocks(header: &str, file: &str, blocks: Vec<String>) -> String {
    let mut text = String::new();
    let mut lines = header.lines();
    if let Some(first) = lines.next() {
        text.push_str(first);
        text.push('\n');
    }
    text.push_str("# file: ");
    text.push_str(file);
    text.push('\n');
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    if !blocks.is_empty() {
        text.push('\n');
        for (index, block) in blocks.iter().enumerate() {
            if index > 0 {
                text.push('\n');
            }
            text.push_str(block);
            if !block.ends_with('\n') {
                text.push('\n');
            }
        }
    }
    text
}

fn emit_theme(theme: &ThemeDraft) -> String {
    let mut out = String::from("[[theme]]\n");
    push_string(&mut out, "name", &theme.name);
    push_tiles(&mut out, "wall_tiles", &theme.walls);
    push_tiles(&mut out, "floor_tiles", &theme.floors);
    push_tiles(&mut out, "ceiling_tiles", &theme.ceilings);
    out.push_str("door_tile = ");
    out.push_str(&emit_surface(&SurfaceDraft {
        picnum: None,
        note: theme.door_note.clone(),
        weight: None,
    }));
    out.push('\n');
    out.push_str(&format!(
        "shade_range = [{}, {}]\n",
        SKELETON_SHADE.0, SKELETON_SHADE.1
    ));
    out.push_str("decor_groups = [\"fixture\"]\n");
    push_shareware(&mut out, theme.shareware);
    out.push_str("reviewed = false\n");
    push_string(&mut out, "source", &theme.source);
    out
}

fn push_tiles(out: &mut String, key: &str, tiles: &[SurfaceDraft]) {
    out.push_str(key);
    out.push_str(" = [\n");
    for tile in tiles {
        out.push_str("    ");
        out.push_str(&emit_surface(tile));
        out.push_str(",\n");
    }
    out.push_str("]\n");
}

fn emit_surface(tile: &SurfaceDraft) -> String {
    let mut parts = Vec::new();
    match tile.picnum {
        Some(picnum) => parts.push(format!("picnum = {picnum}")),
        None => parts.push("placeholder = true".to_string()),
    }
    parts.push(format!("note = {}", toml_string(&tile.note)));
    if let Some(weight) = tile.weight {
        parts.push(format!("weight = {weight}"));
    }
    format!("{{ {} }}", parts.join(", "))
}

fn emit_enemy(enemy: &EnemyDraft) -> String {
    let mut out = String::from("[[enemy]]\n");
    push_string(&mut out, "name", &enemy.name);
    push_raw(&mut out, "tier", &enemy.tier.to_string());
    push_raw(
        &mut out,
        "min_difficulty",
        &enemy.min_difficulty.to_string(),
    );
    push_raw(&mut out, "weight", &enemy.weight.to_string());
    push_raw(&mut out, "clearance", &enemy.clearance.to_string());
    push_raw(&mut out, "room_types", &string_list(ENEMY_ROOMS));
    if let Some(max) = enemy.max_per_map {
        push_raw(&mut out, "max_per_map", &max.to_string());
    }
    push_shareware(&mut out, enemy.shareware);
    out.push_str("reviewed = false\n");
    push_string(&mut out, "source", &enemy.source);
    out
}

fn emit_pickup(pickup: &PickupDraft) -> String {
    let mut out = String::from("[[pickup]]\n");
    push_string(&mut out, "name", &pickup.name);
    push_string(&mut out, "kind", pickup.kind.as_str());
    push_raw(&mut out, "weight", &pickup.weight.to_string());
    push_raw(
        &mut out,
        "scarcity_with_difficulty",
        if pickup.scarcity { "true" } else { "false" },
    );
    push_raw(&mut out, "room_types", &string_list(pickup.rooms));
    if let Some(color) = pickup.key_color {
        push_string(&mut out, "key_color", color.as_str());
    }
    push_raw(
        &mut out,
        "unique_per_map",
        if pickup.unique { "true" } else { "false" },
    );
    push_shareware(&mut out, pickup.shareware);
    out.push_str("reviewed = false\n");
    push_string(&mut out, "source", &pickup.source);
    out
}

fn emit_decor(decor: &DecorDraft) -> String {
    let mut out = String::from("[[decor]]\n");
    push_string(&mut out, "name", &decor.name);
    push_string(&mut out, "group", &decor.group);
    push_string(&mut out, "placement", decor.placement.as_str());
    push_raw(&mut out, "weight", &decor.weight.to_string());
    push_raw(&mut out, "clearance", &decor.clearance.to_string());
    push_raw(
        &mut out,
        "blocking",
        if decor.blocking { "true" } else { "false" },
    );
    if let Some(tile_height) = decor.tile_height {
        push_raw(&mut out, "tile_height", &tile_height.to_string());
    }
    push_shareware(&mut out, decor.shareware);
    out.push_str("reviewed = false\n");
    push_string(&mut out, "source", &decor.source);
    out
}

fn emit_unclassified(row: &UnclassifiedDraft) -> String {
    let mut out = String::from("[[unclassified]]\n");
    push_string(&mut out, "name", &row.name);
    push_raw(&mut out, "picnum", &row.picnum.to_string());
    push_string(&mut out, "source", &row.source);
    push_shareware(&mut out, row.shareware);
    out.push_str("reviewed = false\n");
    out
}

fn emit_resolved(header: &str, rows: &BTreeMap<String, (i16, Option<String>)>) -> String {
    let blocks = rows
        .iter()
        .map(|(name, (picnum, source))| {
            let mut out = String::from("[[name]]\n");
            push_string(&mut out, "name", name);
            push_raw(&mut out, "picnum", &picnum.to_string());
            if let Some(source) = source {
                push_string(&mut out, "source", source);
            }
            out
        })
        .collect();
    emit_named_blocks(header, RESOLVED_NAMES_FILE, blocks)
}

fn resolved_rows(
    names: &NameTable,
    extra: Option<&NameTable>,
) -> BTreeMap<String, (i16, Option<String>)> {
    let mut rows = BTreeMap::new();
    if let Some(extra) = extra {
        for (name, resolved) in extra.iter() {
            rows.insert(
                name.to_string(),
                (resolved.picnum.get(), resolved.source.clone()),
            );
        }
    }
    // The names.h of this run wins on a conflict. It is the file the user passed.
    for (name, resolved) in names.iter() {
        rows.insert(
            name.to_string(),
            (resolved.picnum.get(), resolved.source.clone()),
        );
    }
    rows
}

fn push_string(out: &mut String, key: &str, value: &str) {
    out.push_str(key);
    out.push_str(" = ");
    out.push_str(&toml_string(value));
    out.push('\n');
}

fn push_raw(out: &mut String, key: &str, value: &str) {
    out.push_str(key);
    out.push_str(" = ");
    out.push_str(value);
    out.push('\n');
}

fn push_shareware(out: &mut String, value: Shareware) {
    let rendered = match value {
        Shareware::Yes => "true",
        Shareware::No => "false",
        Shareware::Unknown => "\"unknown\"",
    };
    push_raw(out, "shareware", rendered);
}

fn string_list(items: &[&str]) -> String {
    let inner = items
        .iter()
        .map(|item| toml_string(item))
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{inner}]")
}

fn toml_string(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04X}", u32::from(ch))),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn count_tables(text: &str, table: &str) -> usize {
    let header = format!("[[{table}]]");
    text.lines().filter(|line| line.trim() == header).count()
}

fn check_label(label: &str, what: &str) -> Result<(), InitCatalogError> {
    if label.is_empty() || label.chars().any(char::is_control) {
        return Err(InitCatalogError::Message(format!(
            "{what} `{label}` is empty or contains a control character"
        )));
    }
    Ok(())
}

fn merge_existing(
    existing: &ExistingCatalog<'_>,
    drafts: &Drafts,
    themes: &BTreeMap<String, ThemeDraft>,
    names: &NameTable,
    header: &str,
    fresh: FreshFiles,
) -> Result<(FreshFiles, usize, usize), InitCatalogError> {
    let enemy_rows = read_rows(existing.enemies.as_ref(), "enemy")?;
    let pickup_rows = read_rows(existing.pickups.as_ref(), "pickup")?;
    let decor_rows = read_rows(existing.decor.as_ref(), "decor")?;
    let unclassified_rows = read_rows(existing.unclassified.as_ref(), "unclassified")?;
    let theme_rows = read_rows(existing.themes.as_ref(), "theme")?;

    let mut taken = BTreeSet::new();
    for rows in [&enemy_rows, &pickup_rows, &decor_rows, &unclassified_rows] {
        for (name, _) in rows {
            if !taken.insert(name.clone()) {
                return Err(InitCatalogError::Message(format!(
                    "existing catalog has `{name}` in more than one file; --merge will not guess which to keep"
                )));
            }
        }
    }
    let mut theme_names = BTreeSet::new();
    for (name, _) in &theme_rows {
        if !theme_names.insert(name.clone()) {
            return Err(InitCatalogError::Message(format!(
                "existing themes.toml has theme `{name}` more than once"
            )));
        }
    }

    let kept_reviewed = [
        &enemy_rows,
        &pickup_rows,
        &decor_rows,
        &unclassified_rows,
        &theme_rows,
    ]
    .into_iter()
    .flatten()
    .filter(|(_, reviewed)| *reviewed)
    .count();

    let mut appended = 0;
    let enemies = merge_file(
        existing.enemies.as_ref(),
        &fresh.enemies,
        drafts
            .enemies
            .iter()
            .filter(|(name, _)| !taken.contains(name.as_str()))
            .map(|(_, draft)| emit_enemy(draft)),
        &mut appended,
    );
    let pickups = merge_file(
        existing.pickups.as_ref(),
        &fresh.pickups,
        drafts
            .pickups
            .iter()
            .filter(|(name, _)| !taken.contains(name.as_str()))
            .map(|(_, draft)| emit_pickup(draft)),
        &mut appended,
    );
    let decor = merge_file(
        existing.decor.as_ref(),
        &fresh.decor,
        drafts
            .decor
            .iter()
            .filter(|(name, _)| !taken.contains(name.as_str()))
            .map(|(_, draft)| emit_decor(draft)),
        &mut appended,
    );
    let unclassified = merge_file(
        existing.unclassified.as_ref(),
        &fresh.unclassified,
        drafts
            .unclassified
            .iter()
            .filter(|(name, _)| !taken.contains(name.as_str()))
            .map(|(_, draft)| emit_unclassified(draft)),
        &mut appended,
    );
    let themes_text = merge_file(
        existing.themes.as_ref(),
        &fresh.themes,
        themes
            .iter()
            .filter(|(name, _)| !theme_names.contains(name.as_str()))
            .map(|(_, theme)| emit_theme(theme)),
        &mut appended,
    );

    let old_names = match &existing.names_resolved {
        Some(text) => Some(names::parse_names_resolved(text)?),
        None => None,
    };
    let rows = resolved_rows(names, old_names.as_ref());
    let names_resolved = emit_resolved(header, &rows);

    Ok((
        FreshFiles {
            themes: themes_text,
            enemies,
            pickups,
            decor,
            unclassified,
            names_resolved,
        },
        appended,
        kept_reviewed,
    ))
}

fn merge_file(
    existing: Option<&CatalogText<'_>>,
    fresh: &str,
    new_blocks: impl Iterator<Item = String>,
    appended: &mut usize,
) -> String {
    let Some(existing) = existing else {
        return fresh.to_string();
    };
    let blocks: Vec<String> = new_blocks.collect();
    *appended += blocks.len();
    if blocks.is_empty() {
        return existing.text.to_string();
    }
    let mut out = existing.text.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
    for block in blocks {
        out.push_str(&block);
        if !block.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

fn read_rows(
    file: Option<&CatalogText<'_>>,
    table: &str,
) -> Result<Vec<(String, bool)>, InitCatalogError> {
    let Some(file) = file else {
        return Ok(Vec::new());
    };
    let value: toml::Value = toml::from_str(file.text).map_err(|err| {
        InitCatalogError::Message(format!(
            "{}:{}: could not read existing catalog for --merge: {err}",
            file.path,
            err.span().map(|span| span.start).unwrap_or(0)
        ))
    })?;
    let Some(entries) = value.get(table) else {
        return Ok(Vec::new());
    };
    let Some(entries) = entries.as_array() else {
        return Err(InitCatalogError::Message(format!(
            "{}: `{table}` is not an array of tables",
            file.path
        )));
    };
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in entries {
        let Some(name) = entry.get("name").and_then(toml::Value::as_str) else {
            return Err(InitCatalogError::Message(format!(
                "{}: a `{table}` entry is missing `name`; --merge will not rewrite it",
                file.path
            )));
        };
        if name.is_empty() {
            return Err(InitCatalogError::Message(format!(
                "{}: a `{table}` entry has an empty name",
                file.path
            )));
        }
        if !seen.insert(name.to_string()) {
            return Err(InitCatalogError::Message(format!(
                "{}: `{name}` appears twice in `{table}`",
                file.path
            )));
        }
        let reviewed = entry
            .get("reviewed")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false);
        rows.push((name.to_string(), reviewed));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{
        load, CatalogFiles, CatalogMode, LoadOptions, NameTableSource, OptionalFile,
    };
    use crate::units::{BuildXy, PicNum};

    const NAMES: &str = "\
#define LIZTROOP 1680
#define SHOTGUNAMMO 49
#define ACCESSCARD 60
#define TREE1 908
#define MYSTERY 12
#define AMMOBOX 31
#define ENEMYAMMO 77
";

    const CON: &str = "\
useractor enemy LIZTROOP 30
enda
actor SHOTGUNAMMO 1
enda
useractor enemy ENEMYAMMO 200
enda
useractor notenemy MYSTERY 10
enda
";

    const PATTERNS: &str = r#"
[[pattern]]
match = "contains"
text = "AMMO"
category = "pickup"
kind = "ammo"
exclude = ["AMMOBOX"]

[[pattern]]
match = "exact"
text = "ACCESSCARD"
category = "pickup"
kind = "key"
key_color = "blue"

[[pattern]]
match = "exact"
text = "TREE1"
category = "decor"
group = "fixture"
placement = "scatter"
blocking = true
"#;

    fn sample() -> DraftCatalog {
        init_catalog(&InitCatalogRequest {
            names_h: CatalogText {
                path: "names.h",
                text: NAMES,
            },
            con_files: &[CatalogText {
                path: "actors.con",
                text: CON,
            }],
            patterns: CatalogText {
                path: "patterns.toml",
                text: PATTERNS,
            },
            harvest_maps: &[],
            art: &[],
            theme_name: "default",
            tool_version: "0.1.0",
            existing: None,
        })
        .unwrap_or_else(|err| panic!("{err}"))
    }

    #[test]
    fn drafted_entries_follow_con_then_patterns_and_never_guess() {
        let draft = sample();
        assert!(draft.enemies.contains("name = \"LIZTROOP\""));
        assert!(draft.enemies.contains("tier = 1"));
        assert!(draft.enemies.contains("source = \"con:actors.con:1\""));
        assert!(draft.enemies.contains("name = \"ENEMYAMMO\""));
        assert!(draft.enemies.contains("tier = 4"));
        assert!(
            !draft.pickups.contains("ENEMYAMMO"),
            "a CON enemy must not also be filed as a pickup"
        );
        assert!(draft.pickups.contains("name = \"SHOTGUNAMMO\""));
        assert!(draft.pickups.contains("kind = \"ammo\""));
        assert!(
            !draft.enemies.contains("SHOTGUNAMMO"),
            "classic actor is not an enemy signal"
        );
        assert!(draft.pickups.contains("name = \"ACCESSCARD\""));
        assert!(draft.pickups.contains("key_color = \"blue\""));
        assert!(draft.decor.contains("name = \"TREE1\""));
        assert!(draft.decor.contains("blocking = true"));
        assert!(draft.unclassified.contains("name = \"MYSTERY\""));
        assert!(draft.unclassified.contains("name = \"AMMOBOX\""));
        assert!(draft.enemies.contains("reviewed = false"));
        assert!(draft.enemies.contains("shareware = \"unknown\""));
        // The header mentions picnum 0 to forbid it as a sentinel. The tiles
        // themselves omit picnum and set placeholder = true.
        assert!(!draft.themes.contains("{ picnum = 0"));
        assert!(draft.themes.contains("placeholder = true"));
        assert!(draft.themes.contains("source = \"init-catalog:skeleton\""));
        assert_eq!(draft.summary.enemies, 2);
        assert_eq!(draft.summary.pickups, 2);
        assert_eq!(draft.summary.decor, 1);
        assert_eq!(draft.summary.unclassified, 2);
        assert_eq!(draft.summary.placeholders, 4);
    }

    #[test]
    fn the_same_inputs_are_byte_identical() {
        let first = sample();
        let second = sample();
        assert_eq!(first.files(), second.files());
    }

    #[test]
    fn golden_files_match() {
        let draft = sample();
        let expected = [
            (
                "themes.toml",
                include_str!("../../../../tests/golden/init_catalog/themes.toml"),
            ),
            (
                "enemies.toml",
                include_str!("../../../../tests/golden/init_catalog/enemies.toml"),
            ),
            (
                "pickups.toml",
                include_str!("../../../../tests/golden/init_catalog/pickups.toml"),
            ),
            (
                "decor.toml",
                include_str!("../../../../tests/golden/init_catalog/decor.toml"),
            ),
            (
                "unclassified.toml",
                include_str!("../../../../tests/golden/init_catalog/unclassified.toml"),
            ),
            (
                "names.resolved.toml",
                include_str!("../../../../tests/golden/init_catalog/names.resolved.toml"),
            ),
        ];
        for (name, body) in draft.files() {
            let expected = expected
                .iter()
                .find(|(file, _)| *file == name)
                .unwrap_or_else(|| panic!("no golden for {name}"))
                .1;
            assert_eq!(body, expected, "{name}");
        }
    }

    #[test]
    fn merge_keeps_reviewed_text_and_appends_new_names() {
        let existing_enemies = "\
# hand written\n\
[[enemy]]\n\
name = \"LIZTROOP\"\n\
tier = 9\n\
min_difficulty = 1\n\
weight = 3\n\
clearance = 10\n\
room_types = [\"monster_den\"]\n\
shareware = \"unknown\"\n\
reviewed = true\n\
source = \"hand\"\n\
";
        let draft = init_catalog(&InitCatalogRequest {
            names_h: CatalogText {
                path: "names.h",
                text: NAMES,
            },
            con_files: &[CatalogText {
                path: "actors.con",
                text: CON,
            }],
            patterns: CatalogText {
                path: "patterns.toml",
                text: PATTERNS,
            },
            harvest_maps: &[],
            art: &[],
            theme_name: "default",
            tool_version: "0.1.0",
            existing: Some(ExistingCatalog {
                themes: None,
                enemies: Some(CatalogText {
                    path: "enemies.toml",
                    text: existing_enemies,
                }),
                pickups: None,
                decor: None,
                unclassified: None,
                names_resolved: None,
            }),
        })
        .unwrap_or_else(|err| panic!("{err}"));
        assert!(
            draft.enemies.starts_with(existing_enemies),
            "reviewed text was rewritten:\n{}",
            draft.enemies
        );
        assert!(draft.enemies.contains("tier = 9"));
        assert!(draft.enemies.contains("name = \"ENEMYAMMO\""));
        assert!(!draft.enemies.contains("name = \"LIZTROOP\"\ntier = 1"));
        assert_eq!(draft.summary.kept_reviewed, 1);
        assert!(draft.summary.appended >= 1);
        assert!(draft.summary.merged);
    }

    #[test]
    fn draft_loads_and_strict_refuses_placeholders() {
        let draft = sample();
        let files = CatalogFiles {
            themes: OptionalFile::present("themes.toml", &draft.themes),
            enemies: OptionalFile::present("enemies.toml", &draft.enemies),
            pickups: OptionalFile::present("pickups.toml", &draft.pickups),
            decor: OptionalFile::present("decor.toml", &draft.decor),
            rooms: OptionalFile::absent("rooms.toml"),
            names: NameTableSource::NamesH(CatalogText {
                path: "names.h",
                text: NAMES,
            }),
        };
        let loaded = load(&files, &LoadOptions::draft()).unwrap_or_else(|err| panic!("{err}"));
        assert!(
            loaded
                .warnings
                .iter()
                .any(|warning| warning.to_string().contains("placeholder")),
            "draft mode should warn about placeholders: {:?}",
            loaded.warnings
        );
        let strict = load(
            &files,
            &LoadOptions {
                mode: CatalogMode::Strict,
                ..LoadOptions::strict()
            },
        );
        let err = strict.expect_err("strict generate must refuse placeholders");
        assert!(err.to_string().contains("placeholder"), "{err}");
    }

    #[test]
    fn harvest_sets_theme_weights_and_shareware_only_when_seen() {
        let mut map = crate::single_room().expect("fixture room");
        let enemy_pic = PicNum::new(1680);
        map.sprites[0].picnum = enemy_pic;
        let mut extra = map.sprites[0];
        extra.x = BuildXy::new(extra.x.get().saturating_add(64));
        map.sprites.push(extra);
        let bytes = map.write_bytes().expect("write");
        let room = Map::read_bytes(&bytes).expect("read back");
        let wall_pic = room.walls[0].picnum.get();
        assert_eq!(room.walls.len(), 4);

        let mut share = room.clone();
        share.sprites.clear();
        let mut ammo = room.sprites[0];
        ammo.picnum = PicNum::new(49);
        share.sprites.push(ammo);
        share.sprites.push(ammo);

        let harvested = [
            HarvestedMap {
                label: "room",
                map: &room,
                shareware: false,
            },
            HarvestedMap {
                label: "share",
                map: &share,
                shareware: true,
            },
        ];
        // Reverse the slice in a second call to prove sort, not input order.
        let reversed = [
            HarvestedMap {
                label: "share",
                map: &share,
                shareware: true,
            },
            HarvestedMap {
                label: "room",
                map: &room,
                shareware: false,
            },
        ];
        let first = harvest_draft(&harvested);
        let second = harvest_draft(&reversed);
        assert_eq!(first.themes, second.themes);
        assert_eq!(first.enemies, second.enemies);
        assert_eq!(first.pickups, second.pickups);

        assert!(first.themes.contains("name = \"room\""));
        assert!(first.themes.contains(&format!("picnum = {wall_pic}")));
        assert!(first.themes.contains("weight = 4"));
        assert!(first.themes.contains("source = \"harvest:room\""));
        assert!(first.themes.contains("placeholder = true"));
        assert!(first.enemies.contains("weight = 2"));
        assert!(first.enemies.contains("source = \"harvest:room\""));
        assert!(first.enemies.contains("shareware = \"unknown\""));
        assert!(first.pickups.contains("name = \"SHOTGUNAMMO\""));
        assert!(first.pickups.contains("weight = 2"));
        assert!(first.pickups.contains("shareware = true"));
        assert!(first.themes.contains("name = \"share\""));
        assert!(first.themes.contains("shareware = true"));
    }

    fn harvest_draft(maps: &[HarvestedMap<'_>]) -> DraftCatalog {
        init_catalog(&InitCatalogRequest {
            names_h: CatalogText {
                path: "names.h",
                text: NAMES,
            },
            con_files: &[CatalogText {
                path: "actors.con",
                text: CON,
            }],
            patterns: CatalogText {
                path: "patterns.toml",
                text: PATTERNS,
            },
            harvest_maps: maps,
            art: &[],
            theme_name: "default",
            tool_version: "0.1.0",
            existing: None,
        })
        .unwrap_or_else(|err| panic!("{err}"))
    }

    #[test]
    fn shipped_patterns_skip_the_verified_false_positives() {
        let patterns = patterns::parse_patterns(&CatalogText {
            path: "data/name-patterns.toml",
            text: include_str!("../../../../data/name-patterns.toml"),
        })
        .unwrap_or_else(|err| panic!("{err}"));
        let class_of = |name: &str| {
            patterns
                .iter()
                .find(|pattern| pattern.matches(name))
                .map(|pattern| match &pattern.class {
                    Class::Pickup { kind, .. } => format!("pickup:{kind}"),
                    Class::Decor { .. } => "decor".to_string(),
                })
        };
        assert_eq!(class_of("SHOTGUNAMMO").as_deref(), Some("pickup:ammo"));
        assert_eq!(class_of("AMMOBOX"), None);
        assert_eq!(class_of("ACCESSCARD").as_deref(), Some("pickup:key"));
        assert_eq!(class_of("ACCESSSWITCH"), None);
        assert_eq!(class_of("COLA").as_deref(), Some("pickup:health"));
        assert_eq!(class_of("COLAMACHINE"), None);
        assert_eq!(class_of("JETPACK").as_deref(), Some("pickup:powerup"));
        assert_eq!(class_of("LIZTROOPJETPACK"), None);
        assert_eq!(class_of("TREE1").as_deref(), Some("decor"));
        assert_eq!(class_of("HEALTHBOX"), None);
        assert_eq!(class_of("SHIELD").as_deref(), Some("pickup:armor"));
    }

    fn draft_with_con(files: &[CatalogText<'_>]) -> DraftCatalog {
        init_catalog(&InitCatalogRequest {
            names_h: CatalogText {
                path: "names.h",
                text: NAMES,
            },
            con_files: files,
            patterns: CatalogText {
                path: "patterns.toml",
                text: PATTERNS,
            },
            harvest_maps: &[],
            art: &[],
            theme_name: "default",
            tool_version: "0.1.0",
            existing: None,
        })
        .unwrap_or_else(|err| panic!("{err}"))
    }

    #[test]
    fn actor_strengths_using_another_files_defines_set_the_right_tier_in_both_orders() {
        // GAME.CON refers to strength defines that live in USER.CON, as the
        // stock files do. The result must not depend on --con order.
        let game = CatalogText {
            path: "GAME.CON",
            text: "\
useractor enemy LIZTROOP TROOPSTRENGTH
enda
useractor enemy ENEMYAMMO
strength PIGCOPSTRENGTH
enda
",
        };
        let user = CatalogText {
            path: "USER.CON",
            text: "\
define TROOPSTRENGTH 30
define PIGCOPSTRENGTH 100
",
        };
        for files in [[game, user], [user, game]] {
            let draft = draft_with_con(&files);
            assert!(
                draft.enemies.contains("name = \"LIZTROOP\"\ntier = 1"),
                "{}",
                draft.enemies
            );
            assert!(
                draft.enemies.contains("name = \"ENEMYAMMO\"\ntier = 3"),
                "{}",
                draft.enemies
            );
            assert!(
                !draft
                    .warnings
                    .iter()
                    .any(|w| w.contains("tier stays at the default")),
                "cross-file strengths must not fall back to the default tier: {:?}",
                draft.warnings
            );
        }
    }

    #[test]
    fn duplicate_define_across_files_keeps_the_first_in_con_order_and_warns() {
        let first = CatalogText {
            path: "DEFS.CON",
            text: "define TROOPSTRENGTH 30\n",
        };
        let second = CatalogText {
            path: "USER.CON",
            text: "define TROOPSTRENGTH 100\n",
        };
        let game = CatalogText {
            path: "GAME.CON",
            text: "useractor enemy LIZTROOP TROOPSTRENGTH\nenda\n",
        };
        let draft = draft_with_con(&[game, first, second]);
        assert!(
            draft.enemies.contains("name = \"LIZTROOP\"\ntier = 1"),
            "{}",
            draft.enemies
        );
        assert!(
            draft.warnings.iter().any(|warning| {
                warning.contains("USER.CON:1: ignored redefinition")
                    && warning.contains("`TROOPSTRENGTH` to 100 (kept 30)")
            }),
            "{:?}",
            draft.warnings
        );
    }

    #[test]
    fn actor_tile_named_only_by_a_con_define_uses_the_define_name_and_records_the_picnum() {
        let draft = draft_with_con(&[
            CatalogText {
                path: "DEFS.CON",
                text: "define ONFIRE 5152\ndefine FIREENEMY 5153\n",
            },
            CatalogText {
                path: "FLAMETHROWER.CON",
                text: "actor ONFIRE 1\nenda\nuseractor enemy FIREENEMY 30\nenda\n",
            },
        ]);
        assert!(
            draft
                .unclassified
                .contains("name = \"ONFIRE\"\npicnum = 5152"),
            "{}",
            draft.unclassified
        );
        assert!(
            draft.unclassified.contains("source = \"con:DEFS.CON:1\""),
            "{}",
            draft.unclassified
        );
        assert!(
            draft.enemies.contains("name = \"FIREENEMY\"\ntier = 1"),
            "{}",
            draft.enemies
        );
        assert!(
            draft
                .names_resolved
                .contains("name = \"ONFIRE\"\npicnum = 5152\nsource = \"con:DEFS.CON:1\""),
            "{}",
            draft.names_resolved
        );
        assert!(
            draft
                .names_resolved
                .contains("name = \"FIREENEMY\"\npicnum = 5153\nsource = \"con:DEFS.CON:2\""),
            "{}",
            draft.names_resolved
        );

        // The drafted catalog resolves CON-defined names through the cached
        // names.resolved.toml without needing --names-h.
        let files = CatalogFiles {
            themes: OptionalFile::present("themes.toml", &draft.themes),
            enemies: OptionalFile::present("enemies.toml", &draft.enemies),
            pickups: OptionalFile::present("pickups.toml", &draft.pickups),
            decor: OptionalFile::present("decor.toml", &draft.decor),
            rooms: OptionalFile::absent("rooms.toml"),
            names: NameTableSource::Resolved(CatalogText {
                path: "names.resolved.toml",
                text: &draft.names_resolved,
            }),
        };
        let loaded = load(&files, &LoadOptions::draft()).unwrap_or_else(|err| panic!("{err}"));
        let enemy = loaded
            .enemies
            .iter()
            .find(|enemy| enemy.name == "FIREENEMY")
            .expect("CON-defined enemy survives catalog load");
        assert_eq!(enemy.picnum.get(), 5153);
    }

    #[test]
    fn bare_decimal_actor_tile_without_a_names_h_name_uses_the_decimal_as_its_name() {
        let draft = draft_with_con(&[CatalogText {
            path: "actors.con",
            text: "actor 5152 1\nenda\nuseractor enemy 5153 30\nenda\n",
        }]);
        assert!(
            draft
                .unclassified
                .contains("name = \"5152\"\npicnum = 5152"),
            "{}",
            draft.unclassified
        );
        assert!(
            draft.enemies.contains("name = \"5153\"\ntier = 1"),
            "{}",
            draft.enemies
        );
        assert!(
            draft
                .names_resolved
                .contains("name = \"5152\"\npicnum = 5152\nsource = \"con:actors.con:1\""),
            "{}",
            draft.names_resolved
        );
        assert!(
            draft
                .names_resolved
                .contains("name = \"5153\"\npicnum = 5153\nsource = \"con:actors.con:3\""),
            "{}",
            draft.names_resolved
        );
    }

    #[test]
    fn a_bare_decimal_with_a_names_h_picnum_uses_the_names_h_name() {
        let draft = draft_with_con(&[CatalogText {
            path: "actors.con",
            text: "actor 1680 1\nenda\n",
        }]);
        assert!(
            draft
                .unclassified
                .contains("name = \"LIZTROOP\"\npicnum = 1680"),
            "{}",
            draft.unclassified
        );
        assert!(
            !draft.names_resolved.contains("name = \"1680\""),
            "{}",
            draft.names_resolved
        );
    }

    #[test]
    fn con_define_colliding_with_a_names_h_name_warns_and_names_h_wins() {
        let draft = draft_with_con(&[
            CatalogText {
                path: "DEFS.CON",
                text: "define LIZTROOP 99\n",
            },
            CatalogText {
                path: "GAME.CON",
                text: "useractor enemy LIZTROOP 30\nenda\n",
            },
        ]);
        assert!(
            draft.warnings.iter().any(|warning| {
                warning.contains("actor tile `LIZTROOP`")
                    && warning.contains("names.h as picnum 1680")
                    && warning.contains("CON as 99")
            }),
            "{:?}",
            draft.warnings
        );
        assert!(
            draft
                .names_resolved
                .contains("name = \"LIZTROOP\"\npicnum = 1680"),
            "{}",
            draft.names_resolved
        );
        assert!(
            !draft.names_resolved.contains("picnum = 99"),
            "{}",
            draft.names_resolved
        );
    }

    #[test]
    fn two_con_defines_for_the_same_picnum_warn_and_keep_the_first_name() {
        let draft = draft_with_con(&[
            CatalogText {
                path: "DEFS.CON",
                text: "define FIRE 5152\ndefine SMOKE 5152\n",
            },
            CatalogText {
                path: "actors.con",
                text: "actor FIRE 1\nenda\nactor SMOKE 1\nenda\n",
            },
        ]);
        assert!(
            draft
                .unclassified
                .contains("name = \"FIRE\"\npicnum = 5152"),
            "{}",
            draft.unclassified
        );
        assert!(
            !draft.unclassified.contains("name = \"SMOKE\""),
            "{}",
            draft.unclassified
        );
        assert!(
            !draft.names_resolved.contains("name = \"SMOKE\""),
            "{}",
            draft.names_resolved
        );
        assert!(
            draft.warnings.iter().any(|warning| {
                warning.contains("actor tile `SMOKE`")
                    && warning.contains("already named `FIRE`")
                    && warning.contains("picnum 5152")
            }),
            "{:?}",
            draft.warnings
        );
    }

    #[test]
    fn a_con_define_aliasing_a_names_h_picnum_does_not_add_a_duplicate_name() {
        let draft = draft_with_con(&[
            CatalogText {
                path: "DEFS.CON",
                text: "define ONFIRE 49\n",
            },
            CatalogText {
                path: "actors.con",
                text: "actor ONFIRE 1\nenda\n",
            },
        ]);
        assert!(
            draft.pickups.contains("name = \"SHOTGUNAMMO\""),
            "{}",
            draft.pickups
        );
        assert!(
            !draft.names_resolved.contains("name = \"ONFIRE\""),
            "{}",
            draft.names_resolved
        );
        assert!(
            !draft.unclassified.contains("name = \"ONFIRE\""),
            "{}",
            draft.unclassified
        );
    }

    #[test]
    fn tier_buckets_are_the_documented_policy() {
        assert_eq!(tier_from_strength(None), 2);
        assert_eq!(tier_from_strength(Some(40)), 1);
        assert_eq!(tier_from_strength(Some(41)), 2);
        assert_eq!(tier_from_strength(Some(150)), 3);
        assert_eq!(tier_from_strength(Some(400)), 4);
        assert_eq!(tier_from_strength(Some(401)), 5);
        assert_eq!(min_difficulty(1), 1);
        assert_eq!(min_difficulty(4), 4);
    }
}
