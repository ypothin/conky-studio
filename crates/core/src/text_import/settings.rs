//! Fonts, colours and settings of the config used by the text.

use crate::config::{self, ConfigValue};
use crate::font_metrics::{self, Metrics};

/// Conky font: family, size in pixels, bold.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Font {
    pub(super) family: String,
    pub(super) px: f64,
    pub(super) bold: bool,
    pub(super) metrics: Metrics,
}

impl Font {
    pub(super) fn parse(spec: &str, default: &Font) -> Font {
        let spec = spec.trim();
        if spec.is_empty() {
            return default.clone();
        }
        let (family, size, bold, _) = config::parse_font(spec);
        let pixel = spec.to_lowercase().contains("pixelsize=");
        let px = match size {
            Some(s) if pixel => s,
            // Size in points, screen at 96 dpi.
            Some(s) => s * 96.0 / 72.0,
            None => 12.0 * 96.0 / 72.0,
        };
        let family = if family.is_empty() {
            default.family.clone()
        } else {
            family
        };
        Font {
            metrics: font_metrics::metrics(&family, bold),
            family,
            px: px.max(4.0),
            bold,
        }
    }

    pub(super) fn new(family: &str, px: f64) -> Font {
        Font {
            family: family.into(),
            px,
            bold: false,
            metrics: font_metrics::metrics(family, false),
        }
    }

    /// Like Xft: height above and below the baseline,
    /// rounded up to the pixel.
    pub(super) fn ascent(&self) -> f64 {
        (self.metrics.ascent * self.px).ceil()
    }

    pub(super) fn height(&self) -> f64 {
        self.ascent() + (self.metrics.descent * self.px).ceil()
    }

    /// Estimated width of a text.
    pub(super) fn width(&self, s: &str) -> f64 {
        s.chars().count() as f64 * self.px * self.metrics.average * if self.bold { 1.05 } else { 1.0 }
    }
}

/// Named colours most common in themes.
pub(super) fn named_colour(name: &str) -> Option<&'static str> {
    Some(match name.to_lowercase().as_str() {
        "white" => "ffffff",
        "black" => "000000",
        "red" => "ff0000",
        "green" => "00ff00",
        "blue" => "0000ff",
        "yellow" => "ffff00",
        "cyan" => "00ffff",
        "magenta" => "ff00ff",
        "gray" | "grey" => "bebebe",
        "lightgray" | "lightgrey" => "d3d3d3",
        "darkgray" | "darkgrey" => "a9a9a9",
        "orange" => "ffa500",
        "purple" => "a020f0",
        "pink" => "ffc0cb",
        "brown" => "a52a2a",
        "gold" => "ffd700",
        "silver" => "c0c0c0",
        "navy" => "000080",
        "teal" => "008080",
        _ => return None,
    })
}

/// Conky colour ("ffffff", "#ffffff", "white") as "#rrggbbff".
pub(super) fn parse_colour(s: &str) -> Option<String> {
    let s = s.trim().trim_start_matches('#');
    let hex = if s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        s.to_lowercase()
    } else {
        named_colour(s)?.to_owned()
    };
    Some(format!("#{hex}ff"))
}

/// Config settings useful for the conversion.
pub(super) struct Config {
    pub(super) font: Font,
    pub(super) colour: String,
    pub(super) colours: [Option<String>; 10],
    pub(super) width: Option<f64>,
    pub(super) height: Option<f64>,
}

impl Config {
    pub(super) fn read(src: &str) -> Config {
        let get = |key: &str| match config::config_value(src, key) {
            Some(ConfigValue::Str(s)) => Some(s),
            Some(other) => other.as_num().map(|n| format!("{n}")),
            None => None,
        };
        let default_font = Font::new("DejaVu Sans Mono", 12.0 * 96.0 / 72.0);
        let font = get("font").map_or(default_font.clone(), |f| Font::parse(&f, &default_font));
        let colour = get("default_color")
            .and_then(|c| parse_colour(&c))
            .unwrap_or_else(|| "#ffffffff".into());
        let colours = std::array::from_fn(|i| get(&format!("color{i}")).and_then(|c| parse_colour(&c)));
        let num = |key: &str| {
            config::config_value(src, key)
                .and_then(|v| v.as_num())
                .filter(|v| *v > 0.0)
        };
        let width = match (num("minimum_width"), num("maximum_width")) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        Config {
            font,
            colour,
            colours,
            width,
            height: num("minimum_height"),
        }
    }
}
