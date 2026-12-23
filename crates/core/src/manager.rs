//! High-level widget operations, shared by the CLI and the GUI:
//! they combine themes, saved settings and processes.
//!
//! These functions can block for up to a few seconds (checking that conky
//! started, waiting for it to stop): a GUI must call them off the
//! main thread.

use crate::instances;
use crate::tr;

use std::fmt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use crate::backend::{self, Backend, Layer};
use crate::convert;
use crate::files::write_atomic;
use crate::import;
use crate::placement;
use crate::process;
use crate::settings::{MAX_START_DELAY, Settings, WidgetSettings};
use crate::theme::{self, ConfigFormat, Theme};
use crate::{Error, Result};

/// Time given to conky to stop before starting it again.
const RESTART_TIMEOUT: Duration = Duration::from_secs(3);

/// Serialises the operations: the GUI can start several in a row
/// (slider moved, switch…) and they read then rewrite the
/// settings and the processes.
static OPERATIONS: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    // An operation that panicked leaves no inconsistent state here.
    OPERATIONS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Setting requested but without effect in the current situation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// 1.9 config: started as is, without adapting it to the backend.
    LegacyFormat { backend: Backend, custom: bool },
    /// The "foreground" layer is not supported with this backend.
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

/// Result of a successful start.
#[derive(Debug, Clone)]
pub struct Launched {
    pub pid: u32,
    pub backend: Backend,
    pub warnings: Vec<Warning>,
}

/// Starts a theme with given settings (without saving them).
pub fn launch(theme: &Theme, w: &WidgetSettings, backend: Backend) -> Result<Launched> {
    let mut warnings = Vec::new();
    let custom = w.layer != Layer::Desktop || w.screen.is_some();
    if theme.format == ConfigFormat::Legacy && !w.raw {
        warnings.push(Warning::LegacyFormat { backend, custom });
    } else if w.layer == Layer::Above && !w.raw && !backend.supports_layer() {
        warnings.push(Warning::LayerUnsupported { backend });
    }
    let pid = process::start(theme, backend, &w.options(), w.raw)?;
    Ok(Launched { pid, backend, warnings })
}

