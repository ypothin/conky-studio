//! Free layout in the widget window: **blocks** (frames with a
//! background, border and rounded corners) placed in the widget, each containing
//! **elements** (CPU, memory…) placed inside the block.
//!
//! The layout is saved next to the config (`<config>.layout.toml`)
//! and drawn by a generated script (`<config>.layout.lua`, loaded with
//! `lua_load` and called by `lua_draw_hook_post`). The geometry of the elements
//! is computed here, only once: the editor preview and the script
//! therefore place everything at the same spots.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::blocks::{self, Block, Calendar, Dial, Gauge, Item, OptKind, OptValue, Track, Values, Weather};
use crate::editor::{self, ConfigValue};
use crate::glass::{self, Frost};
use crate::style::{Effect, Style};
use crate::{Error, Result, tr};

const RENDERER: &str = include_str!("../../../data/layout.lua");

/// Fractions offered for sizes, like Tailwind's `w-1/2`.
pub const FRACTIONS: &[(&str, f64)] = &[
    ("1/4", 0.25),
    ("1/3", 1.0 / 3.0),
    ("1/2", 0.5),
    ("2/3", 2.0 / 3.0),
    ("3/4", 0.75),
    ("full", 1.0),
];

/// Pixels conky adds to the minimum window size (inner and outer
/// margins, border, on both sides).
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

/// Frame size to fill `fraction` of the usable area of the screen:
/// conky's margins removed, plus 1 px that conky sometimes adds (a window
/// covering the whole screen would go full screen on GNOME).
pub fn frame_size(screen: u32, fraction: f64, margin: u32) -> u32 {
    ((f64::from(screen) * fraction).floor() as u32)
        .saturating_sub(margin + 1)
        .max(50)
}

/// Drawing function called by conky.
pub const HOOK: &str = "conky_studio_layout";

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

/// Positioned element, relative to the top-left corner of the block.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawn {
    /// `y`: text baseline.
    Text {
        y: f64,
        size: f64,
        bold: bool,
        label: String,
        value: String,
        sample: String,
        label_sample: String,
        rule: bool,
        /// Value alone (without a label): 0 left, 0.5 centered, 1 right.
        anchor: f64,
    },
    /// `y`: top of the image; it fills the element's width.
    Image {
        y: f64,
        h: f64,
        path: String,
    },
    /// `y`: top of the bar.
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
    /// `y`: middle of the stroke.
    Rule {
        y: f64,
        thickness: f64,
        dotted: bool,
    },
    Ring(RingGeometry),
    Dial(DialGeometry),
    Calendar(CalendarGeometry),
    Weather(WeatherGeometry),
}

/// Placed weather card. `y`: top; sizes in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherGeometry {
    pub y: f64,
    pub weather: Weather,
    /// Text size.
    pub s: f64,
    /// Height of the place name line (0 when hidden).
    pub place_h: f64,
    /// Side of the big icon.
    pub icon: f64,
    /// Side of the icons of the forecast.
    pub day_icon: f64,
}

/// Placed calendar dial: center relative to the block, radius.
#[derive(Debug, Clone, PartialEq)]
pub struct CalendarGeometry {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    pub gauges: Vec<Gauge>,
    pub seconds: bool,
    pub hours: bool,
    pub twelve: bool,
}

/// Placed analog clock: center relative to the block, radius.
#[derive(Debug, Clone, PartialEq)]
pub struct DialGeometry {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    pub face: String,
    pub hands: String,
    pub seconds: bool,
    pub date: bool,
    pub fill: bool,
    pub label: String,
    pub label_size: f64,
}

/// Placed gauge: center relative to the block, radii, texts around the center.
#[derive(Debug, Clone, PartialEq)]
pub struct RingGeometry {
    pub cx: f64,
    pub cy: f64,
    /// Radius (middle of the stroke) of each ring, from largest to smallest.
    pub radii: Vec<f64>,
    pub tracks: Vec<Track>,
    pub thickness: f64,
    /// Angles in degrees, 0 at the top, clockwise.
    pub start: f64,
    pub end: f64,
    pub round: bool,
    pub text: String,
    pub text_sample: String,
    pub text_size: f64,
    /// Baselines, relative to the center.
    pub text_y: f64,
    pub label: String,
    pub label_size: f64,
    pub label_y: f64,
}

