//! CON actor / useractor reader for `init-catalog`.
//!
//! The syntax is the one `C_ParseCommand` implements in
//! `vendor-ref/eduke32/source/duke3d/src/gamedef.cpp` (the `CON_ACTOR` /
//! `CON_USERACTOR` case around line 3195, and `CON_DEFINE` around line 2876).
//! This is not a CON interpreter. It only pulls out the facts the draft
//! catalog needs: which tiles are enemies, and a strength number when one is
//! written as a decimal or a `define`.
//!
//! What the engine actually does, and what we copy:
//!
//! - `useractor <type> <tile> [strength] [action] [move] [flags...]` then a
//!   body until `enda`. The header stops at the first keyword
//!   (`C_GetKeyword() != -1`). Slot 0 of that header is strength
//!   (`game.cpp` comment `[0]=strength`).
//! - `type` is a define. `gamedef.cpp` warns that it must be 0, 1, or 2
//!   (`notenemy`, `enemy`, `enemystayput`) or those values with 4 added
//!   (`SFLAG_ROTFIXED`, "doesn't move"). Bit 0 or bit 1 sets `SFLAG_BADGUY`.
//!   Bit 1 also sets `SFLAG_BADGUYSTAYPUT`. A value above 6, or a value whose
//!   low two bits are both set (`j & 3 == 3`), is invalid.
//! - Classic `actor <tile> ...` does not set `SFLAG_BADGUY`. It is recorded
//!   so a later pattern can still classify the name, but it is not an enemy
//!   signal. Original GAME.CON is not in this checkout, so treating every
//!   `actor` as an enemy would be a guess.
//! - `eventloadactor` is the same header shape and does not set the badguy
//!   flags (the parser `continue`s before that assignment). We skip it.
//! - A `strength <value>` command in the body (`CON_STRENGTH`) overrides the
//!   positional number when the value resolves. `ends` ends a `state`, not
//!   the actor; only `enda` does.
//! - `include` / `#include` are not followed. The caller passes each file.
//!   Every `--con` file is parsed as one pool: defines are collected from all
//!   files first, resolved together (so a file may use a define from another
//!   file regardless of `--con` order), then actors are read with the
//!   combined table. `docs/decisions.md` records this.
//!
//! Keywords are the lowercase strings in `data/con-keywords.txt`, copied from
//! `vm_keywords[]`. The engine's `hash_find` is case-sensitive. We accept any
//! ASCII case so a draft is not dropped for capitalization; that difference
//! is recorded in `docs/decisions.md`.
//!
//! Strings end at the next `"`, matching the quote skip in `gamedef.cpp`
//! (around line 6052). There is no backslash escape. `//` and `/* */`
//! comments are skipped. Define values are decimal integers or another
//! define, not expressions: the pinned `names.h` has no expressions, and
//! this parser does not evaluate `1+2`. Cycles (including across files) are
//! errors that name the file and line of each define in the cycle.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use super::{CatalogError, CatalogProblem, CatalogText};

/// One `actor` or `useractor` header. The tile token is resolved later,
/// against `names.h` and the define table. Doing it here would mix two files.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ConActor {
    pub tile_token: String,
    pub line: u32,
    pub kind: ActorKind,
    /// Positional header strength, or a later `strength` command. `None`
    /// when the token was an action name or was absent. Not a guess.
    pub strength: Option<i32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ActorKind {
    /// Classic `actor`. Does not set `SFLAG_BADGUY`.
    Actor,
    /// `useractor` after the type check in `gamedef.cpp`.
    User {
        type_value: i32,
        enemy: bool,
        stayput: bool,
    },
}

impl ActorKind {
    pub(crate) fn is_enemy(self) -> bool {
        match self {
            ActorKind::Actor => false,
            ActorKind::User { enemy, .. } => enemy,
        }
    }
}

/// Single-file view of a parse, kept for the unit tests. Production callers
/// use [`parse_con_files`] so every `--con` file shares one define table.
#[cfg(test)]
#[derive(Clone, Debug)]
pub(crate) struct ConParse {
    pub actors: Vec<ConActor>,
    pub defines: BTreeMap<String, i32>,
    pub warnings: Vec<String>,
}

/// Where a winning `define` was written. `init-catalog` uses this as the
/// provenance source for a tile name that exists only in CON, not names.h.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DefineSource {
    pub path: String,
    pub line: u32,
}

/// All `--con` inputs parsed as one pool. Actors keep the path of the file
/// they came from for `source` and diagnostics. Errors name a file and line.
#[derive(Clone, Debug)]
pub(crate) struct ConFilesParse {
    pub actors: Vec<(String, ConActor)>,
    pub defines: BTreeMap<String, i32>,
    /// Location of the winning define for each resolved name. Sorted by name.
    pub define_sources: BTreeMap<String, DefineSource>,
    pub warnings: Vec<String>,
}

