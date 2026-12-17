//! The layout itself: blocks, elements, and the operations of the editor on them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::geometry::geometry;
use crate::blocks::{Block, OptKind, OptValue, Values};
use crate::style::{Effect, Frost, Style};

/// Fractions offered for sizes, like Tailwind's `w-1/2`.
pub const FRACTIONS: &[(&str, f64)] = &[
    ("1/4", 0.25),
    ("1/3", 1.0 / 3.0),
    ("1/2", 0.5),
    ("2/3", 2.0 / 3.0),
    ("3/4", 0.75),
    ("full", 1.0),
];

/// Frame size to fill `fraction` of the usable area of the screen:
/// conky's margins removed, plus 1 px that conky sometimes adds (a window
/// covering the whole screen would go full screen on GNOME).
pub fn frame_size(screen: u32, fraction: f64, margin: u32) -> u32 {
    ((f64::from(screen) * fraction).floor() as u32)
        .saturating_sub(margin + 1)
        .max(50)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// Frame size (minimum window size), in pixels.
    pub width: u32,
    pub height: u32,
    /// Hook the theme had before us, still called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_hook: Option<String>,
    /// The theme's Lua drawing (its former `lua_draw_hook_pre`, such as
    /// rings): called after the backgrounds and images, before the rest, so it
    /// is not hidden by the images.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under_hook: Option<String>,
    #[serde(default)]
    pub panels: Vec<Panel>,
    /// Old format (elements without a block): moved into a block on load.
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
    /// Old format: the elements go into a transparent block covering the frame.
    pub(super) fn migrate(&mut self) {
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

    /// Brings the blocks back inside the frame (size reduced, then position) and
    /// their elements inside their block. Returns what was changed.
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

    /// Is there anything to draw?
    pub fn is_empty(&self) -> bool {
        self.panels.is_empty()
    }

    /// Grows block `pi` so that its element `ei` fits in it, with a
    /// [`GROW_MARGIN`] around it. The blocks below it move down to make
    /// room, and the frame grows to contain them all. Never shrinks
    /// anything; returns whether the block grew.
    pub fn fit_block_to_element(&mut self, pi: usize, ei: usize, catalog: &[Block]) -> bool {
        let Some(p) = self.panels.get(pi) else { return false };
        let Some(e) = p.elements.get(ei) else { return false };
        let need_w = (e.x.max(0) + e.width as i32 + GROW_MARGIN) as u32;
        let need_h = (f64::from(e.y.max(0)) + element_height(e, catalog)).ceil() as u32 + GROW_MARGIN as u32;
        let (w, h) = (p.width.max(need_w), p.height.max(need_h));
        if (w, h) == (p.width, p.height) {
            return false;
        }
        let (bottom, dh) = (p.y + p.height as i32, (h - p.height) as i32);
        let (left, right) = (p.x, p.x + w as i32);
        if dh > 0 {
            for (i, q) in self.panels.iter_mut().enumerate() {
                let side_by_side = q.x >= right || q.x + q.width as i32 <= left;
                if i != pi && q.y >= bottom && !side_by_side {
                    q.y += dh;
                }
            }
        }
        let p = &mut self.panels[pi];
        p.width = w;
        p.height = h;
        let width = self
            .panels
            .iter()
            .map(|q| q.x.max(0) as u32 + q.width)
            .max()
            .unwrap_or(0);
        let height = self
            .panels
            .iter()
            .map(|q| q.y.max(0) as u32 + q.height)
            .max()
            .unwrap_or(0);
        self.width = self.width.max(width);
        self.height = self.height.max(height);
        true
    }
}

/// Final position of an item taken out at `from` and put back in `slot`
/// (0: before the first one, `len`: after the last one).
fn landing(from: usize, slot: usize, len: usize) -> usize {
    let slot = slot.min(len);
    if slot > from { slot - 1 } else { slot }
}

impl Layout {
    /// Moves a block in the drawing order (the last one is on top).
    /// Returns its new position.
    pub fn move_panel(&mut self, from: usize, slot: usize) -> usize {
        if from >= self.panels.len() {
            return from;
        }
        let to = landing(from, slot, self.panels.len());
        let panel = self.panels.remove(from);
        self.panels.insert(to, panel);
        to
    }

    /// Moves an element in the drawing order of its block, or into another
    /// block: it then stays at the same place on screen, as far as the block
    /// allows. Returns its new (block, position).
    pub fn move_element(&mut self, from: (usize, usize), to: (usize, usize), catalog: &[Block]) -> (usize, usize) {
        let ((pi, ei), (qi, slot)) = (from, to);
        if qi >= self.panels.len() || self.panels.get(pi).is_none_or(|p| ei >= p.elements.len()) {
            return from;
        }
        if pi == qi {
            let p = &mut self.panels[pi];
            let to = landing(ei, slot, p.elements.len());
            let e = p.elements.remove(ei);
            p.elements.insert(to, e);
            return (pi, to);
        }
        let mut e = self.panels[pi].elements.remove(ei);
        let (dx, dy) = (
            self.panels[pi].x - self.panels[qi].x,
            self.panels[pi].y - self.panels[qi].y,
        );
        let height = element_height(&e, catalog).ceil() as i32;
        let q = &mut self.panels[qi];
        e.x = (e.x + dx).clamp(0, (q.width as i32 - e.width as i32).max(0));
        e.y = (e.y + dy).clamp(0, (q.height as i32 - height).max(0));
        let to = slot.min(q.elements.len());
        q.elements.insert(to, e);
        self.fit_block_to_element(qi, to, catalog);
        (qi, to)
    }
}

/// Space kept between an element and the edge of the block it makes grow.
pub const GROW_MARGIN: i32 = 10;

/// What [`Layout::constrain`] had to change.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Constrained {
    pub panels: usize,
    pub elements: usize,
    /// Elements taller than their block: they still overflow.
    pub too_tall: usize,
}

