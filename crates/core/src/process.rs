//! Lancement, arrêt et suivi des instances conky.
//!
//! Pour adapter un thème au backend détecté sans modifier le fichier de
//! l'utilisateur, on génère un petit « wrapper » Lua dans `$XDG_RUNTIME_DIR` :
//!
//! ```lua
//! -- conky-studio-source: /home/u/.conky/Gotham/Gotham.conf
//! dofile([[/home/u/.conky/Gotham/Gotham.conf]])
//! conky.config.out_to_x = true
//! ...
//! ```
//!
//! La première ligne permet de retrouver le thème d'origine d'un conky en cours.

use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;

use crate::backend::{Backend, ConkyEnv, LaunchOptions};
use crate::theme_config;
use crate::theme::{ConfigFormat, Theme};
use crate::{Error, Result};

const SOURCE_MARKER: &str = "-- conky-studio-source: ";
/// Délai après lequel on vérifie que conky n'a pas planté au démarrage.
const STARTUP_CHECK: Duration = Duration::from_millis(400);

/// Une instance conky en cours d'exécution.
#[derive(Debug, Clone)]
pub struct RunningConky {
    pub pid: u32,
    /// Config d'origine (le thème, pas le wrapper). `None` si conky a été
    /// lancé sans `-c` (il utilise alors sa config par défaut).
    pub config: Option<PathBuf>,
    /// Vrai si l'instance a été lancée par conky-studio (via un wrapper).
    pub managed: bool,
}

/// Dossier des fichiers temporaires (wrappers, journaux). Sans
/// `$XDG_RUNTIME_DIR`, on se replie sur le cache de l'utilisateur, jamais sur
/// un dossier partagé comme `/tmp` : conky exécute le wrapper qui s'y trouve.
pub fn runtime_dir() -> PathBuf {
    dirs::runtime_dir()
        .or_else(|| dirs::cache_dir().map(|c| c.join("run")))
        .unwrap_or_else(std::env::temp_dir)
        .join("conky-studio")
}

/// Crée [`runtime_dir`] (0700) et vérifie qu'il est sûr : un vrai dossier,
/// à l'utilisateur, inaccessible aux autres.
pub fn ensure_runtime_dir() -> Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    let dir = runtime_dir();
    match fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let meta = fs::symlink_metadata(&dir)?;
    if !meta.is_dir() || meta.uid() != nix::unistd::geteuid().as_raw() {
        return Err(Error::UnsafeRuntimeDir(dir));
    }
    if meta.mode() & 0o077 != 0 {
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(dir)
}

/// Un chemin avec un caractère de contrôle (retour à la ligne…) pourrait
/// sortir du commentaire ou de la chaîne où il est recopié dans le wrapper.
fn check_path(path: &Path) -> Result<()> {
    if path.to_string_lossy().chars().any(char::is_control) {
        return Err(Error::ControlCharInPath(path.to_owned()));
    }
    Ok(())
}

/// Chemin du journal (stdout/stderr de conky) d'un thème.
pub fn log_path(theme: &Theme) -> PathBuf {
    runtime_dir().join(format!("{}.log", sanitize(&theme.path)))
}

