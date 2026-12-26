//! Parser for the `generate --config <file>` TOML file (milestone 9).
//!
//! This module is pure: it parses and validates text the caller already read.
//! Opening the file and resolving its relative paths against the config file's
//! directory belong to the CLI crate.
//!
//! Keys are the snake_case spellings of the `generate` long options:
//! `seed`, `rooms`, `loops`, `room_size`, `difficulty`, `enemies`, `items`,
//! `decor`, `secrets`, `keys`, `catalog`, `theme`, `shareware`,
//! `strict_catalog`, `names_h`, `out`, and `count`. Unknown keys are errors.
//! Every value is range-checked here, using the same limits as the CLI flags,
//! and every error names the config file and the offending key.
//!
//! Precedence (implemented by the CLI): explicit CLI flag > config value >
//! built-in default. Paths inside the config are strings and are resolved by
//! the CLI relative to the config file's directory. See `docs/decisions.md`
//! and `docs/cli.md`.

use std::path::PathBuf;

use crate::mapfile::MAX_SECTORS;
use crate::params::MIN_ROOM_TILES;

/// Every key accepted in a `generate` config file, in alphabetical order.
/// Also used to build the unknown-key error and kept in sync with the parser.
pub const CONFIG_KEYS: [&str; 17] = [
    "catalog",
    "count",
    "decor",
    "difficulty",
    "enemies",
    "items",
    "keys",
    "loops",
    "names_h",
    "out",
    "room_size",
    "rooms",
    "seed",
    "secrets",
    "shareware",
    "strict_catalog",
    "theme",
];

/// Default number of maps when neither `--count` nor `count` is given.
pub const DEFAULT_COUNT: u32 = 1;

/// One `generate` config file, after parsing and range validation.
///
/// Every field is optional so the CLI can merge: CLI flag, then config value,
/// then built-in default. Path fields are parsed as written; the CLI resolves
/// them relative to the config file's directory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GenerateConfig {
    pub seed: Option<u64>,
    pub rooms: Option<u32>,
    pub loops: Option<u32>,
    /// Validated `room_size = "<min>-<max>"`, split into tiles.
    pub room_size: Option<(u32, u32)>,
    pub difficulty: Option<u8>,
    pub enemies: Option<f64>,
    pub items: Option<f64>,
    pub decor: Option<f64>,
    pub secrets: Option<u32>,
    pub keys: Option<bool>,
    pub catalog: Option<PathBuf>,
    pub theme: Option<String>,
    pub shareware: Option<bool>,
    pub strict_catalog: Option<bool>,
    pub names_h: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub count: Option<u32>,
}

/// A config file problem. Every display line starts with the file path so the
/// user knows which `--config` failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("{path}: could not parse TOML: {message}")]
    Toml { path: String, message: String },
    #[error("{path}: unknown config key(s) {unknown}; allowed keys: {allowed}")]
    UnknownKeys {
        path: String,
        unknown: String,
        allowed: String,
    },
    #[error("{path}: key `{key}`: {message}")]
    Invalid {
        path: String,
        key: String,
        message: String,
    },
}

