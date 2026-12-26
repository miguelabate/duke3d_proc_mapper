//! Serde shapes for the catalog files.
//!
//! Field names match SPEC.md section 14.3. `deny_unknown_fields` is on every
//! struct, so a typo is an error instead of a silently ignored knob. Optional
//! schema fields use `#[serde(default)]` and are filled in by the checker
//! (weight 1, `reviewed = false`, `shareware = "unknown"`).
//!
//! The same fields are documented in prose, with types, defaults, ranges, and
//! generation effects, in `docs/catalog-schema.md`. Keep these comments and
//! that file in sync with the checker in `check.rs`.
//!
//! A TOML type error stops that one file at the first bad value. The loader
//! still parses the other files, and a file that does parse reports every
//! semantic problem in it. See `docs/decisions.md`.

use serde::de::{self, Deserializer, Visitor};
use serde::Deserialize;

use super::{line_number, CatalogProblem, CatalogText, Placement, Shareware};

pub(crate) struct ThemesFile {
    pub(crate) text: String,
    pub(crate) themes: Vec<toml::Spanned<ThemeRaw>>,
}

pub(crate) struct EnemiesFile {
    pub(crate) text: String,
    pub(crate) enemies: Vec<toml::Spanned<EnemyRaw>>,
}

pub(crate) struct PickupsFile {
    pub(crate) text: String,
    pub(crate) pickups: Vec<toml::Spanned<PickupRaw>>,
}

pub(crate) struct DecorFile {
    pub(crate) text: String,
    pub(crate) decor: Vec<toml::Spanned<DecorRaw>>,
}

pub(crate) struct RoomsFile {
    pub(crate) text: String,
    pub(crate) room_types: Vec<toml::Spanned<RoomRaw>>,
}

/// `themes.toml`: top-level container. An empty or missing `[[theme]]` list
/// fails the strict completeness rule; draft mode warns.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemesDoc {
    /// Optional array of table, renamed to the schema spelling `theme`.
    /// Each `[[theme]]` is one selectable texture set.
    #[serde(default, rename = "theme")]
    themes: Vec<toml::Spanned<ThemeRaw>>,
}

/// One `[[theme]]` in `themes.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ThemeRaw {
    /// Required string. Trimmed; must be non-empty and unique among themes.
    /// Selected with `--theme <name>`; otherwise the first theme is the
    /// effective theme when a catalog is supplied.
    pub(crate) name: toml::Spanned<String>,
    /// Optional array of tile tables, default empty. Strict generation needs
    /// at least one real (non-placeholder) wall tile; missing/empty warns in
    /// draft mode and errors in strict mode.
    #[serde(default)]
    pub(crate) wall_tiles: Vec<toml::Spanned<SurfaceTileRaw>>,
    /// Optional array of tile tables, default empty. Same rules as wall_tiles.
    /// Chosen per sector by weighted draw.
    #[serde(default)]
    pub(crate) floor_tiles: Vec<toml::Spanned<SurfaceTileRaw>>,
    /// Optional array of tile tables, default empty. Same rules as wall_tiles.
    /// Chosen per sector by weighted draw.
    #[serde(default)]
    pub(crate) ceiling_tiles: Vec<toml::Spanned<SurfaceTileRaw>>,
    /// Optional door tile table. Required and non-placeholder under strict
    /// generation; draft mode warns. Applied to ST_20 door portal faces and
    /// jamb walls; falls back to stock DOORTILE1 (152) when it equals every
    /// wall tile.
    #[serde(default)]
    pub(crate) door_tile: Option<toml::Spanned<DoorTileRaw>>,
    /// Required `[min, max]` pair of integers, inclusive. Both must fit an
    /// `i8` sector shade (-128..=127) and satisfy min <= max. Each sector draws
    /// one shade uniformly in this range.
    pub(crate) shade_range: toml::Spanned<[i64; 2]>,
    /// Optional list of decor `group` names, default empty. Each entry must be
    /// non-empty. When the effective theme's list is non-empty, only decor
    /// rows whose `group` appears here are eligible for placement.
    #[serde(default)]
    pub(crate) decor_groups: Vec<String>,
    /// Optional `true` | `false` | `"unknown"`, default `"unknown"`. Metadata
    /// and filter: `--shareware` keeps only `true` and then re-checks strict
    /// completeness.
    #[serde(default)]
    pub(crate) shareware: Shareware,
    /// Optional bool, default false. Human-review gate: `--strict-catalog`
    /// fails when a used theme is false; otherwise one summary warning.
    #[serde(default)]
    pub(crate) reviewed: bool,
    /// Optional string, default omitted. Provenance metadata only; never used
    /// by generation.
    #[serde(default)]
    pub(crate) source: Option<String>,
}

