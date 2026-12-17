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

use full_moon::ast::{Expression, Field, Stmt};
use full_moon::node::Node;
use full_moon::tokenizer::TokenType;

use crate::backend;
use crate::blocks::{self, Block};
use crate::geometry::{self, Rect};
use crate::import;
use crate::layout::{self, Layout};
use crate::manager;
use crate::process;
use crate::settings::Settings;
use crate::theme::{self, ConfigFormat, Theme};
use crate::{Error, Result, tr};

/// Value of a setting as written in the theme.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigValue {
    Str(String),
    Num(f64),
    Bool(bool),
    /// Computed expression (variable, call, concatenation…): raw text.
    Other(String),
}

impl ConfigValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            ConfigValue::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_num(&self) -> Option<f64> {
        match self {
            ConfigValue::Num(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            ConfigValue::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

/// Lua syntax error, with its line (from 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&tr!("line {}: {}", self.line, self.message))
    }
}

/// Checks that the text is valid Lua.
pub fn check_syntax(src: &str) -> std::result::Result<(), SyntaxError> {
    match full_moon::parse(src) {
        Ok(_) => Ok(()),
        Err(errors) => {
            let first = errors.first();
            Err(SyntaxError {
                line: first.map_or(1, |e| e.range().0.line()),
                message: first.map(|e| e.error_message().into_owned()).unwrap_or_default(),
            })
        }
    }
}

/// A `conky.config` setting and the location of its value in the text.
struct Entry {
    key: String,
    value: ConfigValue,
    /// Bytes of the value.
    value_span: (usize, usize),
    /// Bytes of the whole field (`key = value`), and of its comma if any.
    field_span: (usize, usize),
    comma_end: Option<usize>,
}

/// The `conky.config = { … }` table: its fields and the position of `}`.
struct ConfigTable {
    entries: Vec<Entry>,
    close_brace: usize,
    /// Is the last field followed by a comma?
    trailing_separator: bool,
}

fn span(node: &impl Node) -> Option<(usize, usize)> {
    Some((node.start_position()?.bytes(), node.end_position()?.bytes()))
}

/// Content of a literal Lua string (simple escapes decoded).
fn string_literal(expr: &Expression) -> Option<String> {
    let Expression::String(token) = expr else {
        return None;
    };
    let TokenType::StringLiteral {
        literal, quote_type, ..
    } = token.token_type()
    else {
        return None;
    };
    if matches!(quote_type, full_moon::tokenizer::StringLiteralQuoteType::Brackets) {
        return Some(literal.to_string());
    }
    let mut out = String::new();
    let mut chars = literal.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    Some(out)
}

fn value_of(expr: &Expression, src: &str, span: (usize, usize)) -> ConfigValue {
    if let Some(s) = string_literal(expr) {
        return ConfigValue::Str(s);
    }
    let raw = src[span.0..span.1].trim();
    match raw {
        "true" => ConfigValue::Bool(true),
        "false" => ConfigValue::Bool(false),
        _ => raw
            .parse::<f64>()
            .ok()
            .filter(|_| matches!(expr, Expression::Number(_)))
            .map_or_else(|| ConfigValue::Other(raw.to_owned()), ConfigValue::Num),
    }
}

fn config_table(src: &str) -> Option<ConfigTable> {
    let ast = full_moon::parse(src).ok()?;
    for stmt in ast.nodes().stmts() {
        let Stmt::Assignment(assignment) = stmt else { continue };
        for (var, expr) in assignment.variables().iter().zip(assignment.expressions().iter()) {
            if !crate::theme_config::is_conky_config(var) {
                continue;
            }
            let Expression::TableConstructor(table) = expr else {
                continue;
            };
            let (_, close) = table.braces().tokens();
            let mut entries = Vec::new();
            let mut trailing_separator = false;
            for pair in table.fields().pairs() {
                let field = pair.value();
                trailing_separator = pair.punctuation().is_some();
                let Field::NameKey { key, value, .. } = field else {
                    continue;
                };
                let (Some(value_span), Some(field_span)) = (span(value), span(field)) else {
                    continue;
                };
                entries.push(Entry {
                    key: key.token().to_string(),
                    value: value_of(value, src, value_span),
                    value_span,
                    field_span,
                    comma_end: pair.punctuation().and_then(|p| p.end_position()).map(|p| p.bytes()),
                });
            }
            return Some(ConfigTable {
                entries,
                close_brace: close.start_position()?.bytes(),
                trailing_separator,
            });
        }
    }
    None
}

/// Settings of `conky.config`, in file order (`None` if the table
/// cannot be found or the text is invalid).
pub fn config_entries(src: &str) -> Option<Vec<(String, ConfigValue)>> {
    Some(
        config_table(src)?
            .entries
            .into_iter()
            .map(|e| (e.key, e.value))
            .collect(),
    )
}

/// Value of a setting.
pub fn config_value(src: &str, key: &str) -> Option<ConfigValue> {
    config_entries(src)?
        .into_iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
}

/// Lua string for `s`: in single quotes if possible, otherwise a long string.
pub fn lua_string(s: &str) -> String {
    if !s.contains(['\n', '\r', '\'', '\\']) {
        return format!("'{s}'");
    }
    let mut level = String::new();
    while s.contains(&format!("]{level}]")) {
        level.push('=');
    }
    // Lua drops a line break right after `[[`: add one to keep it.
    let lead = if s.starts_with('\n') { "\n" } else { "" };
    format!("[{level}[{lead}{s}]{level}]")
}

/// Indentation of the line containing byte `at`.
fn indent_at(src: &str, at: usize) -> &str {
    let line_start = src[..at].rfind('\n').map_or(0, |i| i + 1);
    let line = &src[line_start..];
    &line[..line.len() - line.trim_start().len()]
}

/// Replaces (or adds) the value of a setting with `lua` (Lua code already
/// formed, for example `lua_string(..)`), or removes it with `None`.
pub fn set_config(src: &str, key: &str, lua: Option<&str>) -> Result<String> {
    let table =
        config_table(src).ok_or_else(|| Error::InvalidConfig(tr!("no conky.config table found (or invalid Lua)")))?;
    let existing = table.entries.iter().rev().find(|e| e.key == key);
    let mut out = String::with_capacity(src.len() + 32);
    match (existing, lua) {
        (Some(e), Some(lua)) => {
            out.push_str(&src[..e.value_span.0]);
            out.push_str(lua);
            out.push_str(&src[e.value_span.1..]);
        }
        (Some(e), None) => {
            // Remove the field, its comma and, if it is alone on its line, the line.
            let mut start = e.field_span.0;
            let mut end = e.comma_end.unwrap_or(e.field_span.1);
            let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
            let rest_end = src[end..].find('\n').map_or(src.len(), |i| end + i);
            let rest = &src[end..rest_end];
            if src[line_start..start].trim().is_empty()
                && (rest.trim().is_empty() || rest.trim_start().starts_with("--"))
            {
                start = line_start;
                end = (rest_end + 1).min(src.len());
            }
            out.push_str(&src[..start]);
            out.push_str(&src[end..]);
        }
        (None, Some(lua)) => {
            let close = table.close_brace;
            let indent = table
                .entries
                .last()
                .map_or("    ".to_owned(), |e| indent_at(src, e.field_span.0).to_owned());
            // After the last field (and its comma), before the blanks preceding `}`.
            let insert_at = table
                .entries
                .last()
                .map_or(close, |e| e.comma_end.unwrap_or(e.field_span.1));
            out.push_str(&src[..insert_at]);
            if !table.entries.is_empty() && !table.trailing_separator {
                out.push(',');
            }
            out.push('\n');
            out.push_str(&format!("{indent}{key} = {lua},"));
            if table.entries.is_empty() {
                out.push('\n');
            }
            out.push_str(&src[insert_at..]);
        }
        (None, None) => out.push_str(src),
    }
    Ok(out)
}

/// Conky font ("DejaVu Sans Mono:size=10:bold") → family, size, bold, italic.
pub fn parse_font(s: &str) -> (String, Option<f64>, bool, bool) {
    let mut parts = s.split(':');
    let family = parts.next().unwrap_or("").trim().to_owned();
    let (mut size, mut bold, mut italic) = (None, false, false);
    for part in parts {
        let part = part.trim().to_lowercase();
        if let Some(v) = part.strip_prefix("size=").or_else(|| part.strip_prefix("pixelsize=")) {
            size = v.parse().ok();
        } else if part == "bold" || part == "style=bold" {
            bold = true;
        } else if part == "italic" || part == "style=italic" {
            italic = true;
        } else if part == "style=bold italic" {
            bold = true;
            italic = true;
        }
    }
    (family, size, bold, italic)
}

/// Family, size, bold, italic → conky font.
pub fn format_font(family: &str, size: Option<f64>, bold: bool, italic: bool) -> String {
    let mut s = family.trim().to_owned();
    if let Some(size) = size {
        let size = (size * 10.0).round() / 10.0;
        s.push_str(&format!(":size={size}"));
    }
    if bold {
        s.push_str(":bold");
    }
    if italic {
        s.push_str(":italic");
    }
    s
}

/// Can the theme file be modified?
pub fn is_writable(theme: &Theme) -> bool {
    nix::unistd::access(&theme.path, nix::unistd::AccessFlags::W_OK).is_ok()
}

/// Editable copy of a theme in conky-studio's themes. The theme folder
/// is copied whole, unless it is shared (`~/.config/conky`, home
/// folder…): then only the file is copied.
pub fn editable_copy(theme: &Theme) -> Result<Theme> {
    let dir = theme.dir();
    let shared = dirs::home_dir().as_deref() == Some(dir)
        || theme::search_paths().iter().any(|p| p == dir)
        || dir == Path::new("/");
    let report = import::import(if shared { &theme.path } else { dir })?;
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

/// Writes `content` to `path` atomically, keeping its permissions.
fn write_atomic(path: &Path, content: &str) -> Result<()> {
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
        let dir = process::ensure_runtime_dir()?.join("edit");
        fs::create_dir_all(&dir)?;
        let file_name = theme
            .path
            .file_name()
            .map_or("theme.conf".into(), |n| n.to_string_lossy().into_owned());
        let prefix = process::sanitize(theme.dir());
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
        if process::is_running(&working) {
            process::stop_and_wait(&working, Duration::from_secs(5))?;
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
        if process::is_running(&self.theme) {
            process::stop_and_wait(&self.theme, Duration::from_secs(5))?;
            self.was_running = true;
        }
        process::start_in(&self.working, self.backend, &self.options, false, self.theme.dir())?;
        Ok(())
    }

    /// Hides the preview and restarts the theme's widget if it was running.
    pub fn stop_preview(&mut self) -> Result<()> {
        let _ = process::stop_and_wait(&self.working, Duration::from_secs(5));
        self.restore_theme()
    }

    fn restore_theme(&mut self) -> Result<()> {
        if std::mem::take(&mut self.was_running) && !process::is_running(&self.theme) {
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
        if process::is_running(&self.working) {
            process::refresh(&self.working, self.backend, &self.options).map_err(io)?;
        }
        Ok(())
    }

    /// Screen of the widget (the one it is shown on, otherwise the one chosen for
    /// the theme, otherwise the first) and its usable area (without the top bar…).
    pub fn screen(&self) -> Option<(Rect, Rect)> {
        let monitors = geometry::monitors();
        let chosen = self.screen.and_then(|i| monitors.get(i as usize));
        let shown = geometry::widget_rect(&self.working).and_then(|r| {
            let (cx, cy) = r.center();
            monitors.iter().find(|m| m.contains(cx, cy))
        });
        let monitor = *chosen.or(shown).or(monitors.first())?;
        Some((monitor, geometry::usable_area(&monitor, &geometry::work_areas())))
    }

    /// Where the window of the widget is on the screens, or would be for a
    /// frame of this size if it is not running.
    pub fn window_origin(&self, (width, height): (u32, u32), src: &str) -> (i32, i32) {
        let shown = geometry::widget_rect(&self.working).or_else(|| geometry::widget_rect(&self.theme));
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
        let Some((monitor, usable)) = self.screen() else {
            return Ok(());
        };
        // Without a chosen screen, conky aligns on the whole X screen: absolute gaps.
        let (ox, oy) = if self.screen.is_some() {
            (monitor.x, monitor.y)
        } else {
            (0, 0)
        };
        // conky places the window at "gap − margin/2".
        let half = (margin / 2) as i32;
        self.options.alignment = Some(backend::Alignment::TopLeft);
        self.options.gap_x = Some(usable.x - ox + half);
        self.options.gap_y = Some(usable.y - oy + half);
        self.placement_changed = true;
        if process::is_running(&self.working) {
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
        if process::is_running(&self.working) {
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
        process::is_running(&self.working)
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
        let Ok(log) = fs::read_to_string(process::log_path(&self.working)) else {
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
        let _ = process::stop_and_wait(&self.working, Duration::from_secs(5));
        let _ = fs::remove_file(&self.working.path);
        let _ = fs::remove_file(&self.working_lua);
        let _ = fs::remove_file(process::log_path(&self.working));
        self.restore_theme()
    }
}

/// Writes a file, atomically if it already exists.
pub(crate) fn write_file(path: &Path, content: &str) -> Result<()> {
    write_atomic_or_create(path, content)
}

fn write_atomic_or_create(path: &Path, content: &str) -> Result<()> {
    if path.exists() {
        write_atomic(path, content)
    } else {
        fs::write(path, content)?;
        Ok(())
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

    const SRC: &str = "\
-- My theme
conky.config = {
    alignment = 'top_right', -- corner
    gap_x = 40,
    double_buffer = true,
    font = 'DejaVu Sans:size=10',
    own_window_colour = theme_colour, -- computed
}

conky.text = [[
${time %H:%M}
]]
";

    #[test]
    fn reads_entries_with_types() {
        let e = config_entries(SRC).unwrap();
        assert_eq!(e[0], ("alignment".into(), ConfigValue::Str("top_right".into())));
        assert_eq!(e[1], ("gap_x".into(), ConfigValue::Num(40.0)));
        assert_eq!(e[2], ("double_buffer".into(), ConfigValue::Bool(true)));
        assert_eq!(
            e[4],
            ("own_window_colour".into(), ConfigValue::Other("theme_colour".into()))
        );
    }

    #[test]
    fn replaces_value_in_place() {
        let out = set_config(SRC, "gap_x", Some("12")).unwrap();
        assert!(out.contains("    gap_x = 12,\n"));
        let out = set_config(SRC, "alignment", Some(&lua_string("bottom_left"))).unwrap();
        assert!(
            out.contains("    alignment = 'bottom_left', -- corner\n"),
            "comment kept"
        );
        assert_eq!(out.len(), SRC.len() + 2);
    }

    #[test]
    fn adds_missing_setting_after_last_field() {
        let out = set_config(SRC, "color1", Some("'#ff0000'")).unwrap();
        assert!(
            out.contains("    own_window_colour = theme_colour,\n    color1 = '#ff0000', -- computed"),
            "{out}"
        );
        assert_eq!(config_value(&out, "color1"), Some(ConfigValue::Str("#ff0000".into())));
        check_syntax(&out).unwrap();
        // Table with neither a trailing comma nor a field.
        let out = set_config("conky.config = { a = 1 }", "b", Some("2")).unwrap();
        check_syntax(&out).unwrap();
        assert_eq!(config_value(&out, "b"), Some(ConfigValue::Num(2.0)));
        let out = set_config("conky.config = {}", "b", Some("2")).unwrap();
        check_syntax(&out).unwrap();
        assert_eq!(config_value(&out, "b"), Some(ConfigValue::Num(2.0)));
    }

    #[test]
    fn removes_setting_and_its_line() {
        let out = set_config(SRC, "gap_x", None).unwrap();
        assert!(!out.contains("gap_x"));
        assert!(out.contains("-- corner\n    double_buffer = true,"));
        check_syntax(&out).unwrap();
    }

    #[test]
    fn syntax_errors_have_a_line() {
        let err = check_syntax("conky.config = {\n  a = ,\n}").unwrap_err();
        assert_eq!(err.line, 2);
    }

    #[test]
    fn working_source_points_to_the_working_script() {
        let src = "lua_load = 'a.lua x.layout.lua', other = 'yx.layout.lua'";
        let out = working_source(src, "x.layout.lua", Path::new("/run/w.lua"));
        assert_eq!(out, "lua_load = 'a.lua /run/w.lua', other = 'yx.layout.lua'");
    }

    #[test]
    fn fonts_roundtrip() {
        assert_eq!(
            parse_font("DejaVu Sans Mono:size=10:bold"),
            ("DejaVu Sans Mono".into(), Some(10.0), true, false)
        );
        assert_eq!(
            format_font("Noto Sans", Some(9.5), false, true),
            "Noto Sans:size=9.5:italic"
        );
        assert_eq!(parse_font("Ubuntu"), ("Ubuntu".into(), None, false, false));
    }

    #[test]
    fn strings_are_quoted_safely() {
        assert_eq!(lua_string("a"), "'a'");
        assert_eq!(lua_string("it's"), "[[it's]]");
        assert_eq!(lua_string("x]]y"), "'x]]y'");
        assert_eq!(lua_string("a\n]]b"), "[=[a\n]]b]=]");
        assert_eq!(lua_string("\nx"), "[[\n\nx]]");
    }
}
