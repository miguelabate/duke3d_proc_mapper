//! Serde shapes for the catalog files.
//!
//! Field names match SPEC.md section 14.3. `deny_unknown_fields` is on every
//! struct, so a typo is an error instead of a silently ignored knob. Optional
//! schema fields use `#[serde(default)]` and are filled in by the checker
//! (weight 1, `reviewed = false`, `shareware = "unknown"`).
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemesDoc {
    #[serde(default, rename = "theme")]
    themes: Vec<toml::Spanned<ThemeRaw>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ThemeRaw {
    pub(crate) name: toml::Spanned<String>,
    #[serde(default)]
    pub(crate) wall_tiles: Vec<toml::Spanned<SurfaceTileRaw>>,
    #[serde(default)]
    pub(crate) floor_tiles: Vec<toml::Spanned<SurfaceTileRaw>>,
    #[serde(default)]
    pub(crate) ceiling_tiles: Vec<toml::Spanned<SurfaceTileRaw>>,
    #[serde(default)]
    pub(crate) door_tile: Option<toml::Spanned<DoorTileRaw>>,
    pub(crate) shade_range: toml::Spanned<[i64; 2]>,
    #[serde(default)]
    pub(crate) decor_groups: Vec<String>,
    #[serde(default)]
    pub(crate) shareware: Shareware,
    #[serde(default)]
    pub(crate) reviewed: bool,
    #[serde(default)]
    pub(crate) source: Option<String>,
}

/// Wall / floor / ceiling tile. `weight` is optional; the checker defaults it to 1.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SurfaceTileRaw {
    #[serde(default)]
    pub(crate) picnum: Option<toml::Spanned<i64>>,
    pub(crate) note: toml::Spanned<String>,
    #[serde(default)]
    pub(crate) weight: Option<toml::Spanned<TomlNumber>>,
    #[serde(default)]
    pub(crate) placeholder: Option<toml::Spanned<bool>>,
}

/// Door tile. SPEC.md 14.3 does not give it a weight, so a `weight` key is an
/// unknown field rather than a silent extra.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DoorTileRaw {
    #[serde(default)]
    pub(crate) picnum: Option<toml::Spanned<i64>>,
    pub(crate) note: toml::Spanned<String>,
    #[serde(default)]
    pub(crate) placeholder: Option<toml::Spanned<bool>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EnemiesDoc {
    #[serde(default, rename = "enemy")]
    enemies: Vec<toml::Spanned<EnemyRaw>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EnemyRaw {
    pub(crate) name: toml::Spanned<String>,
    pub(crate) tier: toml::Spanned<i64>,
    pub(crate) min_difficulty: toml::Spanned<i64>,
    pub(crate) weight: toml::Spanned<TomlNumber>,
    pub(crate) clearance: toml::Spanned<i64>,
    pub(crate) room_types: toml::Spanned<Vec<String>>,
    #[serde(default)]
    pub(crate) max_per_map: Option<toml::Spanned<i64>>,
    #[serde(default)]
    pub(crate) shareware: Shareware,
    #[serde(default)]
    pub(crate) reviewed: bool,
    #[serde(default)]
    pub(crate) source: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PickupsDoc {
    #[serde(default, rename = "pickup")]
    pickups: Vec<toml::Spanned<PickupRaw>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PickupRaw {
    pub(crate) name: toml::Spanned<String>,
    pub(crate) kind: toml::Spanned<String>,
    pub(crate) weight: toml::Spanned<TomlNumber>,
    /// Omitted in the SPEC.md 14.4 shape. Defaults to false. See decisions.
    #[serde(default)]
    pub(crate) scarcity_with_difficulty: bool,
    pub(crate) room_types: toml::Spanned<Vec<String>>,
    #[serde(default)]
    pub(crate) key_color: Option<toml::Spanned<String>>,
    /// Omitted in the SPEC.md 14.4 shape. Defaults to false.
    #[serde(default)]
    pub(crate) unique_per_map: bool,
    #[serde(default)]
    pub(crate) shareware: Shareware,
    #[serde(default)]
    pub(crate) reviewed: bool,
    #[serde(default)]
    pub(crate) source: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DecorDoc {
    #[serde(default, rename = "decor")]
    decor: Vec<toml::Spanned<DecorRaw>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DecorRaw {
    pub(crate) name: toml::Spanned<String>,
    pub(crate) group: toml::Spanned<String>,
    pub(crate) placement: toml::Spanned<String>,
    pub(crate) weight: toml::Spanned<TomlNumber>,
    pub(crate) clearance: toml::Spanned<i64>,
    pub(crate) blocking: toml::Spanned<bool>,
    #[serde(default)]
    pub(crate) tile_height: Option<toml::Spanned<i64>>,
    #[serde(default)]
    pub(crate) room_types: Option<toml::Spanned<Vec<String>>>,
    #[serde(default)]
    pub(crate) shareware: Shareware,
    #[serde(default)]
    pub(crate) reviewed: bool,
    #[serde(default)]
    pub(crate) source: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomsDoc {
    #[serde(default, rename = "room_type")]
    room_types: Vec<toml::Spanned<RoomRaw>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoomRaw {
    pub(crate) name: toml::Spanned<String>,
    pub(crate) enemy_budget: toml::Spanned<[i64; 2]>,
    pub(crate) pickup_budget: toml::Spanned<[i64; 2]>,
    pub(crate) decor_budget: toml::Spanned<[i64; 2]>,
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
