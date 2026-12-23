//! Version history of a theme, and export to an archive.
//!
//! Before each save from the editor, the config and its layout are copied
//! to `~/.local/share/conky-studio/history/<key>/<timestamp>/`.
//! The last `HISTORY_MAX` versions are kept; a version identical to the
//! previous one is not copied again.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use walkdir::WalkDir;

use crate::layout;
use crate::theme::Theme;
use crate::tr;
use crate::{Error, Result};

/// Number of versions kept per theme.
pub const HISTORY_MAX: usize = 30;

/// File that records the original config in the history folder.
const ORIGIN: &str = "origin.txt";

/// A saved version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// Identifier: milliseconds since the Unix epoch.
    pub id: String,
    /// Seconds since the Unix epoch.
    pub time: u64,
    /// The version includes a layout.
    pub has_layout: bool,
}

fn history_root() -> Result<PathBuf> {
    dirs::data_dir()
        .map(|d| d.join("conky-studio").join("history"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, tr!("data folder not found")).into())
}

/// Stable key of a config path (64-bit FNV-1a), plus its readable name.
fn key(config: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in config.as_os_str().as_encoded_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let name: String = config
        .file_name()
        .map(|n| {
            n.to_string_lossy()
                .chars()
                .filter(|c| c.is_alphanumeric() || "-_.".contains(*c))
                .take(40)
                .collect()
        })
        .unwrap_or_default();
    format!("{name}-{h:016x}")
}

fn dir_in(root: &Path, config: &Path) -> PathBuf {
    root.join(key(config))
}

/// Tracked files: the config and, if it exists, its `.layout.toml`.
fn tracked(config: &Path) -> Vec<PathBuf> {
    let toml = layout::toml_file(config);
    let mut files = vec![config.to_path_buf()];
    if toml.is_file() {
        files.push(toml);
    }
    files
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Copies the current (on-disk) state of the config into the history. Returns
/// the identifier created, or `None` if nothing changed since the last version.
pub(crate) fn snapshot(config: &Path) -> Result<Option<String>> {
    snapshot_in(&history_root()?, config)
}

fn snapshot_in(root: &Path, config: &Path) -> Result<Option<String>> {
    if !config.is_file() {
        return Ok(None);
    }
    let dir = dir_in(root, config);
    let files = tracked(config);
    if let Some(last) = list_in(root, config)?.first() {
        let last_dir = dir.join(&last.id);
        let same = |p: &PathBuf| fs::read(p).ok() == fs::read(last_dir.join(file_name(p))).ok();
        let count = fs::read_dir(&last_dir)?.count();
        if files.iter().all(same) && count == files.len() {
            return Ok(None);
        }
    }
    fs::create_dir_all(&dir)?;
    fs::write(dir.join(ORIGIN), config.as_os_str().as_encoded_bytes())?;
    let mut millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    // Two saves in the same millisecond: use the next identifier.
    while dir.join(millis.to_string()).exists() {
        millis += 1;
    }
    let id = millis.to_string();
    let tmp = dir.join(format!(".{id}.tmp"));
    fs::create_dir_all(&tmp)?;
    for f in &files {
        fs::copy(f, tmp.join(file_name(f)))?;
    }
    fs::rename(&tmp, dir.join(&id))?;
    prune(&dir, HISTORY_MAX)?;
    Ok(Some(id))
}

fn prune(dir: &Path, keep: usize) -> Result<()> {
    let mut ids = version_ids(dir);
    ids.sort_unstable_by(|a, b| b.cmp(a));
    for id in ids.iter().skip(keep) {
        fs::remove_dir_all(dir.join(id.to_string()))?;
    }
    Ok(())
}

fn version_ids(dir: &Path) -> Vec<u128> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str()?.parse::<u128>().ok())
        .collect()
}

/// Versions of a config, from newest to oldest.
pub fn list(config: &Path) -> Result<Vec<Version>> {
    list_in(&history_root()?, config)
}

fn list_in(root: &Path, config: &Path) -> Result<Vec<Version>> {
    let dir = dir_in(root, config);
    let mut ids = version_ids(&dir);
    ids.sort_unstable_by(|a, b| b.cmp(a));
    let toml = file_name(&layout::toml_file(config));
    Ok(ids
        .into_iter()
        .map(|n| Version {
            id: n.to_string(),
            time: (n / 1000) as u64,
            has_layout: dir.join(n.to_string()).join(&toml).is_file(),
        })
        .collect())
}

