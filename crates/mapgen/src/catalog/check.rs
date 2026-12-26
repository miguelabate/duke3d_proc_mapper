//! Semantic checks and the draft / strict completeness rules.
//!
//! Schema problems (bad ranges, unknown names, unknown room types) are always
//! errors. Completeness and placeholders follow [`CatalogMode`], unless
//! `--shareware` filtered the catalog: a gap after that filter is always an
//! error, because SPEC.md section 14.5 says the filter must fail with a clear
//! message rather than quietly generate from an empty set.
//!
//! A file that fails to parse contributes that parse error and is not also
//! blamed for every missing tier. A file that parses reports every bad entry
//! in it.

use super::names::{picnum_in_range, NameOrigin, NameTable};
use super::parse::{
    self, spanned_line, DecorRaw, DoorTileRaw, EnemyRaw, PickupRaw, SurfaceTileRaw,
};
use super::{
    default_room_budgets, Catalog, CatalogError, CatalogMode, CatalogProblem, Decor, DoorTile,
    Enemy, KeyColor, LoadOptions, Pickup, PickupKind, RoomBudget, RoomType, Shareware, SurfaceTile,
    Theme,
};

pub(crate) struct Sink {
    items: Vec<Item>,
}

struct Item {
    severity: Severity,
    problem: CatalogProblem,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Severity {
    Error,
    Warning,
}

impl Sink {
    pub(crate) fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub(crate) fn error(&mut self, problem: CatalogProblem) {
        self.items.push(Item {
            severity: Severity::Error,
            problem,
        });
    }

    pub(crate) fn warn(&mut self, problem: CatalogProblem) {
        self.items.push(Item {
            severity: Severity::Warning,
            problem,
        });
    }

    /// Completeness / placeholder rule. Draft warns; strict errors.
    fn rule(&mut self, mode: CatalogMode, problem: CatalogProblem) {
        match mode {
            CatalogMode::Draft => self.warn(problem),
            CatalogMode::Strict => self.error(problem),
        }
    }

    /// `--shareware` left a strict requirement unmet. Always an error.
    fn filtered_gap(&mut self, mut problem: CatalogProblem) {
        problem.message = format!("after --shareware, {}", problem.message);
        self.error(problem);
    }

    pub(crate) fn into_result<T>(self, value: T) -> Result<T, CatalogError> {
        let errors: Vec<_> = self
            .items
            .into_iter()
            .filter(|item| item.severity == Severity::Error)
            .map(|item| item.problem)
            .collect();
        if errors.is_empty() {
            Ok(value)
        } else {
            Err(CatalogError::from_problems(errors))
        }
    }

    pub(crate) fn finish(self, mut catalog: Catalog) -> Result<Catalog, CatalogError> {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        for item in self.items {
            match item.severity {
                Severity::Error => errors.push(item.problem),
                Severity::Warning => warnings.push(item.problem),
            }
        }
        if errors.is_empty() {
            catalog.warnings = warnings;
            Ok(catalog)
        } else {
            // A draft warning is still a problem the user should see when the
            // load fails for another reason. Prefix it so it is not mistaken
            // for a second hard error.
            for mut warning in warnings {
                warning.message = format!("warning: {}", warning.message);
                errors.push(warning);
            }
            Err(CatalogError::from_problems(errors))
        }
    }
}

pub(crate) struct InputFile<T> {
    pub path: String,
    pub body: FileBody<T>,
}

pub(crate) enum FileBody<T> {
    Absent,
    Failed,
    Parsed(T),
}

impl<T> InputFile<T> {
    pub(crate) fn absent(path: &str) -> Self {
        Self {
            path: path.to_string(),
            body: FileBody::Absent,
        }
    }

    pub(crate) fn failed(path: &str) -> Self {
        Self {
            path: path.to_string(),
            body: FileBody::Failed,
        }
    }

    pub(crate) fn parsed(path: &str, value: T) -> Self {
        Self {
            path: path.to_string(),
            body: FileBody::Parsed(value),
        }
    }
}

pub(crate) struct ParsedCatalog<'a> {
    pub themes: InputFile<parse::ThemesFile>,
    pub enemies: InputFile<parse::EnemiesFile>,
    pub pickups: InputFile<parse::PickupsFile>,
    pub decor: InputFile<parse::DecorFile>,
    pub rooms: InputFile<parse::RoomsFile>,
    pub names: &'a NameTable,
    pub names_origin: NameOrigin,
}

struct BuiltTheme {
    theme: Theme,
    line: u32,
    unfilled: Vec<Unfilled>,
}

struct Unfilled {
    field: String,
    line: Option<u32>,
    message: String,
}

struct Accepted<T> {
    value: T,
    line: u32,
    reviewed: bool,
    label: String,
}

struct ReviewMark {
    path: String,
    line: Option<u32>,
    label: String,
    reviewed: bool,
}

