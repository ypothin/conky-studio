//! Disposition libre dans la fenêtre du widget : des **blocs** (cadres avec
//! fond, bordure et coins arrondis) placés dans le widget, chacun contenant
//! des **éléments** (processeur, mémoire…) placés à l'intérieur du bloc.
//!
//! La disposition est enregistrée à côté de la config (`<config>.layout.toml`)
//! et dessinée par un script généré (`<config>.layout.lua`, chargé avec
//! `lua_load` et appelé par `lua_draw_hook_post`). La géométrie des éléments
//! est calculée ici, une seule fois : l'aperçu de l'éditeur et le script
//! placent donc tout aux mêmes endroits.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::blocks::{Block, Item, OptValue, Track, Values};
use crate::editor::{self, ConfigValue};
use crate::style::{Effect, Style};
use crate::{Error, Result, tr};

const RENDERER: &str = include_str!("../../../data/layout.lua");

/// Fractions proposées pour les tailles, comme `w-1/2` de Tailwind.
pub const FRACTIONS: &[(&str, f64)] = &[
    ("1/4", 0.25),
    ("1/3", 1.0 / 3.0),
    ("1/2", 0.5),
    ("2/3", 2.0 / 3.0),
    ("3/4", 0.75),
    ("full", 1.0),
];

/// Pixels que conky ajoute à la taille minimale de la fenêtre (marges
/// intérieure et extérieure, bordure, des deux côtés).
pub fn window_margin(src: &str) -> u32 {
    let get = |key: &str, default: f64| {
        editor::config_value(src, key)
            .and_then(|v| v.as_num())
            .unwrap_or(default)
            .max(0.0)
    };
    let one_side = get("border_inner_margin", 3.0) + get("border_outer_margin", 1.0) + get("border_width", 1.0);
    (2.0 * one_side).round() as u32
}

/// Taille du cadre pour occuper `fraction` de la zone utilisable de l'écran :
/// marges de conky ôtées, plus 1 px que conky ajoute parfois (une fenêtre
/// qui couvrirait tout l'écran passerait en plein écran chez GNOME).
pub fn frame_size(screen: u32, fraction: f64, margin: u32) -> u32 {
    ((f64::from(screen) * fraction).floor() as u32)
        .saturating_sub(margin + 1)
        .max(50)
}

/// Fonction de dessin appelée par conky.
pub const HOOK: &str = "conky_studio_layout";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// Taille du cadre (taille minimale de la fenêtre), en pixels.
    pub width: u32,
    pub height: u32,
    /// Hook que le thème avait avant nous, toujours appelé.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_hook: Option<String>,
    /// Dessin Lua du thème (son ancien `lua_draw_hook_pre`, comme des
    /// anneaux) : appelé après les fonds et les images, avant le reste, pour
    /// ne pas être caché par les images.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under_hook: Option<String>,
    #[serde(default)]
    pub panels: Vec<Panel>,
    /// Ancien format (éléments sans bloc) : repris dans un bloc au chargement.
    #[serde(default, skip_serializing)]
    blocks: Vec<Placed>,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            width: 300,
            height: 400,
            previous_hook: None,
            under_hook: None,
            panels: Vec::new(),
            blocks: Vec::new(),
        }
    }
}

impl Layout {
    /// Ancien format : les éléments vont dans un bloc transparent couvrant le cadre.
    fn migrate(&mut self) {
        if !self.blocks.is_empty() {
            let mut panel = Panel::new(String::new(), 0, 0);
            panel.width = self.width;
            panel.height = self.height;
            panel.background = "#00000000".into();
            panel.border_width = 0.0;
            panel.radius = 0.0;
            panel.elements = std::mem::take(&mut self.blocks);
            self.panels.insert(0, panel);
        }
    }