/// Elements of the block placed from top to bottom, and total height.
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
                    // Value just above the center line, label below.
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
            Item::Dial(Dial {
                face,
                hands,
                seconds,
                date,
                fill,
                label,
            }) => {
                let d = f64::from(placed.width).max(40.0);
                out.push(Drawn::Dial(DialGeometry {
                    cx: d / 2.0,
                    cy: top + d / 2.0,
                    r: d / 2.0,
                    face,
                    hands,
                    seconds,
                    date,
                    fill,
                    label,
                    label_size: (s * 0.85).min(d * 0.07).max(6.0),
                }));
                top += d;
            }
            Item::Calendar(Calendar {
                gauges,
                seconds,
                hours,
                twelve,
            }) => {
                let d = f64::from(placed.width).max(80.0);
                out.push(Drawn::Calendar(CalendarGeometry {
                    cx: d / 2.0,
                    cy: top + d / 2.0,
                    r: d / 2.0,
                    gauges,
                    seconds,
                    hours,
                    twelve,
                }));
                top += d;
            }
            Item::Weather(weather) => {
                let w = f64::from(placed.width).max(60.0);
                let place_h = if weather.show_place { s * 1.6 } else { 0.0 };
                let icon = (w * 0.3).clamp(32.0, 120.0);
                let days = f64::from(weather.days);
                let day_icon = if days > 0.0 {
                    (w / days * 0.5).clamp(16.0, 48.0)
                } else {
                    0.0
                };
                let forecast = if days > 0.0 { s * 3.5 + day_icon } else { 0.0 };
                out.push(Drawn::Weather(WeatherGeometry {
                    y: top,
                    weather,
                    s,
                    place_h,
                    icon,
                    day_icon,
                }));
                top += place_h + icon + forecast;
            }
        }
    }
    (out, top.ceil())
}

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

/// Quoted Lua string, every control character escaped.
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
                "{{ t = 'text', y = {y:.3}, s = {size:.3}, bold = {bold}, label = {}, value = {}, rule = {rule}, an = {anchor} }}",
                lua_quote(&label),
                lua_quote(&value)
            ),
            Drawn::Image { y, h, path } => {
                format!("{{ t = 'image', y = {y:.3}, h = {h:.3}, path = {} }}", lua_quote(&path))
            }
            Drawn::Bar { y, h, value } => {
                format!("{{ t = 'bar', y = {y:.3}, h = {h:.3}, value = {} }}", lua_quote(&value))
            }
            Drawn::Graph { y, h, value, max } => {
                *graph_id += 1;
                let max = max.map_or("nil".to_owned(), |m| format!("{m}"));
                format!(
                    "{{ t = 'graph', y = {y:.3}, h = {h:.3}, value = {}, max = {max}, id = {graph_id} }}",
                    lua_quote(&value)
                )
            }
            Drawn::Rule { y, thickness, dotted } => {
                format!("{{ t = 'rule', y = {y:.3}, th = {thickness:.3}, dotted = {dotted} }}")
            }
            Drawn::Ring(g) => {
                let tracks: Vec<String> = g
                    .tracks
                    .iter()
                    .zip(&g.radii)
                    .map(|(t, r)| format!("{{ value = {}, max = {}, r = {r:.3} }}", lua_quote(&t.value), t.max))
                    .collect();
                format!(
                    "{{ t = 'ring', cx = {:.3}, cy = {:.3}, th = {:.3}, a0 = {:.3}, a1 = {:.3}, round = {}, tracks = {{ {} }}, text = {}, ts = {:.3}, ty = {:.3}, label = {}, ls = {:.3}, ly = {:.3} }}",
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
            Drawn::Dial(g) => format!(
                "{{ t = 'dial', cx = {:.3}, cy = {:.3}, r = {:.3}, face = {}, hands = {}, sec = {}, date = {}, fill = {}, label = {}, ls = {:.3} }}",
                g.cx,
                g.cy,
                g.r,
                lua_quote(&g.face),
                lua_quote(&g.hands),
                g.seconds,
                g.date,
                g.fill,
                lua_quote(&g.label),
                g.label_size,
            ),
            Drawn::Calendar(g) => {
                let gauges: Vec<String> = g
                    .gauges
                    .iter()
                    .map(|t| {
                        format!(
                            "{{ value = {}, max = {}, label = {}, text = {} }}",
                            lua_quote(&t.value),
                            t.max,
                            lua_quote(&t.label),
                            lua_quote(&t.text)
                        )
                    })
                    .collect();
                format!(
                    "{{ t = 'calendar', cx = {:.3}, cy = {:.3}, r = {:.3}, sec = {}, hrs = {}, h12 = {}, gauges = {{ {} }} }}",
                    g.cx,
                    g.cy,
                    g.r,
                    g.seconds,
                    g.hours,
                    g.twelve,
                    gauges.join(", "),
                )
            }
            Drawn::Weather(g) => {
                let names: Vec<String> = blocks::weather_kinds()
                    .into_iter()
                    .map(|(k, t)| format!("{k} = {}", lua_quote(&t)))
                    .collect();
                format!(
                    "{{ t = 'weather', y = {:.3}, s = {:.3}, ph = {:.3}, icon = {:.3}, di = {:.3}, place = {}, imp = {}, days = {}, sp = {}, names = {{ {} }} }}",
                    g.y,
                    g.s,
                    g.place_h,
                    g.icon,
                    g.day_icon,
                    lua_quote(&g.weather.place),
                    g.weather.imperial,
                    g.weather.days,
                    g.weather.show_place,
                    names.join(", "),
                )
            }
        };
        let _ = writeln!(out, "        {line},");
    }
    out.push_str("      } },\n");
}

