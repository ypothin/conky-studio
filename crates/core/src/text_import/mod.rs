//! Conversion of a theme's `conky.text` into layout elements.
//!
//! The text is read the way conky draws it: current font and colour,
//! `${offset}`, `${voffset}`, `${goto}`, `${alignr}`, `${alignc}`, conditions,
//! bars, graphs, lines and images. Each piece becomes an element
//! placed freely in a transparent block the size of the widget:
//!
//! - text, variables included, becomes a "free text" evaluated by
//!   conky (`conky_parse`): scripts and variables keep working;
//! - bars and graphs become custom bars or graphs
//!   of the same size and colours;
//! - PNG images become image elements.
//!
//! Positions are estimated (conky does not report its font sizes):
//! they can then be adjusted with the mouse. What cannot be converted (non-PNG
//! images) stays in `conky.text`. The theme's Lua drawings are not
//! touched.

mod elements;
mod reader;
mod settings;
mod tokens;
mod values;

use std::fs;
use std::path::Path;

use crate::blocks::Block;
use crate::config::{self, ConfigValue};
use crate::layout::{Layout, Panel};
use crate::{Error, Result, tr};
use reader::Reader;
use settings::Config;

/// What the conversion produced.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Converted {
    pub source: String,
    pub layout: Layout,
    pub elements: usize,
    /// Pieces left in `conky.text`.
    pub kept: usize,
}

/// Location of the content of `conky.text = [[…]]` (brackets excluded).
fn text_span(src: &str) -> Option<(usize, usize)> {
    let start = src.find("conky.text")?;
    let after = &src[start..];
    let eq = after.find('=')?;
    let open_at = start + eq + 1 + after[eq + 1..].find('[')?;
    let rest = &src[open_at + 1..];
    let level = rest.chars().take_while(|c| *c == '=').count();
    if !rest[level..].starts_with('[') {
        return None;
    }
    let content = open_at + 1 + level + 1;
    let close = format!("]{}]", "=".repeat(level));
    let end = content + src[content..].find(&close)?;
    Some((content, end))
}

/// Converts the `conky.text` of `src` into a layout. `dir`: theme
/// folder (relative images).
pub fn convert(src: &str, dir: &Path, catalog: &[Block]) -> Result<Converted> {
    let (start, end) = text_span(src).ok_or_else(|| Error::Convert(tr!("no conky.text = [[ … ]] in this theme")))?;
    let cfg = Config::read(src);
    let body = &src[start..end];
    // A line ending with "\" continues on the next one; Lua ignores the
    // line break following "[[".
    let body = remove_comments(&body.strip_prefix('\n').unwrap_or(body).replace("\\\n", ""));
    let width = cfg.width.unwrap_or(300.0).max(50.0);
    let mut reader = Reader::new(&cfg, dir, width);
    let lines: Vec<&str> = body.split('\n').collect();
    let n = if body.ends_with('\n') {
        lines.len() - 1
    } else {
        lines.len()
    };
    for line in &lines[..n] {
        reader.line(line);
    }

    let mut elements = Vec::new();
    let mut bottom = reader.y;
    for piece in &reader.pieces {
        if let Some(e) = elements::place(piece, catalog) {
            elements.push(e);
            bottom = bottom.max(piece.bottom());
        }
    }

    // Transparent block covering the whole widget.
    let w = elements
        .iter()
        .map(|e| e.x.max(0) as u32 + e.width)
        .max()
        .unwrap_or(0)
        .max(width as u32);
    let h = (cfg.height.unwrap_or(0.0).max(bottom).ceil() as u32).max(50);
    let mut panel = Panel::new(tr!("Theme content"), 0, 0);
    panel.width = w;
    panel.height = h;
    panel.background = "#00000000".into();
    panel.border = "#00000000".into();
    panel.border_width = 0.0;
    panel.radius = 0.0;
    for e in &mut elements {
        e.x = e.x.max(0);
        e.y = e.y.max(0);
    }
    let count = elements.len();
    panel.elements = elements;

    let mut layout = Layout::default();
    // The theme's Lua drawing goes between the images and the rest (before, conky
    // put the images on top).
    if let Some(ConfigValue::Str(hook)) = config::config_value(src, "lua_draw_hook_pre")
        && !hook.trim().is_empty()
    {
        layout.under_hook = Some(hook.trim().to_owned());
    }
    layout.width = w;
    layout.height = h;
    layout.panels = vec![panel];

    // conky.text only keeps what was not converted.
    let kept = reader.kept.len();
    let mut new_text = String::from("\n");
    for k in &reader.kept {
        new_text.push_str(k);
        new_text.push('\n');
    }
    let mut source = format!("{}{}{}", &src[..start], new_text, &src[end..]);
    if layout.under_hook.is_some() {
        source = config::set_config(&source, "lua_draw_hook_pre", None)?;
    }
    // The width is now the layout's.
    if config::config_value(&source, "maximum_width").is_some() {
        source = config::set_config(&source, "maximum_width", None)?;
    }
    Ok(Converted {
        source,
        layout,
        elements: count,
        kept,
    })
}

/// Backup copy of the config before conversion:
/// `<file>.text.bak`, then `.text-2.bak`… (never through a link).
pub fn backup(path: &Path) -> Result<std::path::PathBuf> {
    use std::io::Write;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut candidate = path.with_file_name(format!("{name}.text.bak"));
    let mut n = 2;
    while candidate.symlink_metadata().is_ok() {
        candidate = path.with_file_name(format!("{name}.text-{n}.bak"));
        n += 1;
    }
    let data = fs::read(path)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&candidate)?
        .write_all(&data)?;
    Ok(candidate)
}

/// Image path: `~` expanded, relative to the theme folder.
fn resolve(path: &str, dir: &Path) -> std::path::PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        dirs::home_dir().unwrap_or_default().join(rest)
    } else if let Some(rest) = path.strip_prefix("$HOME/").or_else(|| path.strip_prefix("${HOME}/")) {
        dirs::home_dir().unwrap_or_default().join(rest)
    } else {
        dir.join(path)
    }
}

/// Like conky (`remove_comments`): a `#` removes the end of the line, line
/// break included; `\#` gives a `#`.
fn remove_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'#') => {
                out.push('#');
                chars.next();
            }
            '#' => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Does the theme have text content to convert?
pub fn has_text(src: &str) -> bool {
    text_span(src).is_some_and(|(a, b)| !src[a..b].trim().is_empty())
}

#[cfg(test)]
mod tests;
