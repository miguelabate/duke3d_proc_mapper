//! `init-catalog`: write a draft catalog from `names.h` and optional extras.
//!
//! File I/O stays here. The library parses the text and the maps this module
//! has already read (`Map::read_bytes`) and returns the TOML to write.
//! SPEC.md section 14.6. `--merge` keeps existing rows and appends new names.
//! `--force` replaces the output files. Neither flag, and an output file
//! already exists: refuse, and write nothing. `--dry-run` prints the texts
//! and the summary and does not create the directory.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use mapgen::catalog::{
    self, ArtTileSource, CatalogText, ExistingCatalog, HarvestedMap, InitCatalogRequest,
    DECOR_FILE, ENEMIES_FILE, PICKUPS_FILE, RESOLVED_NAMES_FILE, THEMES_FILE, UNCLASSIFIED_FILE,
};
use mapgen::mapfile::Map;

const OUTPUT_NAMES: [&str; 6] = [
    THEMES_FILE,
    ENEMIES_FILE,
    PICKUPS_FILE,
    DECOR_FILE,
    UNCLASSIFIED_FILE,
    RESOLVED_NAMES_FILE,
];

pub struct InitArgs {
    pub names_h: PathBuf,
    pub out: PathBuf,
    pub con: Vec<PathBuf>,
    pub harvest_maps: Vec<PathBuf>,
    pub shareware_maps: Vec<PathBuf>,
    pub art: Vec<PathBuf>,
    pub theme_name: String,
    pub patterns: Option<PathBuf>,
    pub merge: bool,
    pub force: bool,
    pub dry_run: bool,
}

pub fn run(args: &InitArgs) -> Result<()> {
    if args.theme_name.is_empty() {
        bail!("--theme-name must not be empty");
    }
    if args.out.exists() && !args.out.is_dir() {
        bail!("{} exists and is not a directory", args.out.display());
    }
    if args.merge && args.force {
        eprintln!(
            "warning: --merge keeps existing rows (including reviewed = true); --force does not replace them"
        );
    }

    let patterns_path = find_patterns(args.patterns.as_ref())?;
    let names_text = read_utf8(&args.names_h)?;
    let patterns_text = read_utf8(&patterns_path)?;
    let con_texts = read_all(&args.con)?;
    let maps = load_maps(&args.harvest_maps, &args.shareware_maps)?;
    let art_files = load_art_files(&args.art)?;

    let names_label = args.names_h.display().to_string();
    let patterns_label = patterns_path.display().to_string();
    let con_labels: Vec<String> = args
        .con
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    let con_refs: Vec<CatalogText<'_>> = con_labels
        .iter()
        .zip(con_texts.iter())
        .map(|(path, text)| CatalogText { path, text })
        .collect();
    let harvest_refs: Vec<HarvestedMap<'_>> = maps
        .iter()
        .map(|map| HarvestedMap {
            label: map.label.as_str(),
            map: &map.parsed,
            shareware: map.shareware,
        })
        .collect();
    let art_refs: Vec<ArtTileSource<'_>> = art_files
        .iter()
        .map(|art| ArtTileSource {
            path: &art.label,
            heights: &art.heights,
        })
        .collect();

    // Read existing files before asking the library to merge. A missing file
    // is created. A file that does not parse fails the run before any write.
    let existing_texts = if args.merge {
        Some(read_existing(&args.out)?)
    } else {
        None
    };
    let existing = existing_texts.as_ref().map(|texts| ExistingCatalog {
        themes: text_ref(&texts.themes),
        enemies: text_ref(&texts.enemies),
        pickups: text_ref(&texts.pickups),
        decor: text_ref(&texts.decor),
        unclassified: text_ref(&texts.unclassified),
        names_resolved: text_ref(&texts.names_resolved),
    });

    let draft = catalog::init_catalog(&InitCatalogRequest {
        names_h: CatalogText {
            path: &names_label,
            text: &names_text,
        },
        con_files: &con_refs,
        patterns: CatalogText {
            path: &patterns_label,
            text: &patterns_text,
        },
        harvest_maps: &harvest_refs,
        art: &art_refs,
        theme_name: &args.theme_name,
        tool_version: env!("CARGO_PKG_VERSION"),
        existing,
    })?;

    let outputs = output_paths(&args.out);
    if !args.merge && !args.force {
        let present: Vec<_> = outputs
            .iter()
            .filter(|path| path.exists())
            .map(|path| path.display().to_string())
            .collect();
        if !present.is_empty() {
            bail!(
                "refusing to overwrite {} (pass --force to replace, or --merge to keep existing rows and append new names)",
                present.join(", ")
            );
        }
    }

    for warning in &draft.warnings {
        eprintln!("warning: {warning}");
    }

    if args.dry_run {
        for (name, body) in draft.files() {
            let path = args.out.join(name);
            println!("dry-run: would write {}", path.display());
            println!("{body}");
        }
        println!("{}", draft.summary);
        return Ok(());
    }

    fs::create_dir_all(&args.out)
        .with_context(|| format!("could not create {}", args.out.display()))?;
    for (name, body) in draft.files() {
        let path = args.out.join(name);
        fs::write(&path, body).with_context(|| format!("could not write {}", path.display()))?;
    }
    println!(
        "wrote {} files in {}",
        OUTPUT_NAMES.len(),
        args.out.display()
    );
    println!("{}", draft.summary);
    Ok(())
}

