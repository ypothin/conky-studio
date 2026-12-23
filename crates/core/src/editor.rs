//! Editing a Lua theme with a live preview.
//!
//! - The `conky.config` settings are read and changed **in the text**:
//!   full_moon gives the exact position of each value, which is replaced
//!   without touching the rest (comments and formatting are kept).
//! - A [`Session`] runs the widget on a working copy: conky
//!   reloads its config as soon as it changes, and the theme itself is only
//!   written on save.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::backend;
use crate::blocks::{self, Block};
use crate::config::{ConfigValue, SyntaxError, check_syntax, config_value};
use crate::files::{write_atomic, write_atomic_or_create};
use crate::geometry::{self, Rect};
use crate::import;
use crate::instances;
use crate::layout::{self, Layout};
use crate::manager;
use crate::placement;
use crate::process;
use crate::runtime;
use crate::settings::Settings;
use crate::theme::{ConfigFormat, Theme};
use crate::window;
use crate::{Error, Result, tr};

/// Can the theme file be modified?
pub fn is_writable(theme: &Theme) -> bool {
    nix::unistd::access(&theme.path, nix::unistd::AccessFlags::W_OK).is_ok()
}

/// Editable copy of a theme in conky-studio's themes. The theme folder
/// is copied whole, unless it is shared (`~/.config/conky`, home
/// folder…): then only the file is copied.
pub fn editable_copy(theme: &Theme) -> Result<Theme> {
    let dir = theme.dir();
    let report = import::import(if theme.in_shared_dir() { &theme.path } else { dir })?;
    let file_name = theme
        .path
        .file_name()
        .map(|n| n.to_string_lossy().trim_start_matches('.').to_owned());
    report
        .configs
        .iter()
        .find(|c| c.path.file_name().map(|n| n.to_string_lossy().into_owned()) == file_name)
        .or_else(|| report.configs.first())
        .cloned()
        .ok_or(Error::NoConfigFound)
}

/// Editing session: the theme is edited in a working copy. On request
/// ([`Session::start_preview`]) the widget runs on that copy, from the theme
/// folder (for its relative paths), and follows each change.
pub struct Session {
    pub theme: Theme,
    working: Theme,
    was_running: bool,
    backend: backend::Backend,
    options: backend::LaunchOptions,
    /// Layout script: name in the config, working copy.
    lua_name: String,
    working_lua: PathBuf,
    /// Layout saved with the theme.
    pub saved_layout: Option<Layout>,
    /// Screen chosen for the theme (xinerama number).
    screen: Option<u32>,
    /// Position changed in the editor, to be saved with the theme.
    placement_changed: bool,
    /// Text last saved to the theme.
    pub saved: String,
}

impl Session {
    /// Opens a Lua theme and writes its working copy. Nothing is started:
    /// see [`Session::start_preview`].
    pub fn open(theme: &Theme) -> Result<Session> {
        if theme.format != ConfigFormat::Lua {
            return Err(Error::InvalidConfig(tr!(
                "the editor needs the Lua syntax: convert the theme first"
            )));
        }
        let saved = fs::read_to_string(&theme.path)?;
        let dir = runtime::ensure_runtime_dir()?.join("edit");
        fs::create_dir_all(&dir)?;
        let file_name = theme
            .path
            .file_name()
            .map_or("theme.conf".into(), |n| n.to_string_lossy().into_owned());
        let prefix = runtime::sanitize(theme.dir());
        let working_path = dir.join(format!("{prefix}--{file_name}"));
        let lua_name = layout::lua_file_name(&theme.path);
        let working_lua = dir.join(format!("{prefix}--{lua_name}"));
        let saved_layout = layout::load(&theme.path)?;
        write_atomic_or_create(
            &working_lua,
            &layout::render_lua(&saved_layout.clone().unwrap_or_default(), &blocks::catalog()),
        )?;
        write_atomic_or_create(&working_path, &working_source(&saved, &lua_name, &working_lua))?;
        let working = Theme {
            name: theme.name.clone(),
            path: working_path,
            format: ConfigFormat::Lua,
        };

        // A preview left over by an editor that did not close (crash…).
        if instances::is_running(&working) {
            instances::stop_and_wait(&working, Duration::from_secs(5))?;
        }
        // The preview is shown like the theme itself (layer, screen, position).
        let mut w = Settings::load()?.get_or_default(&theme.path);
        w.raw = false;
        Ok(Session {
            theme: theme.clone(),
            working,
            was_running: false,
            backend: backend::detect().backend,
            options: w.options(),
            lua_name,
            working_lua,
            saved_layout,
            screen: w.screen,
            placement_changed: false,
            saved,
        })
    }

