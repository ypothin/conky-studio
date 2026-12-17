//! Starting, stopping and tracking conky instances.
//!
//! To adapt a theme to the detected backend without changing the user's
//! file, a small Lua "wrapper" is generated in `$XDG_RUNTIME_DIR`:
//!
//! ```lua
//! -- conky-studio-source: /home/u/.conky/Gotham/Gotham.conf
//! dofile([[/home/u/.conky/Gotham/Gotham.conf]])
//! conky.config.out_to_x = true
//! ...
//! ```
//!
//! The first line gives back the original theme of a running conky.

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
use crate::theme::{ConfigFormat, Theme};
use crate::theme_config;
use crate::{Error, Result};

const SOURCE_MARKER: &str = "-- conky-studio-source: ";
/// Delay after which we check that conky did not crash on startup.
const STARTUP_CHECK: Duration = Duration::from_millis(400);

/// Longest wait for the window manager (some never announce themselves).
const WINDOW_MANAGER_TIMEOUT: Duration = Duration::from_secs(5);

/// A running conky instance.
#[derive(Debug, Clone)]
pub struct RunningConky {
    pub pid: u32,
    /// Original config (the theme, not the wrapper). `None` if conky was
    /// started without `-c` (it then uses its default config).
    pub config: Option<PathBuf>,
    /// True if the instance was started by conky-studio (through a wrapper).
    pub managed: bool,
}

/// Folder for temporary files (wrappers, logs). Without
/// `$XDG_RUNTIME_DIR`, fall back to the user's cache, never to
/// a shared folder such as `/tmp`: conky runs the wrapper found there.
pub fn runtime_dir() -> PathBuf {
    dirs::runtime_dir()
        .or_else(|| dirs::cache_dir().map(|c| c.join("run")))
        .unwrap_or_else(std::env::temp_dir)
        .join("conky-studio")
}

/// Creates [`runtime_dir`] (0700) and checks that it is safe: a real folder,
/// owned by the user, inaccessible to others.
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

/// A path with a control character (line break…) could break out
/// of the comment or string it is copied into in the wrapper.
fn check_path(path: &Path) -> Result<()> {
    if path.to_string_lossy().chars().any(char::is_control) {
        return Err(Error::ControlCharInPath(path.to_owned()));
    }
    Ok(())
}

/// Path of a theme's log (conky's stdout/stderr).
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

/// Long Lua string (`[[...]]`, `[=[...]=]`…) that the content
/// cannot close.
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

/// Restores the usual Unix behaviour when the output is closed
/// (`conky-studio list | head`): silent exit instead of a panic.
/// Call it at the start of `main`, before creating threads.
pub fn default_sigpipe() {
    use nix::sys::signal::{SigHandler, signal};
    // SAFETY: SIG_DFL runs no code of the program; called at startup.
    let _ = unsafe { signal(Signal::SIGPIPE, SigHandler::SigDfl) };
}

/// Installed conky version (major, minor), read once.
pub fn conky_version() -> Option<(u32, u32)> {
    static VERSION: std::sync::OnceLock<Option<(u32, u32)>> = std::sync::OnceLock::new();
    *VERSION.get_or_init(|| {
        let out = Command::new("conky").arg("--version").output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        // "conky 1.24.2-pre- compiled for …"
        let version = text.split_whitespace().nth(1)?;
        let mut parts = version.split(|c: char| !c.is_ascii_digit());
        Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
    })
}