struct LoadedArt {
    label: String,
    heights: std::collections::BTreeMap<i16, u16>,
}

/// `--art` accepts a directory of `*.ART` files or explicit ART files. File
/// bytes are read here; the library parses the Build ART v1 header purely.
fn load_art_files(paths: &[PathBuf]) -> Result<Vec<LoadedArt>> {
    let mut loaded = Vec::new();
    for path in paths {
        if path.is_dir() {
            let mut files = Vec::new();
            for entry in fs::read_dir(path)
                .with_context(|| format!("could not read directory {}", path.display()))?
            {
                let entry = entry.with_context(|| format!("could not read {}", path.display()))?;
                let child = entry.path();
                if child.is_file() && is_art_name(&child) {
                    files.push(child);
                }
            }
            files.sort();
            if files.is_empty() {
                bail!("{} contains no .ART files", path.display());
            }
            for child in files {
                loaded.push(read_one_art(&child)?);
            }
            continue;
        }
        if !path.exists() {
            bail!("ART path {} does not exist", path.display());
        }
        if !path.is_file() {
            bail!("ART path {} is not a file", path.display());
        }
        loaded.push(read_one_art(path)?);
    }
    Ok(loaded)
}

fn read_one_art(path: &Path) -> Result<LoadedArt> {
    let bytes = fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    let heights = mapgen::art::parse_art_v1(&bytes)
        .with_context(|| format!("could not parse {} as a Build ART v1 file", path.display()))?;
    Ok(LoadedArt {
        label: path.display().to_string(),
        heights,
    })
}

fn is_art_name(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("art"))
}

struct LoadedMap {
    /// Canonical path when the OS can give one. Used to collapse a file that
    /// was passed in both lists, not to name the theme.
    key: PathBuf,
    label: String,
    parsed: Map,
    shareware: bool,
}

struct ExistingTexts {
    themes: Option<(String, String)>,
    enemies: Option<(String, String)>,
    pickups: Option<(String, String)>,
    decor: Option<(String, String)>,
    unclassified: Option<(String, String)>,
    names_resolved: Option<(String, String)>,
}

fn text_ref(slot: &Option<(String, String)>) -> Option<CatalogText<'_>> {
    slot.as_ref().map(|(path, text)| CatalogText { path, text })
}

fn read_existing(dir: &Path) -> Result<ExistingTexts> {
    Ok(ExistingTexts {
        themes: read_if_present(&dir.join(THEMES_FILE))?,
        enemies: read_if_present(&dir.join(ENEMIES_FILE))?,
        pickups: read_if_present(&dir.join(PICKUPS_FILE))?,
        decor: read_if_present(&dir.join(DECOR_FILE))?,
        unclassified: read_if_present(&dir.join(UNCLASSIFIED_FILE))?,
        names_resolved: read_if_present(&dir.join(RESOLVED_NAMES_FILE))?,
    })
}