    /// Shows the working copy on the desktop. The theme's own widget, if it
    /// is running, is stopped meanwhile (restarted by [`Session::stop_preview`]).
    pub fn start_preview(&mut self) -> Result<()> {
        if self.is_running() {
            return Ok(());
        }
        if instances::is_running(&self.theme) {
            instances::stop_and_wait(&self.theme, Duration::from_secs(5))?;
            self.was_running = true;
        }
        process::start_in(&self.working, self.backend, &self.options, false, self.theme.dir())?;
        Ok(())
    }

    /// Hides the preview and restarts the theme's widget if it was running.
    pub fn stop_preview(&mut self) -> Result<()> {
        let _ = instances::stop_and_wait(&self.working, Duration::from_secs(5));
        self.restore_theme()
    }

    fn restore_theme(&mut self) -> Result<()> {
        if std::mem::take(&mut self.was_running) && !instances::is_running(&self.theme) {
            let w = Settings::load()?.get_or_default(&self.theme.path);
            manager::launch(&self.theme, &w, backend::detect().backend)?;
        }
        Ok(())
    }

    /// Applies the text to the widget, if it is valid Lua.
    pub fn update(&self, src: &str) -> std::result::Result<(), SyntaxError> {
        check_syntax(src)?;
        let io = |e: Error| SyntaxError {
            line: 0,
            message: e.to_string(),
        };
        write_atomic(
            &self.working.path,
            &working_source(src, &self.lua_name, &self.working_lua),
        )
        .map_err(io)?;
        // conky only watches its wrapper: rewrite it so conky reloads.
        if instances::is_running(&self.working) {
            process::refresh(&self.working, self.backend, &self.options).map_err(io)?;
        }
        Ok(())
    }

    /// Screen of the widget (the one it is shown on, otherwise the one chosen for
    /// the theme, otherwise the first) and its usable area (without the top bar…).
    pub fn screen(&self) -> Option<(Rect, Rect)> {
        let monitors = geometry::monitors();
        let chosen = self.screen.and_then(|i| monitors.get(i as usize));
        let shown = window::widget_rect(&self.working).and_then(|r| {
            let (cx, cy) = r.center();
            monitors.iter().find(|m| m.contains(cx, cy))
        });
        let monitor = *chosen.or(shown).or(monitors.first())?;
        Some((monitor, geometry::usable_area(&monitor, &geometry::work_areas())))
    }

    /// Where the window of the widget is on the screens, or would be for a
    /// frame of this size if it is not running.
    pub fn window_origin(&self, (width, height): (u32, u32), src: &str) -> (i32, i32) {
        let shown = window::widget_rect(&self.working).or_else(|| window::widget_rect(&self.theme));
        if let Some(r) = shown {
            return (r.x, r.y);
        }
        let monitors = geometry::monitors();
        // Without a chosen screen, conky uses the first one.
        let chosen = self.screen.and_then(|i| monitors.get(i as usize));
        let Some(area) = chosen.or(monitors.first()) else {
            return (0, 0);
        };
        let gap = |chosen: Option<i32>, key: &str| {
            chosen.unwrap_or_else(|| config_value(src, key).and_then(|v| v.as_num()).map_or(5, |v| v as i32))
        };
        let alignment = self.options.alignment.or_else(|| match config_value(src, "alignment") {
            Some(ConfigValue::Str(s)) => backend::Alignment::from_conky(&s),
            _ => None,
        });
        let margin = layout::window_margin(src) as i32;
        let origin = alignment.unwrap_or(backend::Alignment::BottomLeft).origin(
            (area.x, area.y, area.w as i32, area.h as i32),
            (width as i32, height as i32),
            (gap(self.options.gap_x, "gap_x"), gap(self.options.gap_y, "gap_y")),
        );
        (origin.0 - margin / 2, origin.1 - margin / 2)
    }

    /// Places the widget in the top-left corner of the usable area of its
    /// screen (for a frame that fills it). Applied right away,
    /// saved in the theme's settings with [`Session::save`].
    pub fn place_top_left(&mut self, margin: u32) -> Result<()> {
        let Some((_, usable)) = self.screen() else {
            return Ok(());
        };
        // The gaps count from the chosen screen, otherwise from the first one.
        let (ox, oy) =
            placement::reference_screen(&geometry::monitors(), self.screen).map_or((0, 0), |(_, r)| (r.x, r.y));
        // conky places the window at "gap − margin/2".
        let half = (margin / 2) as i32;
        self.options.alignment = Some(backend::Alignment::TopLeft);
        self.options.gap_x = Some(usable.x - ox + half);
        self.options.gap_y = Some(usable.y - oy + half);
        self.placement_changed = true;
        if instances::is_running(&self.working) {
            process::refresh(&self.working, self.backend, &self.options)?;
        }
        Ok(())
    }

