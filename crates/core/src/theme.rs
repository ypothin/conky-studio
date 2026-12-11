//! Discovery of installed conky themes.

use std::fs;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::{Error, Result};

/// Maximum size of a file for it to be read as a conky config.
const MAX_CONFIG_SIZE: u64 = 1024 * 1024;
/// Maximum search depth under each root folder.
const MAX_DEPTH: usize = 4;

/// Syntax of the configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFormat {
    /// Conky ≥ 1.10: `conky.config = { ... }` / `conky.text = [[ ... ]]`.
    Lua,
    /// Conky 1.9 and earlier: `key value` pairs, then a `TEXT` line.
    Legacy,
}

impl ConfigFormat {
    pub fn label(self) -> &'static str {
        match self {
            ConfigFormat::Lua => "lua",
            ConfigFormat::Legacy => "1.9",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Theme {
    /// Readable name, relative to the root folder (e.g. `Gotham/Gotham`).
    pub name: String,
    /// Absolute, canonical path of the config file.
    pub path: PathBuf,
    pub format: ConfigFormat,
}

impl Theme {
    /// Theme folder: conky is started there so that relative paths
    /// (images, Lua scripts) work.
    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("/"))
    }
}

/// Locations to search for themes, by priority.
pub fn search_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(config) = dirs::config_dir() {
        out.push(config.join("conky"));
    }
    if let Some(home) = dirs::home_dir() {
        out.push(home.join(".conky"));
        out.push(home.join(".conkyrc"));
    }
    if let Some(data) = dirs::data_dir() {
        // Future folder of themes installed by conky-studio.
        out.push(data.join("conky-studio").join("themes"));
    }
    out.push(PathBuf::from("/etc/conky"));
    out
}

/// Guesses the syntax of a file; `None` if it is not a conky config.
pub fn detect_format(content: &str) -> Option<ConfigFormat> {
    if content.contains("conky.config") {
        Some(ConfigFormat::Lua)
    } else if content.lines().any(|l| l.trim() == "TEXT") {
        Some(ConfigFormat::Legacy)
    } else {
        None
    }
}

/// Template to be filled by a script (`#{{ CPU }}` or `--{{ COLOR0 }}` lines):
/// not a theme usable as is.
pub fn is_template(content: &str) -> bool {
    content.lines().any(|l| {
        let l = l.trim();
        let inner = l
            .strip_prefix("--{{")
            .or_else(|| l.strip_prefix("#{{"))
            .and_then(|r| r.strip_suffix("}}"))
            .map(str::trim);
        inner.is_some_and(|n| {
            !n.is_empty()
                && n.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        })
    })
}

/// Loads a file if it looks like a conky config.
fn load(path: &Path, name: String) -> Option<Theme> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_CONFIG_SIZE {
        return None;
    }
    // Non-UTF-8 files (images, fonts…) fail here: that is intended.
    let content = fs::read_to_string(path).ok()?;
    if is_template(&content) {
        return None;
    }
    let format = detect_format(&content)?;
    Some(Theme {
        name,
        path: fs::canonicalize(path).ok()?,
        format,
    })
}

fn name_for(path: &Path, root: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let rel = if rel.as_os_str().is_empty() {
        // The root is the file itself (e.g. ~/.conkyrc).
        Path::new(path.file_name().unwrap_or_default())
    } else {
        rel
    };
    let mut name = rel.to_string_lossy().into_owned();
    if let Some(ext) = rel.extension().and_then(|e| e.to_str()) {
        name.truncate(name.len() - ext.len() - 1);
    }
    name
}

/// Prefix of the temporary import folders, skipped by discovery.
pub(crate) const IMPORT_TMP_PREFIX: &str = ".import-";

/// Conky configs found under `dir`, named relative to `name_root`.
pub fn scan_dir(dir: &Path, name_root: &Path) -> Vec<Theme> {
    WalkDir::new(dir)
        .max_depth(MAX_DEPTH)
        .follow_links(true)
        .into_iter()
        // The starting folder is always scanned, even if it is temporary.
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_str().is_some_and(|n| n.starts_with(IMPORT_TMP_PREFIX)))
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file() && !is_backup(e.path()))
        .filter_map(|e| load(e.path(), name_for(e.path(), name_root)))
        .collect()
}

/// Backups (`*.bak`, `*~`): never listed as themes.
pub fn is_backup(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(".bak") || n.ends_with('~'))
}

/// Scans [`search_paths`] and returns every theme found, sorted by name.
pub fn discover() -> Vec<Theme> {
    let mut themes: Vec<Theme> = Vec::new();
    for root in search_paths() {
        if !root.exists() {
            continue;
        }
        for theme in scan_dir(&root, &root) {
            if !themes.iter().any(|t| t.path == theme.path) {
                themes.push(theme);
            }
        }
    }
    themes.sort_by_key(|t| t.name.to_lowercase());
    themes
}

/// Finds a theme from a file path or (part of) a name.
pub fn find(themes: &[Theme], query: &str) -> Result<Theme> {
    let as_path = Path::new(query);
    if as_path.is_file() {
        let name = as_path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| query.to_owned());
        return load(as_path, name).ok_or_else(|| Error::ThemeNotFound(query.to_owned()));
    }

    let q = query.to_lowercase();
    if let Some(t) = themes.iter().find(|t| t.name.to_lowercase() == q) {
        return Ok(t.clone());
    }
    let matches: Vec<&Theme> = themes.iter().filter(|t| t.name.to_lowercase().contains(&q)).collect();
    match matches.as_slice() {
        [] => Err(Error::ThemeNotFound(query.to_owned())),
        [one] => Ok((*one).clone()),
        many => Err(Error::AmbiguousTheme {
            query: query.to_owned(),
            candidates: many.iter().map(|t| t.name.clone()).collect(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_are_not_themes() {
        assert!(is_template(
            "conky.config = {\n--{{ COLOR0 }}\n}\nconky.text = [[\n#{{ CPU }}\n]]"
        ));
        assert!(!is_template(
            "conky.config = {}\nconky.text = [[\n${cpu} {{ not a marker }}\n]]"
        ));
        assert!(!is_template("#{{ lower }}"));
    }

    #[test]
    fn detects_lua_format() {
        let cfg = "conky.config = { alignment = 'top_right' }\nconky.text = [[ ${time} ]]";
        assert_eq!(detect_format(cfg), Some(ConfigFormat::Lua));
    }

    #[test]
    fn detects_legacy_format() {
        let cfg = "alignment top_right\ngap_x 10\nTEXT\n${time}";
        assert_eq!(detect_format(cfg), Some(ConfigFormat::Legacy));
    }

    #[test]
    fn rejects_other_files() {
        assert_eq!(detect_format("[Desktop Entry]\nName=foo"), None);
    }

    #[test]
    fn names_are_relative_without_extension() {
        let root = Path::new("/home/u/.conky");
        assert_eq!(
            name_for(Path::new("/home/u/.conky/Gotham/Gotham.conf"), root),
            "Gotham/Gotham"
        );
        let rc = Path::new("/home/u/.conkyrc");
        assert_eq!(name_for(rc, rc), ".conkyrc");
    }
}
