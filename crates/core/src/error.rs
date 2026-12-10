use crate::tr;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
#[error("{}", self.message())]
pub enum Error {
    Io(#[from] std::io::Error),

    ConkyNotFound,

    ThemeNotFound(String),

    AmbiguousTheme {
        query: String,
        candidates: Vec<String>,
    },

    AlreadyRunning(String),

    InvalidSettings { path: PathBuf, message: String },

    UnsupportedPath(PathBuf),

    ControlCharInPath(PathBuf),

    UnsafeRuntimeDir(PathBuf),

    Systemctl(String),

    UnsupportedArchive(PathBuf),

    UnsafeArchive(String),

    ArchiveTooLarge,

    Archive(String),

    NoConfigFound,

    Convert(String),

    NotImported(String),

    StopTimeout(u32),

    Preview(String),

    ConkyExited { log: PathBuf },
}

impl Error {
    /// Translated description (shown through `Display`).
    fn message(&self) -> String {
        match self {
            Error::Io(e) => tr!("input/output error: {}", e),
            Error::ConkyNotFound => {
                tr!("conky was not found in PATH (install it, e.g. `sudo dnf install conky`)")
            }
            Error::ThemeNotFound(q) => tr!("no theme matches “{}”", q),
            Error::AmbiguousTheme { query, candidates } => {
                tr!("several themes match “{}”: {}", query, candidates.join(", "))
            }
            Error::AlreadyRunning(name) => tr!("theme “{}” is already running", name),
            Error::InvalidSettings { path, message } => {
                tr!("invalid settings file ({}): {}", path.display(), message)
            }
            Error::UnsupportedPath(p) => tr!("path not supported for autostart: {}", p.display()),
            Error::ControlCharInPath(p) => tr!("path refused (control character): {}", p.display()),
            Error::UnsafeRuntimeDir(p) => tr!(
                "unsafe temporary directory (not yours, shared or a symbolic link): {}",
                p.display()
            ),
            Error::Systemctl(m) => tr!("systemctl failed: {}", m),
            Error::UnsupportedArchive(p) => tr!(
                "unsupported format: {} (expected zip, tar, tar.gz, tar.bz2, tar.xz, 7z, a folder or a conky config)",
                p.display()
            ),
            Error::UnsafeArchive(p) => tr!("archive refused: dangerous path “{}”", p),
            Error::ArchiveTooLarge => tr!(
                "archive too large (limits: 256 MiB uncompressed, 64 MiB per file, 20,000 files)"
            ),
            Error::Archive(m) => tr!("unreadable archive: {}", m),
            Error::NoConfigFound => tr!("no conky configuration found in this theme"),
            Error::Convert(m) => tr!("conversion failed: {}", m),
            Error::NotImported(m) => tr!("this theme was not imported by conky-studio: {}", m),
            Error::StopTimeout(pid) => tr!("conky did not stop in time (PID {})", pid),
            Error::Preview(m) => tr!("preview not generated: {}", m),
            Error::ConkyExited { log } => {
                tr!("conky stopped right after starting (see the log: {})", log.display())
            }
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
