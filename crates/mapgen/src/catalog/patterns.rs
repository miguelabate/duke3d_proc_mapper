//! Name-pattern table for `init-catalog`.
//!
//! SPEC.md section 14.6: pickups and decor are classified by a data file, not
//! by a match list in Rust. The shipped table is `data/name-patterns.toml`.
//! The library parses text the caller already read. It does not open the file.
//!
//! Patterns are tried in file order. The first match wins. `exclude` is an
//! exact name list, so a broad pattern (`contains AMMO`) can skip a name that
//! was checked and is not that category (`AMMOBOX` is a HUD tile). A name
//! that matches nothing is unclassified. This module does not guess a
//! category for it.

use serde::Deserialize;

use super::{CatalogError, CatalogProblem, CatalogText, KeyColor, PickupKind, Placement};

#[derive(Clone, Debug)]
pub(crate) struct Pattern {
    pub how: MatchHow,
    pub text: String,
    pub class: Class,
    pub exclude: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MatchHow {
    Contains,
    Prefix,
    Suffix,
    Exact,
}

#[derive(Clone, Debug)]
pub(crate) enum Class {
    Pickup {
        kind: PickupKind,
        key_color: Option<KeyColor>,
    },
    Decor {
        group: String,
        placement: Placement,
        blocking: bool,
    },
}

impl Pattern {
    /// Case-sensitive. `names.h` identifiers are uppercase; a lowercase
    /// pattern does not match them. That is recorded in `docs/decisions.md`.
    pub(crate) fn matches(&self, name: &str) -> bool {
        if self.exclude.iter().any(|excluded| excluded == name) {
            return false;
        }
        match self.how {
            MatchHow::Contains => name.contains(&self.text),
            MatchHow::Prefix => name.starts_with(&self.text),
            MatchHow::Suffix => name.ends_with(&self.text),
            MatchHow::Exact => name == self.text,
        }
    }
}

/// Parse a pattern table. Every problem in the file is returned together.
pub(crate) fn parse_patterns(text: &CatalogText<'_>) -> Result<Vec<Pattern>, CatalogError> {
    let doc: PatternDoc = match toml::from_str(text.text) {
        Ok(doc) => doc,
        Err(err) => {
            return Err(CatalogError::from_problems(vec![
                super::parse::toml_problem(text, &err),
            ]))
        }
    };
    let mut patterns = Vec::new();
    let mut problems = Vec::new();
    for spanned in doc.pattern {
        let line = super::line_number(text.text, spanned.span().start);
        let raw = spanned.into_inner();
        match compile(text.path, line, raw) {
            Ok(pattern) => patterns.push(pattern),
            Err(problem) => problems.push(problem),
        }
    }
    if problems.is_empty() {
        Ok(patterns)
    } else {
        Err(CatalogError::from_problems(problems))
    }
}

fn compile(path: &str, line: u32, raw: PatternRaw) -> Result<Pattern, CatalogProblem> {
    if raw.text.is_empty() {
        return Err(problem(path, line, "pattern text is empty"));
    }
    let how = match raw.how.as_str() {
        "contains" => MatchHow::Contains,
        "prefix" => MatchHow::Prefix,
        "suffix" => MatchHow::Suffix,
        "exact" => MatchHow::Exact,
        other => {
            return Err(problem(
                path,
                line,
                format!("match `{other}` is not contains, prefix, suffix, or exact"),
            ));
        }
    };
    let class = match raw.category.as_str() {
        "pickup" => {
            let Some(kind_name) = raw.kind.as_deref() else {
                return Err(problem(path, line, "a pickup pattern needs kind"));
            };
            let Some(kind) = PickupKind::parse(kind_name) else {
                return Err(problem(
                    path,
                    line,
                    format!("unknown pickup kind `{kind_name}`"),
                ));
            };
            let key_color = match raw.key_color.as_deref() {
                Some(name) => Some(KeyColor::parse(name).ok_or_else(|| {
                    problem(
                        path,
                        line,
                        format!("unknown key_color `{name}` (expected red, blue, or yellow)"),
                    )
                })?),
                None => None,
            };
            if kind == PickupKind::Key && key_color.is_none() {
                return Err(problem(
                    path,
                    line,
                    "a key pattern needs key_color (red, blue, or yellow); the palette is not guessed",
                ));
            }
            if kind != PickupKind::Key && key_color.is_some() {
                return Err(problem(
                    path,
                    line,
                    "key_color is only valid when kind = \"key\"",
                ));
            }
            if raw.group.is_some() || raw.placement.is_some() || raw.blocking.is_some() {
                return Err(problem(
                    path,
                    line,
                    "group, placement, and blocking belong on a decor pattern",
                ));
            }
            Class::Pickup { kind, key_color }
        }
        "decor" => {
            if raw.kind.is_some() || raw.key_color.is_some() {
                return Err(problem(
                    path,
                    line,
                    "kind and key_color belong on a pickup pattern",
                ));
            }
            let group = raw.group.unwrap_or_else(|| "fixture".to_string());
            if group.is_empty() {
                return Err(problem(path, line, "decor group is empty"));
            }
            let placement = match raw.placement.as_deref() {
                Some(name) => Placement::parse(name).ok_or_else(|| {
                    problem(
                        path,
                        line,
                        format!("unknown placement `{name}` (expected corner, wall, center, or scatter)"),
                    )
                })?,
                None => Placement::Scatter,
            };
            Class::Decor {
                group,
                placement,
                blocking: raw.blocking.unwrap_or(false),
            }
        }
        other => {
            return Err(problem(
                path,
                line,
                format!("category `{other}` is not pickup or decor (enemies come from CON, not from a name pattern)"),
            ));
        }
    };
    Ok(Pattern {
        how,
        text: raw.text,
        class,
        exclude: raw.exclude,
    })
}

fn problem(path: &str, line: u32, message: impl Into<String>) -> CatalogProblem {
    CatalogProblem::new(path, Some(line), None, message)
}

/// `data/name-patterns.toml`: top-level container of `[[pattern]]` tables.
/// This is tool data for `init-catalog`, not a catalog file; `generate` never
/// reads it. Patterns are tried in file order and the first match wins.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PatternDoc {
    /// Optional array of table, schema spelling `pattern`.
    #[serde(default, rename = "pattern")]
    pattern: Vec<toml::Spanned<PatternRaw>>,
}

