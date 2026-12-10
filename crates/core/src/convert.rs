//! Conversion d'une config conky à l'ancienne syntaxe (1.9) vers la syntaxe
//! Lua (1.10+), d'après les règles du script `convert.lua` fourni avec conky,
//! avec en plus : fins de ligne Windows gérées, valeurs numériques invalides
//! mises entre guillemets plutôt que de produire du Lua cassé, et vérification
//! que le résultat est du Lua valide.

use crate::tr;

use crate::{Error, Result};

const BOOL_SETTINGS: &[&str] = &[
    "background",
    "disable_auto_reload",
    "double_buffer",
    "draw_borders",
    "draw_graph_borders",
    "draw_outline",
    "draw_shades",
    "extra_newline",
    "format_human_readable",
    "no_buffers",
    "out_to_console",
    "out_to_wayland",
    "out_to_ncurses",
    "out_to_stderr",
    "out_to_x",
    "override_utf8_locale",
    "own_window",
    "own_window_argb_visual",
    "own_window_transparent",
    "short_units",
    "show_graph_range",
    "show_graph_scale",
    "times_in_seconds",
    "top_cpu_separate",
    "uppercase",
    "use_xft",
    "draw_blended",
    "forced_redraw",
];

const NUM_SETTINGS: &[&str] = &[
    "border_inner_margin",
    "border_outer_margin",
    "border_width",
    "cpu_avg_samples",
    "diskio_avg_samples",
    "gap_x",
    "gap_y",
    "imlib_cache_flush_interval",
    "imlib_cache_size",
    "max_port_monitor_connections",
    "max_text_width",
    "max_user_text",
    "maximum_width",
    "mpd_port",
    "music_player_interval",
    "net_avg_samples",
    "own_window_argb_value",
    "pad_percents",
    "stippled_borders",
    "text_buffer_size",
    "top_name_width",
    "total_run_times",
    "update_interval",
    "update_interval_on_battery",
    "xftalpha",
    "xinerama_head",
];

/// Réglages « largeur hauteur » éclatés en deux clés.
const SPLIT_SETTINGS: &[&str] = &[
    "default_bar_size",
    "default_gauge_size",
    "default_graph_size",
    "minimum_size",
];

const COLOUR_SETTINGS: &[&str] = &[
    "color0",
    "color1",
    "color2",
    "color3",
    "color4",
    "color5",
    "color6",
    "color7",
    "color8",
    "color9",
    "default_color",
    "default_outline_color",
    "default_shade_color",
    "own_window_colour",
];

/// Résultat d'une conversion.
#[derive(Debug, Clone)]
pub struct Conversion {
    /// Nouvelle config, syntaxe Lua.
    pub lua: String,
    /// Nombre de réglages convertis.
    pub settings: usize,
}

/// Chaîne Lua : entre apostrophes si possible, sinon chaîne longue
/// (`[[…]]`, `[=[…]=]`…) qui ne peut pas être fermée par son contenu.
fn quote(s: &str) -> String {
    if !s.contains(['\n', '\'', '\\']) {
        return format!("'{s}'");
    }
    let mut level = String::new();
    while s.contains(&format!("]{level}]")) {
        level.push('=');
    }
    // Le saut de ligne après `[[` est ignoré par Lua : le contenu est conservé tel quel.
    format!("[{level}[\n{s}]{level}]")
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.parse::<f64>().is_ok_and(f64::is_finite)
}

fn alignment(value: &str) -> String {
    let part = |c: char| match c {
        'm' => Some("middle"),
        't' => Some("top"),
        'b' => Some("bottom"),
        'r' => Some("right"),
        'l' => Some("left"),
        _ => None,
    };
    let mut chars = value.chars();
    match (chars.next().and_then(part), chars.next().and_then(part), chars.next()) {
        (Some(a), Some(b), None) => format!("{a}_{b}"),
        _ => value.to_owned(),
    }
}

/// Convertit une ligne de réglage (sans commentaire) en entrée(s) de table Lua.
/// Renvoie `None` pour une ligne vide.
fn convert_setting(key: &str, value: &str) -> Option<String> {
    let key = key.to_lowercase();
    if key.is_empty() {
        return None;
    }
    let k = key.as_str();

    if SPLIT_SETTINGS.contains(&k) {
        let mut parts = value.split_whitespace();
        let width = parts.next().unwrap_or("");
        let height = parts.next();
        let num = |v: &str| if is_number(v) { v.to_owned() } else { quote(v) };
        let mut out = format!("{} = {},", k.replace("_size", "_width"), num(width));
        if let Some(h) = height {
            out.push_str(&format!(" {} = {},", k.replace("_size", "_height"), num(h)));
        }
        return Some(out);
    }

    if BOOL_SETTINGS.contains(&k) {
        let on = matches!(value.to_lowercase().as_str(), "yes" | "true" | "1" | "");
        return Some(format!("{k} = {on},"));
    }

    if NUM_SETTINGS.contains(&k) && is_number(value) {
        return Some(format!("{k} = {value},"));
    }

    let (key, value) = match k {
        "alignment" if value.chars().count() == 2 => (key.clone(), alignment(value)),
        _ if COLOUR_SETTINGS.contains(&k) && !value.is_empty() && value.chars().all(|c| c.is_ascii_hexdigit()) => {
            (key.clone(), format!("#{value}"))
        }
        "xftfont" => ("font".to_owned(), value.to_owned()),
        _ => (key.clone(), value.to_owned()),
    };
    Some(format!("{key} = {},", quote(&value)))
}

