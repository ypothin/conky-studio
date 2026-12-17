//! Styles of the layout elements (bars, graphs, gauges) and
//! ready-made looks that set colours and styles in one go.

use serde::{Deserialize, Serialize};

use crate::layout::{self, Panel, Placed};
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

/// Look: colours and styles of the elements, background and border of the blocks.
pub struct Look {
    pub id: &'static str,
    pub name: String,
    colour: &'static str,
    label: &'static str,
    accent: &'static str,
    accent2: &'static str,
    bar: BarStyle,
    graph: GraphStyle,
    ring: RingStyle,
    glow: bool,
    levels: bool,
    background: &'static str,
    border: &'static str,
    radius: f64,
    effect: Effect,
    gloss: bool,
    /// Font of the elements (left as it is when `None`).
    font: Option<&'static str>,
    /// Second background colour (gradient from top to bottom), or "".
    background2: &'static str,
    shadow: bool,
}

impl Look {
    pub fn apply_to_element(&self, e: &mut Placed) {
        e.colour = self.colour.into();
        e.label_colour = self.label.into();
        e.accent = self.accent.into();
        e.style.accent2 = self.accent2.into();
        e.style.bar = self.bar;
        e.style.graph = self.graph;
        e.style.ring = self.ring;
        e.style.glow = self.glow;
        e.style.gloss = self.gloss;
        e.style.levels = self.levels;
        if let Some(font) = self.font {
            e.font = font.into();
        }
    }

    pub fn apply_to_panel(&self, p: &mut Panel) {
        p.background = self.background.into();
        p.border = self.border.into();
        p.radius = self.radius;
        p.effect = self.effect;
        if self.effect == Effect::Frosted {
            p.blur = layout::DEFAULT_BLUR;
            p.saturation = layout::DEFAULT_SATURATION;
        }
        p.background2 = self.background2.into();
        p.shadow = self.shadow;
        if p.border_width <= 0.0 {
            p.border_width = 1.0;
        }
    }
}