fn read_if_present(path: &Path) -> Result<Option<(String, String)>> {
    if !path.exists() {
        return Ok(None);
    }
    if !path.is_file() {
        bail!("{} is not a file", path.display());
    }
    let text = read_utf8(path)?;
    Ok(Some((path.display().to_string(), text)))
}

fn output_paths(dir: &Path) -> Vec<PathBuf> {
    OUTPUT_NAMES.iter().map(|name| dir.join(name)).collect()
}

/// `--harvest-maps` and `--shareware-maps` are both harvested. A path in both
/// lists is read once and marked shareware. Directories contribute `*.map`
/// files in that directory only, sorted by file name. An explicit file must
/// be a version 7 map.
fn load_maps(harvest: &[PathBuf], shareware: &[PathBuf]) -> Result<Vec<LoadedMap>> {
    let mut loaded = Vec::new();
    for path in harvest {
        push_maps(path, false, &mut loaded)?;
    }
    for path in shareware {
        push_maps(path, true, &mut loaded)?;
    }
    Ok(loaded)
}

fn push_maps(path: &Path, shareware: bool, loaded: &mut Vec<LoadedMap>) -> Result<()> {
    if path.is_dir() {
        let mut maps = Vec::new();
        for entry in fs::read_dir(path)
            .with_context(|| format!("could not read directory {}", path.display()))?
        {
            let entry = entry.with_context(|| format!("could not read {}", path.display()))?;
            let child = entry.path();
            if child.is_file() && is_map_name(&child) {
                maps.push(child);
            }
        }
        maps.sort();
        if maps.is_empty() {
            bail!("{} contains no .map files", path.display());
        }
        for child in maps {
            push_one(&child, shareware, loaded)?;
        }
        return Ok(());
    }
    if !path.exists() {
        bail!("map path {} does not exist", path.display());
    }
    push_one(path, shareware, loaded)
}

fn push_one(path: &Path, shareware: bool, loaded: &mut Vec<LoadedMap>) -> Result<()> {
    let key = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(map) = loaded.iter_mut().find(|map| map.key == key) {
        // The same file in both lists is one theme. Shareware wins: absence
        // is not evidence, but presence in the shareware list is.
        if shareware {
            map.shareware = true;
        }
        return Ok(());
    }
    let label = label_of(path);
    if label.is_empty() {
        bail!("{} has no file stem to use as a theme name", path.display());
    }
    let bytes = fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    let parsed = Map::read_bytes(&bytes)
        .with_context(|| format!("could not parse {} as a version 7 map", path.display()))?;
    loaded.push(LoadedMap {
        key,
        label,
        parsed,
        shareware,
    });
    Ok(())
}

fn label_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn is_map_name(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("map"))
}

fn read_all(paths: &[PathBuf]) -> Result<Vec<String>> {
    let mut texts = Vec::new();
    for path in paths {
        texts.push(read_utf8(path)?);
    }
    Ok(texts)
}

fn read_utf8(path: &Path) -> Result<String> {
    let bytes = fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("{} is not valid UTF-8", path.display()))
}

/// The pattern table is data, not a flag the spec requires. `--patterns`
/// overrides the search. Otherwise walk up from the working directory for
/// `data/name-patterns.toml`, which is where `cargo test` and `cargo run`
/// from a crate subdirectory still find the repo copy.
fn find_patterns(explicit: Option<&PathBuf>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        if !path.is_file() {
            bail!(
                "pattern table {} does not exist or is not a file",
                path.display()
            );
        }
        return Ok(path.clone());
    }
    let mut dir = std::env::current_dir().context("could not read the working directory")?;
    for _ in 0..8 {
        let candidate = dir.join("data/name-patterns.toml");
        if candidate.is_file() {
            return Ok(candidate);
        }
        if !dir.pop() {
            break;
        }
    }
    bail!(
        "could not find data/name-patterns.toml by walking up from the working directory; pass --patterns"
    )
}
