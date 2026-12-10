//! Import de thèmes depuis une archive (zip, tar, tar.gz, tar.bz2, tar.xz, 7z),
//! un dossier ou un fichier de config isolé, vers
//! `~/.local/share/conky-studio/themes/<nom>/`.
//!
//! Les archives viennent d'Internet : elles ne sont pas dignes de confiance.
//!
//! - chemins absolus ou contenant `..` : archive refusée (« zip slip ») ;
//! - liens symboliques et fichiers spéciaux : ignorés, jamais créés ;
//! - taille totale, taille par fichier et nombre d'entrées plafonnés, en
//!   comptant les octets réellement décompressés (bombes de décompression) ;
//! - droits réduits à 0644 / 0755 (pas de setuid) ;
//! - extraction dans un dossier temporaire, supprimé en cas d'échec, puis
//!   déplacement atomique ;
//! - rien n'est exécuté. Le rapport signale en revanche les commandes que le
//!   thème lancera quand on l'activera (`${exec}`, `lua_load`, `os.execute`…).

use crate::n_;

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use walkdir::WalkDir;

use crate::theme::{self, IMPORT_TMP_PREFIX, Theme};
use crate::{Error, Result};

/// Taille décompressée maximale d'un thème.
pub const MAX_TOTAL_SIZE: u64 = 256 * 1024 * 1024;
/// Taille maximale d'un fichier.
pub const MAX_FILE_SIZE: u64 = 64 * 1024 * 1024;
/// Nombre maximal de fichiers et dossiers.
pub const MAX_ENTRIES: usize = 20_000;
/// Taille maximale d'un fichier analysé à la recherche de commandes.
const MAX_SCAN_SIZE: u64 = 1024 * 1024;
/// Nombre maximal de commandes signalées.
const MAX_FINDINGS: usize = 100;

const FONT_EXTENSIONS: &[&str] = &["ttf", "otf", "ttc"];

/// Motifs signalant qu'un thème exécute des commandes, et leur description.
const COMMAND_PATTERNS: &[(&str, &str)] = &[
    ("${exec", n_!("shell command")),
    ("$exec", n_!("shell command")),
    ("${texec", n_!("shell command")),
    ("$texec", n_!("shell command")),
    ("${pre_exec", n_!("shell command")),
    ("lua_load", n_!("Lua script loaded")),
    ("os.execute", n_!("command run from Lua")),
    ("io.popen", n_!("command run from Lua")),
];

/// Commande ou script que le thème exécutera une fois lancé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Fichier, relatif au dossier du thème.
    pub file: PathBuf,
    /// Ligne (à partir de 1), ou 0 pour un fichier entier (script).
    pub line: usize,
    /// Texte anglais : à traduire à l'affichage avec `i18n::gettext`.
    pub what: &'static str,
    /// Extrait de la ligne, tronqué.
    pub excerpt: String,
}

/// Bilan d'un import réussi.
#[derive(Debug, Clone)]
pub struct ImportReport {
    pub name: String,
    pub dir: PathBuf,
    pub configs: Vec<Theme>,
    pub fonts: Vec<PathBuf>,
    pub findings: Vec<Finding>,
    /// Liens symboliques et fichiers spéciaux ignorés.
    pub skipped: usize,
    /// Chemins codés en dur réécrits vers le dossier du thème.
    pub paths_fixed: usize,
}

