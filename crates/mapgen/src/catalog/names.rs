//! Name -> picnum tables.
//!
//! SPEC.md section 14.2: sprites are referenced by their `names.h` name.
//! The pinned EDuke32 file (`vendor-ref/eduke32/source/duke3d/src/names.h`)
//! is `#define NAME number` lines, a leading `/* */` block comment, `//`
//! comments, and blank lines. Numbers are decimal. There is no hex, no
//! expression, and no other preprocessor directive. That format is recorded
//! in `docs/verify.md`. A cached `names.resolved.toml` is the other accepted
//! table, for a catalog that must load without the engine checkout.
//!
//! A picnum outside `0..MAXTILES` is rejected here. Tile 0 is in range.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::mapfile::MAX_TILES;
use crate::units::PicNum;

use super::check::Sink;
use super::{line_number, CatalogError, CatalogProblem, CatalogText};

/// Which file the names came from. Changes the unknown-name message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NameOrigin {
    NamesH,
    Resolved,
    None,
}

/// One resolved name. `line` is 1-based in the file that defined it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedName {
    pub picnum: PicNum,
    pub source: Option<String>,
    pub line: u32,
}

/// Deterministic name table. Iteration order is the name, not hash order.
#[derive(Clone, Debug, Default)]
pub struct NameTable {
    names: BTreeMap<String, ResolvedName>,
}