    /// Ramène les blocs dans le cadre (taille réduite, puis position) et
    /// leurs éléments dans leur bloc. Renvoie ce qui a été modifié.
    pub fn constrain(&mut self, catalog: &[Block]) -> Constrained {
        let (fw, fh) = (self.width.max(40), self.height.max(30));
        let mut report = Constrained::default();
        for p in &mut self.panels {
            let before = (p.x, p.y, p.width, p.height);
            p.width = p.width.min(fw).max(40);
            p.height = p.height.min(fh).max(30);
            p.x = p.x.clamp(0, (fw - p.width) as i32);
            p.y = p.y.clamp(0, (fh - p.height) as i32);
            if before != (p.x, p.y, p.width, p.height) {
                report.panels += 1;
            }
            let (elements, too_tall) = p.constrain(catalog);
            report.elements += elements;
            report.too_tall += too_tall;
        }
        report
    }

    /// Y a-t-il quelque chose à dessiner ?
    pub fn is_empty(&self) -> bool {
        self.panels.is_empty()
    }
}

/// Ce que [`Layout::constrain`] a dû modifier.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Constrained {
    pub panels: usize,
    pub elements: usize,
    /// Éléments plus hauts que leur bloc : ils dépassent toujours.
    pub too_tall: usize,
}

impl Constrained {
    pub fn is_empty(&self) -> bool {
        *self == Constrained::default()
    }
}

/// Bloc : un cadre placé dans le widget, avec ses éléments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Panel {
    #[serde(default)]
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Couleurs « #rrggbbaa ».
    pub background: String,
    pub border: String,
    pub border_width: f64,
    pub radius: f64,
    /// Effet de matière (brillant, verre) et son intensité (0 à 1).
    #[serde(default)]
    pub effect: Effect,
    #[serde(default = "default_strength")]
    pub effect_strength: f64,
    /// Éléments, positionnés relativement au coin haut-gauche du bloc.
    #[serde(default)]
    pub elements: Vec<Placed>,
}

fn default_strength() -> f64 {
    0.6
}

impl Panel {
    pub fn new(name: String, x: i32, y: i32) -> Panel {
        Panel {
            name,
            x,
            y,
            width: 280,
            height: 160,
            background: "#000000a0".into(),
            border: "#ffffff40".into(),
            border_width: 1.0,
            radius: 10.0,
            effect: Effect::None,
            effect_strength: default_strength(),
            elements: Vec::new(),
        }
    }

    /// Ramène les éléments dans le bloc. Renvoie (éléments modifiés, éléments
    /// plus hauts que le bloc, qui dépassent encore).
    pub fn constrain(&mut self, catalog: &[Block]) -> (usize, usize) {
        let (pw, ph) = (self.width as i32, f64::from(self.height));
        let (mut changed, mut too_tall) = (0, 0);
        for e in &mut self.elements {
            let before = (e.x, e.y, e.width);
            e.width = e.width.min(self.width).max(40.min(self.width));
            e.x = e.x.clamp(0, (pw - e.width as i32).max(0));
            let h = element_height(e, catalog);
            if h > ph {
                too_tall += 1;
                e.y = 0;
            } else {
                e.y = e.y.clamp(0, (ph - h).floor() as i32);
            }
            if before != (e.x, e.y, e.width) {
                changed += 1;
            }
        }
        (changed, too_tall)
    }

    /// Taille ajustée aux éléments (marge de 10 px).
    pub fn fit(&mut self, catalog: &[Block]) {
        if self.elements.is_empty() {
            return;
        }
        let (mut w, mut h) = (0.0_f64, 0.0_f64);
        for e in &self.elements {
            w = w.max(f64::from(e.x) + f64::from(e.width));
            h = h.max(f64::from(e.y) + element_height(e, catalog));
        }
        self.width = (w + 10.0).ceil().max(40.0) as u32;
        self.height = (h + 10.0).ceil().max(30.0) as u32;
    }
}

/// Hauteur d'un élément.
pub fn element_height(e: &Placed, catalog: &[Block]) -> f64 {
    catalog
        .iter()
        .find(|b| b.id == e.kind)
        .map_or(20.0, |b| geometry(e, b).1.max(10.0))
}

/// Un élément placé dans un bloc.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub kind: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub font: String,
    /// Taille du texte, en pixels.
    pub size: f64,
    /// Couleurs « #rrggbbaa » (ou « #rrggbb ») : valeurs, libellés, barres et traits.
    pub colour: String,
    pub label_colour: String,
    pub accent: String,
    /// Valeurs alignées sur le bord droit du bloc.
    pub align_right: bool,
    #[serde(default)]
    pub values: BTreeMap<String, OptValue>,
    #[serde(default)]
    pub style: Style,
}

