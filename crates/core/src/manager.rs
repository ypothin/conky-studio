//! Opérations de haut niveau sur les widgets, partagées par la CLI et l'interface :
//! elles combinent thèmes, réglages mémorisés et processus.
//!
//! Ces fonctions peuvent bloquer jusqu'à quelques secondes (vérification du
//! démarrage de conky, attente de son arrêt) : une interface graphique doit
//! les appeler hors du thread principal.

use crate::tr;

use std::fmt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use crate::backend::{self, Backend, Layer};
use crate::convert;
use crate::import;
use crate::process;
use crate::settings::{Settings, WidgetSettings};
use crate::theme::{self, ConfigFormat, Theme};
use crate::{Error, Result};

/// Délai laissé à conky pour s'arrêter avant de le relancer.
const RESTART_TIMEOUT: Duration = Duration::from_secs(3);

/// Sérialise les opérations : l'interface peut en lancer plusieurs à la suite
/// (curseur déplacé, interrupteur…) et elles lisent puis réécrivent les
/// réglages et les processus.
static OPERATIONS: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    // Une opération qui a paniqué ne laisse pas d'état incohérent ici.
    OPERATIONS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Réglage demandé mais sans effet dans la situation actuelle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// Config 1.9 : lancée telle quelle, sans adaptation au backend.
    LegacyFormat { backend: Backend, custom: bool },
    /// La couche « premier plan » n'est pas gérée avec ce backend.
    LayerUnsupported { backend: Backend },
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::LegacyFormat { backend, custom } => {
                if *custom {
                    f.write_str(&tr!(
                        "old 1.9 syntax: started as is, without adapting to the {} backend (layer and screen are ignored)",
                        backend
                    ))
                } else {
                    f.write_str(&tr!(
                        "old 1.9 syntax: started as is, without adapting to the {} backend",
                        backend
                    ))
                }
            }
            Warning::LayerUnsupported { backend } => f.write_str(&tr!(
                "the “above windows” layer is not supported yet with the {} backend",
                backend
            )),
        }
    }
}

/// Résultat d'un lancement réussi.
#[derive(Debug, Clone)]
pub struct Launched {
    pub pid: u32,
    pub backend: Backend,
    pub warnings: Vec<Warning>,
}

/// Lance un thème avec des réglages donnés (sans les enregistrer).
pub fn launch(theme: &Theme, w: &WidgetSettings, backend: Backend) -> Result<Launched> {
    let mut warnings = Vec::new();
    let custom = w.layer != Layer::Desktop || w.screen.is_some();
    if theme.format == ConfigFormat::Legacy && !w.raw {
        warnings.push(Warning::LegacyFormat { backend, custom });
    } else if w.layer == Layer::Above && !w.raw && !backend.supports_layer() {
        warnings.push(Warning::LayerUnsupported { backend });
    }
    let pid = process::start(theme, backend, &w.options(), w.raw)?;
    Ok(Launched {
        pid,
        backend,
        warnings,
    })
}

/// Lance un thème avec ses réglages mémorisés, modifiés par `edit`, puis
/// enregistre ces réglages et le marque pour `restore`.
pub fn start(
    theme: &Theme,
    edit: impl FnOnce(&mut WidgetSettings),
) -> Result<(Launched, WidgetSettings)> {
    let _guard = lock();
    if process::is_running(theme) {
        return Err(Error::AlreadyRunning(theme.name.clone()));
    }
    let mut settings = Settings::load()?;
    let mut w = settings.get_or_default(&theme.path);
    edit(&mut w);
    w.enabled = true;

    let launched = launch(theme, &w, backend::detect().backend)?;
    settings.upsert(w.clone());
    settings.save()?;
    Ok((launched, w))
}

/// Revient à une version de l'historique et redémarre le widget s'il tourne
/// (un script de disposition modifié n'est relu qu'au démarrage).
pub fn restore_version(theme: &Theme, id: &str) -> Result<Option<Launched>> {
    let _guard = lock();
    crate::history::restore(&theme.path, id, &crate::blocks::catalog())?;
    if !process::is_running(theme) {
        return Ok(None);
    }
    let w = Settings::load()?.get_or_default(&theme.path);
    process::stop_and_wait(theme, RESTART_TIMEOUT)?;
    Ok(Some(launch(theme, &w, backend::detect().backend)?))
}

/// Comment de nouveaux réglages ont été appliqués.
#[derive(Debug, Clone)]
pub enum Applied {
    /// Le thème ne tourne pas : réglages seulement enregistrés.
    Saved,
    /// Appliqués à chaud : conky a rechargé sa config, sans redémarrer.
    Reloaded,
    /// conky a dû être redémarré.
    Restarted(Launched),
}

