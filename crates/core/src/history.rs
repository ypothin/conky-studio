//! Historique des versions d'un thème et export en archive.
//!
//! Avant chaque enregistrement depuis l'éditeur, la config et sa disposition
//! sont copiées dans `~/.local/share/conky-studio/history/<clé>/<horodatage>/`.
//! Les `HISTORY_MAX` dernières versions sont gardées ; une version identique à
//! la précédente n'est pas recopiée.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use walkdir::WalkDir;

use crate::layout;
use crate::theme::Theme;
use crate::{Error, Result};

/// Nombre de versions gardées par thème.
pub const HISTORY_MAX: usize = 30;

/// Fichier qui retient la config d'origine dans le dossier d'historique.
const ORIGIN: &str = "origin.txt";

/// Une version enregistrée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// Identifiant : millisecondes depuis l'époque Unix.
    pub id: String,
    /// Secondes depuis l'époque Unix.
    pub time: u64,
    /// La version contient une disposition.
    pub has_layout: bool,
}

fn history_root() -> Result<PathBuf> {
    dirs::data_dir()
        .map(|d| d.join("conky-studio").join("history"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "data directory not found").into())
}

/// Clé stable d'un chemin de config (FNV-1a 64 bits), plus son nom lisible.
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

/// Fichiers suivis : la config et, s'il existe, son `.layout.toml`.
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

/// Copie l'état actuel (sur disque) de la config dans l'historique. Renvoie
/// l'identifiant créé, ou `None` si rien n'a changé depuis la dernière version.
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
    // Deux enregistrements dans la même milliseconde : identifiant suivant.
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

/// Versions d'une config, de la plus récente à la plus ancienne.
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

/// Revient à une version. L'état actuel est d'abord gardé dans l'historique,
/// pour pouvoir annuler la restauration.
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
    crate::editor::write_file(config, &fs::read_to_string(&saved_config)?)?;
    let toml = layout::toml_file(config);
    let saved_toml = version.join(file_name(&toml));
    if saved_toml.is_file() {
        crate::editor::write_file(&toml, &fs::read_to_string(&saved_toml)?)?;
        // Le script de dessin est regénéré depuis la disposition restaurée.
        if let Some(l) = layout::load(config)? {
            layout::save(config, &l, catalog)?;
        }
    } else if toml.is_file() {
        // La version n'avait pas de disposition : on garde le fichier de côté.
        fs::rename(&toml, toml.with_extension("toml.bak"))?;
    }
    Ok(())
}

/// Date et heure locales d'un horodatage (« 2026-12-10 14:05 »).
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

/// Fichier ignoré à l'export : sauvegardes et fichiers cachés.
fn skipped(name: &str) -> bool {
    name.starts_with('.') || name.ends_with(".bak") || name.ends_with('~')
}

/// Exporte le dossier du thème dans une archive zip, prête à être importée
/// ailleurs (par conky-studio ou à la main). Renvoie le nombre de fichiers.
pub(crate) fn export(theme: &Theme, dest: &Path) -> Result<usize> {
    let dir = theme.dir();
    let base = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "theme".into());
    if dest.starts_with(dir) {
        return Err(Error::ExportInsideTheme);
    }
    let tmp = dest.with_file_name(format!(".{}.part", file_name(dest)));
    let result = (|| -> Result<usize> {
        let mut zip = zip::ZipWriter::new(File::create(&tmp)?);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut count = 0;
        let walker = WalkDir::new(dir)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !skipped(&e.file_name().to_string_lossy()));
        for entry in walker {
            let entry = entry.map_err(|e| io::Error::other(e.to_string()))?;
            // Les liens symboliques ne sont pas suivis : ils pourraient sortir du thème.
            if !entry.file_type().is_file() {
                continue;
            }
            let rel = entry
                .path()
                .strip_prefix(dir)
                .map_err(|e| io::Error::other(e.to_string()))?;
            let name = format!("{base}/{}", rel.to_string_lossy());
            zip.start_file(name, opts)
                .map_err(|e| io::Error::other(e.to_string()))?;
            io::copy(&mut File::open(entry.path())?, &mut zip)?;
            count += 1;
        }
        zip.finish().map_err(|e| io::Error::other(e.to_string()))?.flush()?;
        Ok(count)
    })();
    match result {
        Ok(n) => {
            fs::rename(&tmp, dest)?;
            Ok(n)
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
        // Rien n'a changé : pas de nouvelle version.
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
        // v3 a été gardée avant la restauration.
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
        assert_eq!(export(&theme, &out).unwrap(), 2);
        let mut zip = zip::ZipArchive::new(File::open(&out).unwrap()).unwrap();
        let mut names: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["Demo/demo.conf", "Demo/images/bg.png"]);
        assert!(export(&theme, &dir.join("inside.zip")).is_err());
    }
}
