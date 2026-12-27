//! `tile-gallery`: render the user's own ART tiles into a local HTML gallery.
//!
//! All file I/O lives here; the library parses bytes/text and renders HTML
//! (`mapgen::art`, `mapgen::grp`, `mapgen::gallery`). No game art is ever
//! copied into the repository: this module only reads user-supplied GRP/ART/
//! PALETTE files at runtime and writes the requested local HTML output.
//!
//! Duplicate picnums: ART files are applied in engine load order (GRP entries
//! sorted by name, directory `*.ART` files sorted, explicit paths in argument
//! order), and a later file overwrites an earlier tile with the same picnum.
//! That follows `artLoadFiles` calling `artReadIndexedFile` in ascending
//! `TILES###.ART` order while `artReadManifest` writes the global `tilesiz`/
//! `picanm` arrays (`vendor-ref/eduke32/source/build/src/tiles.cpp` lines
//! 609-610 and 396-425). See `docs/decisions.md` and `docs/verify.md`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use mapgen::art::{parse_art_v1_tiles, ArtTile};
use mapgen::catalog::{
    parse_names_h, parse_names_resolved, CatalogText, NameTable, DECOR_FILE, ENEMIES_FILE,
    PICKUPS_FILE, RESOLVED_NAMES_FILE, THEMES_FILE,
};
use mapgen::gallery::{
    collect_catalog_usage, render_gallery_html, CatalogUsage, CatalogUsageFiles,
    GalleryRenderOptions, GalleryTileView, Palette, TileFilter,
};
use mapgen::grp::GrpArchive;

pub const DEFAULT_OUT: &str = "out/tile-gallery.gallery.html";

pub struct TileGalleryArgs {
    pub grp: Option<PathBuf>,
    pub art: Vec<PathBuf>,
    pub palette: Option<PathBuf>,
    pub out: PathBuf,
    pub names_h: Option<PathBuf>,
    pub catalog: Option<PathBuf>,
    pub range: Option<(i32, i32)>,
    pub min_size: u16,
    pub force: bool,
}

pub fn run(args: &TileGalleryArgs) -> Result<()> {
    validate_inputs(args)?;
    check_output(args)?;

    let (tiles, empty_tiles, palette) = if let Some(grp) = &args.grp {
        load_from_grp(grp)?
    } else {
        let palette_path = args
            .palette
            .as_ref()
            .expect("validate_inputs requires --palette with --art");
        let (tiles, empty_tiles) = load_art_paths(&args.art)?;
        let palette_bytes = fs::read(palette_path)
            .with_context(|| format!("could not read PALETTE.DAT {}", palette_path.display()))?;
        let palette = Palette::parse(&palette_bytes).with_context(|| {
            format!(
                "{} is not a valid PALETTE.DAT (needs 768 bytes of 6-bit RGB)",
                palette_path.display()
            )
        })?;
        (tiles, empty_tiles, palette)
    };

    // Label names: an explicit --names-h always wins. Otherwise a catalog's
    // cached names.resolved.toml supplies labels when present. Either file may
    // be a names.h or a names.resolved.toml table.
    let names_table = load_names(args)?;
    let mut names_by_picnum: BTreeMap<i16, Vec<String>> = BTreeMap::new();
    if let Some(table) = &names_table {
        for (name, resolved) in table.iter() {
            names_by_picnum
                .entry(resolved.picnum.get())
                .or_default()
                .push(name.to_string());
        }
    }

    let usage = load_catalog_usage(args, names_table.as_ref())?;

    // Apply --range / --min-size and build sorted card views. BTreeMap
    // iteration keeps cards in ascending picnum order, so output is stable.
    let filter = TileFilter {
        range: args.range,
        min_size: args.min_size,
    };
    let mut views: Vec<GalleryTileView<'_>> = Vec::new();
    let mut filtered_out = 0usize;
    for (picnum, tile) in &tiles {
        if !filter.accepts(i32::from(*picnum), tile.width, tile.height) {
            filtered_out += 1;
            continue;
        }
        let names = names_by_picnum
            .get(picnum)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        views.push(GalleryTileView {
            picnum: *picnum,
            names,
            tile,
            catalog_uses: usage.uses_for(*picnum),
        });
    }
    let written = views.len();

    let html = render_gallery_html(
        &views,
        &palette,
        GalleryRenderOptions {
            catalog_enabled: args.catalog.is_some(),
        },
    )?;
    write_output(&args.out, &html)?;

    println!("tiles written: {written}");
    println!(
        "tiles skipped: {} (empty: {empty_tiles}, filtered: {filtered_out})",
        empty_tiles + filtered_out
    );
    println!("wrote {}", args.out.display());
    println!(
        "reminder: {} embeds decoded game art from your own files; it is for local use only and must not be committed or redistributed.",
        args.out.display()
    );
    Ok(())
}