/// Looks offered.
pub fn looks() -> Vec<Look> {
    vec![
        Look {
            id: "gnome",
            name: tr!("GNOME blue"),
            colour: "#ffffffff",
            label: "#99c1f1ff",
            accent: "#62a0eaff",
            accent2: "#c061cbff",
            bar: BarStyle::Rounded,
            graph: GraphStyle::Area,
            ring: RingStyle::Solid,
            glow: false,
            levels: false,
            background: "#000000a0",
            border: "#ffffff40",
            radius: 10.0,
            effect: Effect::None,
            gloss: false,
            font: None,
            background2: "",
            shadow: false,
        },
        Look {
            id: "ocean",
            name: tr!("Ocean"),
            colour: "#e6f1ffff",
            label: "#7fb4ffff",
            accent: "#3d8bfdff",
            accent2: "#22d3eeff",
            bar: BarStyle::Gradient,
            graph: GraphStyle::Smooth,
            ring: RingStyle::Gradient,
            glow: true,
            levels: false,
            background: "#0b1a2ecc",
            border: "#3d8bfd55",
            radius: 14.0,
            effect: Effect::None,
            gloss: false,
            font: None,
            background2: "",
            shadow: false,
        },
        Look {
            id: "sunset",
            name: tr!("Sunset"),
            colour: "#fff4e6ff",
            label: "#ffb38aff",
            accent: "#ff6b6bff",
            accent2: "#ffd166ff",
            bar: BarStyle::Gradient,
            graph: GraphStyle::Smooth,
            ring: RingStyle::Gradient,
            glow: false,
            levels: false,
            background: "#2a1420cc",
            border: "#ff6b6b55",
            radius: 16.0,
            effect: Effect::None,
            gloss: false,
            font: None,
            background2: "",
            shadow: false,
        },
        Look {
            id: "mint",
            name: tr!("Mint"),
            colour: "#eafff5ff",
            label: "#8ff0c4ff",
            accent: "#2ec27eff",
            accent2: "#a6e3a1ff",
            bar: BarStyle::Segments,
            graph: GraphStyle::Columns,
            ring: RingStyle::Segments,
            glow: false,
            levels: true,
            background: "#0f241bcc",
            border: "#2ec27e44",
            radius: 8.0,
            effect: Effect::None,
            gloss: false,
            font: None,
            background2: "",
            shadow: false,
        },
        Look {
            id: "neon",
            name: tr!("Neon"),
            colour: "#ffffffff",
            label: "#ff79f2ff",
            accent: "#ff2fd6ff",
            accent2: "#00e5ffff",
            bar: BarStyle::Gradient,
            graph: GraphStyle::Line,
            ring: RingStyle::Gradient,
            glow: true,
            levels: false,
            background: "#0d0221dd",
            border: "#ff2fd688",
            radius: 4.0,
            effect: Effect::None,
            gloss: false,
            font: None,
            background2: "",
            shadow: false,
        },
        Look {
            id: "mono",
            name: tr!("Monochrome"),
            colour: "#f5f5f5ff",
            label: "#9a9a9aff",
            accent: "#e0e0e0ff",
            accent2: "#808080ff",
            bar: BarStyle::Flat,
            graph: GraphStyle::Area,
            ring: RingStyle::Solid,
            glow: false,
            levels: false,
            background: "#000000a0",
            border: "#ffffff22",
            radius: 0.0,
            effect: Effect::None,
            gloss: false,
            font: None,
            background2: "",
            shadow: false,
        },
        Look {
            id: "glass-dark",
            name: tr!("Dark glass"),
            colour: "#ffffffff",
            label: "#ffffffb0",
            accent: "#ffffffd0",
            accent2: "#99c1f1ff",
            bar: BarStyle::Rounded,
            graph: GraphStyle::Smooth,
            ring: RingStyle::Solid,
            glow: false,
            levels: false,
            background: "#1c1c2066",
            border: "#ffffff00",
            radius: 18.0,
            effect: Effect::Glass,
            gloss: false,
            font: None,
            background2: "",
            shadow: false,
        },
        Look {
            id: "glass-light",
            name: tr!("Light glass"),
            colour: "#1e1e1eff",
            label: "#1e1e1eb0",
            accent: "#3584e4ff",
            accent2: "#62a0eaff",
            bar: BarStyle::Rounded,
            graph: GraphStyle::Smooth,
            ring: RingStyle::Solid,
            glow: false,
            levels: false,
            background: "#ffffff59",
            border: "#ffffff00",
            radius: 18.0,
            effect: Effect::Glass,
            gloss: false,
            font: None,
            background2: "",
            shadow: false,
        },
        Look {
            id: "aqua",
            name: tr!("Aqua"),
            colour: "#ffffffff",
            label: "#cfe5ffff",
            accent: "#2a7de1ff",
            accent2: "#7cc4ffff",
            bar: BarStyle::Rounded,
            graph: GraphStyle::Area,
            ring: RingStyle::Gradient,
            glow: false,
            levels: false,
            background: "#16304dcc",
            border: "#7cc4ff66",
            radius: 12.0,
            effect: Effect::Gloss,
            gloss: true,
            font: None,
            background2: "",
            shadow: false,
        },
        // Modern looks: own font, gradient backgrounds and soft shadows.
        Look {
            id: "arctic",
            name: tr!("Arctic"),
            colour: "#eceff4ff",
            label: "#88c0d0ff",
            accent: "#81a1c1ff",
            accent2: "#8fbcbbff",
            bar: BarStyle::Rounded,
            graph: GraphStyle::Smooth,
            ring: RingStyle::Gradient,
            glow: false,
            levels: false,
            background: "#2e3440e0",
            border: "#eceff41f",
            radius: 16.0,
            effect: Effect::None,
            gloss: false,
            font: Some("Adwaita Sans"),
            background2: "#3b4252e0",
            shadow: true,
        },
        Look {
            id: "midnight",
            name: tr!("Midnight purple"),
            colour: "#ffffffff",
            label: "#b8bdf2ff",
            accent: "#ee3a7aff",
            accent2: "#ff9fc6ff",
            bar: BarStyle::Rounded,
            graph: GraphStyle::Smooth,
            ring: RingStyle::Solid,
            glow: false,
            levels: false,
            background: "#2a1d6be6",
            border: "#ffffff1f",
            radius: 20.0,
            effect: Effect::None,
            gloss: false,
            font: Some("Adwaita Sans"),
            background2: "#160f3de6",
            shadow: true,
        },
        Look {
            id: "mocha",
            name: tr!("Mocha"),
            colour: "#cdd6f4ff",
            label: "#a6adc8ff",
            accent: "#cba6f7ff",
            accent2: "#f5c2e7ff",
            bar: BarStyle::Rounded,
            graph: GraphStyle::Area,
            ring: RingStyle::Gradient,
            glow: false,
            levels: true,
            background: "#1e1e2ee6",
            border: "#cba6f733",
            radius: 14.0,
            effect: Effect::None,
            gloss: false,
            font: Some("Cantarell"),
            background2: "#181825e6",
            shadow: true,
        },
        Look {
            id: "cyber",
            name: tr!("Cyber"),
            colour: "#e0fbfcff",
            label: "#5ce1e6ff",
            accent: "#00f5d4ff",
            accent2: "#f15bb5ff",
            bar: BarStyle::Segments,
            graph: GraphStyle::Line,
            ring: RingStyle::Segments,
            glow: true,
            levels: false,
            background: "#05070fdd",
            border: "#00f5d4cc",
            radius: 6.0,
            effect: Effect::Neon,
            gloss: false,
            font: Some("Adwaita Mono"),
            background2: "",
            shadow: false,
        },
        Look {
            id: "paper",
            name: tr!("Paper"),
            colour: "#1f2328ff",
            label: "#57606aff",
            accent: "#0969daff",
            accent2: "#8250dfff",
            bar: BarStyle::Rounded,
            graph: GraphStyle::Area,
            ring: RingStyle::Solid,
            glow: false,
            levels: false,
            background: "#ffffffe6",
            border: "#1f232814",
            radius: 16.0,
            effect: Effect::None,
            gloss: false,
            font: Some("Adwaita Sans"),
            background2: "#f3f4f6e6",
            shadow: true,
        },
        Look {
            id: "frosted-dark",
            name: tr!("Frosted glass, dark"),
            colour: "#ffffffff",
            label: "#ffffffb3",
            accent: "#0a84ffff",
            accent2: "#64d2ffff",
            bar: BarStyle::Rounded,
            graph: GraphStyle::Smooth,
            ring: RingStyle::Solid,
            glow: false,
            levels: false,
            background: "#1e1e2466",
            border: "#00000000",
            radius: 20.0,
            effect: Effect::Frosted,
            gloss: false,
            font: None,
            background2: "",
            shadow: true,
        },
        Look {
            id: "frosted-light",
            name: tr!("Frosted glass, light"),
            colour: "#1d1d1fff",
            label: "#1d1d1fb3",
            accent: "#007affff",
            accent2: "#34aadcff",
            bar: BarStyle::Rounded,
            graph: GraphStyle::Smooth,
            ring: RingStyle::Solid,
            glow: false,
            levels: false,
            background: "#ffffff80",
            border: "#00000000",
            radius: 20.0,
            effect: Effect::Frosted,
            gloss: false,
            font: None,
            background2: "",
            shadow: true,
        },
    ]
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

    #[test]
    fn looks_have_unique_ids() {
        let looks = looks();
        let mut ids: Vec<_> = looks.iter().map(|l| l.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), looks.len());
    }
}