pub(crate) fn validate(
    parsed: &ParsedCatalog<'_>,
    options: &LoadOptions<'_>,
    sink: &mut Sink,
) -> Catalog {
    let themes = take_themes(&parsed.themes, sink);
    let enemies = take_enemies(&parsed.enemies, parsed.names, parsed.names_origin, sink);
    let pickups = take_pickups(&parsed.pickups, parsed.names, parsed.names_origin, sink);
    let decor = take_decor(&parsed.decor, parsed.names, parsed.names_origin, sink);
    let rooms = take_rooms(&parsed.rooms, sink);

    // Selection looks at every parsed theme, including ones `--shareware`
    // will drop, so "unknown theme" and "excluded by shareware" stay distinct.
    let selected = select_theme(&themes, &parsed.themes.path, options, sink);

    let keep_shareware = |flag: Shareware| !options.shareware_only || flag == Shareware::Yes;
    // Completeness still applies to every theme that survived `--shareware`.
    // `--theme` picks which theme is used; it does not excuse a broken sibling.
    // The reviewed check below is the one that follows "entry used".
    let kept_themes: Vec<&BuiltTheme> = themes
        .iter()
        .filter(|theme| keep_shareware(theme.theme.shareware))
        .collect();
    let kept_enemies: Vec<&Accepted<Enemy>> = enemies
        .iter()
        .filter(|enemy| keep_shareware(enemy.value.shareware))
        .collect();
    let kept_pickups: Vec<&Accepted<Pickup>> = pickups
        .iter()
        .filter(|pickup| keep_shareware(pickup.value.shareware))
        .collect();
    let kept_decor: Vec<&Accepted<Decor>> = decor
        .iter()
        .filter(|decor| keep_shareware(decor.value.shareware))
        .collect();

    emit_theme_rules(&parsed.themes, &themes, &kept_themes, options, sink);
    emit_enemy_rules(&parsed.enemies, &kept_enemies, options, sink);
    emit_pickup_rules(&parsed.pickups, &kept_pickups, options, sink);
    emit_decor_tile_height_warnings(&kept_decor, &parsed.decor.path, sink);
    emit_reviewed(
        &UsedEntries {
            themes: &themes,
            enemies: &kept_enemies,
            pickups: &kept_pickups,
            decor: &kept_decor,
            themes_path: &parsed.themes.path,
            enemies_path: &parsed.enemies.path,
            pickups_path: &parsed.pickups.path,
            decor_path: &parsed.decor.path,
            selected: selected.as_deref(),
        },
        options,
        sink,
    );

    Catalog {
        themes: kept_themes
            .into_iter()
            .map(|theme| theme.theme.clone())
            .collect(),
        enemies: kept_enemies
            .into_iter()
            .map(|enemy| enemy.value.clone())
            .collect(),
        pickups: kept_pickups
            .into_iter()
            .map(|pickup| pickup.value.clone())
            .collect(),
        decor: kept_decor
            .into_iter()
            .map(|decor| decor.value.clone())
            .collect(),
        rooms,
        warnings: Vec::new(),
        selected_theme: selected,
    }
}

fn emit_rule(sink: &mut Sink, options: &LoadOptions<'_>, problem: CatalogProblem) {
    if options.shareware_only {
        sink.filtered_gap(problem);
    } else {
        sink.rule(options.mode, problem);
    }
}

fn take_themes(file: &InputFile<parse::ThemesFile>, sink: &mut Sink) -> Vec<BuiltTheme> {
    let FileBody::Parsed(parsed) = &file.body else {
        return Vec::new();
    };
    let mut seen = Vec::new();
    let mut themes = Vec::new();
    for theme in &parsed.themes {
        let line = spanned_line(&parsed.text, theme.span().start);
        let raw = theme.get_ref();
        let name = raw.name.get_ref().trim();
        if name.is_empty() {
            sink.error(problem(
                &file.path,
                Some(spanned_line(&parsed.text, raw.name.span().start)),
                Some("name"),
                "theme name is empty",
            ));
            continue;
        }
        if seen.iter().any(|existing: &String| existing == name) {
            sink.error(problem(
                &file.path,
                Some(spanned_line(&parsed.text, raw.name.span().start)),
                Some("name"),
                format!("theme name `{name}` is already used"),
            ));
            continue;
        }
        seen.push(name.to_string());

        let shade = check_shade(
            *raw.shade_range.get_ref(),
            &file.path,
            spanned_line(&parsed.text, raw.shade_range.span().start),
            sink,
        );
        let mut unfilled = Vec::new();
        let mut tiles = TilePass {
            text: &parsed.text,
            path: &file.path,
            theme: name,
            theme_line: line,
            sink,
            unfilled: &mut unfilled,
        };
        let wall_tiles = take_surfaces(&raw.wall_tiles, "wall_tiles", &mut tiles);
        let floor_tiles = take_surfaces(&raw.floor_tiles, "floor_tiles", &mut tiles);
        let ceiling_tiles = take_surfaces(&raw.ceiling_tiles, "ceiling_tiles", &mut tiles);
        let door_tile = take_door(raw.door_tile.as_ref(), &mut tiles);
        for (index, group) in raw.decor_groups.iter().enumerate() {
            if group.is_empty() {
                sink.error(problem(
                    &file.path,
                    Some(line),
                    Some("decor_groups"),
                    format!("theme `{name}` decor_groups[{index}] is empty"),
                ));
            }
        }
        // A bad shade is already an error. Keep a stand-in so the theme name
        // can still be selected and its tile problems reported beside it.
        let shade_range = shade.unwrap_or((0, 0));
        themes.push(BuiltTheme {
            theme: Theme {
                name: name.to_string(),
                wall_tiles,
                floor_tiles,
                ceiling_tiles,
                door_tile,
                shade_range,
                decor_groups: raw.decor_groups.clone(),
                shareware: raw.shareware,
                reviewed: raw.reviewed,
                source: raw.source.clone(),
            },
            line,
            unfilled,
        });
    }
    themes
}

/// Shared borrows for one theme's tile lists. Keeps `take_surfaces` under
/// clippy's argument limit without hiding which file the errors name.
struct TilePass<'a> {
    text: &'a str,
    path: &'a str,
    theme: &'a str,
    theme_line: u32,
    sink: &'a mut Sink,
    unfilled: &'a mut Vec<Unfilled>,
}

fn take_surfaces(
    tiles: &[toml::Spanned<SurfaceTileRaw>],
    field: &'static str,
    pass: &mut TilePass<'_>,
) -> Vec<SurfaceTile> {
    let text = pass.text;
    let path = pass.path;
    let theme = pass.theme;
    let theme_line = pass.theme_line;
    if tiles.is_empty() {
        pass.unfilled.push(Unfilled {
            field: field.to_string(),
            line: Some(theme_line),
            message: format!("theme `{theme}` {field} is missing or empty"),
        });
        return Vec::new();
    }
    let mut filled = Vec::new();
    for (index, tile) in tiles.iter().enumerate() {
        let raw = tile.get_ref();
        let tile_line = spanned_line(text, tile.span().start);
        let indexed = format!("{field}[{index}]");
        if let Some(surface) =
            classify_surface(raw, text, path, theme, &indexed, tile_line, pass.sink)
        {
            filled.push(surface);
        } else if is_placeholder(raw.placeholder.as_ref().map(|flag| *flag.get_ref())) {
            let line = raw
                .placeholder
                .as_ref()
                .map(|flag| spanned_line(text, flag.span().start))
                .unwrap_or(tile_line);
            pass.unfilled.push(Unfilled {
                field: indexed,
                line: Some(line),
                message: format!(
                    "theme `{theme}` {field}[{index}] is a placeholder (placeholder = true); strict generation refuses it"
                ),
            });
        }
    }
    filled
}

