//! Read a catalog directory and hand the text to the library.
//!
//! The library does not open paths. This module does the I/O, then calls
//! [`mapgen::catalog::load`] in strict mode. `unclassified.toml` is skipped
//! on purpose: SPEC.md section 14.1 says generate ignores it.
//!
//! A successful load returns the [`Catalog`] to the caller, which applies the
//! effective theme (tiles, shade range, visibility) and populates enemies,
//! pickups, decor, keys, and locked doors from it. See `docs/decisions.md`.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use mapgen::catalog::{
    self, Catalog, CatalogFiles, CatalogMode, CatalogText, LoadOptions, NameTableSource,
    OptionalFile, DECOR_FILE, ENEMIES_FILE, PICKUPS_FILE, RESOLVED_NAMES_FILE, ROOMS_FILE,
    THEMES_FILE,
};

/// Flags that only mean something once a catalog directory is being loaded.
pub struct CatalogRequest {
    pub dir: PathBuf,
    pub theme: Option<String>,
    pub shareware_only: bool,
    pub require_reviewed: bool,
    pub names_h: Option<PathBuf>,
}

/// Load and validate `request`. Prints warnings to stderr and returns the
/// catalog so the caller can populate the map from it.
pub fn load_for_generate(request: &CatalogRequest) -> Result<Catalog> {
    if !request.dir.is_dir() {
        bail!(
            "catalog directory {} does not exist or is not a directory",
            request.dir.display()
        );
    }

    // Own the path strings and the file text for the whole call. The library
    // only borrows them.
    let themes_path = joined(&request.dir, THEMES_FILE);
    let enemies_path = joined(&request.dir, ENEMIES_FILE);
    let pickups_path = joined(&request.dir, PICKUPS_FILE);
    let decor_path = joined(&request.dir, DECOR_FILE);
    let rooms_path = joined(&request.dir, ROOMS_FILE);
    let resolved_path = joined(&request.dir, RESOLVED_NAMES_FILE);

    let themes = read_optional(Path::new(&themes_path))?;
    let enemies = read_optional(Path::new(&enemies_path))?;
    let pickups = read_optional(Path::new(&pickups_path))?;
    let decor = read_optional(Path::new(&decor_path))?;
    let rooms = read_optional(Path::new(&rooms_path))?;
    // unclassified.toml is intentionally not read.

    let names_h_path = request
        .names_h
        .as_ref()
        .map(|path| path.display().to_string());
    let names_h_text = match &names_h_path {
        Some(path) => Some(read_utf8(Path::new(path))?),
        None => None,
    };
    // The cached table is read whenever it exists, even with --names-h. An
    // explicit names.h is still authoritative (same-name conflicts keep the
    // names.h picnum), but names only in names.resolved.toml remain usable.
    // This matters for CON-defined actor tile names that an older names.h does
    // not contain: init-catalog records them in the catalog cache so later
    // generate runs load the drafted catalog with or without --names-h.
    let resolved_text = if Path::new(&resolved_path).is_file() {
        Some(read_utf8(Path::new(&resolved_path))?)
    } else {
        None
    };

    let names = match (&names_h_path, &names_h_text, &resolved_text) {
        (Some(path), Some(text), Some(resolved)) => NameTableSource::NamesHWithResolved {
            names_h: CatalogText { path, text },
            resolved: CatalogText {
                path: &resolved_path,
                text: resolved,
            },
        },
        (Some(path), Some(text), None) => NameTableSource::NamesH(CatalogText { path, text }),
        (_, _, Some(resolved)) => NameTableSource::Resolved(CatalogText {
            path: &resolved_path,
            text: resolved,
        }),
        (_, _, None) => NameTableSource::None,
    };

    let files = CatalogFiles {
        themes: file_input(&themes_path, themes.as_deref()),
        enemies: file_input(&enemies_path, enemies.as_deref()),
        pickups: file_input(&pickups_path, pickups.as_deref()),
        decor: file_input(&decor_path, decor.as_deref()),
        rooms: file_input(&rooms_path, rooms.as_deref()),
        names,
    };
    let options = LoadOptions {
        mode: CatalogMode::Strict,
        shareware_only: request.shareware_only,
        theme: request.theme.as_deref(),
        require_reviewed: request.require_reviewed,
    };
    let catalog = catalog::load(&files, &options)?;
    for warning in &catalog.warnings {
        eprintln!("warning: {warning}");
    }
    let theme = catalog
        .effective_theme()
        .map(|theme| theme.name.as_str())
        .unwrap_or("(none)");
    eprintln!(
        "catalog: loaded {} theme(s), {} enemies, {} pickups, {} decor from {} (theme {theme}; applying theme textures and lighting and placing sprites)",
        catalog.themes.len(),
        catalog.enemies.len(),
        catalog.pickups.len(),
        catalog.decor.len(),
        request.dir.display(),
    );
    Ok(catalog)
}

fn joined(dir: &Path, name: &str) -> String {
    dir.join(name).display().to_string()
}

fn file_input<'a>(path: &'a str, text: Option<&'a str>) -> OptionalFile<'a> {
    OptionalFile { path, text }
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    if !path.exists() {
        return Ok(None);
    }
    if !path.is_file() {
        bail!("{} is not a file", path.display());
    }
    read_utf8(path).map(Some)
}

fn read_utf8(path: &Path) -> Result<String> {
    let bytes =
        std::fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("{} is not valid UTF-8", path.display()))
}