/// Parse one CON snippet. Errors name `text.path` and the line.
#[cfg(test)]
pub(crate) fn parse_con(text: &CatalogText<'_>) -> Result<ConParse, CatalogError> {
    let parsed = parse_con_files(std::slice::from_ref(text))?;
    Ok(ConParse {
        actors: parsed.actors.into_iter().map(|(_, actor)| actor).collect(),
        defines: parsed.defines,
        warnings: parsed.warnings,
    })
}

/// Parse every CON file together.
///
/// The flow has three phases because a define in one file may name a define
/// in another file, and the user's `--con` order (for example GAME.CON
/// before DEFS.CON and USER.CON, the order the engine's own includes appear
/// in) must not decide whether a reference resolves:
///
/// 1. Tokenize each file once and collect every raw `define` from every file
///    into one ordered list. Nothing is resolved yet.
/// 2. Resolve all names globally with repeated passes over that list. A name
///    reference may cross files and may chain through several defines. The
///    first definition in `--con` order wins duplicates; resolution itself
///    does not depend on which file came first. Unresolvable names and
///    cycles are errors.
/// 3. Read `actor` / `useractor` blocks in each file using the combined
///    resolved table, so strengths and tile names can use defines from any
///    input file.
pub(crate) fn parse_con_files(files: &[CatalogText<'_>]) -> Result<ConFilesParse, CatalogError> {
    // Phase 0: tokenize every file. Tokens stay alive for phases 1 and 3.
    let mut tokenized: Vec<(&CatalogText<'_>, Vec<Token>)> = Vec::with_capacity(files.len());
    for file in files {
        let tokens = tokenize(file)?;
        tokenized.push((file, tokens));
    }

    // Phase 1: collect raw define directives across all files in input order.
    let mut problems = Vec::new();
    let mut warnings = Vec::new();
    let mut raw_defines = Vec::new();
    for (file, tokens) in &tokenized {
        collect_raw_defines(file.path, tokens, &mut raw_defines, &mut problems);
    }
    if !problems.is_empty() {
        return Err(CatalogError::from_problems(problems));
    }

    // Phase 2: resolve the combined define pool, then compare duplicates and
    // report any cycle or unknown value. The first raw occurrence is the
    // winning definition (duplicates never replace it), so its path/line is
    // the provenance for the resolved name.
    let mut define_sources = BTreeMap::new();
    for entry in &raw_defines {
        define_sources
            .entry(entry.name.to_string())
            .or_insert_with(|| DefineSource {
                path: entry.path.to_string(),
                line: entry.line,
            });
    }
    let defines = resolve_defines(&raw_defines, &mut problems, &mut warnings);
    if !problems.is_empty() {
        return Err(CatalogError::from_problems(problems));
    }
    define_sources.retain(|name, _| defines.contains_key(name));

    // Phase 3: read actors with the full resolved table, so cross-file
    // defines work for actor tiles, useractor types, and strengths.
    let mut actors = Vec::new();
    for (file, tokens) in &tokenized {
        let file_actors = collect_actors(file.path, tokens, &defines, &mut problems, &mut warnings);
        for actor in file_actors {
            actors.push((file.path.to_string(), actor));
        }
    }
    if !problems.is_empty() {
        return Err(CatalogError::from_problems(problems));
    }
    Ok(ConFilesParse {
        actors,
        defines,
        define_sources,
        warnings,
    })
}

struct Token {
    text: String,
    line: u32,
}

fn tokenize(text: &CatalogText<'_>) -> Result<Vec<Token>, CatalogError> {
    let mut tokens = Vec::new();
    let mut problems = Vec::new();
    let chars: Vec<char> = text.text.chars().collect();
    let mut index = 0usize;
    let mut line = 1u32;

    while index < chars.len() {
        let ch = chars[index];
        if ch == '\n' {
            line = line.saturating_add(1);
            index += 1;
            continue;
        }
        if ch.is_ascii_whitespace() {
            index += 1;
            continue;
        }
        // Line comment. Checked before a token so `//` is not a word.
        if ch == '/' && chars.get(index + 1) == Some(&'/') {
            index += 2;
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }
        if ch == '/' && chars.get(index + 1) == Some(&'*') {
            let start_line = line;
            index += 2;
            let mut closed = false;
            while index < chars.len() {
                if chars[index] == '\n' {
                    line = line.saturating_add(1);
                    index += 1;
                    continue;
                }
                if chars[index] == '*' && chars.get(index + 1) == Some(&'/') {
                    index += 2;
                    closed = true;
                    break;
                }
                index += 1;
            }
            if !closed {
                problems.push(con_problem(text.path, start_line, "unclosed block comment"));
            }
            continue;
        }
        // Quote skip from gamedef.cpp: the string ends at the next `"`.
        // No backslash escape. The token is kept so a quoted word cannot
        // start an actor, and it is not a keyword.
        if ch == '"' {
            let start_line = line;
            let mut body = String::from("\"");
            index += 1;
            let mut closed = false;
            while index < chars.len() {
                let c = chars[index];
                if c == '\n' {
                    line = line.saturating_add(1);
                }
                body.push(c);
                index += 1;
                if c == '"' {
                    closed = true;
                    break;
                }
            }
            if !closed {
                problems.push(con_problem(text.path, start_line, "unclosed string"));
                break;
            }
            tokens.push(Token {
                text: body,
                line: start_line,
            });
            continue;
        }
        // `{` and `}` are keywords (`CON_LEFTBRACE` / `CON_RIGHTBRACE`).
        // The engine's `isaltok` would glue them to the next word and then
        // reject that. Splitting them is the form the keyword table expects.
        if ch == '{' || ch == '}' {
            tokens.push(Token {
                text: ch.to_string(),
                line,
            });
            index += 1;
            continue;
        }
        // `#define` / `#include` are single keyword-table entries. `#` is not
        // an `isaltok` character, so the engine skips it and sees `define`.
        // We keep the `#` attached so both spellings match the table.
        if ch == '#' {
            let start_line = line;
            let mut body = String::from("#");
            index += 1;
            while index < chars.len() && is_token_char(chars[index]) {
                if chars[index] == '/' && matches!(chars.get(index + 1), Some('/' | '*')) {
                    break;
                }
                body.push(chars[index]);
                index += 1;
            }
            tokens.push(Token {
                text: body,
                line: start_line,
            });
            continue;
        }
        if is_token_char(ch) {
            let start_line = line;
            let mut body = String::new();
            while index < chars.len() && is_token_char(chars[index]) {
                if chars[index] == '/' && matches!(chars.get(index + 1), Some('/' | '*')) {
                    break;
                }
                body.push(chars[index]);
                index += 1;
            }
            tokens.push(Token {
                text: body,
                line: start_line,
            });
            continue;
        }
        // A character the engine would skip (`+` between tokens, commas).
        // Standalone `+` is not a keyword. Skip it so `enemy + 4` does not
        // become one token; we do not evaluate that expression.
        index += 1;
    }

    if problems.is_empty() {
        Ok(tokens)
    } else {
        Err(CatalogError::from_problems(problems))
    }
}

/// Token characters from `isaltok` in `gamedef.cpp`, minus `{` `}` which are
/// split out above. `#` is handled before this. `+` is not an `isaltok`
/// character; it is included so `enemy+4` stays one token and fails the type
/// check instead of being read as type `enemy` and tile `4`.
fn is_token_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/' | '\\' | '*' | '+')
}

/// One raw `define NAME VALUE` directive, kept with its file and line until
/// the global resolution phase can turn VALUE into a number.
struct RawDefine<'a> {
    path: &'a str,
    line: u32,
    name: &'a str,
    value: &'a str,
}

