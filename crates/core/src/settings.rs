//! Persistent settings of each widget, in
//! `~/.config/conky-studio/settings.toml`.
//!
//! ```toml
//! version = 1
//!
//! [[widget]]
//! path = "/home/u/.conky/Gotham/Gotham.conf"
//! enabled = true      # restarted by `restore`
//! layer = "above"
//! screen = 0
//! ```

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::backend::{Alignment, LaunchOptions, Layer};
use crate::tr;
use crate::{Error, Result};

const CURRENT_VERSION: u32 = 1;
/// Delay at login, in seconds: the time for the desktop to finish starting.
pub const DEFAULT_START_DELAY: u32 = 5;
/// Longest delay accepted at login, in seconds.
pub const MAX_START_DELAY: u32 = 120;

/// Settings of a widget (a theme).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetSettings {
    /// Canonical path of the theme's config file.
    pub path: PathBuf,
    /// Should the widget be restarted by `restore` (and at login)?
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub layer: Layer,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<u32>,
    /// Start the config as is, without a wrapper.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub raw: bool,
    /// Position and transparency; `None`: the theme's value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment: Option<Alignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_y: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<u8>,
}

impl WidgetSettings {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            enabled: false,
            layer: Layer::default(),
            screen: None,
            raw: false,
            alignment: None,
            gap_x: None,
            gap_y: None,
            opacity: None,
        }
    }

    pub fn options(&self) -> LaunchOptions {
        LaunchOptions {
            layer: self.layer,
            screen: self.screen,
            alignment: self.alignment,
            gap_x: self.gap_x,
            gap_y: self.gap_y,
            opacity: self.opacity,
        }
    }

    /// Has the user chosen a position or a transparency?
    pub fn has_placement(&self) -> bool {
        self.alignment.is_some() || self.gap_x.is_some() || self.gap_y.is_some() || self.opacity.is_some()
    }

    /// Goes back to the theme's position and transparency.
    pub fn reset_placement(&mut self) {
        self.alignment = None;
        self.gap_x = None;
        self.gap_y = None;
        self.opacity = None;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "current_version")]
    pub version: u32,
    /// Seconds to wait at login before starting the widgets.
    #[serde(default = "default_start_delay")]
    pub start_delay: u32,
    #[serde(default, rename = "widget", skip_serializing_if = "Vec::is_empty")]
    pub widgets: Vec<WidgetSettings>,
}

fn default_start_delay() -> u32 {
    DEFAULT_START_DELAY
}

fn current_version() -> u32 {
    CURRENT_VERSION
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            start_delay: DEFAULT_START_DELAY,
            widgets: Vec::new(),
        }
    }
}

impl Settings {
    /// Default location of the settings file.
    pub fn default_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("conky-studio").join("settings.toml"))
    }

    /// Loads the settings; a missing file gives empty settings.
    pub fn load() -> Result<Self> {
        match Self::default_path() {
            Some(path) => Self::load_from(&path),
            None => Ok(Self::default()),
        }
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        let content = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        toml::from_str(&content).map_err(|e| Error::InvalidSettings {
            path: path.to_owned(),
            message: e.to_string(),
        })
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::default_path()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, tr!("configuration folder not found")))?;
        self.save_to(&path)
    }

    /// Atomic write: temporary file, then rename, so a half-written
    /// file is never left behind.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        let dir = path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(dir)?;
        let content = toml::to_string_pretty(self).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("toml.tmp");
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(content.as_bytes())?;
            f.sync_all()?;
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn get(&self, path: &Path) -> Option<&WidgetSettings> {
        self.widgets.iter().find(|w| w.path == path)
    }

    /// Settings of a theme, or default settings if it has none.
    pub fn get_or_default(&self, path: &Path) -> WidgetSettings {
        self.get(path)
            .cloned()
            .unwrap_or_else(|| WidgetSettings::new(path.to_owned()))
    }

    /// Adds or replaces the settings of a widget.
    pub fn upsert(&mut self, widget: WidgetSettings) {
        match self.widgets.iter_mut().find(|w| w.path == widget.path) {
            Some(existing) => *existing = widget,
            None => self.widgets.push(widget),
        }
    }

    /// Widgets to restart with `restore`.
    pub fn enabled(&self) -> impl Iterator<Item = &WidgetSettings> {
        self.widgets.iter().filter(|w| w.enabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let s = Settings::load_from(&dir.path().join("absent.toml")).unwrap();
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/settings.toml");
        let mut s = Settings::default();
        s.upsert(WidgetSettings {
            path: "/a.conf".into(),
            enabled: true,
            layer: Layer::Above,
            screen: Some(1),
            opacity: Some(80),
            ..WidgetSettings::new("/a.conf".into())
        });
        s.upsert(WidgetSettings::new("/b.conf".into()));
        s.save_to(&path).unwrap();

        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("layer = \"above\""));
        assert!(!content.contains("raw"), "default values are omitted");
        assert_eq!(Settings::load_from(&path).unwrap(), s);
    }

    #[test]
    fn upsert_replaces_existing() {
        let mut s = Settings::default();
        s.upsert(WidgetSettings::new("/a.conf".into()));
        let mut w = s.get_or_default(Path::new("/a.conf"));
        w.enabled = true;
        s.upsert(w);
        assert_eq!(s.widgets.len(), 1);
        assert_eq!(s.enabled().count(), 1);
    }

    #[test]
    fn minimal_file_is_accepted() {
        let s: Settings = toml::from_str("[[widget]]\npath = \"/a.conf\"\n").unwrap();
        assert_eq!(s.version, CURRENT_VERSION);
        assert_eq!(s.widgets[0].layer, Layer::Desktop);
        assert!(!s.widgets[0].enabled);
    }

    #[test]
    fn invalid_file_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        fs::write(&path, "[[widget]]\nlayer = \"sideways\"\n").unwrap();
        assert!(matches!(Settings::load_from(&path), Err(Error::InvalidSettings { .. })));
    }

    #[test]
    fn start_delay_is_kept_and_has_a_default() {
        // 0 (no delay) is a choice: it must not become the default again.
        for start_delay in [0, 7] {
            let s = Settings {
                start_delay,
                ..Default::default()
            };
            let text = toml::to_string_pretty(&s).unwrap();
            assert_eq!(toml::from_str::<Settings>(&text).unwrap(), s);
        }
        // Files written before the option existed.
        let old: Settings = toml::from_str("version = 1").unwrap();
        assert_eq!(old.start_delay, DEFAULT_START_DELAY);
    }
}