/// Modifie les réglages d'un thème et les applique s'il tourne : à chaud si
/// possible, sinon en le redémarrant.
pub fn update(
    theme: &Theme,
    edit: impl FnOnce(&mut WidgetSettings),
) -> Result<(WidgetSettings, Applied)> {
    let _guard = lock();
    let mut settings = Settings::load()?;
    let mut w = settings.get_or_default(&theme.path);
    edit(&mut w);
    settings.upsert(w.clone());
    settings.save()?;

    if !process::is_running(theme) {
        return Ok((w, Applied::Saved));
    }
    let backend = backend::detect().backend;
    if process::reload(theme, backend, &w.options(), w.raw)? {
        return Ok((w, Applied::Reloaded));
    }
    process::stop_and_wait(theme, RESTART_TIMEOUT)?;
    let launched = launch(theme, &w, backend)?;
    Ok((w, Applied::Restarted(launched)))
}

/// Résultat d'un arrêt.
#[derive(Debug, Clone, Copy)]
pub struct Stopped {
    /// Nombre d'instances arrêtées.
    pub instances: usize,
    /// Le thème était-il relancé par `restore` (et ne l'est plus) ?
    pub was_enabled: bool,
}

/// Arrête un thème et le retire de `restore`.
pub fn stop(theme: &Theme) -> Result<Stopped> {
    let _guard = lock();
    let instances = process::stop(theme)?;
    let mut settings = Settings::load()?;
    let mut was_enabled = false;
    if let Some(mut w) = settings.get(&theme.path).cloned()
        && w.enabled {
            was_enabled = true;
            w.enabled = false;
            settings.upsert(w);
            settings.save()?;
        }
    Ok(Stopped {
        instances,
        was_enabled,
    })
}

/// Arrête tous les conky et retire tous les widgets de `restore`.
/// Renvoie le nombre de processus arrêtés.
pub fn stop_all() -> Result<usize> {
    let _guard = lock();
    let running = process::running();
    for r in &running {
        process::stop_pid(r.pid)?;
    }
    let mut settings = Settings::load()?;
    for w in &mut settings.widgets {
        w.enabled = false;
    }
    settings.save()?;
    Ok(running.len())
}

/// Bilan de [`restore`].
#[derive(Debug, Default)]
pub struct RestoreReport {
    pub started: Vec<(Theme, WidgetSettings, Launched)>,
    pub already_running: usize,
    pub failed: Vec<(PathBuf, Error)>,
}

impl RestoreReport {
    pub fn is_empty(&self) -> bool {
        self.started.is_empty() && self.already_running == 0 && self.failed.is_empty()
    }
}

/// Relance tous les widgets marqués pour `restore` qui ne tournent pas.
pub fn restore() -> Result<RestoreReport> {
    let _guard = lock();
    let settings = Settings::load()?;
    let backend = backend::detect().backend;
    let mut report = RestoreReport::default();

    for w in settings.enabled() {
        let theme = match theme::find(&[], &w.path.to_string_lossy()) {
            Ok(t) => t,
            Err(e) => {
                report.failed.push((w.path.clone(), e));
                continue;
            }
        };
        if process::is_running(&theme) {
            report.already_running += 1;
            continue;
        }
        match launch(&theme, w, backend) {
            Ok(l) => report.started.push((theme, w.clone(), l)),
            Err(e) => report.failed.push((w.path.clone(), e)),
        }
    }
    Ok(report)
}

/// Supprime un thème importé : arrête ses widgets, oublie leurs réglages,
/// puis efface son dossier et ses polices. Renvoie le dossier supprimé.
pub fn remove_imported(theme: &Theme) -> Result<PathBuf> {
    let _guard = lock();
    let dir = import::imported_dir(theme).ok_or_else(|| Error::NotImported(theme.name.clone()))?;

    // Toutes les configs du dossier, pas seulement celle choisie.
    for t in theme::scan_dir(&dir, &dir) {
        process::stop_and_wait(&t, RESTART_TIMEOUT)?;
    }
    let mut settings = Settings::load()?;
    let before = settings.widgets.len();
    settings.widgets.retain(|w| !w.path.starts_with(&dir));
    if settings.widgets.len() != before {
        settings.save()?;
    }
    import::remove_imported_dir(&dir)?;
    Ok(dir)
}

/// Résultat de [`convert()`].
#[derive(Debug, Clone)]
pub struct Converted {
    /// Copie de la config d'origine.
    pub backup: PathBuf,
    /// Nombre de réglages convertis.
    pub settings: usize,
    /// Le widget tournait et a été relancé avec la config convertie.
    pub restarted: Option<Launched>,
}

fn write_new(path: &std::path::Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(data)?;
    Ok(())
}

/// Chemin de sauvegarde libre : `<fichier>.conky19.bak`, puis `.conky19-2.bak`…
fn backup_path(path: &std::path::Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut candidate = path.with_file_name(format!("{name}.conky19.bak"));
    let mut n = 2;
    while candidate.symlink_metadata().is_ok() {
        candidate = path.with_file_name(format!("{name}.conky19-{n}.bak"));
        n += 1;
    }
    candidate
}