fn take_door(
    door: Option<&toml::Spanned<DoorTileRaw>>,
    pass: &mut TilePass<'_>,
) -> Option<DoorTile> {
    let text = pass.text;
    let path = pass.path;
    let theme = pass.theme;
    let theme_line = pass.theme_line;
    let sink = &mut *pass.sink;
    let unfilled = &mut *pass.unfilled;
    let Some(door) = door else {
        unfilled.push(Unfilled {
            field: "door_tile".to_string(),
            line: Some(theme_line),
            message: format!("theme `{theme}` door_tile is missing"),
        });
        return None;
    };
    let raw = door.get_ref();
    let tile_line = spanned_line(text, door.span().start);
    if let Some(tile) = classify_door(raw, text, path, theme, tile_line, sink) {
        return Some(tile);
    }
    if is_placeholder(raw.placeholder.as_ref().map(|flag| *flag.get_ref())) {
        let line = raw
            .placeholder
            .as_ref()
            .map(|flag| spanned_line(text, flag.span().start))
            .unwrap_or(tile_line);
        unfilled.push(Unfilled {
            field: "door_tile".to_string(),
            line: Some(line),
            message: format!(
                "theme `{theme}` door_tile is a placeholder (placeholder = true); strict generation refuses it"
            ),
        });
    }
    None
}

fn is_placeholder(flag: Option<bool>) -> bool {
    flag.unwrap_or(false)
}

/// A filled tile, or `None` when the entry is a placeholder or was rejected.
fn classify_surface(
    raw: &SurfaceTileRaw,
    text: &str,
    path: &str,
    theme: &str,
    field: &str,
    tile_line: u32,
    sink: &mut Sink,
) -> Option<SurfaceTile> {
    let note_line = spanned_line(text, raw.note.span().start);
    if !note_ok(raw.note.get_ref(), path, note_line, theme, field, sink) {
        return None;
    }
    let placeholder = is_placeholder(raw.placeholder.as_ref().map(|flag| *flag.get_ref()));
    if let Some(picnum) = &raw.picnum {
        check_picnum_field(
            *picnum.get_ref(),
            path,
            spanned_line(text, picnum.span().start),
            theme,
            field,
            sink,
        )?;
        // A present picnum that is out of range already returned. Re-read it
        // only when we are going to keep the tile.
    }
    if placeholder {
        if let Some(weight) = &raw.weight {
            // A draft tile can still carry an illegal weight. That is a
            // schema error, not a placeholder warning.
            let _ = require_weight(
                weight.get_ref().0,
                path,
                spanned_line(text, weight.span().start),
                theme,
                field,
                sink,
            );
        }
        return None;
    }
    let Some(picnum) = &raw.picnum else {
        sink.error(problem(
            path,
            Some(tile_line),
            Some("picnum"),
            format!(
                "theme `{theme}` {field} needs a picnum, or placeholder = true (picnum = 0 is a real tile, not a draft marker)"
            ),
        ));
        return None;
    };
    let picnum = picnum_in_range(*picnum.get_ref())?;
    let weight = match &raw.weight {
        Some(weight) => require_weight(
            weight.get_ref().0,
            path,
            spanned_line(text, weight.span().start),
            theme,
            field,
            sink,
        )?,
        None => 1.0,
    };
    Some(SurfaceTile {
        picnum,
        note: raw.note.get_ref().trim().to_string(),
        weight,
    })
}

fn classify_door(
    raw: &DoorTileRaw,
    text: &str,
    path: &str,
    theme: &str,
    tile_line: u32,
    sink: &mut Sink,
) -> Option<DoorTile> {
    let note_line = spanned_line(text, raw.note.span().start);
    if !note_ok(
        raw.note.get_ref(),
        path,
        note_line,
        theme,
        "door_tile",
        sink,
    ) {
        return None;
    }
    let placeholder = is_placeholder(raw.placeholder.as_ref().map(|flag| *flag.get_ref()));
    if let Some(picnum) = &raw.picnum {
        check_picnum_field(
            *picnum.get_ref(),
            path,
            spanned_line(text, picnum.span().start),
            theme,
            "door_tile",
            sink,
        )?;
    }
    if placeholder {
        return None;
    }
    let Some(picnum) = &raw.picnum else {
        sink.error(problem(
            path,
            Some(tile_line),
            Some("picnum"),
            format!(
                "theme `{theme}` door_tile needs a picnum, or placeholder = true (picnum = 0 is a real tile, not a draft marker)"
            ),
        ));
        return None;
    };
    let picnum = picnum_in_range(*picnum.get_ref())?;
    Some(DoorTile {
        picnum,
        note: raw.note.get_ref().trim().to_string(),
    })
}

fn note_ok(note: &str, path: &str, line: u32, theme: &str, field: &str, sink: &mut Sink) -> bool {
    if note.trim().is_empty() {
        sink.error(problem(
            path,
            Some(line),
            Some("note"),
            format!("theme `{theme}` {field} note is empty (a raw picnum must have a note)"),
        ));
        return false;
    }
    true
}

/// `Ok(())`-style: `None` means the picnum is illegal and an error was recorded.
fn check_picnum_field(
    value: i64,
    path: &str,
    line: u32,
    theme: &str,
    field: &str,
    sink: &mut Sink,
) -> Option<()> {
    if picnum_in_range(value).is_some() {
        return Some(());
    }
    sink.error(problem(
        path,
        Some(line),
        Some("picnum"),
        format!(
            "theme `{theme}` {field} picnum {value} is outside 0..{} (MAXTILES)",
            crate::mapfile::MAX_TILES
        ),
    ));
    None
}