/// Dossier des thèmes importés.
pub fn themes_root() -> Result<PathBuf> {
    dirs::data_dir()
        .map(|d| d.join("conky-studio").join("themes"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "data directory not found").into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Zip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    SevenZ,
    Directory,
    ConfigFile,
}

/// Extensions reconnues, de la plus longue à la plus courte.
const EXTENSIONS: &[(&str, Kind)] = &[
    (".cmtp.7z", Kind::SevenZ),
    (".tar.gz", Kind::TarGz),
    (".tar.bz2", Kind::TarBz2),
    (".tar.xz", Kind::TarXz),
    (".tgz", Kind::TarGz),
    (".tbz2", Kind::TarBz2),
    (".tbz", Kind::TarBz2),
    (".txz", Kind::TarXz),
    (".tar", Kind::Tar),
    (".zip", Kind::Zip),
    (".7z", Kind::SevenZ),
];

fn detect_kind(path: &Path) -> Result<(Kind, String)> {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if path.is_dir() {
        return Ok((Kind::Directory, file_name));
    }
    let lower = file_name.to_lowercase();
    for (ext, kind) in EXTENSIONS {
        if lower.ends_with(ext) && lower.len() > ext.len() {
            return Ok((*kind, file_name[..file_name.len() - ext.len()].to_owned()));
        }
    }
    let is_config = fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_SCAN_SIZE)
        && fs::read_to_string(path)
            .ok()
            .and_then(|c| theme::detect_format(&c))
            .is_some();
    if is_config {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().trim_start_matches('.').to_owned())
            .unwrap_or_default();
        return Ok((Kind::ConfigFile, stem));
    }
    Err(Error::UnsupportedArchive(path.to_owned()))
}

/// Nom de dossier sûr et lisible.
fn sanitize_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    let name: String = cleaned.chars().take(64).collect();
    if name.is_empty() { "theme".into() } else { name }
}

/// Chemin relatif sûr : uniquement des composants normaux.
fn safe_relative(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            // Pas de caractères de contrôle dans les noms (retours à la ligne…).
            Component::Normal(part) if part.to_string_lossy().chars().any(char::is_control) => {
                return None;
            }
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Écrit les entrées d'une archive sous `root` en appliquant les limites.
struct Extractor {
    root: PathBuf,
    total: u64,
    entries: usize,
    skipped: usize,
}

impl Extractor {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            total: 0,
            entries: 0,
            skipped: 0,
        }
    }

    fn count(&mut self) -> Result<()> {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(Error::ArchiveTooLarge);
        }
        Ok(())
    }

    fn dest(&self, rel: &Path) -> Result<PathBuf> {
        let rel = safe_relative(rel).ok_or_else(|| Error::UnsafeArchive(rel.display().to_string()))?;
        Ok(self.root.join(rel))
    }

    fn dir(&mut self, rel: &Path) -> Result<()> {
        self.count()?;
        fs::create_dir_all(self.dest(rel)?)?;
        Ok(())
    }

    fn file(&mut self, rel: &Path, reader: &mut dyn Read, executable: bool) -> Result<()> {
        self.count()?;
        let dest = self.dest(rel)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let limit = MAX_FILE_SIZE.min(MAX_TOTAL_SIZE - self.total);
        let mut out = File::create(&dest)?;
        // On lit au plus `limit + 1` octets : un octet de trop signale le dépassement,
        // quelle que soit la taille annoncée par l'archive.
        let written = io::copy(&mut reader.take(limit + 1), &mut out)?;
        if written > limit {
            return Err(Error::ArchiveTooLarge);
        }
        self.total += written;
        let mode = if executable { 0o755 } else { 0o644 };
        fs::set_permissions(&dest, fs::Permissions::from_mode(mode))?;
        Ok(())
    }

    fn skip(&mut self) {
        self.skipped += 1;
    }
}

fn archive_error(e: impl std::fmt::Display) -> Error {
    Error::Archive(e.to_string())
}

fn extract_zip(path: &Path, ex: &mut Extractor) -> Result<()> {
    let mut archive = zip::ZipArchive::new(File::open(path)?).map_err(archive_error)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(archive_error)?;
        let Some(name) = entry.enclosed_name() else {
            let raw = entry.name().map(|n| n.into_owned()).unwrap_or_else(|_| "?".into());
            return Err(Error::UnsafeArchive(raw));
        };
        if entry.is_symlink() {
            ex.skip();
        } else if entry.is_dir() {
            ex.dir(&name)?;
        } else {
            let executable = entry.unix_mode().is_some_and(|m| m & 0o111 != 0);
            ex.file(&name, &mut entry, executable)?;
        }
    }
    Ok(())
}

