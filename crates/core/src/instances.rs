//! The conky processes that are running: finding and stopping them.

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io, thread};

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;

use crate::theme::Theme;
use crate::{Error, Result, runtime};

/// First line of a wrapper (see the `process` module): the theme it starts.
pub(crate) const SOURCE_MARKER: &str = "-- conky-studio-source: ";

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

/// If `config` is a conky-studio wrapper, returns the original theme.
fn wrapper_source(config: &Path) -> Option<PathBuf> {
    if !config.starts_with(runtime::runtime_dir()) {
        return None;
    }
    let content = fs::read_to_string(config).ok()?;
    let first = content.lines().next()?;
    Some(PathBuf::from(first.strip_prefix(SOURCE_MARKER)?))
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
}
