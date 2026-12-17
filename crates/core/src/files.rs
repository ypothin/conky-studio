//! Writing a file without ever leaving it half written.

use std::fs;
use std::path::Path;

use crate::Result;

/// Writes a file, atomically if it already exists.
pub(crate) fn write_file(path: &Path, content: &str) -> Result<()> {
    write_atomic_or_create(path, content)
}

/// Writes `content` to `path` atomically, keeping its permissions.
pub(crate) fn write_atomic(path: &Path, content: &str) -> Result<()> {
    let tmp = path.with_extension("conky-studio-edit.tmp");
    let _ = fs::remove_file(&tmp);
    {
        use std::io::Write;
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(content.as_bytes())?;
    }
    if let Ok(meta) = fs::metadata(path) {
        let _ = fs::set_permissions(&tmp, meta.permissions());
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

pub(crate) fn write_atomic_or_create(path: &Path, content: &str) -> Result<()> {
    if path.exists() {
        write_atomic(path, content)
    } else {
        fs::write(path, content)?;
        Ok(())
    }
}