/// Goes back to a version. The current state is first kept in the history,
/// so the restore can be undone.
pub(crate) fn restore(config: &Path, id: &str, catalog: &[crate::blocks::Block]) -> Result<()> {
    restore_in(&history_root()?, config, id, catalog)
}

fn restore_in(root: &Path, config: &Path, id: &str, catalog: &[crate::blocks::Block]) -> Result<()> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::UnknownVersion(id.to_owned()));
    }
    let version = dir_in(root, config).join(id);
    let saved_config = version.join(file_name(config));
    if !saved_config.is_file() {
        return Err(Error::UnknownVersion(id.to_owned()));
    }
    snapshot_in(root, config)?;
    crate::files::write_file(config, &fs::read_to_string(&saved_config)?)?;
    let toml = layout::toml_file(config);
    let saved_toml = version.join(file_name(&toml));
    if saved_toml.is_file() {
        crate::files::write_file(&toml, &fs::read_to_string(&saved_toml)?)?;
        // The drawing script is regenerated from the restored layout.
        if let Some(l) = layout::load(config)? {
            layout::save(config, &l, catalog)?;
        }
    } else if toml.is_file() {
        // The version had no layout: set the file aside.
        fs::rename(&toml, toml.with_extension("toml.bak"))?;
    }
    Ok(())
}

/// Local date and time of a timestamp ("2026-12-10 14:05").
pub fn local_time(secs: u64) -> String {
    let t = secs as nix::libc::time_t;
    // SAFETY: `tm` is a plain C struct of integers (and a pointer that
    // localtime_r overwrites): the all-zero value is valid.
    let mut tm: nix::libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers come from live, properly aligned locals;
    // localtime_r is the thread-safe variant and only writes into `tm`.
    if unsafe { nix::libc::localtime_r(&t, &mut tm) }.is_null() {
        return secs.to_string();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// File skipped on export: backups and hidden files.
fn skipped(name: &str) -> bool {
    name.starts_with('.') || name.ends_with(".bak") || name.ends_with('~')
}

/// Result of [`export`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exported {
    /// Number of files in the archive.
    pub files: usize,
    /// The folder of the config is shared with other files: only the config
    /// and its layout were exported.
    pub config_only: bool,
}

/// Name given to an exported theme, without extension: its folder, or its
/// config when the folder is shared (the home folder has the user's name).
pub fn export_name(theme: &Theme) -> String {
    let name = if theme.in_shared_dir() {
        theme.path.file_stem()
    } else {
        theme.dir().file_name()
    };
    let name = name.map(|n| n.to_string_lossy()).unwrap_or_default();
    match name.trim_start_matches('.') {
        "" => "theme".into(),
        n => n.to_owned(),
    }
}

/// The config and its layout, when they are regular files.
fn own_files(theme: &Theme) -> Vec<PathBuf> {
    let lua = theme.path.with_file_name(layout::lua_file_name(&theme.path));
    [theme.path.clone(), lua, layout::toml_file(&theme.path)]
        .into_iter()
        .filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_file()))
        .collect()
}

/// Every file of a folder reserved for a theme, except the [`skipped`] ones.
fn folder_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let walker = WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !skipped(&e.file_name().to_string_lossy()));
    for entry in walker {
        let entry = entry.map_err(|e| io::Error::other(e.to_string()))?;
        // Symbolic links are not followed: they could lead outside the theme.
        if entry.file_type().is_file() {
            out.push(entry.into_path());
        }
    }
    Ok(out)
}

