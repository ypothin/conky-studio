//! Lecture des réglages d'un thème **sans exécuter son code** : les thèmes
//! téléchargés ne sont pas dignes de confiance, on se contente d'analyser la
//! syntaxe (Lua avec `full_moon`, ou l'ancienne syntaxe 1.9 ligne par ligne).
//!
//! Seules les valeurs littérales sont comprises ; une valeur calculée
//! (`gap_x = 10 * 2`, variable…) est ignorée.

use std::fs;

use full_moon::ast::{Expression, Field, Index, Prefix, Stmt, Suffix, UnOp, Var};
use full_moon::tokenizer::TokenType;

use crate::backend::Alignment;
use crate::theme::{ConfigFormat, Theme};

/// Réglages d'affichage définis par un thème.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ThemeConfig {
    pub alignment: Option<Alignment>,
    pub gap_x: Option<i32>,
    pub gap_y: Option<i32>,
    pub argb_visual: Option<bool>,
    pub argb_value: Option<u8>,
    pub transparent: Option<bool>,
    /// `own_window_colour` tel qu'écrit dans le thème.
    pub window_colour: Option<String>,
}

impl ThemeConfig {
    /// Opacité du fond (0–100 %) qui résulte des réglages du thème.
    pub fn opacity(&self) -> u8 {
        if self.transparent == Some(true) {
            return 0;
        }
        // Conky récent : opacité dans le canal alpha de la couleur (#AARRGGBB).
        if let Some((Some(alpha), _)) = self.window_colour.as_deref().and_then(parse_colour) {
            return ((u32::from(alpha) * 100 + 127) / 255) as u8;
        }
        match (self.argb_visual, self.argb_value) {
            (Some(true), Some(v)) => ((u32::from(v) * 100 + 127) / 255) as u8,
            _ => 100,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Str(String),
    Num(f64),
    Bool(bool),
}

impl Value {
    fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            Value::Str(s) => match s.as_str() {
                "yes" | "true" => Some(true),
                "no" | "false" => Some(false),
                _ => None,
            },
            Value::Num(n) => Some(*n != 0.0),
        }
    }

