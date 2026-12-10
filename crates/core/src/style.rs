//! Styles des éléments de la disposition (barres, graphiques, jauges) et
//! ambiances toutes faites qui règlent couleurs et styles d'un coup.

use serde::{Deserialize, Serialize};

use crate::layout::{Panel, Placed};
use crate::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarStyle {
    /// Rectangle plein.
    #[default]
    Flat,
    /// Pilule aux bouts arrondis.
    Rounded,
    /// Pilule remplie d'un dégradé (couleur → seconde couleur).
    Gradient,
    /// Segments façon LED.
    Segments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GraphStyle {
    /// Aire remplie sous une ligne brisée.
    #[default]
    Area,
    /// Courbe lissée, aire en fondu.
    Smooth,
    /// Ligne seule.
    Line,
    /// Colonnes.
    Columns,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RingStyle {
    #[default]
    Solid,
    /// Dégradé le long de l'arc.
    Gradient,
    /// Arc découpé en segments.
    Segments,
}

/// Effet de matière d'un bloc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    #[default]
    None,
    /// Reflet blanc sur la moitié haute, liseré clair : façon Aqua.
    Gloss,
    /// Verre : reflet en diagonale et bord lumineux, clair en haut.
    Glass,
}

impl Effect {
    pub const ALL: [Effect; 3] = [Effect::None, Effect::Gloss, Effect::Glass];
    pub fn label(self) -> String {
        match self {
            Effect::None => tr!("None"),
            Effect::Gloss => tr!("Glossy"),
            Effect::Glass => tr!("Glass"),
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Effect::None => "none",
            Effect::Gloss => "gloss",
            Effect::Glass => "glass",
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

/// Style d'un élément, en plus de ses trois couleurs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    /// Seconde couleur des dégradés.
    pub accent2: String,
    pub bar: BarStyle,
    pub graph: GraphStyle,
    pub ring: RingStyle,
    /// Hauteur des barres et des graphiques (0 : selon la taille du texte).
    pub bar_height: f64,
    pub graph_height: f64,
    /// Nombre de segments (barres et jauges segmentées).
    pub segments: u32,
    /// Halo lumineux autour des barres, graphiques et jauges.
    pub glow: bool,
    /// Reflet brillant sur les barres et les jauges.
    pub gloss: bool,
    /// Couleur selon le niveau : attention au-delà de `warn_at` %, alerte au-delà de `crit_at` %.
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

/// Ambiance : couleurs et styles des éléments, fond et bordure des blocs.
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
    }

    pub fn apply_to_panel(&self, p: &mut Panel) {
        p.background = self.background.into();
        p.border = self.border.into();
        p.radius = self.radius;
        p.effect = self.effect;
        if p.border_width <= 0.0 {
            p.border_width = 1.0;
        }
    }
}

/// Ambiances proposées.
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