impl Constrained {
    pub fn is_empty(&self) -> bool {
        *self == Constrained::default()
    }
}

/// Block: a frame placed in the widget, with its elements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Panel {
    #[serde(default)]
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Colours "#rrggbbaa".
    pub background: String,
    pub border: String,
    pub border_width: f64,
    pub radius: f64,
    /// Material effect (gloss, glass) and its strength (0 to 1).
    #[serde(default)]
    pub effect: Effect,
    #[serde(default = "default_strength")]
    pub effect_strength: f64,
    /// Frosted glass: blur (pixels) and saturation (percent) of the wallpaper.
    #[serde(default = "default_blur", skip_serializing_if = "is_default_blur")]
    pub blur: u32,
    #[serde(default = "default_saturation", skip_serializing_if = "is_default_saturation")]
    pub saturation: u32,
    /// Second background colour: gradient from top to bottom ("" for none).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub background2: String,
    /// Soft shadow around the block.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shadow: bool,
    /// Not drawn (eye of the layers panel).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Cannot be picked or moved with the mouse in the editor.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// Elements, positioned relative to the top-left corner of the block.
    #[serde(default)]
    pub elements: Vec<Placed>,
}

fn default_strength() -> f64 {
    0.6
}

/// Frosted glass of a new block.
pub const DEFAULT_BLUR: u32 = 30;

pub const DEFAULT_SATURATION: u32 = 160;

fn default_blur() -> u32 {
    DEFAULT_BLUR
}

fn is_default_blur(v: &u32) -> bool {
    *v == DEFAULT_BLUR
}

fn default_saturation() -> u32 {
    DEFAULT_SATURATION
}

fn is_default_saturation(v: &u32) -> bool {
    *v == DEFAULT_SATURATION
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
            blur: DEFAULT_BLUR,
            saturation: DEFAULT_SATURATION,
            background2: String::new(),
            shadow: false,
            hidden: false,
            locked: false,
            elements: Vec::new(),
        }
    }

    /// Image drawn behind the block by the frosted glass effect.
    pub fn frost(&self) -> Frost {
        Frost::new(self.blur, self.saturation)
    }

    /// Brings the elements back inside the block. Returns (elements changed,
    /// elements taller than the block, which still overflow).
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

    /// Size fitted to the elements (10 px margin).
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