fn extract_tar(reader: impl Read, ex: &mut Extractor) -> Result<()> {
    let mut archive = tar::Archive::new(reader);
    for entry in archive.entries().map_err(archive_error)? {
        let mut entry = entry.map_err(archive_error)?;
        let path = entry.path().map_err(archive_error)?.into_owned();
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            ex.dir(&path)?;
        } else if kind.is_file() {
            let executable = entry.header().mode().is_ok_and(|m| m & 0o111 != 0);
            ex.file(&path, &mut entry, executable)?;
        } else {
            // Liens, périphériques, FIFO… et métadonnées : ignorés.
            ex.skip();
        }
    }
    Ok(())
}

fn extract_7z(path: &Path, ex: &mut Extractor) -> Result<()> {
    let mut reader =
        sevenz_rust2::ArchiveReader::new(File::open(path)?, sevenz_rust2::Password::empty()).map_err(archive_error)?;
    let mut failure: Option<Error> = None;
    reader
        .for_each_entries_with_decision(|entry, data| {
            // Les archives créées sous Windows peuvent utiliser `\`.
            let name = PathBuf::from(entry.name().replace('\\', "/"));
            let result = if entry.is_anti_item() {
                Ok(())
            } else if entry.is_directory() {
                ex.dir(&name)
            } else {
                ex.file(&name, data, false)
            };
            match result {
                Ok(()) => Ok(sevenz_rust2::EntryDecision::Continue),
                Err(e) => {
                    failure = Some(e);
                    Ok(sevenz_rust2::EntryDecision::Stop)
                }
            }
        })
        .map_err(archive_error)?;
    failure.map_or(Ok(()), Err)
}

/// Copie un dossier en appliquant les mêmes règles qu'une archive.
fn copy_dir(src: &Path, ex: &mut Extractor) -> Result<()> {
    for entry in WalkDir::new(src).min_depth(1).follow_links(false) {
        let entry = entry.map_err(|e| Error::Io(e.into()))?;
        let rel = entry.path().strip_prefix(src).unwrap_or(entry.path());
        let ft = entry.file_type();
        if ft.is_dir() {
            ex.dir(rel)?;
        } else if ft.is_file() {
            let executable = entry.metadata().is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
            ex.file(rel, &mut File::open(entry.path())?, executable)?;
        } else {
            ex.skip();
        }
    }
    Ok(())
}

/// Supprime le dossier temporaire si l'import n'est pas allé au bout.
struct TempDir(Option<PathBuf>);

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

pub(crate) fn unique_dest(root: &Path, name: &str) -> (PathBuf, String) {
    let mut candidate = name.to_owned();
    let mut n = 2;
    while root.join(&candidate).exists() {
        candidate = format!("{name}-{n}");
        n += 1;
    }
    (root.join(&candidate), candidate)
}

/// Importe un thème. Rien n'est exécuté.
pub(crate) fn import(source: &Path) -> Result<ImportReport> {
    let root = themes_root()?;
    import_into(source, &root)
}