    fn as_i32(&self) -> Option<i32> {
        match self {
            Value::Num(n) if n.is_finite() => Some(n.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32),
            Value::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
}

impl ThemeConfig {
    fn set(&mut self, key: &str, value: &Value) {
        match key {
            "alignment" => {
                if let Value::Str(s) = value {
                    self.alignment = Alignment::from_conky(s);
                }
            }
            "gap_x" => self.gap_x = value.as_i32(),
            "gap_y" => self.gap_y = value.as_i32(),
            "own_window_argb_visual" => self.argb_visual = value.as_bool(),
            "own_window_argb_value" => {
                self.argb_value = value.as_i32().map(|v| v.clamp(0, 255) as u8);
            }
            "own_window_transparent" => self.transparent = value.as_bool(),
            "own_window_colour" | "own_window_color" => {
                if let Value::Str(s) = value {
                    self.window_colour = Some(s.clone());
                }
            }
            _ => {}
        }
    }
}

/// Couleurs nommées courantes (X11) acceptées par conky.
const NAMED_COLOURS: &[(&str, [u8; 3])] = &[
    ("black", [0, 0, 0]),
    ("white", [255, 255, 255]),
    ("gray", [190, 190, 190]),
    ("grey", [190, 190, 190]),
    ("darkgray", [169, 169, 169]),
    ("darkgrey", [169, 169, 169]),
    ("lightgray", [211, 211, 211]),
    ("lightgrey", [211, 211, 211]),
    ("dimgray", [105, 105, 105]),
    ("dimgrey", [105, 105, 105]),
    ("silver", [192, 192, 192]),
    ("red", [255, 0, 0]),
    ("green", [0, 255, 0]),
    ("blue", [0, 0, 255]),
    ("yellow", [255, 255, 0]),
    ("cyan", [0, 255, 255]),
    ("magenta", [255, 0, 255]),
    ("orange", [255, 165, 0]),
    ("purple", [160, 32, 240]),
    ("brown", [165, 42, 42]),
    ("navy", [0, 0, 128]),
];

/// Lit une couleur conky : `#RRGGBB`, `#AARRGGBB`, `#RGB`, `#ARGB` (avec ou
/// sans `#`) ou un nom courant. Renvoie l'alpha éventuel et la couleur.
pub fn parse_colour(s: &str) -> Option<(Option<u8>, [u8; 3])> {
    let s = s.trim();
    let lower = s.to_lowercase();
    if let Some((_, rgb)) = NAMED_COLOURS.iter().find(|(n, _)| *n == lower) {
        return Some((None, *rgb));
    }
    let hex = s.strip_prefix('#').unwrap_or(s);
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let nibble = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|v| v * 17);
    match hex.len() {
        6 => Some((None, [byte(0)?, byte(2)?, byte(4)?])),
        8 => Some((Some(byte(0)?), [byte(2)?, byte(4)?, byte(6)?])),
        3 => Some((None, [nibble(0)?, nibble(1)?, nibble(2)?])),
        4 => Some((Some(nibble(0)?), [nibble(1)?, nibble(2)?, nibble(3)?])),
        _ => None,
    }
}

/// Lit les réglages d'un thème ; un fichier illisible donne des réglages vides.
pub fn read(theme: &Theme) -> ThemeConfig {
    let Ok(src) = fs::read_to_string(&theme.path) else {
        return ThemeConfig::default();
    };
    match theme.format {
        ConfigFormat::Lua => parse_lua(&src),
        ConfigFormat::Legacy => parse_legacy(&src),
    }
}

/// `conky.config = { clé = valeur, ... }`
pub fn parse_lua(src: &str) -> ThemeConfig {
    let mut cfg = ThemeConfig::default();
    let Ok(ast) = full_moon::parse(src) else {
        return cfg;
    };
    for stmt in ast.nodes().stmts() {
        let Stmt::Assignment(assignment) = stmt else {
            continue;
        };
        let pairs = assignment
            .variables()
            .iter()
            .zip(assignment.expressions().iter());
        for (var, expr) in pairs {
            if !is_conky_config(var) {
                continue;
            }
            let Expression::TableConstructor(table) = expr else {
                continue;
            };
            for field in table.fields().iter() {
                if let Field::NameKey { key, value, .. } = field
                    && let Some(v) = literal(value) {
                        cfg.set(&key.token().to_string(), &v);
                    }
            }
        }
    }
    cfg
}

/// La variable est-elle `conky.config` ?
pub(crate) fn is_conky_config(var: &Var) -> bool {
    is_conky_field(var, "config")
}

/// La variable est-elle `conky.<field>` ?
pub(crate) fn is_conky_field(var: &Var, field: &str) -> bool {
    let Var::Expression(ve) = var else {
        return false;
    };
    let Prefix::Name(prefix) = ve.prefix() else {
        return false;
    };
    let suffixes: Vec<&Suffix> = ve.suffixes().collect();
    prefix.token().to_string() == "conky"
        && matches!(
            suffixes.as_slice(),
            [Suffix::Index(Index::Dot { name, .. })] if name.token().to_string() == field
        )
}

/// Valeur littérale d'une expression (chaîne, nombre, booléen, nombre négatif).
fn literal(expr: &Expression) -> Option<Value> {
    match expr {
        Expression::String(tok) => match tok.token_type() {
            TokenType::StringLiteral { literal, .. } => Some(Value::Str(literal.to_string())),
            _ => None,
        },
        Expression::Number(tok) => tok.token().to_string().parse().ok().map(Value::Num),
        Expression::Symbol(tok) => match tok.token().to_string().as_str() {
            "true" => Some(Value::Bool(true)),
            "false" => Some(Value::Bool(false)),
            _ => None,
        },
        Expression::UnaryOperator {
            unop: UnOp::Minus(_),
            expression,
        } => match literal(expression)? {
            Value::Num(n) => Some(Value::Num(-n)),
            _ => None,
        },
        Expression::Parentheses { expression, .. } => literal(expression),
        _ => None,
    }
}

/// Ancienne syntaxe : `clé valeur` par ligne, jusqu'à la ligne `TEXT`.
pub fn parse_legacy(src: &str) -> ThemeConfig {
    let mut cfg = ThemeConfig::default();
    for line in src.lines() {
        let line = line.trim();
        if line == "TEXT" {
            break;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let (Some(key), Some(raw)) = (parts.next(), parts.next()) else {
            continue;
        };
        let raw = raw.split('#').next().unwrap_or("").trim();
        let value = raw
            .parse::<f64>()
            .map(Value::Num)
            .unwrap_or_else(|_| Value::Str(raw.to_owned()));
        cfg.set(key, &value);
    }
    cfg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lua_literals() {
        let cfg = parse_lua(
            "-- commentaire\n\
             conky.config = {\n\
                 alignment = 'top_right', gap_x = 40, gap_y = -12,\n\
                 own_window_argb_visual = true, own_window_argb_value = 128,\n\
                 font = 'DejaVu Sans:size=10',\n\
             }\n\
             conky.text = [[ ${time} ]]",
        );
        assert_eq!(cfg.alignment, Some(Alignment::TopRight));
        assert_eq!(cfg.gap_x, Some(40));
        assert_eq!(cfg.gap_y, Some(-12));
        assert_eq!(cfg.opacity(), 50);
    }

    #[test]
    fn ignores_computed_values_and_other_tables() {
        let cfg = parse_lua(
            "local x = 10\nsettings = { gap_x = 99 }\nconky.config = { gap_x = x * 2, gap_y = 5 }",
        );
        assert_eq!(cfg.gap_x, None);
        assert_eq!(cfg.gap_y, Some(5));
    }

    #[test]
    fn transparent_means_zero_opacity() {
        let cfg = parse_lua("conky.config = { own_window_transparent = true }");
        assert_eq!(cfg.opacity(), 0);
        assert_eq!(ThemeConfig::default().opacity(), 100);
    }

    #[test]
    fn colours_and_alpha() {
        assert_eq!(parse_colour("#1e1e2e"), Some((None, [0x1e, 0x1e, 0x2e])));
        assert_eq!(parse_colour("80000000"), Some((Some(0x80), [0, 0, 0])));
        assert_eq!(parse_colour("#8000"), Some((Some(0x88), [0, 0, 0])));
        assert_eq!(parse_colour("Grey"), Some((None, [190, 190, 190])));
        assert_eq!(parse_colour("chartreuse"), None);
        let cfg = parse_lua("conky.config = { own_window_colour = '#40102030' }");
        assert_eq!(cfg.opacity(), 25);
    }

    #[test]
    fn invalid_lua_gives_defaults() {
        assert_eq!(parse_lua("conky.config = {{{"), ThemeConfig::default());
    }

    #[test]
    fn reads_legacy_syntax() {
        let cfg = parse_legacy(
            "# thème 1.9\nalignment br\ngap_x 25 # commentaire\nown_window_transparent yes\nTEXT\ngap_y 99",
        );
        assert_eq!(cfg.alignment, Some(Alignment::BottomRight));
        assert_eq!(cfg.gap_x, Some(25));
        assert_eq!(cfg.gap_y, None, "rien n'est lu après TEXT");
        assert_eq!(cfg.opacity(), 0);
    }
}