impl Placed {
    pub fn new(block: &Block, x: i32, y: i32) -> Placed {
        Placed {
            kind: block.id.to_owned(),
            x,
            y,
            width: block.width,
            font: "DejaVu Sans".into(),
            size: 13.0,
            colour: "#ffffffff".into(),
            label_colour: "#99c1f1ff".into(),
            accent: "#62a0eaff".into(),
            align_right: true,
            values: BTreeMap::new(),
            style: Style::default(),
        }
    }

    pub fn values(&self, block: &Block) -> Values {
        block.values_from(&self.values)
    }

    pub fn set_value(&mut self, id: &str, value: OptValue) {
        self.values.insert(id.to_owned(), value);
    }
}

/// Élément positionné, relativement au coin haut-gauche du bloc.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawn {
    /// `y` : ligne de base du texte.
    Text {
        y: f64,
        size: f64,
        bold: bool,
        label: String,
        value: String,
        sample: String,
        label_sample: String,
        rule: bool,
        /// Valeur seule (sans libellé) : 0 à gauche, 0,5 centrée, 1 à droite.
        anchor: f64,
    },
    /// `y` : haut de l'image ; elle occupe la largeur de l'élément.
    Image {
        y: f64,
        h: f64,
        path: String,
    },
    /// `y` : haut de la barre.
    Bar {
        y: f64,
        h: f64,
        value: String,
    },
    Graph {
        y: f64,
        h: f64,
        value: String,
        max: Option<f64>,
    },
    /// `y` : milieu du trait.
    Rule {
        y: f64,
        thickness: f64,
        dotted: bool,
    },
    Ring(RingGeometry),
}

/// Jauge placée : centre relatif au bloc, rayons, textes autour du centre.
#[derive(Debug, Clone, PartialEq)]
pub struct RingGeometry {
    pub cx: f64,
    pub cy: f64,
    /// Rayon (milieu du trait) de chaque anneau, du plus grand au plus petit.
    pub radii: Vec<f64>,
    pub tracks: Vec<Track>,
    pub thickness: f64,
    /// Angles en degrés, 0 en haut, sens horaire.
    pub start: f64,
    pub end: f64,
    pub round: bool,
    pub text: String,
    pub text_sample: String,
    pub text_size: f64,
    /// Lignes de base, relatives au centre.
    pub text_y: f64,
    pub label: String,
    pub label_size: f64,
    pub label_y: f64,
}