pub(crate) fn sanitize(path: &Path) -> String {
    path.to_string_lossy()
        .trim_start_matches('/')
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Chaîne Lua longue (`[[...]]`, `[=[...]=]`…) qui ne peut pas être fermée
/// par le contenu.
fn lua_long_string(s: &str) -> String {
    let mut level = 0;
    loop {
        let eq = "=".repeat(level);
        if !s.contains(&format!("]{eq}]")) {
            return format!("[{eq}[{s}]{eq}]");
        }
        level += 1;
    }
}

/// Rétablit le comportement Unix habituel quand la sortie est fermée
/// (`conky-studio list | head`) : arrêt silencieux au lieu d'une panique.
/// À appeler au début de `main`, avant de créer des threads.
pub fn default_sigpipe() {
    use nix::sys::signal::{SigHandler, signal};
    // SAFETY: SIG_DFL n'exécute aucun code du programme ; appelé au démarrage.
    let _ = unsafe { signal(Signal::SIGPIPE, SigHandler::SigDfl) };
}

/// Version de conky installée (majeure, mineure), lue une fois.
pub fn conky_version() -> Option<(u32, u32)> {
    static VERSION: std::sync::OnceLock<Option<(u32, u32)>> = std::sync::OnceLock::new();
    *VERSION.get_or_init(|| {
        let out = Command::new("conky").arg("--version").output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        // « conky 1.24.2-pre- compiled for … »
        let version = text.split_whitespace().nth(1)?;
        let mut parts = version.split(|c: char| !c.is_ascii_digit());
        Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
    })
}

/// Contexte d'adaptation pour un thème avec le conky installé.
fn conky_env(theme: &Theme) -> ConkyEnv {
    let cfg = theme_config::read(theme);
    ConkyEnv {
        // Vérifié avec conky 1.24 : `own_window_argb_*` y sont obsolètes.
        alpha_colour: conky_version().is_some_and(|v| v >= (1, 24)),
        window_rgb: cfg
            .window_colour
            .as_deref()
            .and_then(theme_config::parse_colour)
            .map(|(_, rgb)| rgb),
        theme_transparent: cfg.transparent == Some(true),
        theme_argb_value: cfg.argb_value.is_some(),
    }
}

/// Script chargé avant ceux d'un thème : depuis conky 1.22, les fonctions
/// X11 de cairo (`cairo_xlib_surface_create`, utilisée par la plupart des
/// anciens scripts d'anneaux) sont dans un module à part que ces scripts ne
/// chargent pas ; sans lui, leur dessin échoue à chaque image.
const COMPAT_LUA: &str = "-- Generated by conky-studio: compatibility for older theme scripts.\n\
require 'cairo'\n\
pcall(require, 'cairo_xlib')\n";

const COMPAT_NAME: &str = "compat.lua";

/// Génère le contenu du wrapper Lua pour un thème, un backend et des options.
pub fn wrapper_content(theme: &Theme, backend: Backend, opts: &LaunchOptions) -> String {
    let source = theme.path.to_string_lossy();
    let mut lua = format!(
        "{SOURCE_MARKER}{source}\n-- Generated by conky-studio: do not edit.\ndofile({})\n",
        lua_long_string(&source)
    );
    // Thème avec des scripts Lua : la compatibilité est chargée en premier.
    let compat = runtime_dir().join(COMPAT_NAME);
    if !compat.to_string_lossy().contains(char::is_whitespace) {
        lua.push_str(&format!(
            "if conky.config.lua_load and conky.config.lua_load ~= '' then\n  conky.config.lua_load = {} .. ' ' .. conky.config.lua_load\nend\n",
            lua_long_string(&compat.to_string_lossy())
        ));
    }
    for (key, value) in backend.lua_overrides(opts, &conky_env(theme)) {
        lua.push_str(&format!("conky.config.{key} = {value}\n"));
    }
    lua
}

/// Écrit le wrapper de façon atomique (fichier temporaire puis renommage) :
/// un conky en cours le relit dès qu'il change et ne doit jamais tomber sur
/// un fichier à moitié écrit.
fn write_wrapper(theme: &Theme, backend: Backend, opts: &LaunchOptions) -> Result<PathBuf> {
    check_path(&theme.path)?;
    let dir = ensure_runtime_dir()?;
    let compat = dir.join(COMPAT_NAME);
    if fs::read_to_string(&compat).ok().as_deref() != Some(COMPAT_LUA) {
        let tmp = dir.join("compat.lua.tmp");
        fs::write(&tmp, COMPAT_LUA)?;
        fs::rename(&tmp, &compat)?;
    }
    let path = dir.join(format!("{}.lua", sanitize(&theme.path)));
    let tmp = path.with_extension("lua.tmp");
    fs::write(&tmp, wrapper_content(theme, backend, opts))?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Réécrit le wrapper d'un thème lancé pour que conky recharge sa config.
/// conky ne surveille que le fichier passé avec `-c` (le wrapper), pas ceux
/// qu'il charge avec `dofile` : un thème modifié n'est relu que si le
/// wrapper change aussi.
pub fn refresh(theme: &Theme, backend: Backend, opts: &LaunchOptions) -> Result<()> {
    write_wrapper(theme, backend, opts)?;
    Ok(())
}

/// Applique de nouvelles options à un thème lancé **sans le redémarrer** :
/// conky surveille son fichier de config et se recharge quand il change.
///
/// Renvoie `false` (rien n'est fait) si ce n'est pas possible : thème non
/// lancé, config 1.9, mode brut, ou instance lancée hors de conky-studio.
pub fn reload(theme: &Theme, backend: Backend, opts: &LaunchOptions, raw: bool) -> Result<bool> {
    let instances = instances_of(theme);
    if raw
        || theme.format == ConfigFormat::Legacy
        || instances.is_empty()
        || instances.iter().any(|r| !r.managed)
    {
        return Ok(false);
    }
    write_wrapper(theme, backend, opts)?;
    Ok(true)
}

/// Si `config` est un wrapper conky-studio, renvoie le thème d'origine.
fn wrapper_source(config: &Path) -> Option<PathBuf> {
    if !config.starts_with(runtime_dir()) {
        return None;
    }
    let content = fs::read_to_string(config).ok()?;
    let first = content.lines().next()?;
    Some(PathBuf::from(first.strip_prefix(SOURCE_MARKER)?))
}

/// Lance conky pour un thème. Renvoie le PID.
///
/// Avec `raw`, ou pour une config 1.9 (le wrapper Lua ne s'y applique pas),
/// le fichier est passé tel quel à conky et `opts` est ignoré.
pub fn start(theme: &Theme, backend: Backend, opts: &LaunchOptions, raw: bool) -> Result<u32> {
    start_in(theme, backend, opts, raw, theme.dir())
}

/// Comme [`start`], avec conky lancé depuis le dossier `cwd` (celui du thème
/// d'origine quand on lance une copie de travail : ses chemins relatifs
/// restent valides).
pub fn start_in(
    theme: &Theme,
    backend: Backend,
    opts: &LaunchOptions,
    raw: bool,
    cwd: &Path,
) -> Result<u32> {
    if is_running(theme) {
        return Err(Error::AlreadyRunning(theme.name.clone()));
    }
    ensure_runtime_dir()?;

    let config = if raw || theme.format == ConfigFormat::Legacy {
        theme.path.clone()
    } else {
        write_wrapper(theme, backend, opts)?
    };

    let log_file = log_path(theme);
    let log = fs::File::create(&log_file)?;
    let mut child = Command::new("conky")
        .arg("-c")
        .arg(&config)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        // Nouveau groupe : un Ctrl+C dans le terminal ne tue pas conky.
        .process_group(0)
        .spawn()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                Error::ConkyNotFound
            } else {
                Error::Io(e)
            }
        })?;

    thread::sleep(STARTUP_CHECK);
    if child.try_wait()?.is_some() {
        return Err(Error::ConkyExited { log: log_file });
    }
    Ok(child.id())
}