impl NameTable {
    pub(crate) fn empty() -> Self {
        Self {
            names: BTreeMap::new(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&ResolvedName> {
        self.names.get(name)
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.names.contains_key(name)
    }

    /// Names in sorted order. `init-catalog` walks this so draft files do not
    /// depend on hash order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &ResolvedName)> {
        self.names
            .iter()
            .map(|(name, resolved)| (name.as_str(), resolved))
    }

    /// Add `(name, resolved)` only when `name` is not already present. Used
    /// when CON defines add a tile name outside names.h, and when a catalog's
    /// `names.resolved.toml` fills in names missing from an explicit names.h.
    /// The existing entry always wins a name collision.
    pub(crate) fn insert_missing(&mut self, name: String, resolved: ResolvedName) -> bool {
        if self.names.contains_key(&name) {
            return false;
        }
        self.names.insert(name, resolved);
        true
    }
}

/// Parse a `names.h` snippet. Errors name `text.path` and the line.
pub fn parse_names_h(text: &CatalogText<'_>) -> Result<NameTable, CatalogError> {
    let mut sink = Sink::new();
    let table = parse_names_h_inner(text, &mut sink);
    sink.into_result(table)
}

/// Parse `names.resolved.toml`. See the module comment for the shape.
pub fn parse_names_resolved(text: &CatalogText<'_>) -> Result<NameTable, CatalogError> {
    let mut sink = Sink::new();
    let table = parse_resolved_inner(text, &mut sink);
    sink.into_result(table)
}

pub(crate) fn parse_names_h_inner(text: &CatalogText<'_>, sink: &mut Sink) -> NameTable {
    let mut table = NameTable::empty();
    let mut in_block = false;

    for (index, raw_line) in text.text.lines().enumerate() {
        let line_no = u32::try_from(index).unwrap_or(u32::MAX).saturating_add(1);
        let line = raw_line.trim();

        if in_block {
            if let Some(end) = line.find("*/") {
                in_block = false;
                let after = line[end + 2..].trim();
                if !after.is_empty() && !after.starts_with("//") {
                    sink.error(define_problem(
                        text.path,
                        line_no,
                        "unexpected text after a block comment",
                    ));
                }
            }
            continue;
        }

        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if line.starts_with("/*") {
            if !line.contains("*/") {
                in_block = true;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#define") {
            parse_define(text.path, line_no, rest, &mut table, sink);
            continue;
        }
        sink.error(define_problem(
            text.path,
            line_no,
            "expected a #define NAME <decimal>, a comment, or a blank line",
        ));
    }

    if in_block {
        let line_no = u32::try_from(text.text.lines().count()).unwrap_or(u32::MAX);
        sink.error(define_problem(
            text.path,
            line_no.max(1),
            "unclosed block comment",
        ));
    }

    table
}

fn parse_define(path: &str, line_no: u32, rest: &str, table: &mut NameTable, sink: &mut Sink) {
    // A trailing `//` comment is not in the pinned file, but it is ordinary
    // for this line shape, so it is accepted. A `/* */` on the same line is
    // not: the pinned file keeps block comments on their own lines.
    if rest.contains("/*") {
        sink.error(define_problem(
            path,
            line_no,
            "block comments on a #define line are not part of the verified names.h format",
        ));
        return;
    }
    let rest = rest.split("//").next().unwrap_or(rest).trim();
    let mut parts = rest.split_whitespace();
    let Some(name) = parts.next() else {
        sink.error(define_problem(
            path,
            line_no,
            "#define is missing a name and a number",
        ));
        return;
    };
    let Some(number) = parts.next() else {
        sink.error(define_problem(
            path,
            line_no,
            format!("#define {name} is missing a decimal number"),
        ));
        return;
    };
    if parts.next().is_some() {
        sink.error(define_problem(
            path,
            line_no,
            format!("#define {name} has extra tokens (expected NAME <decimal>)"),
        ));
        return;
    }
    if !is_ident(name) {
        sink.error(define_problem(
            path,
            line_no,
            format!("`{name}` is not a names.h identifier"),
        ));
        return;
    }
    let Ok(picnum) = number.parse::<i64>() else {
        sink.error(define_problem(
            path,
            line_no,
            format!(
                "picnum `{number}` is not a decimal integer (hex and expressions are not accepted)"
            ),
        ));
        return;
    };
    let Some(picnum) = picnum_in_range(picnum) else {
        sink.error(define_problem(
            path,
            line_no,
            format!("picnum {picnum} for `{name}` is outside 0..{MAX_TILES} (MAXTILES)"),
        ));
        return;
    };
    if let Some(first) = table.get(name) {
        sink.error(define_problem(
            path,
            line_no,
            format!(
                "name `{name}` is defined twice (first at line {})",
                first.line
            ),
        ));
        return;
    }
    table.names.insert(
        name.to_string(),
        ResolvedName {
            picnum,
            source: Some(format!("{path}:{line_no}")),
            line: line_no,
        },
    );
}

pub(crate) fn parse_resolved_inner(text: &CatalogText<'_>, sink: &mut Sink) -> NameTable {
    let parsed = match toml::from_str::<ResolvedFile>(text.text) {
        Ok(parsed) => parsed,
        Err(err) => {
            sink.error(super::parse::toml_problem(text, &err));
            return NameTable::empty();
        }
    };

    let mut table = NameTable::empty();
    for entry in parsed.name {
        let line = line_number(text.text, entry.span().start);
        let raw = entry.into_inner();
        if raw.name.is_empty() {
            sink.error(define_problem(text.path, line, "name is empty"));
            continue;
        }
        let Some(picnum) = picnum_in_range(raw.picnum) else {
            sink.error(define_problem(
                text.path,
                line,
                format!(
                    "picnum {} for `{}` is outside 0..{MAX_TILES} (MAXTILES)",
                    raw.picnum, raw.name
                ),
            ));
            continue;
        };
        if let Some(first) = table.get(&raw.name) {
            sink.error(define_problem(
                text.path,
                line,
                format!(
                    "name `{}` is defined twice (first at line {})",
                    raw.name, first.line
                ),
            ));
            continue;
        }
        table.names.insert(
            raw.name,
            ResolvedName {
                picnum,
                source: raw.source,
                line,
            },
        );
    }
    table
}

fn define_problem(path: &str, line: u32, message: impl Into<String>) -> CatalogProblem {
    CatalogProblem::new(path, Some(line), Some("name"), message)
}

fn is_ident(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `0..MAXTILES`, matching `check_sprite` (`docs/verify.md`). Tile 0 is legal.
pub(crate) fn picnum_in_range(value: i64) -> Option<PicNum> {
    if value < 0 || value >= i64::from(MAX_TILES) {
        return None;
    }
    i16::try_from(value).ok().map(PicNum::new)
}

/// `names.resolved.toml`: top-level container of `[[name]]` tables. This is
/// the alternative to `--names-h`, read only when `--names-h` is omitted.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolvedFile {
    /// Optional array of table, schema spelling `name`. Sorted by name when
    /// written by `init-catalog`; loader order does not affect generation.
    #[serde(default)]
    name: Vec<toml::Spanned<ResolvedRaw>>,
}

/// One `[[name]]` in `names.resolved.toml`. Unknown fields are errors.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolvedRaw {
    /// Required non-empty string. The symbolic sprite name used by catalog
    /// rows. Duplicate names are errors.
    name: String,
    /// Required integer 0..=30719 (`0..MAXTILES`). Tile 0 is a real tile.
    /// Out-of-range values are errors.
    picnum: i64,
    /// Optional string provenance metadata (for example `"names.h:428"`),
    /// never used by generation. `init-catalog` records the names.h source.
    #[serde(default)]
    source: Option<String>,
}
