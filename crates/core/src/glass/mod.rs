//! Frosted glass: the wallpaper, blurred, behind the blocks of a layout.
//!
//! conky cannot see the desktop. conky-studio prepares, once, a small blurred
//! image of each screen ([`wallpaper`], [`render`]) and keeps it in its cache;
//! the layout script draws the part that lies under the block. Moving the
//! widget therefore costs nothing: only its position changes.
//!
//! A conky script does not know where its window is either. For each widget, a
//! small **state file** gives it the position and the images. It is kept up to
//! date by the [`watch`] process, which only lives as long as a widget uses the
//! effect, and sleeps until something changes.
//!
//! The wallpaper stays in the user's cache: neither the theme nor its script
//! holds an image, or a path to one. Without conky-studio, or without a
//! wallpaper, the script finds no state and the block is simply transparent.

use std::path::PathBuf;

use crate::geometry::Rect;
use crate::runtime;
use crate::style::Frost;
use crate::theme::Theme;

pub mod render;
#[cfg(feature = "glass")]
pub mod wallpaper;
#[cfg(all(feature = "glass", feature = "x11"))]
pub mod watch;

/// Environment variable giving the layout script its state file.
pub const STATE_ENV: &str = "CONKY_STUDIO_GLASS";
/// Hidden command of the `conky-studio` program that runs [`watch`].
pub const WATCH_COMMAND: &str = "glass-watch";

/// Blurred image of a screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub frost: Frost,
    /// Screen it covers, in X pixels.
    pub monitor: Rect,
    pub path: PathBuf,
}

/// Folder of the images and states: the user's cache, unreadable by others.
pub fn dir() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("conky-studio/glass"))
}

#[cfg(feature = "glass")]
fn ensure_dir() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let dir = dir().ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    Ok(dir)
}

/// State file of a theme. It is kept when the widget stops: at the next login,
/// the first frame is already right.
pub fn state_path(theme: &Theme) -> Option<PathBuf> {
    Some(dir()?.join(format!("{}.state", runtime::sanitize(&theme.path))))
}

/// Content of a state file, read by `data/layout.lua`.
pub fn state_text(window: (i32, i32), shots: &[Shot]) -> String {
    use std::fmt::Write as _;
    let mut out = format!("conky-studio-glass 1\nwindow {} {}\n", window.0, window.1);
    for s in shots {
        let (f, m) = (s.frost, s.monitor);
        let _ = writeln!(
            out,
            "image {} {} {} {} {} {} {}",
            f.blur,
            f.saturation,
            m.x,
            m.y,
            m.w,
            m.h,
            s.path.display()
        );
    }
    out
}

/// Starts the [`watch`] process if the theme needs it and none is running.
pub fn ensure_watcher(theme: &Theme) {
    #[cfg(all(feature = "glass", feature = "x11"))]
    if !crate::layout::frosts_of(&theme.path).is_empty() {
        watch::spawn();
    }
    #[cfg(not(all(feature = "glass", feature = "x11")))]
    let _ = theme;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{self, Layout, Panel};
    use crate::style::Effect;

    #[test]
    fn script_never_holds_a_path_to_the_wallpaper() {
        let mut l = Layout::default();
        let mut panel = Panel::new("A".into(), 0, 0);
        panel.effect = Effect::Frosted;
        l.panels = vec![panel];
        let cache = dir().unwrap().to_string_lossy().into_owned();
        let toml = toml::to_string_pretty(&l).unwrap();
        for text in [layout::render_lua(&l, &[]), toml] {
            assert!(!text.contains(&cache) && !text.contains("file://"));
        }
    }
}