    /// Has the position changed since the last save?
    pub fn placement_changed(&self) -> bool {
        self.placement_changed
    }

    /// Name of the layout script, as written in `lua_load`.
    pub fn layout_script(&self) -> &str {
        &self.lua_name
    }

    /// Applies a layout to the widget (working copy of the script).
    pub fn update_layout(&self, layout: &Layout, catalog: &[Block]) -> Result<()> {
        write_atomic(&self.working_lua, &layout::render_lua(layout, catalog))?;
        if instances::is_running(&self.working) {
            process::refresh(&self.working, self.backend, &self.options)?;
        }
        Ok(())
    }

    /// Saves the text to the theme, and the layout if there is one.
    /// Saves the theme. `Ok(Some(e))`: saved, but the previous version
    /// could not be kept in the history.
    pub fn save(&mut self, src: &str, layout: Option<&Layout>, catalog: &[Block]) -> Result<Option<Error>> {
        if let Err(e) = check_syntax(src) {
            return Err(Error::InvalidConfig(e.to_string()));
        }
        // The previous state goes into the history (without blocking the save).
        let history_error = crate::history::snapshot(&self.theme.path).err();
        write_atomic(&self.theme.path, src)?;
        self.saved = src.to_owned();
        if let Some(layout) = layout {
            layout::save(&self.theme.path, layout, catalog)?;
            self.saved_layout = Some(layout.clone());
        }
        if self.placement_changed {
            let mut settings = Settings::load()?;
            let mut w = settings.get_or_default(&self.theme.path);
            w.alignment = self.options.alignment;
            w.gap_x = self.options.gap_x;
            w.gap_y = self.options.gap_y;
            settings.upsert(w);
            settings.save()?;
            self.placement_changed = false;
        }
        Ok(history_error)
    }

    /// Is the preview (the working copy's widget) running?
    pub fn is_running(&self) -> bool {
        instances::is_running(&self.working)
    }

    /// Restarts the working copy's widget (after a fatal error).
    pub fn restart(&self) -> Result<()> {
        if self.is_running() {
            return Ok(());
        }
        process::start_in(&self.working, self.backend, &self.options, false, self.theme.dir())?;
        Ok(())
    }

    /// Latest conky errors and warnings for the working copy.
    pub fn log_problems(&self) -> Vec<String> {
        let Ok(log) = fs::read_to_string(runtime::log_path(&self.working)) else {
            return Vec::new();
        };
        // Only since the last (re)load.
        let start = log
            .rfind("modified, reloading")
            .or_else(|| log.rfind("created window"))
            .unwrap_or(0);
        log[start..]
            .lines()
            .filter(|l| l.contains("[error") || l.contains("llua") || l.contains("[critical"))
            .map(|l| {
                // "[date] [error ] [src/…] message" → message
                l.rsplit("] ").next().unwrap_or(l).trim().to_owned()
            })
            .collect()
    }

    /// Closes the session: stops the preview, removes the working copy and
    /// restarts the theme's widget if the preview had stopped it.
    pub fn close(mut self) -> Result<()> {
        let _ = instances::stop_and_wait(&self.working, Duration::from_secs(5));
        let _ = fs::remove_file(&self.working.path);
        let _ = fs::remove_file(&self.working_lua);
        let _ = fs::remove_file(runtime::log_path(&self.working));
        self.restore_theme()
    }
}

/// Config of the working copy: the layout script in it points to its
/// working copy (the bare name would be looked up in the theme folder).
fn working_source(src: &str, lua_name: &str, working_lua: &Path) -> String {
    let path = working_lua.to_string_lossy();
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(i) = rest.find(lua_name) {
        let before = rest[..i].chars().next_back();
        let after = rest[i + lua_name.len()..].chars().next();
        let bounded = |c: Option<char>| c.is_none_or(|c| matches!(c, '\'' | '"' | ' ' | '[' | ']' | '\t'));
        out.push_str(&rest[..i]);
        out.push_str(if bounded(before) && bounded(after) {
            &path
        } else {
            lua_name
        });
        rest = &rest[i + lua_name.len()..];
    }
    out.push_str(rest);
    out
}

/// Path of the working copy (useful for tests and debugging).
pub fn working_path(session: &Session) -> &PathBuf {
    &session.working.path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_source_points_to_the_working_script() {
        let src = "lua_load = 'a.lua x.layout.lua', other = 'yx.layout.lua'";
        let out = working_source(src, "x.layout.lua", Path::new("/run/w.lua"));
        assert_eq!(out, "lua_load = 'a.lua /run/w.lua', other = 'yx.layout.lua'");
    }
}