/// Convertit sur place une config 1.9 en syntaxe Lua, après en avoir fait une
/// copie de sauvegarde. Le chemin ne change pas : les réglages mémorisés sont
/// conservés. Un widget lancé est relancé avec la nouvelle config.
pub fn convert(theme: &Theme) -> Result<Converted> {
    let _guard = lock();
    if theme.format != ConfigFormat::Legacy {
        return Err(Error::Convert(tr!("“{}” already uses the Lua syntax", theme.name)));
    }
    let src = std::fs::read_to_string(&theme.path)?;
    let origin = theme
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let conversion = convert::convert_legacy(&src, &origin)?;

    // Fichiers créés avec `create_new` : jamais d'écriture à travers un lien
    // symbolique déjà présent sous ce nom.
    let backup = backup_path(&theme.path);
    write_new(&backup, src.as_bytes())?;
    // Écriture atomique dans le même dossier, en gardant les droits d'origine.
    let tmp = theme.path.with_extension("conky-studio.tmp");
    let _ = std::fs::remove_file(&tmp); // reste d'un essai interrompu (supprime le lien, pas sa cible)
    write_new(&tmp, conversion.lua.as_bytes())?;
    if let Ok(meta) = std::fs::metadata(&theme.path) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    if let Err(e) = std::fs::rename(&tmp, &theme.path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }

    let mut restarted = None;
    if process::is_running(theme) {
        let converted = Theme {
            format: ConfigFormat::Lua,
            ..theme.clone()
        };
        process::stop_and_wait(&converted, RESTART_TIMEOUT)?;
        let w = Settings::load()?.get_or_default(&converted.path);
        restarted = Some(launch(&converted, &w, backend::detect().backend)?);
    }
    Ok(Converted {
        backup,
        settings: conversion.settings,
        restarted,
    })
}

/// Génère l'aperçu d'un thème : capture du widget s'il tourne, sinon
/// lancement temporaire (au premier plan pour qu'il soit dessiné), capture
/// après quelques secondes, puis arrêt.
pub fn generate_preview(theme: &Theme) -> Result<PathBuf> {
    use std::time::{Duration, Instant};
    let _guard = lock();
    if process::is_running(theme) {
        return crate::preview::capture_running(theme);
    }
    let mut w = Settings::load()?.get_or_default(&theme.path);
    if !w.raw {
        w.layer = Layer::Above;
    }
    launch(theme, &w, backend::detect().backend)?;
    let result = {
        // Attente de la fenêtre, puis d'un premier dessin complet.
        let deadline = Instant::now() + Duration::from_secs(6);
        while crate::geometry::widget_window(theme).is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(2500));
        crate::preview::capture_running(theme)
    };
    process::stop_and_wait(theme, RESTART_TIMEOUT)?;
    result
}

// --- Façade des opérations sur les fichiers des thèmes ---------------------
//
// Les interfaces (ligne de commande, fenêtre) passent par ici pour tout ce qui
// modifie des fichiers : les modules qui font le travail restent internes.

/// Importe un thème (archive, dossier ou config), sans rien exécuter.
pub fn import_theme(source: &std::path::Path) -> Result<import::ImportReport> {
    import::import(source)
}

/// Installe les polices fournies avec un thème qui vient d'être importé.
pub fn install_imported_fonts(report: &import::ImportReport) -> Result<usize> {
    import::install_fonts(report)
}

/// Installe les polices d'un thème déjà importé.
pub fn install_theme_fonts(theme: &Theme) -> Result<usize> {
    import::install_theme_fonts(theme)
}

/// Crée un thème à partir d'un modèle (`empty`, `sidebar`, `cards`, `gauges`).
pub fn create_theme(name: &str, template: &str) -> Result<Theme> {
    crate::templates::create(name, template)
}

/// Redirige vers le dossier du thème les chemins écrits pour l'installation
/// de son auteur (copie `.bak` gardée). Renvoie le nombre de chemins réparés.
pub fn repair_paths(theme: &Theme) -> Result<usize> {
    let _guard = lock();
    crate::paths::fix_theme(theme, true)
}

/// Exporte le dossier du thème dans une archive zip.
pub fn export_theme(theme: &Theme, dest: &std::path::Path) -> Result<usize> {
    crate::history::export(theme, dest)
}

/// Ce que la fiche d'un thème signale : chemins cassés, polices manquantes,
/// versions enregistrées.
#[derive(Debug, Clone, Default)]
pub struct Details {
    pub broken_paths: Vec<crate::paths::Broken>,
    pub missing_fonts: Vec<PathBuf>,
    pub versions: Vec<crate::history::Version>,
}

/// Rassemble les [`Details`] d'un thème (lectures de fichiers et `fc-list` :
/// à appeler hors du fil de l'interface). Les polices zippées d'un thème
/// importé sont extraites au passage, une seule fois.
pub fn details(theme: &Theme) -> Details {
    let missing_fonts = match import::imported_dir(theme) {
        Some(dir) => {
            import::unpack_font_zips(&dir);
            import::missing_fonts(theme)
        }
        None => Vec::new(),
    };
    Details {
        broken_paths: crate::paths::broken_in(theme),
        missing_fonts,
        versions: crate::history::list(&theme.path).unwrap_or_default(),
    }
}