/// Phase 1: scan one file's tokens and append its raw defines, in file order,
/// to the shared list. This does not resolve anything; a value may be a name
/// defined in a file that has not been visited yet.
fn collect_raw_defines<'a>(
    path: &'a str,
    tokens: &'a [Token],
    raw: &mut Vec<RawDefine<'a>>,
    problems: &mut Vec<CatalogProblem>,
) {
    let mut index = 0;
    while index < tokens.len() {
        if !is_define(&tokens[index].text) {
            index += 1;
            continue;
        }
        let line = tokens[index].line;
        let name = tokens.get(index + 1);
        let value = tokens.get(index + 2);
        match (name, value) {
            (Some(name), Some(value)) if !name.text.starts_with('"') => {
                raw.push(RawDefine {
                    path,
                    line,
                    name: &name.text,
                    value: &value.text,
                });
                index += 3;
            }
            _ => {
                problems.push(con_problem(
                    path,
                    line,
                    "define needs a name and a decimal value (expressions are not accepted)",
                ));
                index += 1;
            }
        }
    }
}

/// Phase 2: resolve the combined raw define list.
///
/// Definitions are split into winners and duplicates first. The first
/// occurrence in `--con` command-line order (then file order inside a file)
/// is the winner; the engine keeps the first value on a conflicting
/// redefinition and warns (`gamedef.cpp` CON_DEFINE). Only winners take part
/// in resolution, so the resolved value of a chain never depends on which
/// file or line was visited first. Repeated passes resolve chains of any
/// length, including across files.
///
/// Duplicates are compared after the winner table is complete, so a
/// redefinition written as another define (possibly from a third file) is
/// compared by its resolved number, not silently skipped. A duplicate with
/// the same value is quiet; a different value warns. Invalid values and
/// cycles are errors.
fn resolve_defines(
    raw: &[RawDefine<'_>],
    problems: &mut Vec<CatalogProblem>,
    warnings: &mut Vec<String>,
) -> BTreeMap<String, i32> {
    let mut seen_names = std::collections::BTreeSet::new();
    let mut winners: Vec<&RawDefine<'_>> = Vec::new();
    let mut duplicates: Vec<&RawDefine<'_>> = Vec::new();
    for entry in raw {
        if seen_names.insert(entry.name) {
            winners.push(entry);
        } else {
            duplicates.push(entry);
        }
    }

    let mut resolved: BTreeMap<String, i32> = BTreeMap::new();
    let mut pending = winners;
    let mut guard = pending.len() + 1;
    while !pending.is_empty() && guard > 0 {
        guard -= 1;
        let mut still = Vec::new();
        let mut progress = false;
        for entry in pending {
            if let Some(number) = resolve_value(entry.value, &resolved) {
                if !in_i32(number) {
                    problems.push(con_problem(
                        entry.path,
                        entry.line,
                        format!(
                            "define `{}` value {number} does not fit in an i32",
                            entry.name
                        ),
                    ));
                } else {
                    resolved.insert(entry.name.to_string(), number as i32);
                }
                progress = true;
            } else if looks_like_number(entry.value) {
                problems.push(con_problem(
                    entry.path,
                    entry.line,
                    format!(
                        "define `{}` value `{}` is not a decimal integer",
                        entry.name, entry.value
                    ),
                ));
                progress = true;
            } else {
                still.push(entry);
            }
        }
        if !progress {
            // Nothing resolved this pass. A cycle (possibly spanning files)
            // gets its own diagnostic naming every file and line in the
            // cycle; anything left that merely depends on the cycle keeps
            // the existing unknown-name message.
            let cycle_members = report_cycles(&still, problems);
            for entry in &still {
                if cycle_members.contains(entry.name) {
                    continue;
                }
                problems.push(con_problem(
                    entry.path,
                    entry.line,
                    format!(
                        "define `{}` value `{}` is not a decimal integer or a known define (expressions are not accepted)",
                        entry.name, entry.value
                    ),
                ));
            }
            break;
        }
        pending = still;
    }

    // Compare duplicates against the finished winner table. `resolve_value`
    // looks up another define in that table, so a redefinition such as
    // `define X Y` is compared correctly no matter where Y was defined.
    for entry in duplicates {
        if let Some(number) = resolve_value(entry.value, &resolved) {
            if let Some(kept) = resolved.get(entry.name).copied() {
                if i64::from(kept) != number {
                    warnings.push(format!(
                        "{}:{}: ignored redefinition of `{}` to {number} (kept {kept})",
                        entry.path, entry.line, entry.name
                    ));
                }
            }
        } else if looks_like_number(entry.value) {
            problems.push(con_problem(
                entry.path,
                entry.line,
                format!(
                    "define `{}` value `{}` is not a decimal integer",
                    entry.name, entry.value
                ),
            ));
        } else {
            problems.push(con_problem(
                entry.path,
                entry.line,
                format!(
                    "define `{}` value `{}` is not a decimal integer or a known define (expressions are not accepted)",
                    entry.name, entry.value
                ),
            ));
        }
    }
    resolved
}

/// Find define cycles among the still-pending winners and report one error
/// per cycle. Each pending define has at most one outgoing edge (its value is
/// either a decimal or another define name), so following values until a
/// name repeats finds every cycle in linear time. Returns the names in
/// cycles so the caller does not also emit a generic unknown-name error for
/// them; names that merely point into a cycle get the generic error.
fn report_cycles(
    pending: &[&RawDefine<'_>],
    problems: &mut Vec<CatalogProblem>,
) -> std::collections::BTreeSet<String> {
    let by_name: BTreeMap<&str, &RawDefine<'_>> =
        pending.iter().map(|entry| (entry.name, *entry)).collect();
    let mut done: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    let mut cycle_members: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    for start in pending {
        if done.contains(start.name) {
            continue;
        }
        let mut path: Vec<&RawDefine<'_>> = Vec::new();
        let mut current = start.name;
        loop {
            if done.contains(current) {
                break;
            }
            if let Some(position) = path.iter().position(|entry| entry.name == current) {
                let cycle = &path[position..];
                // Print the chain with the location of every member, so a
                // cycle spanning files names each file and line.
                let mut labels: Vec<String> = cycle
                    .iter()
                    .map(|entry| format!("`{}` ({}:{})", entry.name, entry.path, entry.line))
                    .collect();
                if let Some(first) = cycle.first() {
                    labels.push(format!("`{}` ({}:{})", first.name, first.path, first.line));
                    problems.push(con_problem(
                        first.path,
                        first.line,
                        format!("define cycle: {}", labels.join(" -> ")),
                    ));
                }
                for entry in cycle {
                    cycle_members.insert(entry.name.to_string());
                }
                break;
            }
            let Some(entry) = by_name.get(current).copied() else {
                break;
            };
            path.push(entry);
            current = entry.value;
        }
        for entry in path {
            done.insert(entry.name);
        }
    }
    cycle_members
}

fn resolve_value(value: &str, defines: &BTreeMap<String, i32>) -> Option<i64> {
    if let Some(number) = parse_decimal(value) {
        return Some(number);
    }
    defines.get(value).map(|number| i64::from(*number))
}

fn collect_actors(
    path: &str,
    tokens: &[Token],
    defines: &BTreeMap<String, i32>,
    problems: &mut Vec<CatalogProblem>,
    warnings: &mut Vec<String>,
) -> Vec<ConActor> {
    let mut actors = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        if is_include(&token.text) {
            let included = tokens
                .get(index + 1)
                .map(|next| next.text.trim_matches('"').to_string())
                .unwrap_or_else(|| "(missing path)".to_string());
            warnings.push(format!(
                "{path}:{}: `{included}` is included but not read; pass that file as --con",
                token.line
            ));
            index += 1;
            continue;
        }
        if is_word(&token.text, "eventloadactor") {
            // Same header shape, no badguy flags. Skip it so the tile token
            // is not mistaken for a later actor.
            index = skip_header(tokens, index + 1);
            continue;
        }
        let user = is_word(&token.text, "useractor");
        let actor = is_word(&token.text, "actor");
        if !user && !actor {
            index += 1;
            continue;
        }
        let line = token.line;
        let mut cursor = index + 1;
        let kind = if user {
            let Some(type_token) = tokens.get(cursor) else {
                problems.push(con_problem(
                    path,
                    line,
                    "useractor is missing a type and a tile",
                ));
                break;
            };
            cursor += 1;
            match resolve_user_type(&type_token.text, defines) {
                Ok(kind) => kind,
                Err(message) => {
                    problems.push(con_problem(path, type_token.line, message));
                    index = skip_header(tokens, cursor);
                    continue;
                }
            }
        } else {
            ActorKind::Actor
        };
        let Some(tile) = tokens.get(cursor) else {
            problems.push(con_problem(path, line, "actor is missing a tile name"));
            break;
        };
        if tile.text.starts_with('"') || is_keyword(&tile.text) {
            problems.push(con_problem(
                path,
                tile.line,
                format!("actor tile `{}` is not a name or a number", tile.text),
            ));
            index = cursor + 1;
            continue;
        }
        cursor += 1;
        // Header parameters until a keyword. The first one that resolves is
        // strength. Later ones are action / move / flags; we do not need them.
        let mut strength = None;
        while let Some(param) = tokens.get(cursor) {
            if is_keyword(&param.text) {
                break;
            }
            if strength.is_none() {
                strength = resolve_value(&param.text, defines)
                    .and_then(|number| i32::try_from(number).ok());
            }
            cursor += 1;
        }
        // Body: a `strength` command overrides the positional value. Stop at
        // `enda` or at the next actor header so a missing `enda` does not
        // swallow the following definition. `ends` is a state terminator.
        while let Some(body) = tokens.get(cursor) {
            if is_word(&body.text, "enda")
                || is_word(&body.text, "actor")
                || is_word(&body.text, "useractor")
                || is_word(&body.text, "eventloadactor")
            {
                break;
            }
            if is_word(&body.text, "strength") {
                match tokens.get(cursor + 1) {
                    Some(value) if !is_keyword(&value.text) => {
                        match resolve_value(&value.text, defines) {
                            Some(number) => match i32::try_from(number) {
                                Ok(number) => strength = Some(number),
                                Err(_) => problems.push(con_problem(
                                    path,
                                    value.line,
                                    format!("strength {number} does not fit in an i32"),
                                )),
                            },
                            None => warnings.push(format!(
                                "{path}:{}: strength `{}` is not a decimal or a define; tier stays at the default",
                                value.line, value.text
                            )),
                        }
                        cursor += 2;
                        continue;
                    }
                    _ => {
                        problems.push(con_problem(path, body.line, "strength is missing a value"));
                    }
                }
            }
            cursor += 1;
        }
        actors.push(ConActor {
            tile_token: tile.text.clone(),
            line,
            kind,
            strength,
        });
        if tokens
            .get(cursor)
            .is_some_and(|token| is_word(&token.text, "enda"))
        {
            cursor += 1;
        }
        index = cursor;
    }
    actors
}

fn skip_header(tokens: &[Token], mut cursor: usize) -> usize {
    while let Some(token) = tokens.get(cursor) {
        if is_keyword(&token.text) {
            break;
        }
        cursor += 1;
    }
    cursor
}

/// `gamedef.cpp`: invalid if `j > 6 || (j & 3) == 3`. Enemy if bit 0 or bit 1.
fn resolve_user_type(token: &str, defines: &BTreeMap<String, i32>) -> Result<ActorKind, String> {
    let value = if let Some(number) = resolve_value(token, defines) {
        number
    } else {
        // The warning text names these three. They are not labels in the
        // engine source; DEFS.CON (not in this checkout) is what usually
        // defines them. Accept the names so a snippet can say `useractor enemy`
        // without repeating the define. A real `define enemy N` wins, because
        // `resolve_value` checks the define table first.
        match token.to_ascii_lowercase().as_str() {
            "notenemy" => 0,
            "enemy" => 1,
            "enemystayput" => 2,
            _ => {
                return Err(format!(
                    "useractor type `{token}` is not 0, 1, 2, 4, 5, or 6 (notenemy, enemy, enemystayput, or those with 4 added). Expressions such as enemy+4 are not accepted"
                ));
            }
        }
    };
    if !(0..=6).contains(&value) || value & 3 == 3 {
        return Err(format!(
            "useractor type {value} is invalid (gamedef.cpp: must be 0, 1, 2, or those with 4 added; 3 and 7 are rejected)"
        ));
    }
    let value = value as i32;
    Ok(ActorKind::User {
        type_value: value,
        enemy: value & 3 != 0,
        stayput: value & 2 != 0,
    })
}

fn is_define(word: &str) -> bool {
    is_word(word, "define") || is_word(word, "#define")
}

fn is_include(word: &str) -> bool {
    is_word(word, "include")
        || is_word(word, "#include")
        || is_word(word, "includedefault")
        || is_word(word, "includeoptional")
}

fn is_word(word: &str, keyword: &str) -> bool {
    word.eq_ignore_ascii_case(keyword)
}

fn is_keyword(word: &str) -> bool {
    if word.starts_with('"') {
        return false;
    }
    let lower = word.to_ascii_lowercase();
    keywords().binary_search(&lower.as_str()).is_ok()
}

fn keywords() -> &'static [&'static str] {
    static CACHE: OnceLock<Vec<&'static str>> = OnceLock::new();
    CACHE.get_or_init(|| {
        // Comment lines are `# ` (hash, space) or a lone `#`. `#define` and
        // `#include` are keywords in the same file, so a blanket "skip #"
        // would drop them.
        let mut words: Vec<&str> = include_str!("../../../../data/con-keywords.txt")
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && *line != "#" && !line.starts_with("# "))
            .collect();
        words.sort_unstable();
        words.dedup();
        words
    })
}