fn validate_inputs(args: &TileGalleryArgs) -> Result<()> {
    if args.grp.is_some() && (!args.art.is_empty() || args.palette.is_some()) {
        bail!(
            "--grp cannot be combined with --art or --palette: pass either --grp <DUKE3D.GRP> (which supplies TILES*.ART and PALETTE.DAT) or --art <path>... --palette <PALETTE.DAT>"
        );
    }
    if args.grp.is_none() {
        if args.art.is_empty() {
            if args.palette.is_some() {
                bail!(
                    "--palette requires --art, or pass --grp <DUKE3D.GRP> to read PALETTE.DAT from the container"
                );
            }
            bail!(
                "no tile input: pass --grp <DUKE3D.GRP> or --art <dir or TILES*.ART>... with --palette <PALETTE.DAT>"
            );
        }
        if args.palette.is_none() {
            bail!(
                "--art requires --palette <PALETTE.DAT> (or use --grp <DUKE3D.GRP> to read both from the container)"
            );
        }
    }
    Ok(())
}

fn check_output(args: &TileGalleryArgs) -> Result<()> {
    if args.out.exists() {
        if args.out.is_dir() {
            bail!(
                "--out {} is a directory; pass an .html file path",
                args.out.display()
            );
        }
        if !args.force {
            bail!(
                "{} already exists; pass --force to overwrite it",
                args.out.display()
            );
        }
    }
    Ok(())
}

fn load_from_grp(path: &Path) -> Result<(BTreeMap<i16, ArtTile>, usize, Palette)> {
    let bytes = fs::read(path).with_context(|| format!("could not read GRP {}", path.display()))?;
    let grp = GrpArchive::parse(&bytes)
        .with_context(|| format!("{} is not a valid Build GRP file", path.display()))?;

    // Engine lookups are case-insensitive (`kplib.cpp` / `vfs.cpp`), so accept
    // PALETTE.DAT in any letter case.
    let palette_bytes = grp.data(&bytes, "PALETTE.DAT").ok_or_else(|| {
        anyhow!(
            "{} does not contain PALETTE.DAT (looked up case-insensitively)",
            path.display()
        )
    })?;
    let palette = Palette::parse(palette_bytes)
        .with_context(|| format!("PALETTE.DAT in {} is invalid", path.display()))?;

    let art_entries = grp.tile_art_entries();
    if art_entries.is_empty() {
        bail!("{} contains no TILES*.ART files", path.display());
    }

    let mut tiles = BTreeMap::new();
    let mut empty_tiles = 0usize;
    for entry in art_entries {
        let end = entry
            .offset
            .checked_add(entry.length)
            .ok_or_else(|| anyhow!("GRP entry {} has an invalid range", entry.name))?;
        let data = bytes.get(entry.offset..end).ok_or_else(|| {
            anyhow!(
                "GRP entry {} extends past the end of {}",
                entry.name,
                path.display()
            )
        })?;
        let parsed = parse_art_v1_tiles(data)
            .with_context(|| format!("could not parse {} inside {}", entry.name, path.display()))?;
        empty_tiles += parsed.empty_tiles;
        // Entries are sorted TILES000, TILES001, ...; a later file wins on
        // duplicate picnums, matching engine ART load order.
        for (picnum, tile) in parsed.tiles {
            tiles.insert(picnum, tile);
        }
    }
    Ok((tiles, empty_tiles, palette))
}

fn load_art_paths(paths: &[PathBuf]) -> Result<(BTreeMap<i16, ArtTile>, usize)> {
    let mut tiles = BTreeMap::new();
    let mut empty_tiles = 0usize;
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
            for file in files {
                load_one_art(&file, &mut tiles, &mut empty_tiles)?;
            }
        } else if path.is_file() {
            load_one_art(path, &mut tiles, &mut empty_tiles)?;
        } else if !path.exists() {
            bail!("ART path {} does not exist", path.display());
        } else {
            bail!(
                "ART path {} is neither a file nor a directory",
                path.display()
            );
        }
    }
    Ok((tiles, empty_tiles))
}