/// One wall, floor, or ceiling tile table in a theme's `*_tiles` list.
/// `weight` is optional; the checker defaults it to 1.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SurfaceTileRaw {
    /// Optional raw tile number 0..=30719 (`0..MAXTILES`, 30720). Required
    /// unless `placeholder = true`; tile 0 is a real tile, not a TODO marker.
    #[serde(default)]
    pub(crate) picnum: Option<toml::Spanned<i64>>,
    /// Required non-empty string. Human note (e.g. which tile/name this is);
    /// required even on placeholder and retained as metadata.
    pub(crate) note: toml::Spanned<String>,
    /// Optional number, finite and > 0; default 1. Relative selection weight
    /// within the theme's list. Validated even when placeholder = true, but
    /// not stored for a placeholder.
    #[serde(default)]
    pub(crate) weight: Option<toml::Spanned<TomlNumber>>,
    /// Optional bool, default false. `true` marks an unfilled draft tile: the
    /// tile is omitted from the loaded catalog and is a draft warning / strict
    /// error. `picnum` may be omitted; never use `picnum = 0` as a marker.
    #[serde(default)]
    pub(crate) placeholder: Option<toml::Spanned<bool>>,
}

/// `door_tile` table. SPEC.md 14.3 does not give it a weight, so a `weight`
/// key is an unknown field rather than a silent extra.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DoorTileRaw {
    /// Optional raw tile number 0..=30719. Required unless placeholder = true.
    #[serde(default)]
    pub(crate) picnum: Option<toml::Spanned<i64>>,
    /// Required non-empty string explained in `docs/catalog-schema.md`.
    pub(crate) note: toml::Spanned<String>,
    /// Optional bool, default false. True marks an unfilled draft door tile
    /// (omitted from the catalog; optional draft field, not an error by
    /// itself until completeness is applied).
    #[serde(default)]
    pub(crate) placeholder: Option<toml::Spanned<bool>>,
}

/// `enemies.toml`: top-level container of `[[enemy]]` tables.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EnemiesDoc {
    #[serde(default, rename = "enemy")]
    enemies: Vec<toml::Spanned<EnemyRaw>>,
}

/// One `[[enemy]]` in `enemies.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EnemyRaw {
    /// Required `names.h` sprite name, trimmed, resolved through `--names-h`
    /// or `names.resolved.toml`. Unknown names are errors. Duplicate rows are
    /// allowed.
    pub(crate) name: toml::Spanned<String>,
    /// Required integer 1..=5 (1 weak, 5 boss). Tiers 1-3 must be coverable at
    /// every difficulty by the strict completeness rule; tiers 4-5 are
    /// optional. Used by the difficulty curve's tier weighting.
    pub(crate) tier: toml::Spanned<i64>,
    /// Required integer 1..=5. Lowest `--difficulty` where the enemy is
    /// eligible; written to the sprite's `lotag` capped at 4 for Duke's skill
    /// filter.
    pub(crate) min_difficulty: toml::Spanned<i64>,
    /// Required finite number > 0. Relative likelihood within the eligible
    /// pool, further weighted by tier distance from the room's target tier.
    pub(crate) weight: toml::Spanned<TomlNumber>,
    /// Required integer >= 0 and fitting an i32. Free radius around the spawn
    /// in Build x/y units (a generator spacing hint, not Duke's clipdist).
    pub(crate) clearance: toml::Spanned<i64>,
    /// Required list of room-type strings (`start`, `exit`, `empty`,
    /// `treasure`, `monster_den`, `key_room`, `trap`, `secret`, `corridor`).
    /// Unknown names are errors. An empty list means the enemy is never
    /// eligible.
    pub(crate) room_types: toml::Spanned<Vec<String>>,
    /// Optional integer >= 1 fitting a u32; default unlimited. Per-row cap per
    /// generated map (duplicate names each keep their own cap).
    #[serde(default)]
    pub(crate) max_per_map: Option<toml::Spanned<i64>>,
    /// Optional true | false | "unknown", default "unknown". Metadata/filter;
    /// `--shareware` keeps only true.
    #[serde(default)]
    pub(crate) shareware: Shareware,
    /// Optional bool, default false. Human-review gate; checked by
    /// `--strict-catalog` / warning summary.
    #[serde(default)]
    pub(crate) reviewed: bool,
    /// Optional string provenance metadata, never used by generation.
    #[serde(default)]
    pub(crate) source: Option<String>,
}

/// `pickups.toml`: top-level container of `[[pickup]]` tables.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PickupsDoc {
    #[serde(default, rename = "pickup")]
    pickups: Vec<toml::Spanned<PickupRaw>>,
}