/// Starts a theme with its saved settings, modified by `edit`, then
/// saves these settings and marks it for `restore`.
pub fn start(theme: &Theme, edit: impl FnOnce(&mut WidgetSettings)) -> Result<(Launched, WidgetSettings)> {
    let _guard = lock();
    if instances::is_running(theme) {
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

/// Goes back to a version from the history and restarts the widget if it is
/// running (a modified layout script is only read at startup).
pub fn restore_version(theme: &Theme, id: &str) -> Result<Option<Launched>> {
    let _guard = lock();
    crate::history::restore(&theme.path, id, &crate::blocks::catalog())?;
    if !instances::is_running(theme) {
        return Ok(None);
    }
    let w = Settings::load()?.get_or_default(&theme.path);
    instances::stop_and_wait(theme, RESTART_TIMEOUT)?;
    Ok(Some(launch(theme, &w, backend::detect().backend)?))
}

/// How new settings were applied.
#[derive(Debug, Clone)]
pub enum Applied {
    /// The theme is not running: settings only saved.
    Saved,
    /// Applied live: conky reloaded its config without restarting.
    Reloaded,
    /// conky had to be restarted.
    Restarted(Launched),
}

/// Changes the settings of a theme and applies them if it is running: live
/// if possible, otherwise by restarting it.
pub fn update(theme: &Theme, edit: impl FnOnce(&mut WidgetSettings)) -> Result<(WidgetSettings, Applied)> {
    let _guard = lock();
    let mut settings = Settings::load()?;
    let mut w = settings.get_or_default(&theme.path);
    edit(&mut w);
    settings.upsert(w.clone());
    settings.save()?;
    let applied = apply(theme, &w)?;
    Ok((w, applied))
}

/// Applies the settings of a theme to its widget, if it is running.
fn apply(theme: &Theme, w: &WidgetSettings) -> Result<Applied> {
    if !instances::is_running(theme) {
        return Ok(Applied::Saved);
    }
    let backend = backend::detect().backend;
    if process::reload(theme, backend, &w.options(), w.raw)? {
        return Ok(Applied::Reloaded);
    }
    instances::stop_and_wait(theme, RESTART_TIMEOUT)?;
    Ok(Applied::Restarted(launch(theme, w, backend)?))
}

/// Writes the position and transparency chosen for a theme in the theme
/// itself, so that they go with it when it is shared. The previous version is
/// kept in the history. The screen stays a setting: it depends on the computer.
///
/// Returns `None` (nothing is done) if nothing was chosen.
pub fn save_placement(theme: &Theme) -> Result<Option<Applied>> {
    let _guard = lock();
    let mut settings = Settings::load()?;
    let mut w = settings.get_or_default(&theme.path);
    if !w.has_placement() {
        return Ok(None);
    }
    if theme.format == ConfigFormat::Legacy {
        return Err(Error::InvalidConfig(tr!("convert the theme to the Lua syntax first")));
    }
    let src = std::fs::read_to_string(&theme.path)?;
    let out = placement::write_in_theme(
        &src,
        backend::detect().backend,
        &w.options(),
        &process::conky_env(theme),
    )?;
    crate::history::snapshot(&theme.path)?;
    write_atomic(&theme.path, &out)?;
    w.reset_placement();
    settings.upsert(w.clone());
    settings.save()?;
    apply(theme, &w).map(Some)
}

/// Result of a stop.
#[derive(Debug, Clone, Copy)]
pub struct Stopped {
    /// Number of instances stopped.
    pub instances: usize,
    /// Was the theme restarted by `restore` (and no longer is)?
    pub was_enabled: bool,
}

/// Stops a theme and removes it from `restore`.
pub fn stop(theme: &Theme) -> Result<Stopped> {
    let _guard = lock();
    let instances = instances::stop(theme)?;
    let mut settings = Settings::load()?;
    let mut was_enabled = false;
    if let Some(mut w) = settings.get(&theme.path).cloned()
        && w.enabled
    {
        was_enabled = true;
        w.enabled = false;
        settings.upsert(w);
        settings.save()?;
    }
    Ok(Stopped { instances, was_enabled })
}

/// Stops every conky and removes every widget from `restore`.
/// Returns the number of processes stopped.
pub fn stop_all() -> Result<usize> {
    let _guard = lock();
    let running = instances::running();
    for r in &running {
        instances::stop_pid(r.pid)?;
    }
    let mut settings = Settings::load()?;
    for w in &mut settings.widgets {
        w.enabled = false;
    }
    settings.save()?;
    Ok(running.len())
}

/// Summary of [`restore`].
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

/// Waits for the delay chosen by the user, at login: the time for the desktop
/// to finish starting.
pub fn wait_start_delay() -> Result<()> {
    let delay = Settings::load()?.start_delay.min(MAX_START_DELAY);
    std::thread::sleep(Duration::from_secs(delay.into()));
    Ok(())
}

/// Changes the delay before the widgets start at login (in seconds).
pub fn set_start_delay(seconds: u32) -> Result<()> {
    let _guard = lock();
    let mut settings = Settings::load()?;
    settings.start_delay = seconds.min(MAX_START_DELAY);
    settings.save()
}

/// Restarts every widget marked for `restore` that is not running.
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
        if instances::is_running(&theme) {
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

/// Removes an imported theme: stops its widgets, forgets their settings,
/// then deletes its folder and its fonts. Returns the folder removed.
pub fn remove_imported(theme: &Theme) -> Result<PathBuf> {
    let _guard = lock();
    let dir = import::imported_dir(theme).ok_or_else(|| Error::NotImported(theme.name.clone()))?;

    // Every config in the folder, not only the chosen one.
    for t in theme::scan_dir(&dir, &dir) {
        instances::stop_and_wait(&t, RESTART_TIMEOUT)?;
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

/// Result of [`convert()`].
#[derive(Debug, Clone)]
pub struct Converted {
    /// Copy of the original config.
    pub backup: PathBuf,
    /// Number of settings converted.
    pub settings: usize,
    /// The widget was running and was restarted with the converted config.
    pub restarted: Option<Launched>,
}

fn write_new(path: &std::path::Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(data)?;
    Ok(())
}

/// Free backup path: `<file>.conky19.bak`, then `.conky19-2.bak`…
fn backup_path(path: &std::path::Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut candidate = path.with_file_name(format!("{name}.conky19.bak"));
    let mut n = 2;
    while candidate.symlink_metadata().is_ok() {
        candidate = path.with_file_name(format!("{name}.conky19-{n}.bak"));
        n += 1;
    }
    candidate
}

/// Converts a 1.9 config to the Lua syntax in place, after making a
/// backup copy. The path does not change: the saved settings are
/// kept. A running widget is restarted with the new config.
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

    // Files created with `create_new`: never write through a symbolic
    // link already present under that name.
    let backup = backup_path(&theme.path);
    write_new(&backup, src.as_bytes())?;
    // Atomic write in the same folder, keeping the original permissions.
    let tmp = theme.path.with_extension("conky-studio.tmp");
    let _ = std::fs::remove_file(&tmp); // left over from an interrupted attempt (removes the link, not its target)
    write_new(&tmp, conversion.lua.as_bytes())?;
    if let Ok(meta) = std::fs::metadata(&theme.path) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    if let Err(e) = std::fs::rename(&tmp, &theme.path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }

    let mut restarted = None;
    if instances::is_running(theme) {
        let converted = Theme {
            format: ConfigFormat::Lua,
            ..theme.clone()
        };
        instances::stop_and_wait(&converted, RESTART_TIMEOUT)?;
        let w = Settings::load()?.get_or_default(&converted.path);
        restarted = Some(launch(&converted, &w, backend::detect().backend)?);
    }
    Ok(Converted {
        backup,
        settings: conversion.settings,
        restarted,
    })
}

/// Generates the preview of a theme: captures the widget if it is running,
/// otherwise starts it temporarily (in the foreground so it gets drawn),
/// captures it after a few seconds, then stops it.
pub fn generate_preview(theme: &Theme) -> Result<PathBuf> {
    use std::time::{Duration, Instant};
    let _guard = lock();
    if instances::is_running(theme) {
        return crate::preview::capture_running(theme);
    }
    let mut w = Settings::load()?.get_or_default(&theme.path);
    if !w.raw {
        w.layer = Layer::Above;
    }
    launch(theme, &w, backend::detect().backend)?;
    let result = {
        // Wait for the window, then for a first complete drawing.
        let deadline = Instant::now() + Duration::from_secs(6);
        while crate::window::widget_window(theme).is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(2500));
        crate::preview::capture_running(theme)
    };
    instances::stop_and_wait(theme, RESTART_TIMEOUT)?;
    result
}

// --- Facade for operations on theme files ---------------------------------
//
// The interfaces (command line, window) go through here for anything that
// changes files: the modules doing the work stay internal.

/// Imports a theme (archive, folder or config), without running anything.
pub fn import_theme(source: &std::path::Path) -> Result<import::ImportReport> {
    import::import(source)
}

/// Installs the fonts shipped with a theme that was just imported.
pub fn install_imported_fonts(report: &import::ImportReport) -> Result<usize> {
    import::install_fonts(report)
}

/// Installs the fonts of a theme already imported.
pub fn install_theme_fonts(theme: &Theme) -> Result<usize> {
    import::install_theme_fonts(theme)
}

/// Creates a theme from a template (`empty`, `sidebar`, `cards`, `gauges`).
pub fn create_theme(name: &str, template: &str) -> Result<Theme> {
    crate::templates::create(name, template)
}

/// Redirects to the theme folder the paths written for its author's
/// installation (`.bak` copy kept). Returns the number of paths repaired.
pub fn repair_paths(theme: &Theme) -> Result<usize> {
    let _guard = lock();
    crate::paths::fix_theme(theme, true)
}

/// Exports a theme to a zip archive: its folder, or only its own files when
/// the folder is shared.
pub fn export_theme(theme: &Theme, dest: &std::path::Path) -> Result<crate::history::Exported> {
    crate::history::export(theme, dest)
}

/// What a theme's card reports: broken paths, missing fonts,
/// saved versions.
#[derive(Debug, Clone, Default)]
pub struct Details {
    pub broken_paths: Vec<crate::paths::Broken>,
    pub missing_fonts: Vec<PathBuf>,
    pub versions: Vec<crate::history::Version>,
}

/// Gathers the [`Details`] of a theme (file reads and `fc-list`:
/// call it off the GUI thread). The zipped fonts of an imported
/// theme are extracted along the way, only once.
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