/// Comme [`import`], vers un dossier de thèmes donné (tests).
pub(crate) fn import_into(source: &Path, root: &Path) -> Result<ImportReport> {
    let (kind, stem) = detect_kind(source)?;
    fs::create_dir_all(root)?;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let tmp = root.join(format!("{IMPORT_TMP_PREFIX}{}-{nanos}", std::process::id()));
    fs::create_dir(&tmp)?;
    let mut guard = TempDir(Some(tmp.clone()));

    let mut ex = Extractor::new(tmp.clone());
    match kind {
        Kind::Zip => extract_zip(source, &mut ex)?,
        Kind::Tar => extract_tar(File::open(source)?, &mut ex)?,
        Kind::TarGz => extract_tar(flate2::read::GzDecoder::new(File::open(source)?), &mut ex)?,
        Kind::TarBz2 => extract_tar(bzip2::read::BzDecoder::new(File::open(source)?), &mut ex)?,
        Kind::TarXz => extract_tar(xz2::read::XzDecoder::new(File::open(source)?), &mut ex)?,
        Kind::SevenZ => extract_7z(source, &mut ex)?,
        Kind::Directory => copy_dir(source, &mut ex)?,
        Kind::ConfigFile => {
            let file_name = source.file_name().unwrap_or(OsStr::new("conky.conf"));
            // Un fichier caché (.conkyrc) ne serait pas visible dans le dossier.
            let name = file_name.to_string_lossy().trim_start_matches('.').to_owned();
            let name = if name.is_empty() { "conky.conf".into() } else { name };
            ex.file(Path::new(&name), &mut File::open(source)?, false)?;
        }
    }

    // Une archive contient souvent un unique dossier racine : on le prend tel quel.
    let entries: Vec<PathBuf> = fs::read_dir(&tmp)?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    let (content, raw_name) = match entries.as_slice() {
        [single] if single.is_dir() => (
            single.clone(),
            single
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| stem.clone()),
        ),
        _ => (tmp.clone(), stem),
    };

    if theme::scan_dir(&content, &content).is_empty() {
        // Des modèles et un script pour les remplir : le dire plutôt que
        // « rien trouvé ».
        let mut templates = false;
        let mut script = None;
        for e in files(&content) {
            let p = e.path();
            if fs::metadata(p).is_ok_and(|m| m.len() < 1024 * 1024)
                && fs::read_to_string(p).is_ok_and(|s| theme::is_template(&s))
            {
                templates = true;
            }
            if p.extension().is_some_and(|x| x == "py" || x == "sh") && script.is_none() {
                script = p.file_name().map(|n| n.to_string_lossy().into_owned());
            }
        }
        if templates {
            return Err(Error::TemplateOnly(script.unwrap_or_else(|| "?".into())));
        }
        return Err(Error::NoConfigFound);
    }

    let (dest, name) = unique_dest(root, &sanitize_name(&raw_name));
    fs::rename(&content, &dest)?;
    if content == tmp {
        guard.0 = None;
    }
    drop(guard);

    let configs = theme::scan_dir(&dest, root);
    unpack_font_zips(&dest);
    // Chemins de l'installation de l'auteur (~/.config/conky/<thème>/…).
    let paths_fixed = configs
        .iter()
        .map(|c| crate::paths::fix_theme(c, false).unwrap_or(0))
        .sum();
    let fonts = find_fonts(&dest);
    let findings = scan_commands(&dest);
    Ok(ImportReport {
        name,
        dir: dest,
        configs,
        fonts,
        findings,
        skipped: ex.skipped,
        paths_fixed,
    })
}

fn files(dir: &Path) -> impl Iterator<Item = walkdir::DirEntry> {
    WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
}

fn find_fonts(dir: &Path) -> Vec<PathBuf> {
    files(dir)
        .map(|e| e.into_path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| FONT_EXTENSIONS.contains(&e.to_lowercase().as_str()))
        })
        .collect()
}