fn require_weight(
    value: f64,
    path: &str,
    line: u32,
    owner: &str,
    field: &str,
    sink: &mut Sink,
) -> Option<f64> {
    if value.is_finite() && value > 0.0 {
        return Some(value);
    }
    sink.error(problem(
        path,
        Some(line),
        Some("weight"),
        format!("{owner} {field}: weight must be a finite number > 0, got {value}"),
    ));
    None
}

fn check_shade(range: [i64; 2], path: &str, line: u32, sink: &mut Sink) -> Option<(i8, i8)> {
    // Sector shade is an i8 (`docs/verify.md`, ceilingshade / floorshade).
    // A range that cannot be stored is an out-of-range value, not a draft gap.
    let min = match i8::try_from(range[0]) {
        Ok(value) => Some(value),
        Err(_) => {
            sink.error(problem(
                path,
                Some(line),
                Some("shade_range"),
                format!(
                    "shade_range min {} does not fit in an i8 sector shade (-128..=127)",
                    range[0]
                ),
            ));
            None
        }
    };
    let max = match i8::try_from(range[1]) {
        Ok(value) => Some(value),
        Err(_) => {
            sink.error(problem(
                path,
                Some(line),
                Some("shade_range"),
                format!(
                    "shade_range max {} does not fit in an i8 sector shade (-128..=127)",
                    range[1]
                ),
            ));
            None
        }
    };
    match (min, max) {
        (Some(min), Some(max)) if min <= max => Some((min, max)),
        (Some(_), Some(_)) => {
            sink.error(problem(
                path,
                Some(line),
                Some("shade_range"),
                format!(
                    "shade_range must be ordered (min <= max), got [{}, {}]",
                    range[0], range[1]
                ),
            ));
            None
        }
        _ => None,
    }
}

fn take_enemies(
    file: &InputFile<parse::EnemiesFile>,
    names: &NameTable,
    origin: NameOrigin,
    sink: &mut Sink,
) -> Vec<Accepted<Enemy>> {
    let FileBody::Parsed(parsed) = &file.body else {
        return Vec::new();
    };
    let mut enemies = Vec::new();
    for (index, enemy) in parsed.enemies.iter().enumerate() {
        if let Some(accepted) = take_enemy(
            enemy.get_ref(),
            &parsed.text,
            &file.path,
            index,
            names,
            origin,
            sink,
        ) {
            enemies.push(accepted);
        }
    }
    enemies
}

fn take_enemy(
    raw: &EnemyRaw,
    text: &str,
    path: &str,
    index: usize,
    names: &NameTable,
    origin: NameOrigin,
    sink: &mut Sink,
) -> Option<Accepted<Enemy>> {
    // Every field is checked, even after an earlier one failed, so one entry
    // can report a bad tier and a bad weight together.
    let line = spanned_line(text, raw.name.span().start);
    let name = raw.name.get_ref().trim();
    let label = if name.is_empty() {
        format!("enemy[{index}]")
    } else {
        format!("enemy `{name}`")
    };
    let picnum = resolve_sprite(names, origin, name, path, line, &label, sink);
    let tier = ranged_u8(
        *raw.tier.get_ref(),
        1,
        5,
        "tier must be from 1 to 5",
        &mut RangeAt {
            path,
            line: spanned_line(text, raw.tier.span().start),
            field: "tier",
            label: &label,
            sink,
        },
    );
    let min_difficulty = ranged_u8(
        *raw.min_difficulty.get_ref(),
        1,
        5,
        "min_difficulty must be from 1 to 5",
        &mut RangeAt {
            path,
            line: spanned_line(text, raw.min_difficulty.span().start),
            field: "min_difficulty",
            label: &label,
            sink,
        },
    );
    let weight = require_weight(
        raw.weight.get_ref().0,
        path,
        spanned_line(text, raw.weight.span().start),
        &label,
        "weight",
        sink,
    );
    let clearance = check_clearance(
        *raw.clearance.get_ref(),
        path,
        spanned_line(text, raw.clearance.span().start),
        &label,
        sink,
    );
    let room_types = parse_room_list(
        raw.room_types.get_ref(),
        path,
        spanned_line(text, raw.room_types.span().start),
        &label,
        sink,
    );
    let max_per_map = match &raw.max_per_map {
        None => Some(None),
        Some(value) => check_max_per_map(
            *value.get_ref(),
            path,
            spanned_line(text, value.span().start),
            &label,
            sink,
        )
        .map(Some),
    };
    Some(Accepted {
        value: Enemy {
            name: name.to_string(),
            picnum: picnum?,
            tier: tier?,
            min_difficulty: min_difficulty?,
            weight: weight?,
            clearance: clearance?,
            room_types: room_types?,
            max_per_map: max_per_map?,
            shareware: raw.shareware,
            reviewed: raw.reviewed,
            source: raw.source.clone(),
        },
        line,
        reviewed: raw.reviewed,
        label,
    })
}

fn take_pickups(
    file: &InputFile<parse::PickupsFile>,
    names: &NameTable,
    origin: NameOrigin,
    sink: &mut Sink,
) -> Vec<Accepted<Pickup>> {
    let FileBody::Parsed(parsed) = &file.body else {
        return Vec::new();
    };
    let mut pickups = Vec::new();
    for (index, pickup) in parsed.pickups.iter().enumerate() {
        if let Some(accepted) = take_pickup(
            pickup.get_ref(),
            &parsed.text,
            &file.path,
            index,
            names,
            origin,
            sink,
        ) {
            pickups.push(accepted);
        }
    }
    pickups
}