/// Liste les conky en cours en lisant `/proc`.
pub fn running() -> Vec<RunningConky> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok())
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            let raw = fs::read(entry.path().join("cmdline")).ok()?;
            let args: Vec<String> = raw
                .split(|b| *b == 0)
                .filter(|a| !a.is_empty())
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .collect();
            let exe = Path::new(args.first()?).file_name()?.to_str()?;
            if exe != "conky" {
                return None;
            }

            let config = config_arg(&args[1..]).map(|c| {
                let c = PathBuf::from(c);
                if c.is_relative() {
                    // Chemin relatif au dossier courant de conky.
                    fs::read_link(entry.path().join("cwd"))
                        .map(|cwd| cwd.join(&c))
                        .unwrap_or(c)
                } else {
                    c
                }
            });
            let (config, managed) = match config {
                Some(c) => match wrapper_source(&c) {
                    Some(src) => (Some(src), true),
                    None => (Some(fs::canonicalize(&c).unwrap_or(c)), false),
                },
                None => (None, false),
            };
            Some(RunningConky {
                pid,
                config,
                managed,
            })
        })
        .collect()
}

/// Extrait la valeur de `-c` / `--config` d'une ligne de commande conky.
fn config_arg(args: &[String]) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "-c" || arg == "--config" {
            return iter.next().cloned();
        }
        if let Some(v) = arg.strip_prefix("--config=") {
            return Some(v.to_owned());
        }
        if let Some(v) = arg.strip_prefix("-c")
            && !v.is_empty() && !arg.starts_with("--") {
                return Some(v.to_owned());
            }
    }
    None
}