/// Éléments du bloc placés de haut en bas, et hauteur totale.
pub fn geometry(placed: &Placed, block: &Block) -> (Vec<Drawn>, f64) {
    let s = placed.size.max(4.0);
    let mut top = 0.0;
    let mut out = Vec::new();
    for item in block.items(&placed.values(block)) {
        match item {
            Item::Line {
                label,
                value,
                sample,
                label_sample,
            } => {
                out.push(Drawn::Text {
                    y: top + s,
                    size: s,
                    bold: false,
                    label,
                    value,
                    sample,
                    label_sample,
                    rule: false,
                    anchor: 0.0,
                });
                top += s * 1.45;
            }
            Item::Heading { text, rule } => {
                out.push(Drawn::Text {
                    y: top + s,
                    size: s,
                    bold: true,
                    label: text,
                    value: String::new(),
                    sample: String::new(),
                    label_sample: String::new(),
                    rule,
                    anchor: 0.0,
                });
                top += s * 1.45;
            }
            Item::Big { value, sample, size } => {
                let size = size.max(4.0);
                out.push(Drawn::Text {
                    y: top + size * 0.95,
                    size,
                    bold: false,
                    label: String::new(),
                    value,
                    sample,
                    label_sample: String::new(),
                    rule: false,
                    anchor: 0.0,
                });
                top += size * 1.2;
            }
            Item::Bar { value } => {
                let h = if placed.style.bar_height > 0.0 {
                    placed.style.bar_height
                } else {
                    (s * 0.45).max(3.0)
                };
                out.push(Drawn::Bar {
                    y: top + s * 0.1,
                    h,
                    value,
                });
                top += h + s * 0.5;
            }
            Item::Graph { value, max } => {
                let h = if placed.style.graph_height > 0.0 {
                    placed.style.graph_height
                } else {
                    s * 2.4
                };
                out.push(Drawn::Graph {
                    y: top + s * 0.1,
                    h,
                    value,
                    max,
                });
                top += h + s * 0.45;
            }
            Item::Rule { dotted, thickness } => {
                out.push(Drawn::Rule {
                    y: top + s * 0.6,
                    thickness,
                    dotted,
                });
                top += s * 1.2;
            }
            Item::Space => top += s,
            Item::Free {
                text,
                sample,
                bold,
                anchor,
            } => {
                out.push(Drawn::Text {
                    y: top + s,
                    size: s,
                    bold,
                    label: String::new(),
                    value: text,
                    sample,
                    label_sample: String::new(),
                    rule: false,
                    anchor,
                });
                top += s * 1.25;
            }
            Item::Image { path, height } => {
                out.push(Drawn::Image {
                    y: top,
                    h: height,
                    path,
                });
                top += height;
            }
            Item::Ring(ring) => {
                let d = f64::from(placed.width).max(20.0);
                let th = ring.thickness.clamp(1.0, d / 4.0);
                let gap = (th * 0.3).max(2.0);
                let radii: Vec<f64> = (0..ring.tracks.len())
                    .map(|i| d / 2.0 - th / 2.0 - i as f64 * (th + gap))
                    .filter(|r| *r > th / 2.0)
                    .collect();
                let (text_size, label_size) = (s * 1.4, s * 0.85);
                let has_text = !ring.text.is_empty();
                let has_label = !ring.label.is_empty();
                let (text_y, label_y, height) = if ring.half {
                    // Valeur juste au-dessus de la ligne du centre, libellé dessous.
                    (
                        -th * 0.3,
                        label_size * 1.2,
                        d / 2.0 + th / 2.0 + if has_label { label_size * 1.6 } else { 0.0 },
                    )
                } else {
                    let total =
                        if has_text { text_size } else { 0.0 } + if has_label { label_size * 1.25 } else { 0.0 };
                    let text_y = -total / 2.0 + text_size * 0.85;
                    let label_y = if has_text {
                        text_y + label_size * 1.35
                    } else {
                        label_size * 0.35
                    };
                    (text_y, label_y, d)
                };
                out.push(Drawn::Ring(RingGeometry {
                    cx: d / 2.0,
                    cy: top + d / 2.0,
                    tracks: ring.tracks.into_iter().take(radii.len()).collect(),
                    radii,
                    thickness: th,
                    start: ring.start,
                    end: ring.end,
                    round: ring.round,
                    text: ring.text,
                    text_sample: ring.text_sample,
                    text_size,
                    text_y,
                    label: ring.label,
                    label_size,
                    label_y,
                }));
                top += height;
            }
        }
    }
    (out, top.ceil())
}

