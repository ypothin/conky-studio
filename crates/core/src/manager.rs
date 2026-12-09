//! Opérations de haut niveau sur les widgets, partagées par la CLI et l'interface :
//! elles combinent thèmes, réglages mémorisés et processus.
//!
//! Ces fonctions peuvent bloquer jusqu'à quelques secondes (vérification du
//! démarrage de conky, attente de son arrêt) : une interface graphique doit
//! les appeler hors du thread principal.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use crate::backend::{self, Backend, Layer};
use crate::process;
use crate::settings::{Settings, WidgetSettings};
use crate::theme::{self, ConfigFormat, Theme};
use crate::{Error, Result};

/// Délai laissé à conky pour s'arrêter avant de le relancer.
const RESTART_TIMEOUT: Duration = Duration::from_secs(3);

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
                write!(
                    f,
                    "ancienne syntaxe 1.9 : lancé tel quel, sans adaptation au backend {backend}"
                )?;
                if *custom {
                    f.write_str(" (la couche et l'écran sont ignorés)")?;
                }
                Ok(())
            }
            Warning::LayerUnsupported { backend } => write!(
                f,
                "la couche « premier plan » n'est pas encore prise en charge avec le backend {backend}"
            ),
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

/// Modifie les réglages d'un thème et le relance s'il tourne.
/// Renvoie les nouveaux réglages et le lancement éventuel.
pub fn update(
    theme: &Theme,
    edit: impl FnOnce(&mut WidgetSettings),
) -> Result<(WidgetSettings, Option<Launched>)> {
    let mut settings = Settings::load()?;
    let mut w = settings.get_or_default(&theme.path);
    edit(&mut w);
    settings.upsert(w.clone());
    settings.save()?;

    if !process::is_running(theme) {
        return Ok((w, None));
    }
    process::stop_and_wait(theme, RESTART_TIMEOUT)?;
    let launched = launch(theme, &w, backend::detect().backend)?;
    Ok((w, Some(launched)))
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
    let instances = process::stop(theme)?;
    let mut settings = Settings::load()?;
    let mut was_enabled = false;
    if let Some(mut w) = settings.get(&theme.path).cloned() {
        if w.enabled {
            was_enabled = true;
            w.enabled = false;
            settings.upsert(w);
            settings.save()?;
        }
    }
    Ok(Stopped {
        instances,
        was_enabled,
    })
}

/// Arrête tous les conky et retire tous les widgets de `restore`.
/// Renvoie le nombre de processus arrêtés.
pub fn stop_all() -> Result<usize> {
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