fn take_pickup(
    raw: &PickupRaw,
    text: &str,
    path: &str,
    index: usize,
    names: &NameTable,
    origin: NameOrigin,
    sink: &mut Sink,
) -> Option<Accepted<Pickup>> {
    let line = spanned_line(text, raw.name.span().start);
    let name = raw.name.get_ref().trim();
    let label = if name.is_empty() {
        format!("pickup[{index}]")
    } else {
        format!("pickup `{name}`")
    };
    let picnum = resolve_sprite(names, origin, name, path, line, &label, sink);
    let kind_line = spanned_line(text, raw.kind.span().start);
    let kind = match PickupKind::parse(raw.kind.get_ref()) {
        Some(kind) => Some(kind),
        None => {
            sink.error(problem(
                path,
                Some(kind_line),
                Some("kind"),
                format!(
                    "{label}: unknown pickup kind `{}` (expected ammo, weapon, health, armor, key, or powerup)",
                    raw.kind.get_ref()
                ),
            ));
            None
        }
    };
    // key_color is checked even when `kind` did not parse, so a bad kind and a
    // stray key_color are both reported. A missing color is only an error once
    // we know the kind is `key`.
    let key_color = match kind {
        Some(parsed) => take_key_color(raw, text, path, &label, parsed, sink),
        None => {
            if let Some(color) = &raw.key_color {
                if KeyColor::parse(color.get_ref()).is_none() {
                    sink.error(problem(
                        path,
                        Some(spanned_line(text, color.span().start)),
                        Some("key_color"),
                        format!(
                            "{label}: unknown key_color `{}` (expected red, blue, or yellow)",
                            color.get_ref()
                        ),
                    ));
                }
            }
            None
        }
    };
    let weight = require_weight(
        raw.weight.get_ref().0,
        path,
        spanned_line(text, raw.weight.span().start),
        &label,
        "weight",
        sink,
    );
    let room_types = parse_room_list(
        raw.room_types.get_ref(),
        path,
        spanned_line(text, raw.room_types.span().start),
        &label,
        sink,
    );
    Some(Accepted {
        value: Pickup {
            name: name.to_string(),
            picnum: picnum?,
            kind: kind?,
            weight: weight?,
            scarcity_with_difficulty: raw.scarcity_with_difficulty,
            room_types: room_types?,
            key_color: key_color?,
            unique_per_map: raw.unique_per_map,
            shareware: raw.shareware,
            reviewed: raw.reviewed,
            source: raw.source.clone(),
        },
        line,
        reviewed: raw.reviewed,
        label,
    })
}

fn take_key_color(
    raw: &PickupRaw,
    text: &str,
    path: &str,
    label: &str,
    kind: PickupKind,
    sink: &mut Sink,
) -> Option<Option<KeyColor>> {
    match (&raw.key_color, kind) {
        (None, PickupKind::Key) => {
            sink.error(problem(
                path,
                Some(spanned_line(text, raw.kind.span().start)),
                Some("key_color"),
                format!("{label}: kind = \"key\" requires key_color (red, blue, or yellow)"),
            ));
            None
        }
        (Some(color), PickupKind::Key) => match KeyColor::parse(color.get_ref()) {
            Some(color) => Some(Some(color)),
            None => {
                sink.error(problem(
                    path,
                    Some(spanned_line(text, color.span().start)),
                    Some("key_color"),
                    format!(
                        "{label}: unknown key_color `{}` (expected red, blue, or yellow)",
                        color.get_ref()
                    ),
                ));
                None
            }
        },
        (Some(color), _) => {
            sink.error(problem(
                path,
                Some(spanned_line(text, color.span().start)),
                Some("key_color"),
                format!("{label}: key_color is only valid when kind = \"key\""),
            ));
            None
        }
        (None, _) => Some(None),
    }
}

fn take_decor(
    file: &InputFile<parse::DecorFile>,
    names: &NameTable,
    origin: NameOrigin,
    sink: &mut Sink,
) -> Vec<Accepted<Decor>> {
    let FileBody::Parsed(parsed) = &file.body else {
        return Vec::new();
    };
    let mut decor = Vec::new();
    for (index, entry) in parsed.decor.iter().enumerate() {
        if let Some(accepted) = take_one_decor(
            entry.get_ref(),
            &parsed.text,
            &file.path,
            index,
            names,
            origin,
            sink,
        ) {
            decor.push(accepted);
        }
    }
    decor
}

fn take_one_decor(
    raw: &DecorRaw,
    text: &str,
    path: &str,
    index: usize,
    names: &NameTable,
    origin: NameOrigin,
    sink: &mut Sink,
) -> Option<Accepted<Decor>> {
    let line = spanned_line(text, raw.name.span().start);
    let name = raw.name.get_ref().trim();
    let label = if name.is_empty() {
        format!("decor[{index}]")
    } else {
        format!("decor `{name}`")
    };
    let picnum = resolve_sprite(names, origin, name, path, line, &label, sink);
    let group = raw.group.get_ref().trim();
    let group = if group.is_empty() {
        sink.error(problem(
            path,
            Some(spanned_line(text, raw.group.span().start)),
            Some("group"),
            format!("{label}: group is empty"),
        ));
        None
    } else {
        Some(group.to_string())
    };
    let placement = match parse::placement_from(raw.placement.get_ref()) {
        Some(placement) => Some(placement),
        None => {
            sink.error(problem(
                path,
                Some(spanned_line(text, raw.placement.span().start)),
                Some("placement"),
                format!(
                    "{label}: unknown placement `{}` (expected corner, wall, center, or scatter)",
                    raw.placement.get_ref()
                ),
            ));
            None
        }
    };
    let weight = require_weight(
        raw.weight.get_ref().0,
        path,
        spanned_line(text, raw.weight.span().start),
        &label,
        "weight",
        sink,
    );
    let clearance = check_clearance(
        *raw.clearance.get_ref(),
        path,
        spanned_line(text, raw.clearance.span().start),
        &label,
        sink,
    );
    let tile_height = match &raw.tile_height {
        None => Some(None),
        Some(value) => check_tile_height(
            *value.get_ref(),
            path,
            spanned_line(text, value.span().start),
            &label,
            sink,
        )
        .map(Some),
    };
    let room_types = match &raw.room_types {
        None => Some(Vec::new()),
        Some(list) => parse_room_list(
            list.get_ref(),
            path,
            spanned_line(text, list.span().start),
            &label,
            sink,
        ),
    };
    Some(Accepted {
        value: Decor {
            name: name.to_string(),
            picnum: picnum?,
            group: group?,
            placement: placement?,
            weight: weight?,
            clearance: clearance?,
            blocking: *raw.blocking.get_ref(),
            tile_height: tile_height?,
            room_types: room_types?,
            shareware: raw.shareware,
            reviewed: raw.reviewed,
            source: raw.source.clone(),
        },
        line,
        reviewed: raw.reviewed,
        label,
    })
}