fn format_keys<'a>(keys: impl IntoIterator<Item = &'a str>) -> String {
    keys.into_iter()
        .map(|key| format!("`{key}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parse and validate config text. `path` is only used in error messages.
///
/// The parser walks the top-level table itself instead of deriving serde so an
/// unknown key or a bad value always names the file and the key, even when the
/// value has the wrong TOML type. An empty file is a valid empty config.
pub fn parse_generate_config(path: &str, text: &str) -> Result<GenerateConfig, ConfigError> {
    let value: toml::Value = toml::from_str(text).map_err(|err| ConfigError::Toml {
        path: path.to_string(),
        message: err.message().to_string(),
    })?;
    let table = match value {
        toml::Value::Table(table) => table,
        other => {
            return Err(ConfigError::Toml {
                path: path.to_string(),
                message: format!(
                    "expected a TOML table at the top level, got {}",
                    other.type_str()
                ),
            });
        }
    };

    // Report every unknown key together. Keys are collected in sorted order so
    // the error is deterministic regardless of TOML map iteration order.
    let mut unknown: Vec<String> = table
        .keys()
        .filter(|key| !CONFIG_KEYS.contains(&key.as_str()))
        .cloned()
        .collect();
    unknown.sort();
    if !unknown.is_empty() {
        let unknown_text = format_keys(unknown.iter().map(String::as_str));
        let allowed_text = format_keys(CONFIG_KEYS);
        return Err(ConfigError::UnknownKeys {
            path: path.to_string(),
            unknown: unknown_text,
            allowed: allowed_text,
        });
    }

    let mut config = GenerateConfig::default();
    if let Some(value) = table.get("seed") {
        config.seed = Some(parse_seed(path, value)?);
    }
    if let Some(value) = table.get("rooms") {
        config.rooms = Some(parse_rooms(path, value)?);
    }
    if let Some(value) = table.get("loops") {
        config.loops = Some(parse_u32_key(path, "loops", value, 0, "extra loop count")?);
    }
    if let Some(value) = table.get("room_size") {
        config.room_size = Some(parse_room_size(path, value)?);
    }
    if let Some(value) = table.get("difficulty") {
        config.difficulty = Some(parse_difficulty(path, value)?);
    }
    if let Some(value) = table.get("enemies") {
        config.enemies = Some(parse_density(path, "enemies", value)?);
    }
    if let Some(value) = table.get("items") {
        config.items = Some(parse_density(path, "items", value)?);
    }
    if let Some(value) = table.get("decor") {
        config.decor = Some(parse_density(path, "decor", value)?);
    }
    if let Some(value) = table.get("secrets") {
        config.secrets = Some(parse_u32_key(
            path,
            "secrets",
            value,
            0,
            "secret room count",
        )?);
    }
    if let Some(value) = table.get("keys") {
        config.keys = Some(expect_bool(path, "keys", value)?);
    }
    if let Some(value) = table.get("catalog") {
        config.catalog = Some(parse_path(path, "catalog", value)?);
    }
    if let Some(value) = table.get("theme") {
        config.theme = Some(parse_nonempty_string(path, "theme", value)?);
    }
    if let Some(value) = table.get("shareware") {
        config.shareware = Some(expect_bool(path, "shareware", value)?);
    }
    if let Some(value) = table.get("strict_catalog") {
        config.strict_catalog = Some(expect_bool(path, "strict_catalog", value)?);
    }
    if let Some(value) = table.get("names_h") {
        config.names_h = Some(parse_path(path, "names_h", value)?);
    }
    if let Some(value) = table.get("out") {
        config.out = Some(parse_path(path, "out", value)?);
    }
    if let Some(value) = table.get("count") {
        config.count = Some(parse_count(path, value)?);
    }
    Ok(config)
}

fn invalid(path: &str, key: &str, message: impl Into<String>) -> ConfigError {
    ConfigError::Invalid {
        path: path.to_string(),
        key: key.to_string(),
        message: message.into(),
    }
}

fn expect_int(path: &str, key: &str, value: &toml::Value) -> Result<i64, ConfigError> {
    match value {
        toml::Value::Integer(number) => Ok(*number),
        other => Err(invalid(
            path,
            key,
            format!("expected an integer, got {}", other.type_str()),
        )),
    }
}

fn expect_bool(path: &str, key: &str, value: &toml::Value) -> Result<bool, ConfigError> {
    match value {
        toml::Value::Boolean(flag) => Ok(*flag),
        other => Err(invalid(
            path,
            key,
            format!("expected true or false, got {}", other.type_str()),
        )),
    }
}

fn expect_string<'a>(
    path: &str,
    key: &str,
    value: &'a toml::Value,
) -> Result<&'a str, ConfigError> {
    match value {
        toml::Value::String(text) => Ok(text),
        other => Err(invalid(
            path,
            key,
            format!("expected a string, got {}", other.type_str()),
        )),
    }
}

fn parse_nonempty_string(
    path: &str,
    key: &str,
    value: &toml::Value,
) -> Result<String, ConfigError> {
    let text = expect_string(path, key, value)?;
    if text.is_empty() {
        return Err(invalid(path, key, "must not be empty"));
    }
    Ok(text.to_string())
}

fn parse_path(path: &str, key: &str, value: &toml::Value) -> Result<PathBuf, ConfigError> {
    parse_nonempty_string(path, key, value).map(PathBuf::from)
}

fn parse_seed(path: &str, value: &toml::Value) -> Result<u64, ConfigError> {
    let number = expect_int(path, "seed", value)?;
    if number < 0 {
        return Err(invalid(
            path,
            "seed",
            format!("seed must be a non-negative integer, got {number}"),
        ));
    }
    u64::try_from(number)
        .map_err(|_| invalid(path, "seed", format!("seed {number} does not fit in a u64")))
}

fn parse_rooms(path: &str, value: &toml::Value) -> Result<u32, ConfigError> {
    let number = expect_int(path, "rooms", value)?;
    if !(1..=i64::try_from(MAX_SECTORS).unwrap_or(i64::MAX)).contains(&number) {
        return Err(invalid(
            path,
            "rooms",
            format!(
                "rooms must be from 1 to {MAX_SECTORS} (the classic sector limit), got {number}"
            ),
        ));
    }
    Ok(number as u32)
}

fn parse_u32_key(
    path: &str,
    key: &str,
    value: &toml::Value,
    min: u32,
    label: &str,
) -> Result<u32, ConfigError> {
    let number = expect_int(path, key, value)?;
    if number < i64::from(min) || number > i64::from(u32::MAX) {
        return Err(invalid(
            path,
            key,
            format!("{label} must be from {min} to {}, got {number}", u32::MAX),
        ));
    }
    Ok(number as u32)
}

fn parse_room_size(path: &str, value: &toml::Value) -> Result<(u32, u32), ConfigError> {
    let raw = expect_string(path, "room_size", value)?;
    let Some((min_raw, max_raw)) = raw.split_once('-') else {
        return Err(invalid(
            path,
            "room_size",
            format!("room_size must be \"<min>-<max>\" in tiles, got \"{raw}\""),
        ));
    };
    let min = min_raw.parse::<u32>().map_err(|_| {
        invalid(
            path,
            "room_size",
            format!("invalid room size min '{min_raw}' in \"{raw}\""),
        )
    })?;
    let max = max_raw.parse::<u32>().map_err(|_| {
        invalid(
            path,
            "room_size",
            format!("invalid room size max '{max_raw}' in \"{raw}\""),
        )
    })?;
    if min < MIN_ROOM_TILES {
        return Err(invalid(
            path,
            "room_size",
            format!(
                "room size min {min} is below {MIN_ROOM_TILES} tiles (a 2-tile doorway needs a 1-tile shoulder on each side)"
            ),
        ));
    }
    if min > max {
        return Err(invalid(
            path,
            "room_size",
            format!("room size min {min} is greater than max {max}"),
        ));
    }
    let limit = i32::MAX as u32;
    if min > limit || max > limit {
        return Err(invalid(
            path,
            "room_size",
            format!("room size {min}-{max} does not fit in a Build coordinate"),
        ));
    }
    Ok((min, max))
}

fn parse_difficulty(path: &str, value: &toml::Value) -> Result<u8, ConfigError> {
    let number = expect_int(path, "difficulty", value)?;
    if !(1..=5).contains(&number) {
        return Err(invalid(
            path,
            "difficulty",
            format!("difficulty must be from 1 to 5, got {number}"),
        ));
    }
    Ok(number as u8)
}

fn parse_density(path: &str, key: &str, value: &toml::Value) -> Result<f64, ConfigError> {
    let number = match value {
        toml::Value::Float(value) => *value,
        toml::Value::Integer(value) => *value as f64,
        other => {
            return Err(invalid(
                path,
                key,
                format!(
                    "expected a number between 0.0 and 1.0, got {}",
                    other.type_str()
                ),
            ));
        }
    };
    if !number.is_finite() || !(0.0..=1.0).contains(&number) {
        return Err(invalid(
            path,
            key,
            format!("density must be between 0.0 and 1.0, got {number}"),
        ));
    }
    Ok(number)
}

fn parse_count(path: &str, value: &toml::Value) -> Result<u32, ConfigError> {
    let number = expect_int(path, "count", value)?;
    if number < i64::from(DEFAULT_COUNT) || number > i64::from(u32::MAX) {
        return Err(invalid(
            path,
            "count",
            format!(
                "count must be at least {} (and fit in a u32), got {number}",
                DEFAULT_COUNT
            ),
        ));
    }
    Ok(number as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<GenerateConfig, ConfigError> {
        parse_generate_config("test.toml", text)
    }

    #[test]
    fn parses_every_known_key() {
        let config = parse(
            r#"
seed = 42
rooms = 10
loops = 2
room_size = "6-10"
difficulty = 4
enemies = 0.5
items = 0.25
decor = 1
secrets = 2
keys = true
catalog = "catalog"
theme = "dungeon"
shareware = true
strict_catalog = false
names_h = "names.h"
out = "maps"
count = 3
"#,
        )
        .unwrap();
        assert_eq!(
            config,
            GenerateConfig {
                seed: Some(42),
                rooms: Some(10),
                loops: Some(2),
                room_size: Some((6, 10)),
                difficulty: Some(4),
                enemies: Some(0.5),
                items: Some(0.25),
                decor: Some(1.0),
                secrets: Some(2),
                keys: Some(true),
                catalog: Some(PathBuf::from("catalog")),
                theme: Some("dungeon".to_string()),
                shareware: Some(true),
                strict_catalog: Some(false),
                names_h: Some(PathBuf::from("names.h")),
                out: Some(PathBuf::from("maps")),
                count: Some(3),
            }
        );
    }

    #[test]
    fn empty_file_is_an_empty_config() {
        assert_eq!(parse("").unwrap(), GenerateConfig::default());
    }

    #[test]
    fn unknown_key_names_file_and_key() {
        let err = parse("rooms = 4\nmystery = true\n").unwrap_err();
        let text = err.to_string();
        assert!(text.contains("test.toml"), "{text}");
        assert!(text.contains("mystery"), "{text}");
        assert!(text.contains("allowed keys"), "{text}");
    }

    #[test]
    fn out_of_range_values_name_file_and_key() {
        for (text, key) in [
            ("rooms = 0\n", "rooms"),
            ("rooms = 1025\n", "rooms"),
            ("difficulty = 6\n", "difficulty"),
            ("enemies = 1.5\n", "enemies"),
            ("items = -0.1\n", "items"),
            ("decor = nan\n", "decor"),
            ("secrets = -1\n", "secrets"),
            ("count = 0\n", "count"),
            ("room_size = \"2-6\"\n", "room_size"),
            ("room_size = \"10-6\"\n", "room_size"),
            ("seed = -1\n", "seed"),
        ] {
            let err = parse(text).unwrap_err();
            let rendered = err.to_string();
            assert!(rendered.contains("test.toml"), "{rendered}");
            assert!(rendered.contains(key), "{rendered}");
        }
    }

    #[test]
    fn wrong_types_are_clear_errors() {
        let err = parse("keys = \"yes\"\n").unwrap_err();
        let text = err.to_string();
        assert!(
            text.contains("test.toml") && text.contains("keys"),
            "{text}"
        );
        let err = parse("rooms = \"ten\"\n").unwrap_err();
        let text = err.to_string();
        assert!(text.contains("rooms") && text.contains("integer"), "{text}");
        let err = parse("count = 1.5\n").unwrap_err();
        let text = err.to_string();
        assert!(text.contains("count"), "{text}");
    }
}
