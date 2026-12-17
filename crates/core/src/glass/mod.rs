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

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::geometry::Rect;
use crate::layout::{self, Layout};
use crate::process;
use crate::style::Effect;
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

/// Strongest blur, in pixels.
pub const MAX_BLUR: u32 = 100;
/// Highest saturation, in percent.
pub const MAX_SATURATION: u32 = 250;
/// Different images made for one theme (a theme may come from anyone).
const MAX_FROSTS: usize = 8;

/// What distinguishes the image of a block from that of another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Frost {
    /// Blur radius (standard deviation), in screen pixels.
    pub blur: u32,
    /// Saturation, in percent (100: unchanged).
    pub saturation: u32,
}

impl Frost {
    pub fn new(blur: u32, saturation: u32) -> Frost {
        Frost {
            blur: blur.min(MAX_BLUR),
            saturation: saturation.min(MAX_SATURATION),
        }
    }
}

/// Blurred image of a screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub frost: Frost,
    /// Screen it covers, in X pixels.
    pub monitor: Rect,
    pub path: PathBuf,
}

/// Images needed by the visible blocks of a layout.
pub fn frosts(layout: &Layout) -> BTreeSet<Frost> {
    layout
        .panels
        .iter()
        .filter(|p| !p.hidden && p.effect == Effect::Frosted)
        .map(|p| p.frost())
        .take(MAX_FROSTS)
        .collect()
}

/// Start of the line of a layout script that lists its images: the process
/// that prepares them does not have to understand the rest.
const MARKER: &str = "-- conky-studio-glass:";

/// That line, or nothing for a layout without frosted glass.
pub(crate) fn marker(layout: &Layout) -> String {
    let frosts = frosts(layout);
    if frosts.is_empty() {
        return String::new();
    }
    let list: String = frosts.iter().map(|f| format!(" {}/{}", f.blur, f.saturation)).collect();
    format!("{MARKER}{list}\n")
}

fn parse_marker(script: &str) -> BTreeSet<Frost> {
    script
        .lines()
        .take(5)
        .find_map(|l| l.strip_prefix(MARKER))
        .into_iter()
        .flat_map(str::split_whitespace)
        .filter_map(|f| {
            let (blur, saturation) = f.split_once('/')?;
            Some(Frost::new(blur.parse().ok()?, saturation.parse().ok()?))
        })
        .take(MAX_FROSTS)
        .collect()
}

/// Images needed by the script of a theme (its layout as conky draws it).
pub fn frosts_of(config: &Path) -> BTreeSet<Frost> {
    use std::io::Read;
    let path = config.with_file_name(layout::lua_file_name(config));
    let mut start = Vec::new();
    match fs::File::open(path).map(|f| f.take(2048).read_to_end(&mut start)) {
        Ok(Ok(_)) => parse_marker(&String::from_utf8_lossy(&start)),
        _ => BTreeSet::new(),
    }
}

/// Folder of the images and states: the user's cache, unreadable by others.
pub fn dir() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("conky-studio/glass"))
}

#[cfg(feature = "glass")]
fn ensure_dir() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let dir = dir().ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    Ok(dir)
}

/// State file of a theme. It is kept when the widget stops: at the next login,
/// the first frame is already right.
pub fn state_path(theme: &Theme) -> Option<PathBuf> {
    Some(dir()?.join(format!("{}.state", process::sanitize(&theme.path))))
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
    if !frosts_of(&theme.path).is_empty() {
        watch::spawn();
    }
    #[cfg(not(all(feature = "glass", feature = "x11")))]
    let _ = theme;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Panel;

    fn frosted(blur: u32, saturation: u32) -> Panel {
        let mut p = Panel::new("A".into(), 0, 0);
        p.effect = Effect::Frosted;
        (p.blur, p.saturation) = (blur, saturation);
        p
    }

    #[test]
    fn script_lists_the_images_it_needs() {
        let mut l = Layout::default();
        assert_eq!(marker(&l), "", "no frosted glass: the script does not change");
        l.panels = vec![frosted(30, 140), frosted(12, 100), frosted(30, 140)];
        let mut hidden = frosted(50, 50);
        hidden.hidden = true;
        l.panels.push(hidden);
        let script = layout::render_lua(&l, &[]);
        assert_eq!(parse_marker(&script), [Frost::new(12, 100), Frost::new(30, 140)].into());
    }

    #[test]
    fn scripts_from_others_are_bounded() {
        let many: String = (0..100).map(|i| format!(" {i}/100")).collect();
        assert_eq!(parse_marker(&format!("{MARKER}{many}")).len(), MAX_FROSTS);
        assert_eq!(
            parse_marker(&format!("{MARKER} 99999/99999 x/1 -3/4")),
            [Frost::new(MAX_BLUR, MAX_SATURATION)].into()
        );
    }

    #[test]
    fn script_never_holds_a_path_to_the_wallpaper() {
        let mut l = Layout::default();
        l.panels = vec![frosted(30, 140)];
        let cache = dir().unwrap().to_string_lossy().into_owned();
        let toml = toml::to_string_pretty(&l).unwrap();
        for text in [layout::render_lua(&l, &[]), toml] {
            assert!(!text.contains(&cache) && !text.contains("file://"));
        }
    }
}