/// Adaptation context for a theme with the installed conky.
fn conky_env(theme: &Theme) -> ConkyEnv {
    let cfg = theme_config::read(theme);
    ConkyEnv {
        // Checked with conky 1.24: `own_window_argb_*` are deprecated there.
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

/// Script loaded before a theme's scripts:
///
/// - since conky 1.22, the X11 functions of cairo (`cairo_xlib_surface_create`,
///   used by most old ring scripts) are in a separate module that these scripts
///   do not load; without it, their drawing fails on every frame;
/// - on X11, the surface given by `conky_surface()` is not renewed when the
///   window manager resizes the window (checked with conky 1.24): the theme then
///   draws in a discarded buffer and the widget stays invisible, always at login
///   with GNOME. It is replaced by a new surface on each call.
const COMPAT_LUA: &str = "\
-- Generated by conky-studio: compatibility for theme scripts.
require 'cairo'
pcall(require, 'cairo_xlib')

if conky_surface and cairo_xlib_surface_create then
  local original, last = conky_surface, nil
  function conky_surface()
    local w = conky_window
    if not (w and w.display and w.drawable and w.visual) then return original() end
    local surface = cairo_xlib_surface_create(w.display, w.drawable, w.visual, w.width, w.height)
    -- A cairo context still using the previous one keeps it alive.
    if last then cairo_surface_destroy(last) end
    last = surface
    return surface
  end
end
";

const COMPAT_NAME: &str = "compat.lua";

/// Generates the content of the Lua wrapper for a theme, a backend and options.
pub fn wrapper_content(theme: &Theme, backend: Backend, opts: &LaunchOptions) -> String {
    let source = theme.path.to_string_lossy();
    let mut lua = format!(
        "{SOURCE_MARKER}{source}\n-- Generated by conky-studio: do not edit.\ndofile({})\n",
        lua_long_string(&source)
    );
    // Theme with Lua scripts: the compatibility module is loaded first.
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

/// Writes the wrapper atomically (temporary file, then rename):
/// a running conky reads it again as soon as it changes and must never see
/// a half-written file.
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

/// Rewrites the wrapper of a running theme so conky reloads its config.
/// conky only watches the file passed with `-c` (the wrapper), not those
/// it loads with `dofile`: a modified theme is only read again if the
/// wrapper changes too.
pub fn refresh(theme: &Theme, backend: Backend, opts: &LaunchOptions) -> Result<()> {
    write_wrapper(theme, backend, opts)?;
    if backend != Backend::LayerShell {
        crate::glass::ensure_watcher(theme);
    }
    Ok(())
}

/// Applies new options to a running theme **without restarting it**:
/// conky watches its config file and reloads when it changes.
///
/// Returns `false` (nothing is done) if that is not possible: theme not
/// running, 1.9 config, raw mode, or instance started outside conky-studio.
pub fn reload(theme: &Theme, backend: Backend, opts: &LaunchOptions, raw: bool) -> Result<bool> {
    let instances = instances_of(theme);
    if raw || theme.format == ConfigFormat::Legacy || instances.is_empty() || instances.iter().any(|r| !r.managed) {
        return Ok(false);
    }
    write_wrapper(theme, backend, opts)?;
    Ok(true)
}

/// If `config` is a conky-studio wrapper, returns the original theme.
fn wrapper_source(config: &Path) -> Option<PathBuf> {
    if !config.starts_with(runtime_dir()) {
        return None;
    }
    let content = fs::read_to_string(config).ok()?;
    let first = content.lines().next()?;
    Some(PathBuf::from(first.strip_prefix(SOURCE_MARKER)?))
}

/// Starts conky for a theme. Returns the PID.
///
/// With `raw`, or for a 1.9 config (the Lua wrapper does not apply to it),
/// the file is passed to conky as is and `opts` is ignored.
pub fn start(theme: &Theme, backend: Backend, opts: &LaunchOptions, raw: bool) -> Result<u32> {
    start_in(theme, backend, opts, raw, theme.dir())
}

/// Like [`start`], with conky started from the `cwd` folder (the original
/// theme's folder when starting a working copy: its relative paths
/// stay valid).
pub fn start_in(theme: &Theme, backend: Backend, opts: &LaunchOptions, raw: bool, cwd: &Path) -> Result<u32> {
    if is_running(theme) {
        return Err(Error::AlreadyRunning(theme.name.clone()));
    }
    ensure_runtime_dir()?;

    let config = if raw || theme.format == ConfigFormat::Legacy {
        theme.path.clone()
    } else {
        write_wrapper(theme, backend, opts)?
    };

    // Kept until the end: XWayland could stop before conky uses it.
    let _session = (backend != Backend::LayerShell)
        .then(|| crate::geometry::wait_for_window_manager(WINDOW_MANAGER_TIMEOUT))
        .flatten();

    let log_file = log_path(theme);
    let log = fs::File::create(&log_file)?;
    let mut command = Command::new("conky");
    // Frosted glass. With layer-shell, the position of the widget is unknown:
    // an old state (another session) would be wrong.
    command.env_remove(crate::glass::STATE_ENV);
    let managed = config != theme.path;
    if managed
        && backend != Backend::LayerShell
        && let Some(state) = crate::glass::state_path(theme)
    {
        command.env(crate::glass::STATE_ENV, state);
    }
    let mut child = command
        .arg("-c")
        .arg(&config)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        // New process group: a Ctrl+C in the terminal does not kill conky.
        .process_group(0)
        .spawn()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                Error::ConkyNotFound
            } else {
                Error::Io(e)
            }
        })?;

    if managed && backend != Backend::LayerShell {
        crate::glass::ensure_watcher(theme);
    }
    thread::sleep(STARTUP_CHECK);
    if child.try_wait()?.is_some() {
        return Err(Error::ConkyExited { log: log_file });
    }
    Ok(child.id())
}

/// Lists the running conky processes by reading `/proc`.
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
                    // Path relative to conky's current folder.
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
            Some(RunningConky { pid, config, managed })
        })
        .collect()
}

/// Extracts the value of `-c` / `--config` from a conky command line.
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
            && !v.is_empty()
            && !arg.starts_with("--")
        {
            return Some(v.to_owned());
        }
    }
    None
}

/// conky instances showing this theme.
pub fn instances_of(theme: &Theme) -> Vec<RunningConky> {
    running()
        .into_iter()
        .filter(|r| r.config.as_deref() == Some(theme.path.as_path()))
        .collect()
}

pub fn is_running(theme: &Theme) -> bool {
    !instances_of(theme).is_empty()
}

/// Sends SIGTERM to a conky process.
pub fn stop_pid(pid: u32) -> Result<()> {
    let pid = i32::try_from(pid).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    kill(Pid::from_raw(pid), Signal::SIGTERM).map_err(io::Error::from)?;
    Ok(())
}

/// Stops the instances of a theme and waits until they are gone
/// (useful before restarting with other settings).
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

/// Stops every instance of a theme. Returns the number stopped.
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
        let lua = wrapper_content(&theme, Backend::XWayland { gnome: true }, &LaunchOptions::default());
        assert!(lua.starts_with("-- conky-studio-source: /home/u/.conky/t.conf\n"));
        assert!(lua.contains("dofile([[/home/u/.conky/t.conf]])"));
        assert!(lua.contains("conky.config.own_window_type = 'normal'"));
    }
}