/// One `[[pickup]]` in `pickups.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PickupRaw {
    /// Required `names.h` sprite name, trimmed, resolved through the name
    /// table. Unknown names are errors.
    pub(crate) name: toml::Spanned<String>,
    /// Required one of `ammo`, `weapon`, `health`, `armor`, `key`, `powerup`.
    /// Strict completeness requires at least one entry of every kind.
    pub(crate) kind: toml::Spanned<String>,
    /// Required finite number > 0. Relative likelihood within its kind/category
    /// and room selection, multiplied 3x for a room's preferred_kinds.
    pub(crate) weight: toml::Spanned<TomlNumber>,
    /// Optional bool, default false. Omitted in the SPEC.md 14.4 shape. When
    /// true, difficulty lowers this entry's expected spawn count (scarcity).
    #[serde(default)]
    pub(crate) scarcity_with_difficulty: bool,
    /// Required list of room-type strings; same spelling as enemy room_types.
    /// Unknown names are errors; an empty list means never eligible.
    pub(crate) room_types: toml::Spanned<Vec<String>>,
    /// Optional `red` | `blue` | `yellow`. Required when kind = "key" and
    /// forbidden otherwise. Selects sprite palette 0/21/23 and matching lock
    /// switch color under `--keys`.
    #[serde(default)]
    pub(crate) key_color: Option<toml::Spanned<String>>,
    /// Optional bool, default false (omitted in the SPEC.md 14.4 shape). At
    /// most one copy of this row per map.
    #[serde(default)]
    pub(crate) unique_per_map: bool,
    /// Optional true | false | "unknown", default "unknown". Metadata/filter.
    #[serde(default)]
    pub(crate) shareware: Shareware,
    /// Optional bool, default false. Human-review gate.
    #[serde(default)]
    pub(crate) reviewed: bool,
    /// Optional string provenance metadata.
    #[serde(default)]
    pub(crate) source: Option<String>,
}

/// `decor.toml`: top-level container of `[[decor]]` tables.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DecorDoc {
    #[serde(default, rename = "decor")]
    decor: Vec<toml::Spanned<DecorRaw>>,
}

/// One `[[decor]]` in `decor.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DecorRaw {
    /// Required `names.h` sprite name, trimmed, resolved through the name
    /// table. Unknown names are errors.
    pub(crate) name: toml::Spanned<String>,
    /// Required non-empty string. Thematic group matched against the effective
    /// theme's `decor_groups` list when that list is non-empty.
    pub(crate) group: toml::Spanned<String>,
    /// Required one of `corner`, `wall`, `center`, `scatter`; selects which
    /// candidate points inside a room are tried.
    pub(crate) placement: toml::Spanned<String>,
    /// Required finite number > 0. Relative likelihood among fitting,
    /// eligible decor entries.
    pub(crate) weight: toml::Spanned<TomlNumber>,
    /// Required integer >= 0 fitting an i32. Free radius around the spawn in
    /// Build x/y units (spacing/wall-clearance hint).
    pub(crate) clearance: toml::Spanned<i64>,
    /// Required bool. True writes blocking `cstat` 257 (block + hitscan);
    /// false writes `cstat` 0.
    pub(crate) blocking: toml::Spanned<bool>,
    /// Optional integer 1..=32767 (i16::MAX), ART pixels (`tilesiz.y`). Missing
    /// warns and generation uses the 512 px conservative fallback (which fits
    /// no generated sector, so the entry is skipped). Used for ceiling-fit:
    /// `tile_height * 64 * 4 + (4 << 8) <= floor_z - ceiling_z`.
    #[serde(default)]
    pub(crate) tile_height: Option<toml::Spanned<i64>>,
    /// Optional list of room-type strings; default omitted/empty means all
    /// room types are allowed (unlike enemies/pickups, empty is not "never").
    #[serde(default)]
    pub(crate) room_types: Option<toml::Spanned<Vec<String>>>,
    /// Optional true | false | "unknown", default "unknown". Metadata/filter.
    #[serde(default)]
    pub(crate) shareware: Shareware,
    /// Optional bool, default false. Human-review gate (decor filtered by
    /// selected theme groups when a theme is selected).
    #[serde(default)]
    pub(crate) reviewed: bool,
    /// Optional string provenance metadata.
    #[serde(default)]
    pub(crate) source: Option<String>,
}

/// `rooms.toml`: top-level container of `[[room_type]]` tables.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomsDoc {
    #[serde(default, rename = "room_type")]
    room_types: Vec<toml::Spanned<RoomRaw>>,
}

