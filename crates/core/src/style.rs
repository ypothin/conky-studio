//! Styles of the layout elements (bars, graphs, gauges) and effects of the blocks.

use serde::{Deserialize, Serialize};

use crate::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarStyle {
    /// Solid rectangle.
    #[default]
    Flat,
    /// Pill with rounded ends.
    Rounded,
    /// Pill filled with a gradient (colour → second colour).
    Gradient,
    /// LED-like segments.
    Segments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GraphStyle {
    /// Area filled under a polyline.
    #[default]
    Area,
    /// Smoothed curve, faded area.
    Smooth,
    /// Line only.
    Line,
    /// Columns.
    Columns,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RingStyle {
    #[default]
    Solid,
    /// Gradient along the arc.
    Gradient,
    /// Arc cut into segments.
    Segments,
}

/// Material effect of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    #[default]
    None,
    /// White highlight on the top half, light rim: Aqua-like.
    Gloss,
    /// Glass: diagonal highlight and luminous edge, light at the top.
    Glass,
    /// Neon: the border glows, in its own colour.
    Neon,
    /// Frosted glass: the blurred wallpaper behind the block, luminous edge.
    Frosted,
}

impl Effect {
    pub const ALL: [Effect; 5] = [
        Effect::None,
        Effect::Gloss,
        Effect::Glass,
        Effect::Neon,
        Effect::Frosted,
    ];
    pub fn label(self) -> String {
        match self {
            Effect::None => tr!("None"),
            Effect::Gloss => tr!("Glossy"),
            Effect::Glass => tr!("Glass"),
            Effect::Neon => tr!("Neon edge"),
            Effect::Frosted => tr!("Frosted glass"),
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Effect::None => "none",
            Effect::Gloss => "gloss",
            Effect::Glass => "glass",
            Effect::Neon => "neon",
            Effect::Frosted => "frosted",
        }
    }
}

impl BarStyle {
    pub const ALL: [BarStyle; 4] = [
        BarStyle::Flat,
        BarStyle::Rounded,
        BarStyle::Gradient,
        BarStyle::Segments,
    ];
    pub fn label(self) -> String {
        match self {
            BarStyle::Flat => tr!("Flat"),
            BarStyle::Rounded => tr!("Rounded"),
            BarStyle::Gradient => tr!("Gradient"),
            BarStyle::Segments => tr!("Segments (LED)"),
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            BarStyle::Flat => "flat",
            BarStyle::Rounded => "rounded",
            BarStyle::Gradient => "gradient",
            BarStyle::Segments => "segments",
        }
    }
}

impl GraphStyle {
    pub const ALL: [GraphStyle; 4] = [
        GraphStyle::Area,
        GraphStyle::Smooth,
        GraphStyle::Line,
        GraphStyle::Columns,
    ];
    pub fn label(self) -> String {
        match self {
            GraphStyle::Area => tr!("Filled area"),
            GraphStyle::Smooth => tr!("Smooth curve"),
            GraphStyle::Line => tr!("Line"),
            GraphStyle::Columns => tr!("Columns"),
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            GraphStyle::Area => "area",
            GraphStyle::Smooth => "smooth",
            GraphStyle::Line => "line",
            GraphStyle::Columns => "columns",
        }
    }
}

impl RingStyle {
    pub const ALL: [RingStyle; 3] = [RingStyle::Solid, RingStyle::Gradient, RingStyle::Segments];
    pub fn label(self) -> String {
        match self {
            RingStyle::Solid => tr!("Solid"),
            RingStyle::Gradient => tr!("Gradient"),
            RingStyle::Segments => tr!("Segments"),
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            RingStyle::Solid => "solid",
            RingStyle::Gradient => "gradient",
            RingStyle::Segments => "segments",
        }
    }
}

/// Style of an element, on top of its three colours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    /// Second colour of gradients.
    pub accent2: String,
    pub bar: BarStyle,
    pub graph: GraphStyle,
    pub ring: RingStyle,
    /// Height of bars and graphs (0: based on the text size).
    pub bar_height: f64,
    pub graph_height: f64,
    /// Number of segments (segmented bars and gauges).
    pub segments: u32,
    /// Glow around bars, graphs and gauges.
    pub glow: bool,
    /// Glossy highlight on bars and gauges.
    pub gloss: bool,
    /// Colour by level: warning above `warn_at` %, alert above `crit_at` %.
    pub levels: bool,
    pub warn_at: f64,
    pub crit_at: f64,
    pub warn: String,
    pub crit: String,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            accent2: "#c061cbff".into(),
            bar: BarStyle::Flat,
            graph: GraphStyle::Area,
            ring: RingStyle::Solid,
            bar_height: 0.0,
            graph_height: 0.0,
            segments: 12,
            glow: false,
            gloss: false,
            levels: false,
            warn_at: 70.0,
            crit_at: 90.0,
            warn: "#f6d32dff".into(),
            crit: "#ff5555ff".into(),
        }
    }
}

/// Strongest blur, in pixels.
pub const MAX_BLUR: u32 = 100;

/// Highest saturation, in percent.
pub const MAX_SATURATION: u32 = 250;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_elements_get_the_default_style() {
        let s: Style = toml::from_str("").unwrap();
        assert_eq!(s, Style::default());
        let s: Style = toml::from_str("bar = 'segments'\nglow = true").unwrap();
        assert_eq!((s.bar, s.glow, s.segments), (BarStyle::Segments, true, 12));
    }
}
