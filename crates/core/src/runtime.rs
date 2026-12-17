//! Folder of the temporary files: wrappers, logs, working copies, locks.

use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::theme::Theme;
use crate::{Error, Result};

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