/// Recherche les commandes que le thème exécutera.
pub fn scan_commands(dir: &Path) -> Vec<Finding> {
    let mut findings = Vec::new();
    for entry in files(dir) {
        let path = entry.path();
        let rel = path.strip_prefix(dir).unwrap_or(path).to_owned();
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_script = meta.permissions().mode() & 0o111 != 0
            || path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e, "sh" | "py" | "pl" | "rb" | "bash"));
        if is_script {
            findings.push(Finding {
                file: rel.clone(),
                line: 0,
                what: n_!("executable script"),
                excerpt: String::new(),
            });
        }
        if meta.len() > MAX_SCAN_SIZE {
            continue;
        }
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        for (i, line) in content.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("--") || trimmed.starts_with('#') {
                continue;
            }
            if let Some((_, what)) = COMMAND_PATTERNS.iter().find(|(p, _)| line.contains(p)) {
                findings.push(Finding {
                    file: rel.clone(),
                    line: i + 1,
                    what,
                    excerpt: trimmed.chars().take(120).collect(),
                });
            }
            if findings.len() >= MAX_FINDINGS {
                return findings;
            }
        }
    }
    findings
}

/// Dossier des polices installées pour un thème importé.
fn fonts_dir(theme_name: &str) -> Result<PathBuf> {
    dirs::font_dir()
        .or_else(|| dirs::data_dir().map(|d| d.join("fonts")))
        .map(|d| d.join("conky-studio").join(theme_name))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "fonts directory not found").into())
}

/// Taille maximale d'une police extraite d'une archive.
const MAX_FONT_SIZE: u64 = 32 * 1024 * 1024;

/// Extrait, à côté de l'archive, les polices des `.zip` d'un thème (souvent
/// fournies ainsi, avec leur licence). Seuls les fichiers de police sont
/// écrits, sous leur seul nom de fichier, sans écraser l'existant.
pub(crate) fn unpack_font_zips(dir: &Path) -> usize {
    // Plafonds globaux : un zip interne peut être une bombe de décompression
    // (des centaines d'entrées de 32 Mio très compressées).
    const MAX_TOTAL: u64 = 128 * 1024 * 1024;
    const MAX_FILES: usize = 200;
    let mut count = 0;
    let mut total: u64 = 0;
    let zips: Vec<PathBuf> = files(dir)
        .map(|e| e.into_path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")))
        .collect();
    for zip_path in zips {
        let Some(folder) = zip_path.parent() else { continue };
        let Ok(file) = File::open(&zip_path) else { continue };
        let Ok(mut archive) = zip::ZipArchive::new(file) else {
            continue;
        };
        for i in 0..archive.len() {
            if count >= MAX_FILES || total >= MAX_TOTAL {
                return count;
            }
            let Ok(mut entry) = archive.by_index(i) else { continue };
            let Some(name) = entry.enclosed_name().and_then(|n| n.file_name().map(|f| f.to_owned())) else {
                continue;
            };
            let is_font = Path::new(&name)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| FONT_EXTENSIONS.contains(&e.to_lowercase().as_str()));
            if !is_font || entry.is_dir() || entry.is_symlink() || entry.size() > MAX_FONT_SIZE {
                continue;
            }
            let dest = folder.join(&name);
            let Ok(mut out) = fs::OpenOptions::new().write(true).create_new(true).open(&dest) else {
                continue;
            };
            let limit = MAX_FONT_SIZE.min(MAX_TOTAL - total);
            if let Ok(n) = io::copy(&mut (&mut entry).take(limit), &mut out) {
                total += n;
                count += 1;
            } else {
                let _ = fs::remove_file(&dest);
            }
        }
    }
    count
}

/// Polices fournies par un thème importé qui ne sont pas installées (aucune
/// police connue de fontconfig ne porte leur nom de fichier).
pub(crate) fn missing_fonts(theme: &Theme) -> Vec<PathBuf> {
    let Some(dir) = imported_dir(theme) else {
        return Vec::new();
    };
    let fonts = find_fonts(&dir);
    if fonts.is_empty() {
        return fonts;
    }
    let Ok(out) = Command::new("fc-list").args(["-f", "%{file}\n"]).output() else {
        return Vec::new();
    };
    let installed: std::collections::HashSet<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| Path::new(l).file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    fonts
        .into_iter()
        .filter(|f| {
            f.file_name()
                .is_some_and(|n| !installed.contains(n.to_string_lossy().as_ref()))
        })
        .collect()
}