/// Convertit le contenu d'une config 1.9. `origin` est cité en commentaire.
pub fn convert_legacy(src: &str, origin: &str) -> Result<Conversion> {
    // Les configs téléchargées viennent parfois de Windows.
    let src = src.replace("\r\n", "\n");
    let (settings_part, text) = split_at_text(&src).ok_or_else(|| Error::Convert(tr!("TEXT line not found")))?;

    let mut lua = String::new();
    lua.push_str("-- Converted from the old syntax (conky 1.9) by conky-studio.\n");
    // Lua termine aussi un commentaire sur `\r` : aucun caractère de contrôle.
    let origin: String = origin.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    lua.push_str(&format!("-- Original: {origin}\n\n"));
    lua.push_str("conky.config = {\n");

    let mut count = 0;
    for line in settings_part.lines() {
        let (setting, comment) = match line.split_once('#') {
            Some((s, c)) => (s, Some(c)),
            None => (line, None),
        };
        let setting = setting.trim();
        let (key, value) = match setting.split_once(char::is_whitespace) {
            Some((k, v)) => (k, v.trim()),
            None => (setting, ""),
        };
        let entry = convert_setting(key, value);
        if entry.is_some() {
            count += 1;
        }
        match (entry, comment) {
            (Some(e), Some(c)) => lua.push_str(&format!("    {e} --{c}\n")),
            (Some(e), None) => lua.push_str(&format!("    {e}\n")),
            (None, Some(c)) => lua.push_str(&format!("    --{c}\n")),
            (None, None) => lua.push('\n'),
        }
    }
    lua.push_str("}\n\nconky.text = ");
    lua.push_str(&quote(text));
    lua.push('\n');

    if let Err(errors) = full_moon::parse(&lua) {
        let first = errors.first().map(|e| e.to_string()).unwrap_or_default();
        return Err(Error::Convert(tr!("the result is not valid Lua ({})", first)));
    }
    Ok(Conversion { lua, settings: count })
}

/// Sépare les réglages et le texte affiché (après la ligne `TEXT`).
fn split_at_text(src: &str) -> Option<(&str, &str)> {
    let mut offset = 0;
    for line in src.split_inclusive('\n') {
        if line.trim_end() == "TEXT" {
            return Some((&src[..offset], &src[offset + line.len()..]));
        }
        offset += line.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Alignment;
    use crate::theme_config;

    const LEGACY: &str = "\
# Mon thème
background yes
alignment tr
gap_x 25
gap_y abc
own_window_argb_value 120
own_window_hints undecorated,below,sticky
double_buffer
default_color 00ff00   # vert
xftfont DejaVu Sans:size=9
minimum_size 200 5
template0 ${font Mono:size=8}\\1 ${color}
TEXT
${color grey}Uptime:$color $uptime
Mémoire : ${memperc}% ]] fin
";

    fn converted() -> Conversion {
        convert_legacy(LEGACY, "test.conkyrc").unwrap()
    }

    #[test]
    fn converts_settings_by_type() {
        let lua = converted().lua;
        assert!(lua.contains("    background = true,\n"));
        assert!(lua.contains("    alignment = 'top_right',\n"));
        assert!(lua.contains("    gap_x = 25,\n"));
        assert!(
            lua.contains("    gap_y = 'abc',\n"),
            "nombre invalide mis entre guillemets"
        );
        assert!(
            lua.contains("    double_buffer = true,\n"),
            "réglage sans valeur = vrai"
        );
        assert!(lua.contains("    default_color = '#00ff00', -- vert\n"));
        assert!(lua.contains("    font = 'DejaVu Sans:size=9',\n"));
        assert!(lua.contains("    minimum_width = 200, minimum_height = 5,\n"));
        assert!(lua.contains("    -- Mon thème\n"));
    }

    #[test]
    fn backslashes_use_long_strings() {
        let lua = converted().lua;
        assert!(lua.contains("template0 = [[\n${font Mono:size=8}\\1 ${color}]],"));
    }

    #[test]
    fn text_is_kept_verbatim_even_with_closing_brackets() {
        let lua = converted().lua;
        assert!(
            lua.contains("conky.text = [=[\n${color grey}Uptime:$color $uptime\nMémoire : ${memperc}% ]] fin\n]=]")
        );
    }

    #[test]
    fn result_is_readable_as_lua_config() {
        let conversion = converted();
        assert_eq!(conversion.settings, 11);
        let cfg = theme_config::parse_lua(&conversion.lua);
        assert_eq!(cfg.alignment, Some(Alignment::TopRight));
        assert_eq!(cfg.gap_x, Some(25));
        assert_eq!(cfg.argb_value, Some(120));
    }

    #[test]
    fn windows_line_endings() {
        let c = convert_legacy("gap_x 5\r\nTEXT\r\nhello\r\n", "x").unwrap();
        assert!(c.lua.contains("gap_x = 5,"));
        assert!(c.lua.contains("conky.text = [[\nhello\n]]"));
    }

    #[test]
    fn missing_text_is_an_error() {
        assert!(matches!(convert_legacy("gap_x 5\n", "x"), Err(Error::Convert(_))));
    }
}