/// One `[[pattern]]` table. Unknown fields are errors; every problem is
/// reported with the pattern table file and line.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PatternRaw {
    /// Required match mode: `contains`, `prefix`, `suffix`, or `exact`.
    /// Matching is case-sensitive against the `names.h` identifier.
    #[serde(rename = "match")]
    how: String,
    /// Required non-empty text to match.
    text: String,
    /// Required category: `pickup` or `decor`. Enemies come from CON, never
    /// from a name pattern.
    category: String,
    /// Optional pickup kind (`ammo`, `weapon`, `health`, `armor`, `key`,
    /// `powerup`). Required when category = "pickup"; forbidden on decor.
    #[serde(default)]
    kind: Option<String>,
    /// Optional `red` | `blue` | `yellow`. Required when kind = "key";
    /// forbidden for other pickups and for decor.
    #[serde(default)]
    key_color: Option<String>,
    /// Optional decor group string, default `"fixture"` when omitted. Only
    /// valid on decor patterns; must be non-empty.
    #[serde(default)]
    group: Option<String>,
    /// Optional decor placement (`corner`, `wall`, `center`, `scatter`),
    /// default `scatter`. Only valid on decor patterns.
    #[serde(default)]
    placement: Option<String>,
    /// Optional decor blocking flag, default false. Only valid on decor rows.
    #[serde(default)]
    blocking: Option<bool>,
    /// Optional list of exact names this pattern must skip, default empty.
    /// An excluded name can still match a later pattern.
    #[serde(default)]
    exclude: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(body: &str) -> Vec<Pattern> {
        parse_patterns(&CatalogText {
            path: "patterns.toml",
            text: body,
        })
        .unwrap_or_else(|err| panic!("{err}"))
    }

    #[test]
    fn first_match_wins_and_exclude_is_exact() {
        let patterns = table(
            r#"
[[pattern]]
match = "contains"
text = "AMMO"
category = "pickup"
kind = "ammo"
exclude = ["AMMOBOX"]

[[pattern]]
match = "exact"
text = "AMMOBOX"
category = "decor"
group = "hud"
placement = "scatter"
blocking = false
"#,
        );
        assert!(patterns[0].matches("SHOTGUNAMMO"));
        assert!(!patterns[0].matches("AMMOBOX"));
        assert!(patterns[1].matches("AMMOBOX"));
        assert!(!patterns[0].matches("ammo"));
    }

    #[test]
    fn a_key_pattern_without_a_color_is_rejected() {
        let err = parse_patterns(&CatalogText {
            path: "patterns.toml",
            text: "[[pattern]]\nmatch = \"exact\"\ntext = \"ACCESSCARD\"\ncategory = \"pickup\"\nkind = \"key\"\n",
        })
        .unwrap_err();
        assert!(err.to_string().contains("key_color"), "{err}");
    }

    #[test]
    fn shipped_pattern_table_parses() {
        let text = include_str!("../../../../data/name-patterns.toml");
        let patterns = parse_patterns(&CatalogText {
            path: "data/name-patterns.toml",
            text,
        })
        .unwrap_or_else(|err| panic!("{err}"));
        assert!(patterns.len() > 10, "the shipped table should not be empty");
        assert!(patterns.iter().any(|pattern| pattern.text == "AMMO"));
        assert!(patterns.iter().any(|pattern| pattern.text == "ARMOR"));
    }
}