/// Extrait les polices zippées d'un thème importé et installe celles qui
/// manquent. Renvoie le nombre de polices installées.
pub(crate) fn install_theme_fonts(theme: &Theme) -> Result<usize> {
    let dir = imported_dir(theme).ok_or_else(|| Error::NotImported(theme.path.display().to_string()))?;
    unpack_font_zips(&dir);
    let fonts = missing_fonts(theme);
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    install_font_files(&name, &fonts)
}

/// Installe les polices d'un thème importé pour l'utilisateur.
/// Renvoie le nombre de polices copiées.
pub(crate) fn install_fonts(report: &ImportReport) -> Result<usize> {
    install_font_files(&report.name, &report.fonts)
}

fn install_font_files(theme_name: &str, fonts: &[PathBuf]) -> Result<usize> {
    if fonts.is_empty() {
        return Ok(0);
    }
    let dest = fonts_dir(theme_name)?;
    fs::create_dir_all(&dest)?;
    for font in fonts {
        if let Some(name) = font.file_name() {
            fs::copy(font, dest.join(name))?;
            fs::set_permissions(dest.join(name), fs::Permissions::from_mode(0o644))?;
        }
    }
    // Mise à jour du cache des polices ; sans fc-cache, elles seront vues au prochain démarrage.
    let _ = Command::new("fc-cache").arg("-f").arg(&dest).status();
    Ok(fonts.len())
}

/// Si le thème a été importé, renvoie son dossier (enfant direct de [`themes_root`]).
pub fn imported_dir(theme: &Theme) -> Option<PathBuf> {
    let root = themes_root().ok()?.canonicalize().ok()?;
    let rel = theme.path.strip_prefix(&root).ok()?;
    let first = rel.components().next()?;
    match first {
        Component::Normal(name) if rel.components().count() > 1 => Some(root.join(name)),
        _ => None,
    }
}