/// « #rrggbb » ou « #rrggbbaa » → composantes de 0 à 1 (blanc si illisible).
pub fn parse_rgba(s: &str) -> [f64; 4] {
    let hex = s.trim().trim_start_matches('#');
    let byte = |i: usize| {
        hex.get(i..i + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .map(|v| f64::from(v) / 255.0)
    };
    match hex.len() {
        6 | 8 if hex.is_ascii() => [
            byte(0).unwrap_or(1.0),
            byte(2).unwrap_or(1.0),
            byte(4).unwrap_or(1.0),
            if hex.len() == 8 { byte(6).unwrap_or(1.0) } else { 1.0 },
        ],
        _ => [1.0; 4],
    }
}

/// Chaîne Lua entre guillemets, tout caractère de contrôle échappé.
fn lua_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 || c == '\x7f' => {
                let _ = write!(out, "\\{:03}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn lua_colour(s: &str) -> String {
    let [r, g, b, a] = parse_rgba(s);
    format!("{{{r:.3},{g:.3},{b:.3},{a:.3}}}")
}

fn render_element(out: &mut String, p: &Placed, block: &Block, dx: i32, dy: i32, graph_id: &mut u32) {
    let _ = writeln!(
        out,
        "      {{ x = {}, y = {}, w = {}, font = {}, align = {}, c = {}, lc = {}, ac = {}, ac2 = {}, bs = '{}', gs = '{}', rs = '{}', seg = {}, glow = {}, gloss = {}, lv = {}, items = {{",
        p.x + dx,
        p.y + dy,
        p.width,
        lua_quote(&p.font),
        p.align_right,
        lua_colour(&p.colour),
        lua_colour(&p.label_colour),
        lua_colour(&p.accent),
        lua_colour(&p.style.accent2),
        p.style.bar.id(),
        p.style.graph.id(),
        p.style.ring.id(),
        p.style.segments.clamp(2, 100),
        p.style.glow,
        p.style.gloss,
        if p.style.levels {
            format!(
                "{{ warn = {}, crit = {}, w = {}, c = {} }}",
                p.style.warn_at,
                p.style.crit_at,
                lua_colour(&p.style.warn),
                lua_colour(&p.style.crit)
            )
        } else {
            "nil".to_owned()
        },
    );
    for d in geometry(p, block).0 {
        let line = match d {
            Drawn::Text {
                y,
                size,
                bold,
                label,
                value,
                rule,
                anchor,
                ..
            } => format!(
                "{{ t = 'text', y = {y:.1}, s = {size:.1}, bold = {bold}, label = {}, value = {}, rule = {rule}, an = {anchor} }}",
                lua_quote(&label),
                lua_quote(&value)
            ),
            Drawn::Image { y, h, path } => {
                format!("{{ t = 'image', y = {y:.1}, h = {h:.1}, path = {} }}", lua_quote(&path))
            }
            Drawn::Bar { y, h, value } => {
                format!("{{ t = 'bar', y = {y:.1}, h = {h:.1}, value = {} }}", lua_quote(&value))
            }
            Drawn::Graph { y, h, value, max } => {
                *graph_id += 1;
                let max = max.map_or("nil".to_owned(), |m| format!("{m}"));
                format!(
                    "{{ t = 'graph', y = {y:.1}, h = {h:.1}, value = {}, max = {max}, id = {graph_id} }}",
                    lua_quote(&value)
                )
            }
            Drawn::Rule { y, thickness, dotted } => {
                format!("{{ t = 'rule', y = {y:.1}, th = {thickness:.1}, dotted = {dotted} }}")
            }
            Drawn::Ring(g) => {
                let tracks: Vec<String> = g
                    .tracks
                    .iter()
                    .zip(&g.radii)
                    .map(|(t, r)| format!("{{ value = {}, max = {}, r = {r:.1} }}", lua_quote(&t.value), t.max))
                    .collect();
                format!(
                    "{{ t = 'ring', cx = {:.1}, cy = {:.1}, th = {:.1}, a0 = {:.1}, a1 = {:.1}, round = {}, tracks = {{ {} }}, text = {}, ts = {:.1}, ty = {:.1}, label = {}, ls = {:.1}, ly = {:.1} }}",
                    g.cx,
                    g.cy,
                    g.thickness,
                    g.start,
                    g.end,
                    g.round,
                    tracks.join(", "),
                    lua_quote(&g.text),
                    g.text_size,
                    g.text_y,
                    lua_quote(&g.label),
                    g.label_size,
                    g.label_y,
                )
            }
        };
        let _ = writeln!(out, "        {line},");
    }
    out.push_str("      } },\n");
}

/// Script Lua qui dessine la disposition.
pub fn render_lua(layout: &Layout, catalog: &[Block]) -> String {
    let mut out = String::from("-- Generated by conky-studio (theme editor): do not edit by hand.\n");
    out.push_str("L = {\n");
    if let Some(prev) = &layout.previous_hook {
        let _ = writeln!(out, "  previous = {},", lua_quote(prev));
    }
    if let Some(under) = &layout.under_hook {
        let _ = writeln!(out, "  under = {},", lua_quote(under));
    }
    out.push_str("  panels = {\n");
    let mut graph_id = 0;
    for panel in &layout.panels {
        let _ = writeln!(
            out,
            "    {{ x = {}, y = {}, w = {}, h = {}, bg = {}, bc = {}, bw = {:.1}, r = {:.1}, fx = '{}', fs = {:.2}, blocks = {{",
            panel.x,
            panel.y,
            panel.width,
            panel.height,
            lua_colour(&panel.background),
            lua_colour(&panel.border),
            panel.border_width.max(0.0),
            panel.radius.max(0.0),
            panel.effect.id(),
            panel.effect_strength.clamp(0.0, 1.0),
        );
        for p in &panel.elements {
            if let Some(block) = catalog.iter().find(|b| b.id == p.kind) {
                render_element(&mut out, p, block, panel.x, panel.y, &mut graph_id);
            }
        }
        out.push_str("    } },\n");
    }
    out.push_str("  },\n}\n\n");
    out.push_str(RENDERER);
    out
}

/// Nom du script de la disposition pour une config (« horloge.conf.layout.lua »).
pub fn lua_file_name(config: &Path) -> String {
    format!(
        "{}.layout.lua",
        config.file_name().map_or("theme".into(), |n| n.to_string_lossy())
    )
}

/// Fichier de la disposition d'une config (`<config>.layout.toml`).
pub fn toml_file(config: &Path) -> PathBuf {
    toml_path(config)
}

fn toml_path(config: &Path) -> PathBuf {
    config.with_file_name(format!(
        "{}.layout.toml",
        config.file_name().map_or("theme".into(), |n| n.to_string_lossy())
    ))
}

/// Disposition enregistrée à côté de la config, s'il y en a une.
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

/// Enregistre la disposition et son script à côté de la config.
pub fn save(config: &Path, layout: &Layout, catalog: &[Block]) -> Result<()> {
    let toml = toml::to_string_pretty(layout).map_err(|e| Error::Layout(e.to_string()))?;
    editor::write_file(&toml_path(config), &toml)?;
    editor::write_file(
        &config.with_file_name(lua_file_name(config)),
        &render_lua(layout, catalog),
    )?;
    Ok(())
}

/// Branche la disposition dans `conky.config` : script dans `lua_load`, hook
/// de dessin (l'ancien est retenu dans `layout` pour être appelé aussi),
/// taille minimale de la fenêtre, double tampon. Le texte n'est modifié que
/// là où il le faut.
pub fn attach(src: &str, layout: &mut Layout, lua_name: &str) -> Result<String> {
    let mut out = src.to_owned();
    let computed = || {
        Error::Layout(tr!(
            "lua_load is computed in this theme: add {} to it yourself",
            lua_name
        ))
    };
    let current = match editor::config_value(&out, "lua_load") {
        Some(ConfigValue::Str(s)) => s,
        Some(ConfigValue::Other(_)) => return Err(computed()),
        _ => String::new(),
    };
    if !current.split_whitespace().any(|f| f == lua_name) {
        let files = format!("{} {lua_name}", current.trim());
        out = editor::set_config(&out, "lua_load", Some(&editor::lua_string(files.trim())))?;
    }
    let same = |h: &str| h.trim_start_matches("conky_") == HOOK.trim_start_matches("conky_");
    match editor::config_value(&out, "lua_draw_hook_post") {
        Some(ConfigValue::Str(h)) if same(&h) => {}
        Some(ConfigValue::Str(h)) => {
            layout.previous_hook = Some(h);
            out = editor::set_config(&out, "lua_draw_hook_post", Some(&editor::lua_string(HOOK)))?;
        }
        Some(ConfigValue::Other(_)) => return Err(computed()),
        _ => out = editor::set_config(&out, "lua_draw_hook_post", Some(&editor::lua_string(HOOK)))?,
    }
    // Dessin « pre » du thème : appelé par la disposition, entre les fonds
    // et les éléments (sinon les fonds des blocs le cacheraient).
    match editor::config_value(&out, "lua_draw_hook_pre") {
        Some(ConfigValue::Str(h)) if !h.trim().is_empty() => {
            layout.under_hook = Some(h.trim().to_owned());
            out = editor::set_config(&out, "lua_draw_hook_pre", None)?;
        }
        Some(ConfigValue::Other(_)) => return Err(computed()),
        _ => {}
    }
    for (key, value) in [("minimum_width", layout.width), ("minimum_height", layout.height)] {
        if editor::config_value(&out, key).and_then(|v| v.as_num()) != Some(f64::from(value)) {
            out = editor::set_config(&out, key, Some(&value.to_string()))?;
        }
    }
    if editor::config_value(&out, "double_buffer").is_none() {
        out = editor::set_config(&out, "double_buffer", Some("true"))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks;

    fn sample() -> Layout {
        let catalog = blocks::catalog();
        let mut l = Layout::default();
        let mut panel = Panel::new("A".into(), 100, 50);
        panel
            .elements
            .push(Placed::new(catalog.iter().find(|b| b.id == "memory").unwrap(), 10, 20));
        panel
            .elements
            .push(Placed::new(catalog.iter().find(|b| b.id == "title").unwrap(), 10, 0));
        l.panels.push(panel);
        l
    }

    #[test]
    fn geometry_stacks_items() {
        let catalog = blocks::catalog();
        let mem = catalog.iter().find(|b| b.id == "memory").unwrap();
        let (items, height) = geometry(&Placed::new(mem, 0, 0), mem);
        // Ligne, barre, ligne du swap, barre du swap.
        assert_eq!(items.len(), 4);
        assert!(matches!(items[1], Drawn::Bar { y, .. } if y > 13.0));
        assert!(height > 50.0 && height < 80.0, "{height}");
    }

    #[test]
    fn layout_roundtrips_through_toml() {
        let mut l = sample();
        l.panels[0].elements[0].set_value("swap", OptValue::Bool(false));
        l.panels[0].elements[0].set_value("style", OptValue::Choice("graph".into()));
        let text = toml::to_string_pretty(&l).unwrap();
        let back: Layout = toml::from_str(&text).unwrap();
        assert_eq!(back.panels[0].elements.len(), 2);
        let catalog = blocks::catalog();
        let mem = catalog.iter().find(|b| b.id == "memory").unwrap();
        let v = back.panels[0].elements[0].values(mem);
        assert_eq!(v.get("style"), Some(&OptValue::Choice("graph".into())));
        assert_eq!(v.get("swap"), Some(&OptValue::Bool(false)));
    }

    #[test]
    fn renders_quoted_lua() {
        let mut l = sample();
        l.previous_hook = Some("main".into());
        l.panels[0].elements[1].set_value("label", OptValue::Text("a \"b\" \\ ]] \n".into()));
        let lua = render_lua(&l, &blocks::catalog());
        assert!(lua.contains(r#"label = "a \"b\" \\ ]] \n""#), "{lua}");
        assert!(lua.contains(r#"previous = "main""#));
        assert!(lua.contains("t = 'bar'") && lua.contains("value = \"${memperc}\""));
        assert!(lua.contains("function conky_studio_layout()"));
        assert!(lua.contains("bs = 'flat'") && lua.contains("lv = nil"));
        // Coordonnées absolues : bloc (100, 50) + élément (10, 20).
        assert!(lua.contains("{ x = 110, y = 70,"), "{lua}");
        assert!(editor::check_syntax(&lua).is_ok());
    }

    #[test]
    fn attaches_to_the_config() {
        let src =
            "conky.config = {\n    lua_load = 'rings.lua',\n    lua_draw_hook_post = 'main',\n}\nconky.text = [[]]\n";
        let mut l = Layout::default();
        let out = attach(src, &mut l, "x.conf.layout.lua").unwrap();
        assert_eq!(l.previous_hook.as_deref(), Some("main"));
        assert_eq!(
            editor::config_value(&out, "lua_load"),
            Some(ConfigValue::Str("rings.lua x.conf.layout.lua".into()))
        );
        assert_eq!(
            editor::config_value(&out, "lua_draw_hook_post"),
            Some(ConfigValue::Str(HOOK.into()))
        );
        assert_eq!(
            editor::config_value(&out, "minimum_width"),
            Some(ConfigValue::Num(300.0))
        );
        // Déjà branché : rien ne change.
        assert_eq!(attach(&out, &mut l, "x.conf.layout.lua").unwrap(), out);
        assert_eq!(l.previous_hook.as_deref(), Some("main"));
    }

    #[test]
    fn old_format_goes_into_a_panel() {
        let old = "width = 300\nheight = 200\n[[blocks]]\nkind = 'cpu'\nx = 5\ny = 6\nwidth = 200\nfont = 'Sans'\nsize = 12.0\ncolour = '#ffffffff'\nlabel_colour = '#ffffffff'\naccent = '#ffffffff'\nalign_right = true\n";
        let mut l: Layout = toml::from_str(old).unwrap();
        l.migrate();
        assert_eq!(l.panels.len(), 1);
        assert_eq!(l.panels[0].elements[0].x, 5);
        assert_eq!((l.panels[0].width, l.panels[0].height), (300, 200));
        assert!(!toml::to_string(&l).unwrap().contains("[[blocks]]"));
    }

    #[test]
    fn panel_fits_its_elements() {
        let catalog = blocks::catalog();
        let mut l = sample();
        l.panels[0].fit(&catalog);
        assert_eq!(l.panels[0].width, 280);
        assert!(l.panels[0].height > 60);
    }

    #[test]
    fn frame_fractions() {
        assert_eq!(window_margin("conky.config = {}"), 10);
        assert_eq!(
            window_margin("conky.config = { border_inner_margin = 0, border_width = 0, border_outer_margin = 0 }"),
            0
        );
        assert_eq!(frame_size(1920, 1.0, 10), 1909);
        assert_eq!(frame_size(1920, 0.5, 0), 959);
        assert_eq!(frame_size(1042, 1.0, 10), 1031);
    }

    #[test]
    fn shrinking_the_frame_constrains_blocks() {
        let catalog = blocks::catalog();
        let mut l = sample(); // bloc en (100, 50), 280 × 160
        l.width = 400;
        assert!(l.constrain(&catalog).is_empty());
        l.width = 200;
        l.height = 100;
        let report = l.constrain(&catalog);
        let p = &l.panels[0];
        assert_eq!((p.x, p.y, p.width, p.height), (0, 0, 200, 100));
        assert_eq!(report.panels, 1);
        // Éléments de 260 px ramenés à 200 ; la mémoire (≈ 70 px) descendait trop bas.
        assert_eq!(report.elements, 2);
        assert!(p.elements.iter().all(|e| e.width == 200 && e.x == 0));
        assert_eq!(report.too_tall, 0);
        l.height = 40;
        assert_eq!(l.constrain(&catalog).too_tall, 1);
    }

    #[test]
    fn ring_geometry_and_lua() {
        let catalog = blocks::catalog();
        let ring = catalog.iter().find(|b| b.id == "ring").unwrap();
        let mut e = Placed::new(ring, 0, 0);
        e.set_value("inner", OptValue::Text("mem".into()));
        let (items, h) = geometry(&e, ring);
        assert_eq!(h, 120.0);
        let Drawn::Ring(g) = &items[0] else { panic!() };
        assert_eq!((g.cx, g.cy), (60.0, 60.0));
        assert_eq!(g.radii.len(), 2);
        assert_eq!(g.radii[0], 55.0);
        assert!(g.radii[1] < 45.0);
        e.set_value("shape", OptValue::Text("half".into()));
        assert!(geometry(&e, ring).1 < 100.0);

        let mut l = Layout::default();
        let mut panel = Panel::new("R".into(), 0, 0);
        panel.elements.push(e);
        l.panels.push(panel);
        let lua = render_lua(&l, &catalog);
        assert!(
            lua.contains("t = 'ring'") && lua.contains("value = \"${memperc}\""),
            "{lua}"
        );
        assert!(editor::check_syntax(&lua).is_ok());
    }

    #[test]
    fn colours() {
        assert_eq!(parse_rgba("#ff000080"), [1.0, 0.0, 0.0, 128.0 / 255.0]);
        assert_eq!(parse_rgba("#00ff00")[3], 1.0);
        assert_eq!(parse_rgba("bogus"), [1.0; 4]);
    }
}
