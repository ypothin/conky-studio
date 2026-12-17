//! The text of a conky config: its settings are read and changed **in the
//! text**. full_moon gives the exact position of each value, which is replaced
//! without touching the rest (comments and formatting are kept).

use full_moon::ast::{Expression, Field, Stmt};
use full_moon::node::Node;
use full_moon::tokenizer::TokenType;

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