/// Supprime un thème importé et ses polices. Refuse tout dossier qui n'est pas
/// directement dans [`themes_root`].
pub fn remove_imported_dir(dir: &Path) -> Result<()> {
    let root = themes_root()?.canonicalize()?;
    let dir = dir.canonicalize()?;
    if dir.parent() != Some(root.as_path()) || fs::symlink_metadata(&dir)?.file_type().is_symlink() {
        return Err(Error::NotImported(dir.display().to_string()));
    }
    if let Some(name) = dir.file_name().and_then(|n| n.to_str())
        && let Ok(fonts) = fonts_dir(name)
        && fonts.is_dir()
    {
        fs::remove_dir_all(&fonts)?;
        let _ = Command::new("fc-cache").arg("-f").status();
    }
    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const CONFIG: &str = "conky.config = { alignment = 'top_right' }\nconky.text = [[ ${execi 60 uptime} ]]\n";

    fn tar_gz(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (path, data) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o4755); // setuid : doit être retiré
            header.set_entry_type(tar::EntryType::Regular);
            // set_path refuse `..` : on écrit le nom brut pour simuler une archive malveillante.
            let name = header.as_old_mut().name.as_mut();
            name[..path.len()].copy_from_slice(path.as_bytes());
            header.set_cksum();
            builder.append(&header, *data).unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap()
    }

    fn write(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
        let p = dir.join(name);
        File::create(&p).unwrap().write_all(data).unwrap();
        p
    }

    #[test]
    fn imports_tar_gz_with_single_root_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = write(
            tmp.path(),
            "Mon Thème v2.tar.gz",
            &tar_gz(&[("Gotham/Gotham.conf", CONFIG.as_bytes()), ("Gotham/font.TTF", b"x")]),
        );
        let root = tmp.path().join("themes");
        let report = import_into(&archive, &root).unwrap();
        assert_eq!(report.name, "Gotham");
        assert_eq!(report.configs.len(), 1);
        assert_eq!(report.configs[0].name, "Gotham/Gotham");
        assert_eq!(report.fonts.len(), 1);
        assert!(report.findings.iter().any(|f| f.what == "shell command" && f.line == 2));
        let mode = fs::metadata(root.join("Gotham/Gotham.conf"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o7777, 0o755, "setuid retiré");
        // Aucun dossier temporaire ne reste.
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    }

    #[test]
    fn refuses_path_traversal() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = write(
            tmp.path(),
            "evil.tar.gz",
            &tar_gz(&[("../evil.conf", CONFIG.as_bytes())]),
        );
        let root = tmp.path().join("themes");
        assert!(matches!(import_into(&archive, &root), Err(Error::UnsafeArchive(_))));
        assert!(!tmp.path().join("evil.conf").exists());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0, "dossier temporaire supprimé");
    }

    #[test]
    fn refuses_archives_without_config() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = write(tmp.path(), "x.tar.gz", &tar_gz(&[("readme.txt", b"hello")]));
        let root = tmp.path().join("themes");
        assert!(matches!(import_into(&archive, &root), Err(Error::NoConfigFound)));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }

    #[test]
    fn zip_with_symlink_and_bomb_limits() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("t.zip");
        {
            let mut z = zip::ZipWriter::new(File::create(&path).unwrap());
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("t/t.conf", opts).unwrap();
            z.write_all(CONFIG.as_bytes()).unwrap();
            z.add_symlink("t/link", "/etc/passwd", opts).unwrap();
            z.finish().unwrap();
        }
        let root = tmp.path().join("themes");
        let report = import_into(&path, &root).unwrap();
        assert_eq!(report.skipped, 1);
        assert!(!root.join("t/link").exists());
    }

    #[test]
    fn imports_single_config_and_avoids_name_clash() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = write(tmp.path(), ".conkyrc", CONFIG.as_bytes());
        let root = tmp.path().join("themes");
        let a = import_into(&cfg, &root).unwrap();
        let b = import_into(&cfg, &root).unwrap();
        assert_eq!(a.name, "conkyrc");
        assert_eq!(b.name, "conkyrc-2");
        assert!(root.join("conkyrc/conkyrc").is_file());
    }

    #[test]
    fn rejects_unknown_files() {
        let tmp = tempfile::tempdir().unwrap();
        let f = write(tmp.path(), "photo.png", b"\x89PNG");
        assert!(matches!(
            import_into(&f, &tmp.path().join("themes")),
            Err(Error::UnsupportedArchive(_))
        ));
    }

    #[test]
    fn imports_7z() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src/Meteo");
        fs::create_dir_all(&src).unwrap();
        write(&src, "meteo.conf", CONFIG.as_bytes());
        let archive = tmp.path().join("Meteo.cmtp.7z");
        sevenz_rust2::compress_to_path(tmp.path().join("src"), &archive).unwrap();
        let report = import_into(&archive, &tmp.path().join("themes")).unwrap();
        assert_eq!(report.configs.len(), 1);
        assert!(report.dir.join("meteo.conf").is_file() || report.dir.join("Meteo/meteo.conf").is_file());
    }

    #[test]
    fn names_are_sanitized() {
        assert_eq!(sanitize_name("../../etc"), "_.._etc");
        assert_eq!(sanitize_name("Mon thème/v2"), "Mon thème_v2");
        assert_eq!(sanitize_name(""), "theme");
        assert_eq!(sanitize_name("..."), "theme");
    }

    #[test]
    fn safe_relative_rejects_escapes() {
        assert!(safe_relative(Path::new("../a")).is_none());
        assert!(safe_relative(Path::new("/etc/passwd")).is_none());
        assert!(safe_relative(Path::new("a/../../b")).is_none());
        assert_eq!(safe_relative(Path::new("./a/b")), Some(PathBuf::from("a/b")));
        assert!(safe_relative(Path::new("a/b\nc")).is_none());
    }
}