/// Exports a theme to a zip archive, ready to be imported elsewhere (by
/// conky-studio or by hand): its folder, or only its own files when the folder
/// is shared, so that no unrelated file leaves the computer.
pub(crate) fn export(theme: &Theme, dest: &Path) -> Result<Exported> {
    let dir = theme.dir();
    let base = export_name(theme);
    let config_only = theme.in_shared_dir();
    let files = if config_only {
        let files = own_files(theme);
        if files.iter().any(|f| f == dest) {
            return Err(Error::ExportInsideTheme);
        }
        files
    } else {
        if dest.starts_with(dir) {
            return Err(Error::ExportInsideTheme);
        }
        folder_files(dir)?
    };
    let tmp = dest.with_file_name(format!(".{}.part", file_name(dest)));
    let result = (|| -> Result<()> {
        let mut zip = zip::ZipWriter::new(File::create(&tmp)?);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for path in &files {
            let rel = path.strip_prefix(dir).map_err(|e| io::Error::other(e.to_string()))?;
            let name = format!("{base}/{}", rel.to_string_lossy());
            zip.start_file(name, opts)
                .map_err(|e| io::Error::other(e.to_string()))?;
            io::copy(&mut File::open(path)?, &mut zip)?;
        }
        zip.finish().map_err(|e| io::Error::other(e.to_string()))?.flush()?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            fs::rename(&tmp, dest)?;
            Ok(Exported {
                files: files.len(),
                config_only,
            })
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_list_and_restore() {
        let root = tempfile::tempdir().unwrap();
        let themes = tempfile::tempdir().unwrap();
        let config = themes.path().join("t.conf");
        fs::write(&config, "conky.config = {}\nconky.text = [[v1]]\n").unwrap();
        let first = snapshot_in(root.path(), &config).unwrap().expect("first version");
        // Nothing changed: no new version.
        assert_eq!(snapshot_in(root.path(), &config).unwrap(), None);
        fs::write(&config, "conky.config = {}\nconky.text = [[v2]]\n").unwrap();
        snapshot_in(root.path(), &config).unwrap().expect("second version");
        let versions = list_in(root.path(), &config).unwrap();
        assert_eq!(versions.len(), 2);
        assert!(versions[0].id > versions[1].id);
        assert!(!versions[0].has_layout);

        fs::write(&config, "conky.config = {}\nconky.text = [[v3]]\n").unwrap();
        restore_in(root.path(), &config, &first, &[]).unwrap();
        assert!(fs::read_to_string(&config).unwrap().contains("v1"));
        // v3 was kept before the restore.
        assert_eq!(list_in(root.path(), &config).unwrap().len(), 3);
        assert!(restore_in(root.path(), &config, "../x", &[]).is_err());
    }

    #[test]
    fn keeps_only_the_latest() {
        let root = tempfile::tempdir().unwrap();
        let themes = tempfile::tempdir().unwrap();
        let config = themes.path().join("t.conf");
        for i in 0..HISTORY_MAX + 5 {
            fs::write(&config, format!("conky.text = [[{i}]]")).unwrap();
            snapshot_in(root.path(), &config).unwrap();
        }
        assert_eq!(list_in(root.path(), &config).unwrap().len(), HISTORY_MAX);
    }

    #[test]
    fn exports_without_backups() {
        let themes = tempfile::tempdir().unwrap();
        let dir = themes.path().join("Demo");
        fs::create_dir_all(dir.join("images")).unwrap();
        fs::write(dir.join("demo.conf"), "conky.text = [[x]]").unwrap();
        fs::write(dir.join("demo.conf.bak"), "old").unwrap();
        fs::write(dir.join("images/bg.png"), "png").unwrap();
        let theme = Theme {
            name: "Demo".into(),
            path: dir.join("demo.conf"),
            format: crate::theme::ConfigFormat::Lua,
        };
        let out = themes.path().join("demo.zip");
        assert_eq!(
            export(&theme, &out).unwrap(),
            Exported {
                files: 2,
                config_only: false
            }
        );
        let mut zip = zip::ZipArchive::new(File::open(&out).unwrap()).unwrap();
        let mut names: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["Demo/demo.conf", "Demo/images/bg.png"]);
        assert!(export(&theme, &dir.join("inside.zip")).is_err());
    }

    #[test]
    fn export_from_a_shared_folder_takes_only_the_theme() {
        let home = tempfile::tempdir().unwrap();
        for (name, text) in [
            (".conkyrc", "conky.config = {}\nconky.text = [[x]]"),
            (".conkyrc.layout.lua", "lua"),
            ("taxes.ods", "private"),
        ] {
            fs::write(home.path().join(name), text).unwrap();
        }
        // A layout that is a link would lead to another file.
        std::os::unix::fs::symlink(home.path().join("taxes.ods"), home.path().join(".conkyrc.layout.toml")).unwrap();
        let theme = Theme {
            name: "x".into(),
            path: home.path().join(".conkyrc"),
            format: crate::theme::ConfigFormat::Lua,
        };
        // Inside the shared folder: allowed, except over the theme itself.
        assert!(export(&theme, &theme.path).is_err());
        let out = home.path().join("x.zip");
        assert_eq!(
            export(&theme, &out).unwrap(),
            Exported {
                files: 2,
                config_only: true
            }
        );
        let mut zip = zip::ZipArchive::new(File::open(&out).unwrap()).unwrap();
        let names: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
            .collect();
        assert_eq!(names, ["conkyrc/.conkyrc", "conkyrc/.conkyrc.layout.lua"]);
        // It can be imported again.
        let themes = tempfile::tempdir().unwrap();
        assert_eq!(
            crate::import::import_into(&out, themes.path()).unwrap().configs.len(),
            1
        );
    }
}
