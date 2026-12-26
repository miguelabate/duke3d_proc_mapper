//! Read a `generate --config <file>` TOML file and resolve its paths.
//!
//! The library parses and range-checks the text
//! (`mapgen::config::parse_generate_config`); this module owns the filesystem
//! read and the path rules. Paths written inside the config file (`catalog`,
//! `names_h`, `out`) are resolved relative to the directory containing the
//! config file, not the process working directory. That makes a config file
//! portable when it sits next to the catalog it references. Paths passed as
//! CLI flags stay relative to the current working directory, as usual.
//! See `docs/decisions.md` and `docs/cli.md`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use mapgen::config::{parse_generate_config, GenerateConfig};

/// A parsed config plus the directory its relative paths are rooted at.
pub struct LoadedConfig {
    pub config: GenerateConfig,
    /// Directory of the config file. An empty path means the current
    /// directory, which is what `Path::parent` returns for a bare file name.
    pub dir: PathBuf,
}

/// Read and parse `path`. A missing file, non-UTF-8 file, or invalid config
/// all become readable `anyhow` errors; none panic.
pub fn read_config(path: &Path) -> Result<LoadedConfig> {
    let label = path.display().to_string();
    let bytes =
        std::fs::read(path).with_context(|| format!("could not read config file {label}"))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| anyhow::anyhow!("config file {label} is not valid UTF-8"))?;
    let config = parse_generate_config(&label, &text)?;
    // `foo.toml` has parent `Some("")`; resolving against that gives the
    // current directory, matching the file's own location.
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    Ok(LoadedConfig { config, dir })
}

/// Resolve a config-file path against the config file's directory. Absolute
/// paths are left untouched.
pub fn resolve_path(config_dir: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() || config_dir.as_os_str().is_empty() {
        path.to_path_buf()
    } else {
        config_dir.join(path)
    }
}
