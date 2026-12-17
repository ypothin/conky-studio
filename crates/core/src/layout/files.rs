//! The files of a layout next to the config, and its link with the config.

use std::fs;
use std::path::{Path, PathBuf};

use super::{Layout, render_lua};
use crate::blocks::Block;
use crate::config::{self, ConfigValue};
use crate::files::write_file;
use crate::{Error, Result, tr};

/// Pixels conky adds to the minimum window size (inner and outer
/// margins, border, on both sides).
pub fn window_margin(src: &str) -> u32 {
    let get = |key: &str, default: f64| {
        config::config_value(src, key)
            .and_then(|v| v.as_num())
            .unwrap_or(default)
            .max(0.0)
    };
    let one_side = get("border_inner_margin", 3.0) + get("border_outer_margin", 1.0) + get("border_width", 1.0);
    (2.0 * one_side).round() as u32
}

/// Drawing function called by conky.
pub const HOOK: &str = "conky_studio_layout";

/// Name of the layout script for a config ("clock.conf.layout.lua").
pub fn lua_file_name(config: &Path) -> String {
    format!(
        "{}.layout.lua",
        config.file_name().map_or("theme".into(), |n| n.to_string_lossy())
    )
}

/// Layout file of a config (`<config>.layout.toml`).
pub fn toml_file(config: &Path) -> PathBuf {
    toml_path(config)
}

fn toml_path(config: &Path) -> PathBuf {
    config.with_file_name(format!(
        "{}.layout.toml",
        config.file_name().map_or("theme".into(), |n| n.to_string_lossy())
    ))
}

/// Layout saved next to the config, if there is one.
pub fn load(config: &Path) -> Result<Option<Layout>> {
    let path = toml_path(config);
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)?;
    let mut layout: Layout = toml::from_str(&text).map_err(|e| Error::Layout(tr!("{}: {}", path.display(), e)))?;
    layout.migrate();
    Ok(Some(layout))
}

/// Saves the layout and its script next to the config.
pub fn save(config: &Path, layout: &Layout, catalog: &[Block]) -> Result<()> {
    let toml = toml::to_string_pretty(layout).map_err(|e| Error::Layout(e.to_string()))?;
    write_file(&toml_path(config), &toml)?;
    write_file(
        &config.with_file_name(lua_file_name(config)),
        &render_lua(layout, catalog),
    )?;
    Ok(())
}

/// Wires the layout into `conky.config`: script in `lua_load`, drawing
/// hook (the old one is kept in `layout` to be called too),
/// minimum window size, double buffering. The text is only changed
/// where needed.
pub fn attach(src: &str, layout: &mut Layout, lua_name: &str) -> Result<String> {
    let mut out = src.to_owned();
    let computed = || {
        Error::Layout(tr!(
            "lua_load is computed in this theme: add {} to it yourself",
            lua_name
        ))
    };
    let current = match config::config_value(&out, "lua_load") {
        Some(ConfigValue::Str(s)) => s,
        Some(ConfigValue::Other(_)) => return Err(computed()),
        _ => String::new(),
    };
    if !current.split_whitespace().any(|f| f == lua_name) {
        let files = format!("{} {lua_name}", current.trim());
        out = config::set_config(&out, "lua_load", Some(&config::lua_string(files.trim())))?;
    }
    let same = |h: &str| h.trim_start_matches("conky_") == HOOK.trim_start_matches("conky_");
    match config::config_value(&out, "lua_draw_hook_post") {
        Some(ConfigValue::Str(h)) if same(&h) => {}
        Some(ConfigValue::Str(h)) => {
            layout.previous_hook = Some(h);
            out = config::set_config(&out, "lua_draw_hook_post", Some(&config::lua_string(HOOK)))?;
        }
        Some(ConfigValue::Other(_)) => return Err(computed()),
        _ => out = config::set_config(&out, "lua_draw_hook_post", Some(&config::lua_string(HOOK)))?,
    }
    // The theme's "pre" drawing: called by the layout, between the backgrounds
    // and the elements (otherwise the block backgrounds would hide it).
    match config::config_value(&out, "lua_draw_hook_pre") {
        Some(ConfigValue::Str(h)) if !h.trim().is_empty() => {
            layout.under_hook = Some(h.trim().to_owned());
            out = config::set_config(&out, "lua_draw_hook_pre", None)?;
        }
        Some(ConfigValue::Other(_)) => return Err(computed()),
        _ => {}
    }
    for (key, value) in [("minimum_width", layout.width), ("minimum_height", layout.height)] {
        if config::config_value(&out, key).and_then(|v| v.as_num()) != Some(f64::from(value)) {
            out = config::set_config(&out, key, Some(&value.to_string()))?;
        }
    }
    if config::config_value(&out, "double_buffer").is_none() {
        out = config::set_config(&out, "double_buffer", Some("true"))?;
    }
    Ok(out)
}