/// Height of an element.
pub fn element_height(e: &Placed, catalog: &[Block]) -> f64 {
    catalog
        .iter()
        .find(|b| b.id == e.kind)
        .map_or(20.0, |b| geometry(e, b).1.max(10.0))
}

/// An element placed in a block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub kind: String,
    /// Name given in the layers panel ("" for the name of its kind).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Not drawn (eye of the layers panel).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Cannot be picked or moved with the mouse in the editor.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub font: String,
    /// Text size, in pixels.
    pub size: f64,
    /// Colours "#rrggbbaa" (or "#rrggbb"): values, labels, bars and lines.
    pub colour: String,
    pub label_colour: String,
    pub accent: String,
    /// Values aligned on the right edge of the block.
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
            name: String::new(),
            hidden: false,
            locked: false,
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

    /// Copy enlarged or shrunk by `factor`, keeping its proportions: width,
    /// text size, bar and graph heights and the options that are pixel sizes
    /// (large value, ring thickness, image height, line thickness). The
    /// position does not change.
    pub fn scaled(&self, block: &Block, factor: f64) -> Placed {
        let f = factor.max(0.01);
        let half_px = |v: f64| (v * 2.0).round() / 2.0;
        let mut e = self.clone();
        e.width = (f64::from(self.width) * f).round().max(MIN_ELEMENT_WIDTH) as u32;
        e.size = half_px(self.size * f).clamp(MIN_TEXT_SIZE, MAX_TEXT_SIZE);
        for h in [&mut e.style.bar_height, &mut e.style.graph_height] {
            // 0 means "based on the text size", which already follows.
            if *h > 0.0 {
                *h = half_px(*h * f).max(1.0);
            }
        }
        let mut values = block.defaults();
        values.extend(self.values(block));
        for o in &block.options {
            if let (true, OptKind::Number { min, max }, Some(OptValue::Number(n))) =
                (PIXEL_OPTIONS.contains(&o.id), &o.kind, values.get(o.id))
            {
                let n = ((*n as f64) * f).round() as i64;
                e.values.insert(o.id.to_owned(), OptValue::Number(n.clamp(*min, *max)));
            }
        }
        e
    }
}

impl Panel {
    /// Copy enlarged or shrunk by `factor` with all its elements (positions
    /// inside the block, sizes, border and corners). The block keeps its place
    /// in the frame; [`Layout::constrain`] brings it back inside if needed.
    pub fn scaled(&self, catalog: &[Block], factor: f64) -> Panel {
        let f = factor.max(0.01);
        let px = |v: u32, min: f64| (f64::from(v) * f).round().max(min) as u32;
        let mut p = self.clone();
        p.width = px(self.width, 40.0);
        p.height = px(self.height, 30.0);
        p.radius = (self.radius * f).round();
        p.border_width = ((self.border_width * f) * 2.0).round() / 2.0;
        for e in &mut p.elements {
            let x = (f64::from(e.x) * f).round() as i32;
            let y = (f64::from(e.y) * f).round() as i32;
            if let Some(block) = catalog.iter().find(|b| b.id == e.kind) {
                *e = e.scaled(block, f);
            }
            (e.x, e.y) = (x, y);
        }
        p
    }
}

/// Number options that are sizes in pixels: they follow [`Placed::scaled`].
const PIXEL_OPTIONS: [&str; 3] = ["size", "thickness", "height"];

/// Smallest element width, in pixels.
pub const MIN_ELEMENT_WIDTH: f64 = 40.0;

/// Text size limits, in pixels.
pub const MIN_TEXT_SIZE: f64 = 6.0;

pub const MAX_TEXT_SIZE: f64 = 200.0;

/// "#rrggbb" or "#rrggbbaa" → components from 0 to 1 (white if unreadable).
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