/// Lua script that draws the layout.
pub fn render_lua(layout: &Layout, catalog: &[Block]) -> String {
    let mut out = String::from("-- Generated by conky-studio (theme editor): do not edit by hand.\n");
    out.push_str(&glass::marker(layout));
    out.push_str("L = {\n");
    if let Some(prev) = &layout.previous_hook {
        let _ = writeln!(out, "  previous = {},", lua_quote(prev));
    }
    if let Some(under) = &layout.under_hook {
        let _ = writeln!(out, "  under = {},", lua_quote(under));
    }
    out.push_str("  panels = {\n");
    let mut graph_id = 0;
    for panel in layout.panels.iter().filter(|p| !p.hidden) {
        let _ = writeln!(
            out,
            "    {{ x = {}, y = {}, w = {}, h = {}, bg = {}, bg2 = {}, sh = {}, bc = {}, bw = {:.3}, r = {:.3}, fx = '{}', fs = {:.2}{}, blocks = {{",
            panel.x,
            panel.y,
            panel.width,
            panel.height,
            lua_colour(&panel.background),
            if panel.background2.is_empty() {
                "nil".to_owned()
            } else {
                lua_colour(&panel.background2)
            },
            panel.shadow,
            lua_colour(&panel.border),
            panel.border_width.max(0.0),
            panel.radius.max(0.0),
            panel.effect.id(),
            panel.effect_strength.clamp(0.0, 1.0),
            if panel.effect == Effect::Frosted {
                let f = panel.frost();
                format!(", bl = '{}', sa = '{}'", f.blur, f.saturation)
            } else {
                String::new()
            },
        );
        for p in panel.elements.iter().filter(|e| !e.hidden) {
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
    editor::write_file(&toml_path(config), &toml)?;
    editor::write_file(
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
    // The theme's "pre" drawing: called by the layout, between the backgrounds
    // and the elements (otherwise the block backgrounds would hide it).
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

    #[test]
    fn analog_clock_is_square_and_drawn_by_the_script() {
        let catalog = blocks::catalog();
        let block = catalog.iter().find(|b| b.id == "dial").unwrap();
        let mut e = Placed::new(block, 0, 0);
        e.width = 180;
        e.set_value("label", OptValue::Text("Paris \"night\"".into()));
        let (items, height) = geometry(&e, block);
        assert_eq!(height, 180.0, "as tall as it is wide");
        let Drawn::Dial(g) = &items[0] else { panic!() };
        assert_eq!((g.cx, g.cy, g.r), (90.0, 90.0, 90.0));
        assert_eq!(
            (g.face.as_str(), g.hands.as_str(), g.seconds),
            ("classic", "sword", true)
        );

        let mut panel = Panel::new(String::new(), 0, 0);
        panel.elements.push(e);
        let mut l = Layout::default();
        l.panels.push(panel);
        let lua = render_lua(&l, &catalog);
        assert!(lua.contains("t = 'dial'"));
        assert!(lua.contains(r#"label = "Paris \"night\"""#), "label quoted");
        assert!(lua.contains("dial = draw_dial"), "the renderer knows the element");
    }

    #[test]
    fn calendar_dial_is_square_with_its_gauges() {
        let catalog = blocks::catalog();
        let block = catalog.iter().find(|b| b.id == "calendar").unwrap();
        let mut e = Placed::new(block, 0, 0);
        e.width = 300;
        e.set_value("gauge1", OptValue::Choice("mem".into()));
        e.set_value("gauge2", OptValue::Choice("cpu".into()));
        e.set_value("gauge3", OptValue::Choice(String::new()));
        let (items, height) = geometry(&e, block);
        assert_eq!(height, 300.0, "as tall as it is wide");
        let Drawn::Calendar(g) = &items[0] else { panic!() };
        assert_eq!((g.cx, g.cy, g.r), (150.0, 150.0, 150.0));
        let labels: Vec<&str> = g.gauges.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(labels, ["RAM", "CPU"], "an empty gauge is left out");

        let mut panel = Panel::new(String::new(), 0, 0);
        panel.elements.push(e);
        let mut l = Layout::default();
        l.panels.push(panel);
        let lua = render_lua(&l, &catalog);
        assert!(lua.contains("t = 'calendar'"));
        assert!(lua.contains(r#"value = "${memperc}""#));
        assert!(
            lua.contains("calendar = draw_calendar"),
            "the renderer knows the element"
        );
    }

    #[test]
    fn weather_card_grows_with_its_forecast() {
        let catalog = blocks::catalog();
        let block = catalog.iter().find(|b| b.id == "weather").unwrap();
        let mut e = Placed::new(block, 0, 0);
        e.width = 300;
        e.set_value("place", OptValue::Text("Saint-Étienne 'x'".into()));
        e.set_value("days", OptValue::Number(0));
        let (_, alone) = geometry(&e, block);
        e.set_value("days", OptValue::Number(4));
        let (items, with_days) = geometry(&e, block);
        assert!(with_days > alone, "the forecast adds a row");
        let Drawn::Weather(g) = &items[0] else { panic!() };
        assert_eq!(g.weather.days, 4);

        let mut panel = Panel::new(String::new(), 0, 0);
        panel.elements.push(e);
        let mut l = Layout::default();
        l.panels.push(panel);
        let lua = render_lua(&l, &catalog);
        assert!(lua.contains("t = 'weather'"));
        assert!(lua.contains(r#"place = "Saint-Étienne 'x'""#), "place quoted as is");
        assert!(lua.contains("weather = draw_weather"), "the renderer knows the element");
    }

    #[test]
    fn weather_codes_have_a_drawn_kind() {
        let kinds: Vec<&str> = blocks::weather_kinds().iter().map(|(k, _)| *k).collect();
        for code in 0..=99 {
            assert!(kinds.contains(&blocks::weather_kind(code)));
        }
        assert_eq!(blocks::weather_kind(61), "rain");
        assert_eq!(blocks::weather_kind(95), "storm");
    }

    #[test]
    fn a_growing_element_makes_its_block_grow() {
        let catalog = blocks::catalog();
        let dial = catalog.iter().find(|b| b.id == "dial").unwrap();
        let mut l = Layout::default();
        let mut top = Panel::new("Top".into(), 0, 0);
        top.width = 200;
        top.height = 120;
        let mut e = Placed::new(dial, 10, 10);
        e.width = 100;
        top.elements.push(e);
        let mut below = Panel::new("Below".into(), 0, 130);
        below.width = 200;
        let beside = Panel::new("Beside".into(), 400, 130);
        l.panels = vec![top, below, beside];
        let frame = l.height;

        assert!(!l.fit_block_to_element(0, 0, &catalog), "it already fits");
        l.panels[0].elements[0].width = 250; // a dial is as tall as it is wide
        assert!(l.fit_block_to_element(0, 0, &catalog));
        let p = &l.panels[0];
        assert_eq!((p.width, p.height), (270, 270), "element + margin");
        assert_eq!(l.panels[1].y, 130 + 150, "the block below moves down");
        assert_eq!(l.panels[2].y, 130, "the block on the side stays");
        assert!(l.height >= l.panels[1].y as u32 + l.panels[1].height && l.height > frame);
        assert!(l.width >= 270);
    }

    #[test]
    fn scaling_keeps_proportions() {
        let catalog = blocks::catalog();
        let block = |id: &str| catalog.iter().find(|b| b.id == id).unwrap();
        let cpu = Placed::new(block("cpu"), 7, 9);
        let big = cpu.scaled(block("cpu"), 2.0);
        assert_eq!((big.x, big.y), (7, 9), "position unchanged");
        assert_eq!(big.width, cpu.width * 2);
        assert_eq!(big.size, cpu.size * 2.0);
        let ratio = element_height(&big, &catalog) / element_height(&cpu, &catalog);
        assert!((ratio - 2.0).abs() < 0.05, "height follows: {ratio}");

        // Pixel options follow, defaults included; other numbers do not.
        let mut ring = Placed::new(block("ring"), 0, 0);
        ring.set_value("rotation", OptValue::Number(30));
        let half = ring.scaled(block("ring"), 0.5);
        assert_eq!(half.values.get("thickness"), Some(&OptValue::Number(5)));
        assert_eq!(half.values.get("rotation"), Some(&OptValue::Number(30)));

        let mut image = Placed::new(block("image"), 0, 0);
        image.style.bar_height = 8.0;
        let image = image.scaled(block("image"), 1.5);
        assert_eq!(image.values.get("height"), Some(&OptValue::Number(150)));
        assert_eq!(image.style.bar_height, 12.0);
        assert_eq!(image.style.graph_height, 0.0, "automatic height stays automatic");

        // A whole block: positions inside it follow too.
        let mut panel = sample().panels[0].clone();
        panel.elements[0].x = 10;
        panel.elements[0].y = 20;
        let double = panel.scaled(&catalog, 2.0);
        assert_eq!((double.x, double.y), (panel.x, panel.y), "the block stays in place");
        assert_eq!((double.width, double.height), (panel.width * 2, panel.height * 2));
        assert_eq!((double.elements[0].x, double.elements[0].y), (20, 40));
        assert_eq!(double.elements[0].width, panel.elements[0].width * 2);

        // Limits: never narrower than the minimum, text size clamped.
        let tiny = cpu.scaled(block("cpu"), 0.01);
        assert_eq!(tiny.width, MIN_ELEMENT_WIDTH as u32);
        assert_eq!(tiny.size, MIN_TEXT_SIZE);
    }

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
        // Line, bar, swap line, swap bar.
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
        // Absolute coordinates: block (100, 50) + element (10, 20).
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
        // Already wired: nothing changes.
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
        let mut l = sample(); // block at (100, 50), 280 × 160
        l.width = 400;
        assert!(l.constrain(&catalog).is_empty());
        l.width = 200;
        l.height = 100;
        let report = l.constrain(&catalog);
        let p = &l.panels[0];
        assert_eq!((p.x, p.y, p.width, p.height), (0, 0, 200, 100));
        assert_eq!(report.panels, 1);
        // 260 px elements brought back to 200; the memory (≈ 70 px) went too low.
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

    #[test]
    fn layers_are_reordered() {
        let catalog = blocks::catalog();
        let mut l = Layout::default();
        for (i, name) in ["a", "b", "c"].iter().enumerate() {
            l.panels.push(Panel::new((*name).into(), 0, 200 * i as i32));
        }
        let names = |l: &Layout| l.panels.iter().map(|p| p.name.clone()).collect::<String>();
        assert_eq!(l.move_panel(0, 3), 2);
        assert_eq!(names(&l), "bca");
        assert_eq!(l.move_panel(2, 0), 0);
        assert_eq!(names(&l), "abc");
        assert_eq!(l.move_panel(1, 1), 1, "dropped on itself");
        assert_eq!(l.move_panel(1, 2), 1, "dropped just above itself");
        assert_eq!(names(&l), "abc");

        // Into another block: same place on screen, kept inside the block.
        let text = catalog.iter().find(|b| b.id == "clock").unwrap();
        let mut e = Placed::new(text, 10, 20);
        e.width = 100;
        l.panels[0].elements.push(e);
        l.panels[1].y = 10;
        assert_eq!(l.move_element((0, 0), (1, 0), &catalog), (1, 0));
        assert!(l.panels[0].elements.is_empty());
        assert_eq!((l.panels[1].elements[0].x, l.panels[1].elements[0].y), (10, 10));
        assert_eq!(l.move_element((1, 0), (9, 0), &catalog), (1, 0), "unknown block");
        assert_eq!(l.move_element((1, 5), (0, 0), &catalog), (1, 5), "unknown element");
    }

    #[test]
    fn hidden_layers_are_not_drawn() {
        let catalog = blocks::catalog();
        let mut l = sample();
        let drawn = |l: &Layout| {
            render_lua(l, &catalog)
                .split("require 'cairo'")
                .next()
                .unwrap()
                .to_owned()
        };
        let count = |s: &str| s.matches("items = {").count();
        let all = count(&drawn(&l));
        l.panels[0].elements[0].hidden = true;
        assert_eq!(count(&drawn(&l)), all - 1);
        l.panels[0].hidden = true;
        assert_eq!(count(&drawn(&l)), 0);
        // Kept in the file, and absent from it when not used.
        let text = toml::to_string_pretty(&l).unwrap();
        assert_eq!(toml::from_str::<Layout>(&text).unwrap(), l);
        assert!(!toml::to_string_pretty(&sample()).unwrap().contains("hidden"));
    }
}