/// Instances conky qui affichent ce thème.
pub fn instances_of(theme: &Theme) -> Vec<RunningConky> {
    running()
        .into_iter()
        .filter(|r| r.config.as_deref() == Some(theme.path.as_path()))
        .collect()
}

pub fn is_running(theme: &Theme) -> bool {
    !instances_of(theme).is_empty()
}

/// Envoie SIGTERM à un processus conky.
pub fn stop_pid(pid: u32) -> Result<()> {
    let pid = i32::try_from(pid).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    kill(Pid::from_raw(pid), Signal::SIGTERM).map_err(io::Error::from)?;
    Ok(())
}

/// Arrête les instances d'un thème et attend qu'elles aient disparu
/// (utile avant de relancer avec d'autres réglages).
pub fn stop_and_wait(theme: &Theme, timeout: Duration) -> Result<usize> {
    let instances = instances_of(theme);
    for r in &instances {
        stop_pid(r.pid)?;
    }
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let left = instances_of(theme);
        match left.first() {
            None => return Ok(instances.len()),
            Some(r) if std::time::Instant::now() >= deadline => {
                return Err(Error::StopTimeout(r.pid));
            }
            Some(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Arrête toutes les instances d'un thème. Renvoie le nombre arrêté.
pub fn stop(theme: &Theme) -> Result<usize> {
    let instances = instances_of(theme);
    for r in &instances {
        stop_pid(r.pid)?;
    }
    Ok(instances.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_in_paths_are_refused() {
        assert!(check_path(Path::new("/home/u/.conky/a\nos.execute('x')")).is_err());
        assert!(check_path(Path::new("/home/u/.conky/a\rb")).is_err());
        assert!(check_path(Path::new("/home/u/.conky/Thème été/x.conf")).is_ok());
    }

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_config_arguments() {
        assert_eq!(config_arg(&args(&["-c", "/a.conf"])), Some("/a.conf".into()));
        assert_eq!(config_arg(&args(&["-d", "--config", "b"])), Some("b".into()));
        assert_eq!(config_arg(&args(&["--config=/c"])), Some("/c".into()));
        assert_eq!(config_arg(&args(&["-c/d"])), Some("/d".into()));
        assert_eq!(config_arg(&args(&["-d"])), None);
    }

    #[test]
    fn long_strings_cannot_be_closed_early() {
        assert_eq!(lua_long_string("/a/b"), "[[/a/b]]");
        assert_eq!(lua_long_string("/x]]y"), "[=[/x]]y]=]");
    }

    #[test]
    fn wrapper_references_source_and_overrides() {
        let theme = Theme {
            name: "t".into(),
            path: PathBuf::from("/home/u/.conky/t.conf"),
            format: ConfigFormat::Lua,
        };
        let lua = wrapper_content(
            &theme,
            Backend::XWayland { gnome: true },
            &LaunchOptions::default(),
        );
        assert!(lua.starts_with("-- conky-studio-source: /home/u/.conky/t.conf\n"));
        assert!(lua.contains("dofile([[/home/u/.conky/t.conf]])"));
        assert!(lua.contains("conky.config.own_window_type = 'normal'"));
    }
}