fn load_one_art(
    path: &Path,
    tiles: &mut BTreeMap<i16, ArtTile>,
    empty_tiles: &mut usize,
) -> Result<()> {
    let bytes = fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    let parsed = parse_art_v1_tiles(&bytes)
        .with_context(|| format!("could not parse {} as a Build ART v1 file", path.display()))?;
    *empty_tiles += parsed.empty_tiles;
    // Later sources override duplicate picnums (same rule as engine ART order
    // and init-catalog --art). See docs/decisions.md.
    for (picnum, tile) in parsed.tiles {
        tiles.insert(picnum, tile);
    }
    Ok(())
}

fn is_art_name(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("art"))
}

fn load_names(args: &TileGalleryArgs) -> Result<Option<NameTable>> {
    let explicit = args.names_h.clone().map(|path| (path, true));
    let implicit = if explicit.is_some() {
        None
    } else {
        args.catalog.as_ref().and_then(|dir| {
            let path = dir.join(RESOLVED_NAMES_FILE);
            path.is_file().then_some((path, false))
        })
    };
    let Some((path, _is_explicit)) = explicit.or(implicit) else {
        return Ok(None);
    };
    let text = read_utf8(&path)?;
    let label = path.display().to_string();
    let catalog_text = CatalogText {
        path: &label,
        text: &text,
    };
    // --names-h accepts either names.h defines or a cached names.resolved.toml
    // table. Detect by extension, with a content fallback for a toml file
    // passed under another name.
    let is_toml = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
        || text.lines().map(str::trim).any(|line| line == "[[name]]");
    let table = if is_toml {
        parse_names_resolved(&catalog_text)
    } else {
        parse_names_h(&catalog_text)
    }
    .with_context(|| format!("could not parse name table {}", path.display()))?;
    Ok(Some(table))
}

fn load_catalog_usage(args: &TileGalleryArgs, names: Option<&NameTable>) -> Result<CatalogUsage> {
    let Some(dir) = &args.catalog else {
        return Ok(CatalogUsage::default());
    };
    if !dir.is_dir() {
        bail!(
            "catalog directory {} does not exist or is not a directory",
            dir.display()
        );
    }
    let themes = read_optional_catalog_file(dir, THEMES_FILE)?;
    let decor = read_optional_catalog_file(dir, DECOR_FILE)?;
    let enemies = read_optional_catalog_file(dir, ENEMIES_FILE)?;
    let pickups = read_optional_catalog_file(dir, PICKUPS_FILE)?;
    let files = CatalogUsageFiles {
        themes: themes.as_deref().map(|text| CatalogText {
            path: THEMES_FILE,
            text,
        }),
        decor: decor.as_deref().map(|text| CatalogText {
            path: DECOR_FILE,
            text,
        }),
        enemies: enemies.as_deref().map(|text| CatalogText {
            path: ENEMIES_FILE,
            text,
        }),
        pickups: pickups.as_deref().map(|text| CatalogText {
            path: PICKUPS_FILE,
            text,
        }),
    };
    let usage = collect_catalog_usage(&files, names)
        .with_context(|| format!("could not scan catalog files in {}", dir.display()))?;
    for warning in usage.warnings() {
        eprintln!("warning: {warning}");
    }
    Ok(usage)
}

fn read_optional_catalog_file(dir: &Path, name: &str) -> Result<Option<String>> {
    let path = dir.join(name);
    if !path.exists() {
        return Ok(None);
    }
    if !path.is_file() {
        bail!("{} is not a file", path.display());
    }
    read_utf8(&path).map(Some)
}

fn read_utf8(path: &Path) -> Result<String> {
    let bytes = fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    String::from_utf8(bytes).map_err(|_| anyhow!("{} is not valid UTF-8", path.display()))
}

fn write_output(out: &Path, html: &str) -> Result<()> {
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("could not create directory {}", parent.display()))?;
        }
    }
    fs::write(out, html).with_context(|| format!("could not write {}", out.display()))
}