fn parse_decimal(value: &str) -> Option<i64> {
    // A leading `+` is not a token character, so it never arrives here.
    // A leading `-` is included in the token (`isaltok` contains `-`).
    if value.is_empty() || !looks_like_number(value) {
        return None;
    }
    value.parse().ok()
}

fn looks_like_number(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

fn in_i32(value: i64) -> bool {
    i32::try_from(value).is_ok()
}

fn con_problem(path: &str, line: u32, message: impl Into<String>) -> CatalogProblem {
    CatalogProblem::new(path, Some(line), None, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(body: &str) -> ConParse {
        parse_con(&CatalogText {
            path: "actors.con",
            text: body,
        })
        .unwrap_or_else(|err| panic!("{err}"))
    }

    #[test]
    fn useractor_enemy_reads_type_and_positional_strength() {
        let parsed = parse("useractor enemy LIZTROOP 30 LIZWALK LIZRUN 0\nenda\n");
        assert_eq!(parsed.actors.len(), 1);
        let actor = &parsed.actors[0];
        assert_eq!(actor.tile_token, "LIZTROOP");
        assert_eq!(actor.strength, Some(30));
        assert!(actor.kind.is_enemy());
        assert!(matches!(
            actor.kind,
            ActorKind::User {
                type_value: 1,
                enemy: true,
                stayput: false,
            }
        ));
    }

    #[test]
    fn numeric_types_follow_the_badguy_bits() {
        let parsed = parse(
            "\
useractor 0 NOTENEMY 1
enda
useractor 2 STAY 80
enda
useractor 5 MOVED 10
enda
useractor 4 FIXED 10
enda
useractor 6 STAYFIXED 10
enda
",
        );
        let flags: Vec<bool> = parsed
            .actors
            .iter()
            .map(|actor| actor.kind.is_enemy())
            .collect();
        assert_eq!(flags, vec![false, true, true, false, true]);
    }

    #[test]
    fn classic_actor_is_not_an_enemy() {
        let parsed = parse("actor COLA 0\nenda\n");
        assert!(!parsed.actors[0].kind.is_enemy());
        assert_eq!(parsed.actors[0].strength, Some(0));
    }

    #[test]
    fn strength_command_overrides_the_positional_value() {
        let parsed = parse(
            "\
useractor enemy LIZTROOP 1
    strength 90
    ifcansee
enda
",
        );
        assert_eq!(parsed.actors[0].strength, Some(90));
    }

    #[test]
    fn define_and_comments_do_not_hide_the_actor() {
        let parsed = parse(
            "\
// a comment
define TROOPHP 40
/* block
   actor HIDDEN 1
*/
useractor enemy LIZTROOP TROOPHP
enda
#define ALSO 7
",
        );
        assert_eq!(parsed.defines.get("TROOPHP"), Some(&40));
        assert_eq!(parsed.defines.get("ALSO"), Some(&7));
        assert_eq!(parsed.actors.len(), 1);
        assert_eq!(parsed.actors[0].strength, Some(40));
        assert_eq!(parsed.actors[0].tile_token, "LIZTROOP");
    }

    #[test]
    fn include_is_a_warning_and_is_not_followed() {
        let parsed = parse("include GAME.CON\nactor ONLY 5\nenda\n");
        assert_eq!(parsed.actors.len(), 1);
        assert!(parsed
            .warnings
            .iter()
            .any(|warning| warning.contains("GAME.CON")));
    }

    #[test]
    fn invalid_useractor_type_is_an_error() {
        let err = parse_con(&CatalogText {
            path: "actors.con",
            text: "useractor 3 BROKEN 1\nenda\n",
        })
        .unwrap_err();
        assert!(err.to_string().contains("invalid"), "{err}");
    }

    #[test]
    fn keyword_list_contains_the_header_words() {
        for word in [
            "actor",
            "useractor",
            "strength",
            "enda",
            "define",
            "#define",
            "ifcansee",
        ] {
            assert!(is_keyword(word), "{word}");
        }
    }

    #[test]
    fn a_missing_enda_does_not_swallow_the_next_actor() {
        let parsed = parse("actor ONE 1\nactor TWO 2\n");
        assert_eq!(parsed.actors.len(), 2);
        assert_eq!(parsed.actors[1].tile_token, "TWO");
        assert_eq!(parsed.actors[1].strength, Some(2));
    }

    fn parse_files(files: &[(&str, &str)]) -> Result<ConFilesParse, CatalogError> {
        let texts: Vec<CatalogText<'_>> = files
            .iter()
            .map(|(path, text)| CatalogText { path, text })
            .collect();
        parse_con_files(&texts)
    }

    #[test]
    fn a_file_can_use_yes_and_no_defined_in_another_file() {
        // The common stock-CON shape: USER.CON uses NO/YES from DEFS.CON,
        // and the user may pass USER.CON before DEFS.CON.
        let parsed = parse_files(&[
            (
                "USER.CON",
                "\
define CAMERASDESTRUCTABLE NO
define FREEZERHURTOWNER YES
",
            ),
            (
                "DEFS.CON",
                "\
define NO 0
define YES 1
",
            ),
        ])
        .unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(parsed.defines.get("NO"), Some(&0));
        assert_eq!(parsed.defines.get("YES"), Some(&1));
        assert_eq!(parsed.defines.get("CAMERASDESTRUCTABLE"), Some(&0));
        assert_eq!(parsed.defines.get("FREEZERHURTOWNER"), Some(&1));
        assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    }

    #[test]
    fn cross_file_define_chains_resolve_in_any_file_order() {
        // A -> B (a.con), B -> C (b.con), C -> 7 (c.con). A is also used as
        // an actor strength in a.con, before any of the other files.
        let a = "define A B\nuseractor enemy LIZTROOP A\nenda\n";
        let b = "define B C\n";
        let c = "define C 7\n";
        for order in [
            [("a.con", a), ("b.con", b), ("c.con", c)],
            [("c.con", c), ("b.con", b), ("a.con", a)],
        ] {
            let parsed = parse_files(&order).unwrap_or_else(|err| panic!("{err}"));
            assert_eq!(parsed.defines.get("A"), Some(&7));
            assert_eq!(parsed.defines.get("B"), Some(&7));
            assert_eq!(parsed.defines.get("C"), Some(&7));
            assert_eq!(parsed.actors.len(), 1);
            assert_eq!(parsed.actors[0].1.strength, Some(7));
        }
    }

    #[test]
    fn a_define_cycle_across_files_names_the_files_and_lines() {
        let err = parse_files(&[
            ("a.con", "\n// a comment\ndefine A B\n"),
            ("b.con", "define B A\n"),
        ])
        .expect_err("a cycle must be rejected");
        let text = err.to_string();
        assert!(text.contains("cycle"), "{text}");
        assert!(text.contains("a.con:3"), "{text}");
        assert!(text.contains("b.con:1"), "{text}");
        assert!(text.contains("`A`"), "{text}");
        assert!(text.contains("`B`"), "{text}");
    }

    #[test]
    fn a_self_cycle_is_reported_as_a_cycle() {
        let err = parse_files(&[("self.con", "define LOOP LOOP\n")])
            .expect_err("a self-cycle must be rejected");
        let text = err.to_string();
        assert!(text.contains("cycle"), "{text}");
        assert!(text.contains("self.con:1"), "{text}");
    }

    #[test]
    fn an_unknown_define_keeps_the_existing_unresolvable_message() {
        let err = parse_files(&[
            ("a.con", "define ONE 1\n"),
            ("b.con", "define TWO MISSING\n"),
        ])
        .expect_err("an unknown define name must be rejected");
        let text = err.to_string();
        assert!(
            text.contains(
                "define `TWO` value `MISSING` is not a decimal integer or a known define (expressions are not accepted)"
            ),
            "{text}"
        );
        assert!(text.contains("b.con:1"), "{text}");
    }

    #[test]
    fn duplicates_across_files_keep_the_first_file_and_warn_only_when_different() {
        let same = parse_files(&[("a.con", "define YES 1\n"), ("b.con", "define YES 1\n")])
            .unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(same.defines.get("YES"), Some(&1));
        assert!(same.warnings.is_empty(), "{:?}", same.warnings);

        let different = parse_files(&[("a.con", "define YES 1\n"), ("b.con", "define YES 0\n")])
            .unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(different.defines.get("YES"), Some(&1));
        assert_eq!(different.warnings.len(), 1, "{:?}", different.warnings);
        let warning = &different.warnings[0];
        assert!(
            warning.contains("b.con:1: ignored redefinition"),
            "{warning}"
        );
        assert!(warning.contains("`YES` to 0 (kept 1)"), "{warning}");
    }

    #[test]
    fn a_redefinition_that_names_another_define_is_resolved_before_comparing() {
        // The duplicate `X VAL` in c.con appears before VAL's defining file
        // b.con. It must still resolve VAL to 2 and warn against kept X=5.
        let parsed = parse_files(&[
            ("a.con", "define X 5\n"),
            ("c.con", "define PAD 1\ndefine X VAL\n"),
            ("b.con", "define VAL 2\n"),
        ])
        .unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(parsed.defines.get("X"), Some(&5));
        assert_eq!(parsed.defines.get("VAL"), Some(&2));
        assert_eq!(parsed.warnings.len(), 1, "{:?}", parsed.warnings);
        let warning = &parsed.warnings[0];
        assert!(
            warning.contains("c.con:2: ignored redefinition"),
            "{warning}"
        );
        assert!(warning.contains("`X` to 2 (kept 5)"), "{warning}");
    }

    #[test]
    fn expressions_are_still_rejected_across_files() {
        let err = parse_files(&[("a.con", "define ONE 1\n"), ("b.con", "define SUM ONE+1\n")])
            .expect_err("expressions must be rejected");
        let text = err.to_string();
        assert!(
            text.contains(
                "define `SUM` value `ONE+1` is not a decimal integer or a known define (expressions are not accepted)"
            ),
            "{text}"
        );
        assert!(text.contains("b.con:1"), "{text}");

        let duplicate = parse_files(&[("a.con", "define ONE 1\n"), ("b.con", "define ONE 1+2\n")])
            .expect_err("a duplicate expression must be rejected, not silently ignored");
        let text = duplicate.to_string();
        assert!(text.contains("expressions are not accepted"), "{text}");
        assert!(text.contains("b.con:1"), "{text}");
    }
}