fn take_rooms(file: &InputFile<parse::RoomsFile>, sink: &mut Sink) -> Vec<RoomBudget> {
    let mut budgets = default_room_budgets();
    let FileBody::Parsed(parsed) = &file.body else {
        return budgets;
    };
    // Unknown names are reported here, before overrides, so a bad name and a
    // bad budget on a later row both appear. `apply_room_overrides` skips
    // names that did not parse and does not emit that error again.
    for room in &parsed.room_types {
        let raw = room.get_ref();
        let name = raw.name.get_ref().trim();
        if RoomType::parse(name).is_none() {
            sink.error(problem(
                &file.path,
                Some(spanned_line(&parsed.text, raw.name.span().start)),
                Some("name"),
                format!("unknown room type `{name}`"),
            ));
        }
    }
    apply_room_overrides(parsed, &file.path, &mut budgets, sink);
    budgets
}

fn apply_room_overrides(
    parsed: &parse::RoomsFile,
    path: &str,
    budgets: &mut [RoomBudget],
    sink: &mut Sink,
) {
    let mut seen = Vec::new();
    for room in &parsed.room_types {
        let raw = room.get_ref();
        let name = raw.name.get_ref().trim();
        let room_type = RoomType::parse(name);
        let duplicate = room_type.is_some_and(|room_type| seen.contains(&room_type));
        if duplicate {
            sink.error(problem(
                path,
                Some(spanned_line(&parsed.text, raw.name.span().start)),
                Some("name"),
                format!("room type `{name}` is already defined"),
            ));
        } else if let Some(room_type) = room_type {
            seen.push(room_type);
        }
        // Budgets are checked even when the name is unknown, so one row can
        // report both problems. An unknown name was already recorded.
        let enemy_budget = check_budget(
            *raw.enemy_budget.get_ref(),
            path,
            spanned_line(&parsed.text, raw.enemy_budget.span().start),
            "enemy_budget",
            name,
            sink,
        );
        let pickup_budget = check_budget(
            *raw.pickup_budget.get_ref(),
            path,
            spanned_line(&parsed.text, raw.pickup_budget.span().start),
            "pickup_budget",
            name,
            sink,
        );
        let decor_budget = check_budget(
            *raw.decor_budget.get_ref(),
            path,
            spanned_line(&parsed.text, raw.decor_budget.span().start),
            "decor_budget",
            name,
            sink,
        );
        let preferred = parse_kinds(
            &raw.preferred_kinds,
            path,
            spanned_line(&parsed.text, room.span().start),
            name,
            sink,
        );
        let (
            Some(room_type),
            Some(enemy_budget),
            Some(pickup_budget),
            Some(decor_budget),
            Some(preferred_kinds),
        ) = (
            room_type,
            enemy_budget,
            pickup_budget,
            decor_budget,
            preferred,
        )
        else {
            continue;
        };
        if duplicate {
            continue;
        }
        if let Some(slot) = budgets
            .iter_mut()
            .find(|budget| budget.room_type == room_type)
        {
            slot.enemy_budget = enemy_budget;
            slot.pickup_budget = pickup_budget;
            slot.decor_budget = decor_budget;
            slot.preferred_kinds = preferred_kinds;
        }
    }
}

fn check_budget(
    range: [i64; 2],
    path: &str,
    line: u32,
    field: &'static str,
    room: &str,
    sink: &mut Sink,
) -> Option<(u32, u32)> {
    let min = budget_end(range[0], path, line, field, room, "min", sink)?;
    let max = budget_end(range[1], path, line, field, room, "max", sink)?;
    if min > max {
        sink.error(problem(
            path,
            Some(line),
            Some(field),
            format!("room type `{room}` {field} must be ordered (min <= max), got [{min}, {max}]"),
        ));
        return None;
    }
    Some((min, max))
}

fn budget_end(
    value: i64,
    path: &str,
    line: u32,
    field: &str,
    room: &str,
    which: &str,
    sink: &mut Sink,
) -> Option<u32> {
    if value < 0 {
        sink.error(problem(
            path,
            Some(line),
            Some(field),
            format!("room type `{room}` {field} {which} must be >= 0, got {value}"),
        ));
        return None;
    }
    match u32::try_from(value) {
        Ok(value) => Some(value),
        Err(_) => {
            sink.error(problem(
                path,
                Some(line),
                Some(field),
                format!("room type `{room}` {field} {which} does not fit in a u32, got {value}"),
            ));
            None
        }
    }
}

fn parse_kinds(
    kinds: &[String],
    path: &str,
    line: u32,
    room: &str,
    sink: &mut Sink,
) -> Option<Vec<PickupKind>> {
    let mut ok = true;
    let mut parsed = Vec::new();
    for kind in kinds {
        match PickupKind::parse(kind) {
            Some(kind) => parsed.push(kind),
            None => {
                ok = false;
                sink.error(problem(
                    path,
                    Some(line),
                    Some("preferred_kinds"),
                    format!("room type `{room}`: unknown pickup kind `{kind}`"),
                ));
            }
        }
    }
    if ok {
        Some(parsed)
    } else {
        None
    }
}