/// One `[[room_type]]` in `rooms.toml`. Replaces all four budget fields for
/// that room type; omitted room types keep built-in defaults.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoomRaw {
    /// Required room-type name from the fixed list; unknown names and
    /// duplicate rows are errors.
    pub(crate) name: toml::Spanned<String>,
    /// Required `[min, max]` pair of integers >= 0 fitting a u32, min <= max.
    /// Enemy slot budget per room before density scaling.
    pub(crate) enemy_budget: toml::Spanned<[i64; 2]>,
    /// Required `[min, max]` pair, same validation. Pickup slot budget per
    /// room before density/scarcity scaling.
    pub(crate) pickup_budget: toml::Spanned<[i64; 2]>,
    /// Required `[min, max]` pair, same validation. Decor slot budget per room
    /// before density scaling.
    pub(crate) decor_budget: toml::Spanned<[i64; 2]>,
    /// Optional list of pickup-kind strings, default empty. Matching pickups
    /// get a 3x selection-weight multiplier in this room type; unknown kinds
    /// are errors.
    #[serde(default)]
    pub(crate) preferred_kinds: Vec<String>,
}

/// A TOML number, integer or float. Semantic checks (weight > 0) happen later
/// so one entry can report every bad field, not just the first.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TomlNumber(pub(crate) f64);

impl<'de> Deserialize<'de> for TomlNumber {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NumberVisitor;

        impl Visitor<'_> for NumberVisitor {
            type Value = TomlNumber;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a number")
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<TomlNumber, E> {
                Ok(TomlNumber(value as f64))
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<TomlNumber, E> {
                Ok(TomlNumber(value as f64))
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<TomlNumber, E> {
                Ok(TomlNumber(value))
            }
        }

        deserializer.deserialize_any(NumberVisitor)
    }
}

impl<'de> Deserialize<'de> for Shareware {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SharewareVisitor;

        impl Visitor<'_> for SharewareVisitor {
            type Value = Shareware;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("true, false, or \"unknown\"")
            }

            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Shareware, E> {
                Ok(if value { Shareware::Yes } else { Shareware::No })
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Shareware, E> {
                parse_shareware_str(value)
            }

            fn visit_string<E: de::Error>(self, value: String) -> Result<Shareware, E> {
                parse_shareware_str(&value)
            }
        }

        deserializer.deserialize_any(SharewareVisitor)
    }
}

fn parse_shareware_str<E: de::Error>(value: &str) -> Result<Shareware, E> {
    if value == "unknown" {
        Ok(Shareware::Unknown)
    } else {
        Err(E::custom(format!(
            "shareware must be true, false, or \"unknown\", got \"{value}\""
        )))
    }
}

pub(crate) fn parse_themes(text: &CatalogText<'_>) -> Result<ThemesFile, CatalogProblem> {
    let doc: ThemesDoc = toml::from_str(text.text).map_err(|err| toml_problem(text, &err))?;
    Ok(ThemesFile {
        text: text.text.to_string(),
        themes: doc.themes,
    })
}

pub(crate) fn parse_enemies(text: &CatalogText<'_>) -> Result<EnemiesFile, CatalogProblem> {
    let doc: EnemiesDoc = toml::from_str(text.text).map_err(|err| toml_problem(text, &err))?;
    Ok(EnemiesFile {
        text: text.text.to_string(),
        enemies: doc.enemies,
    })
}

pub(crate) fn parse_pickups(text: &CatalogText<'_>) -> Result<PickupsFile, CatalogProblem> {
    let doc: PickupsDoc = toml::from_str(text.text).map_err(|err| toml_problem(text, &err))?;
    Ok(PickupsFile {
        text: text.text.to_string(),
        pickups: doc.pickups,
    })
}

pub(crate) fn parse_decor(text: &CatalogText<'_>) -> Result<DecorFile, CatalogProblem> {
    let doc: DecorDoc = toml::from_str(text.text).map_err(|err| toml_problem(text, &err))?;
    Ok(DecorFile {
        text: text.text.to_string(),
        decor: doc.decor,
    })
}

pub(crate) fn parse_rooms(text: &CatalogText<'_>) -> Result<RoomsFile, CatalogProblem> {
    let doc: RoomsDoc = toml::from_str(text.text).map_err(|err| toml_problem(text, &err))?;
    Ok(RoomsFile {
        text: text.text.to_string(),
        room_types: doc.room_types,
    })
}

pub(crate) fn toml_problem(text: &CatalogText<'_>, err: &toml::de::Error) -> CatalogProblem {
    let line = err.span().map(|span| line_number(text.text, span.start));
    // `message()` is the one-line reason. The Display form also repeats the
    // line, which we already put in `line`, so the stored text stays short.
    CatalogProblem::new(text.path, line, None, err.message().to_string())
}

pub(crate) fn spanned_line(text: &str, span_start: usize) -> u32 {
    line_number(text, span_start)
}

/// Map a placement string. Unknown values are the checker's job, so this only
/// recognizes the four schema names.
pub(crate) fn placement_from(name: &str) -> Option<Placement> {
    match name {
        "corner" => Some(Placement::Corner),
        "wall" => Some(Placement::Wall),
        "center" => Some(Placement::Center),
        "scatter" => Some(Placement::Scatter),
        _ => None,
    }
}