fn resolve_sprite(
    names: &NameTable,
    origin: NameOrigin,
    name: &str,
    path: &str,
    line: u32,
    label: &str,
    sink: &mut Sink,
) -> Option<crate::units::PicNum> {
    if name.is_empty() {
        sink.error(problem(
            path,
            Some(line),
            Some("name"),
            format!("{label}: name is empty"),
        ));
        return None;
    }
    match names.get(name) {
        Some(resolved) => Some(resolved.picnum),
        None => {
            let message = match origin {
                NameOrigin::None => format!(
                    "{label}: name `{name}` cannot be resolved; pass --names-h or provide names.resolved.toml"
                ),
                NameOrigin::NamesH | NameOrigin::Resolved => {
                    format!("{label}: name `{name}` is not in the name table")
                }
            };
            sink.error(problem(path, Some(line), Some("name"), message));
            None
        }
    }
}

struct RangeAt<'a> {
    path: &'a str,
    line: u32,
    field: &'static str,
    label: &'a str,
    sink: &'a mut Sink,
}

fn ranged_u8(value: i64, min: i64, max: i64, what: &str, at: &mut RangeAt<'_>) -> Option<u8> {
    if (min..=max).contains(&value) {
        return u8::try_from(value).ok();
    }
    at.sink.error(problem(
        at.path,
        Some(at.line),
        Some(at.field),
        format!("{}: {what}, got {value}", at.label),
    ));
    None
}

fn check_clearance(value: i64, path: &str, line: u32, label: &str, sink: &mut Sink) -> Option<i32> {
    if value < 0 {
        sink.error(problem(
            path,
            Some(line),
            Some("clearance"),
            format!("{label}: clearance must be >= 0, got {value}"),
        ));
        return None;
    }
    match i32::try_from(value) {
        Ok(value) => Some(value),
        Err(_) => {
            sink.error(problem(
                path,
                Some(line),
                Some("clearance"),
                format!("{label}: clearance does not fit in a Build coordinate, got {value}"),
            ));
            None
        }
    }
}

/// `tile_height` is an ART pixel height (`tilesiz[picnum].y`, an i16 in the
/// Build tile table), so it must be in `1..=i16::MAX`.
fn check_tile_height(
    value: i64,
    path: &str,
    line: u32,
    label: &str,
    sink: &mut Sink,
) -> Option<u32> {
    if !(1..=i64::from(i16::MAX)).contains(&value) {
        sink.error(problem(
            path,
            Some(line),
            Some("tile_height"),
            format!(
                "{label}: tile_height must be an ART pixel height from 1 to {}, got {value}",
                i16::MAX
            ),
        ));
        return None;
    }
    Some(value as u32)
}

fn check_max_per_map(
    value: i64,
    path: &str,
    line: u32,
    label: &str,
    sink: &mut Sink,
) -> Option<u32> {
    if value < 1 {
        sink.error(problem(
            path,
            Some(line),
            Some("max_per_map"),
            format!("{label}: max_per_map must be >= 1, got {value}"),
        ));
        return None;
    }
    match u32::try_from(value) {
        Ok(value) => Some(value),
        Err(_) => {
            sink.error(problem(
                path,
                Some(line),
                Some("max_per_map"),
                format!("{label}: max_per_map does not fit in a u32, got {value}"),
            ));
            None
        }
    }
}

fn parse_room_list(
    names: &[String],
    path: &str,
    line: u32,
    label: &str,
    sink: &mut Sink,
) -> Option<Vec<RoomType>> {
    let mut ok = true;
    let mut rooms = Vec::new();
    for name in names {
        match RoomType::parse(name) {
            Some(room) => rooms.push(room),
            None => {
                ok = false;
                sink.error(problem(
                    path,
                    Some(line),
                    Some("room_types"),
                    format!("{label}: unknown room type `{name}`"),
                ));
            }
        }
    }
    if ok {
        Some(rooms)
    } else {
        None
    }
}

fn select_theme(
    themes: &[BuiltTheme],
    path: &str,
    options: &LoadOptions<'_>,
    sink: &mut Sink,
) -> Option<String> {
    let wanted = options.theme?;
    let Some(theme) = themes.iter().find(|theme| theme.theme.name == wanted) else {
        let known = themes
            .iter()
            .map(|theme| theme.theme.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let known = if known.is_empty() {
            "(none)".to_string()
        } else {
            known
        };
        sink.error(problem(
            path,
            None,
            Some("name"),
            format!("unknown theme `{wanted}` (known: {known})"),
        ));
        return None;
    };
    if options.shareware_only && theme.theme.shareware != Shareware::Yes {
        sink.error(problem(
            path,
            Some(theme.line),
            Some("shareware"),
            format!(
                "theme `{wanted}` is not available with --shareware (shareware = {})",
                theme.theme.shareware
            ),
        ));
        return None;
    }
    Some(wanted.to_string())
}

fn emit_theme_rules(
    file: &InputFile<parse::ThemesFile>,
    all: &[BuiltTheme],
    kept: &[&BuiltTheme],
    options: &LoadOptions<'_>,
    sink: &mut Sink,
) {
    if matches!(file.body, FileBody::Failed) {
        return;
    }
    if kept.is_empty() {
        let why = match &file.body {
            FileBody::Absent => "themes.toml is missing",
            FileBody::Failed => "themes.toml failed to parse",
            FileBody::Parsed(_) if all.is_empty() => "no theme is defined",
            FileBody::Parsed(_) => {
                "no theme with shareware = true remains (other themes were excluded)"
            }
        };
        emit_rule(
            sink,
            options,
            problem(
                &file.path,
                None,
                Some("name"),
                format!("no theme has wall, floor, ceiling, and door tiles ({why})"),
            ),
        );
        return;
    }
    for theme in kept {
        for note in &theme.unfilled {
            emit_rule(
                sink,
                options,
                problem(
                    &file.path,
                    note.line,
                    Some(&note.field),
                    note.message.clone(),
                ),
            );
        }
    }
}

fn emit_enemy_rules(
    file: &InputFile<parse::EnemiesFile>,
    kept: &[&Accepted<Enemy>],
    options: &LoadOptions<'_>,
    sink: &mut Sink,
) {
    if matches!(file.body, FileBody::Failed) {
        return;
    }
    let absent = matches!(file.body, FileBody::Absent);
    for tier in 1..=3u8 {
        let mut missing = Vec::new();
        for difficulty in 1..=5u8 {
            let covered = kept
                .iter()
                .any(|enemy| enemy.value.tier == tier && enemy.value.min_difficulty <= difficulty);
            if !covered {
                missing.push(difficulty.to_string());
            }
        }
        if missing.is_empty() {
            continue;
        }
        let extra = if absent {
            " (enemies.toml is missing)"
        } else if options.shareware_only {
            " (entries with shareware other than true were excluded)"
        } else {
            ""
        };
        emit_rule(
            sink,
            options,
            problem(
                &file.path,
                None,
                Some("tier"),
                format!(
                    "tier {tier} has no enemy usable at difficulty {}{extra}",
                    missing.join(", ")
                ),
            ),
        );
    }
}

fn emit_pickup_rules(
    file: &InputFile<parse::PickupsFile>,
    kept: &[&Accepted<Pickup>],
    options: &LoadOptions<'_>,
    sink: &mut Sink,
) {
    if matches!(file.body, FileBody::Failed) {
        return;
    }
    let absent = matches!(file.body, FileBody::Absent);
    for kind in PickupKind::ALL {
        if kept.iter().any(|pickup| pickup.value.kind == kind) {
            continue;
        }
        let extra = if absent {
            " (pickups.toml is missing)"
        } else if options.shareware_only {
            " (entries with shareware other than true were excluded)"
        } else {
            ""
        };
        emit_rule(
            sink,
            options,
            problem(
                &file.path,
                None,
                Some("kind"),
                format!("pickup kind `{kind}` has no entry{extra}"),
            ),
        );
    }
}

/// Warn whenever a decor entry omits `tile_height`. The generator falls back
/// to the 512 px conservative ceiling, so an unknown-height entry is skipped
/// instead of risking a ceiling clip; the warning asks the human reviewer to
/// fill the real height from ART headers (`init-catalog --art`) or review the
/// tile in Mapster32.
fn emit_decor_tile_height_warnings(decor: &[&Accepted<Decor>], path: &str, sink: &mut Sink) {
    for entry in decor {
        if entry.value.tile_height.is_none() {
            sink.warn(problem(
                path,
                Some(entry.line),
                Some("tile_height"),
                format!(
                    "{} has no tile_height; using the conservative {} px default for ceiling-fit checks (harvest it with init-catalog --art, or review tall decor such as TREE1)",
                    entry.label, crate::catalog::DEFAULT_DECOR_TILE_HEIGHT
                ),
            ));
        }
    }
}

struct UsedEntries<'a> {
    themes: &'a [BuiltTheme],
    enemies: &'a [&'a Accepted<Enemy>],
    pickups: &'a [&'a Accepted<Pickup>],
    decor: &'a [&'a Accepted<Decor>],
    themes_path: &'a str,
    enemies_path: &'a str,
    pickups_path: &'a str,
    decor_path: &'a str,
    selected: Option<&'a str>,
}

fn emit_reviewed(used: &UsedEntries<'_>, options: &LoadOptions<'_>, sink: &mut Sink) {
    let UsedEntries {
        themes,
        enemies,
        pickups,
        decor,
        themes_path,
        enemies_path,
        pickups_path,
        decor_path,
        selected,
    } = used;
    let mut marks = Vec::new();
    for theme in *themes {
        if options.shareware_only && theme.theme.shareware != Shareware::Yes {
            continue;
        }
        if let Some(name) = options.theme {
            if theme.theme.name != name {
                continue;
            }
        }
        marks.push(ReviewMark {
            path: themes_path.to_string(),
            line: Some(theme.line),
            label: format!("theme `{}`", theme.theme.name),
            reviewed: theme.theme.reviewed,
        });
    }
    for enemy in *enemies {
        marks.push(ReviewMark {
            path: enemies_path.to_string(),
            line: Some(enemy.line),
            label: enemy.label.clone(),
            reviewed: enemy.reviewed,
        });
    }
    for pickup in *pickups {
        marks.push(ReviewMark {
            path: pickups_path.to_string(),
            line: Some(pickup.line),
            label: pickup.label.clone(),
            reviewed: pickup.reviewed,
        });
    }
    let groups = selected.and_then(|name| {
        themes
            .iter()
            .find(|theme| theme.theme.name == *name && theme_kept(theme, options))
            .map(|theme| theme.theme.decor_groups.clone())
    });
    for entry in *decor {
        if options.shareware_only && entry.value.shareware != Shareware::Yes {
            continue;
        }
        if options.theme.is_some() {
            let Some(groups) = &groups else {
                continue;
            };
            if !groups.iter().any(|group| group == &entry.value.group) {
                continue;
            }
        }
        marks.push(ReviewMark {
            path: decor_path.to_string(),
            line: Some(entry.line),
            label: entry.label.clone(),
            reviewed: entry.reviewed,
        });
    }

    let unreviewed: Vec<&ReviewMark> = marks.iter().filter(|mark| !mark.reviewed).collect();
    if unreviewed.is_empty() {
        return;
    }
    if options.require_reviewed {
        for mark in unreviewed {
            sink.error(problem(
                &mark.path,
                mark.line,
                Some("reviewed"),
                format!("{} is reviewed = false", mark.label),
            ));
        }
        return;
    }
    let mut files = std::collections::BTreeSet::new();
    for mark in &unreviewed {
        files.insert(mark.path.as_str());
    }
    let listed = files.into_iter().collect::<Vec<_>>().join(", ");
    let path = unreviewed[0].path.clone();
    sink.warn(problem(
        path,
        None,
        Some("reviewed"),
        format!(
            "{} catalog entries still have reviewed = false ({listed}). Pass --strict-catalog to fail instead",
            unreviewed.len()
        ),
    ));
}

fn theme_kept(theme: &BuiltTheme, options: &LoadOptions<'_>) -> bool {
    !options.shareware_only || theme.theme.shareware == Shareware::Yes
}

fn problem(
    path: impl Into<String>,
    line: Option<u32>,
    field: Option<&str>,
    message: impl Into<String>,
) -> CatalogProblem {
    CatalogProblem::new(path, line, field, message)
}
