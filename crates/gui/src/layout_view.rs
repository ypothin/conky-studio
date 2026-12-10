//! Onglet « Disposition » de l'éditeur : le cadre du widget avec ses blocs
//! (cadres avec fond et bordure) et leurs éléments, que l'on glisse à la
//! souris, et les propriétés de la sélection.
//!
//! L'aperçu reprend la géométrie de `core::layout` (la même que le script
//! dessiné par conky), avec des valeurs d'exemple.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use conky_studio_core::blocks::{self, Block, OptKind, OptValue};
use conky_studio_core::layout::{self, Drawn, Layout, Panel, Placed};
use conky_studio_core::{tr, trn};
use conky_studio_core::style::{self, BarStyle, Effect, GraphStyle, RingStyle};
use gtk::cairo::{self, Context, FontSlant, FontWeight, LineCap};
use gtk::{gdk, glib, pango};

/// Pas de la grille d'aimantation, en pixels.
const SNAP: f64 = 5.0;
/// Marge autour du cadre dans l'aperçu.
const PAD: f64 = 24.0;

/// Sélection : un bloc, ou un élément d'un bloc.
#[derive(Clone, Copy, PartialEq)]
enum Sel {
    Panel(usize),
    Element(usize, usize),
}

impl Sel {
    fn panel(self) -> usize {
        match self {
            Sel::Panel(p) | Sel::Element(p, _) => p,
        }
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Move { x: i32, y: i32 },
    ResizePanel { width: u32, height: u32 },
    ResizeElement { width: u32 },
}

pub struct LayoutView {
    pub widget: gtk::Paned,
    pub layout: Rc<RefCell<Layout>>,
    catalog: Rc<Vec<Block>>,
    area: gtk::DrawingArea,
    page: adw::PreferencesPage,
    groups: RefCell<Vec<adw::PreferencesGroup>>,
    selected: Cell<Option<Sel>>,
    /// Origine et échelle du cadre dans la zone de dessin.
    view: Cell<(f64, f64, f64)>,
    drag: Cell<Option<Drag>>,
    changed: Box<dyn Fn()>,
    /// Zone utilisable de l'écran du widget et marges de conky : (largeur, hauteur, marge).
    screen: Box<dyn Fn() -> Option<(u32, u32, u32)>>,
    /// Place le widget dans le coin haut-gauche de cette zone.
    place_top_left: Box<dyn Fn()>,
    /// Avertissement à afficher (blocs redimensionnés…).
    warn: Box<dyn Fn(&str)>,
    rebuild_pending: Rc<RefCell<Option<glib::SourceId>>>,
    /// Conversion du texte du thème en éléments (proposée tant qu'il n'y a
    /// pas de disposition).
    convert: RefCell<Option<Rc<dyn Fn()>>>,
    /// Annuler / rétablir (Ctrl+Z, Ctrl+Maj+Z), placés par l'éditeur dans sa barre.
    pub undo_button: gtk::Button,
    pub redo_button: gtk::Button,
    history: RefCell<History>,
    history_pending: Rc<RefCell<Option<glib::SourceId>>>,
    /// Lien vers soi, pour les rappels différés.
    me: RefCell<std::rc::Weak<LayoutView>>,
}

/// Historique de la disposition : états précédents et annulés, et le
/// dernier état enregistré (celui affiché quand rien n'est en cours).
struct History {
    undo: Vec<Layout>,
    redo: Vec<Layout>,
    last: Layout,
}

/// Modifications regroupées en une étape d'historique (un glisser, une saisie).
const HISTORY_DELAY: std::time::Duration = std::time::Duration::from_millis(400);
const HISTORY_MAX: usize = 100;

/// Ligne avec un curseur d'opacité de 0 à 100 % (`set` reçoit 0 à 1).
fn opacity_row(title: String, alpha: f64, set: impl Fn(f64) + 'static) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale.set_value((alpha * 100.0).round());
    scale.set_draw_value(true);
    scale.set_value_pos(gtk::PositionType::Left);
    scale.set_format_value_func(|_, v| format!("{v:.0} %"));
    scale.set_width_request(170);
    scale.set_valign(gtk::Align::Center);
    scale.connect_value_changed(move |s| set(s.value() / 100.0));
    row.add_suffix(&scale);
    row
}

/// Ligne avec des boutons de fraction (1/4 … full), comme `w-1/2` de Tailwind.
fn fractions_row(title: String, subtitle: Option<String>, pick: impl Fn(f64) + 'static) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    if let Some(sub) = subtitle {
        row.set_subtitle(&sub);
    }
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .valign(gtk::Align::Center)
        .css_classes(["linked"])
        .build();
    let pick = Rc::new(pick);
    for (label, fraction) in layout::FRACTIONS {
        let label = if *label == "full" { tr!("full") } else { (*label).to_owned() };
        let button = gtk::Button::builder().label(label).css_classes(["caption"]).build();
        let pick = pick.clone();
        let f = *fraction;
        button.connect_clicked(move |_| pick(f));
        buttons.append(&button);
    }
    row.add_suffix(&buttons);
    row
}

fn snap(v: f64) -> f64 {
    (v / SNAP).round() * SNAP
}

fn rgba_hex(c: &gdk::RGBA) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        byte(c.red()),
        byte(c.green()),
        byte(c.blue()),
        byte(c.alpha())
    )
}

fn hex_rgba(s: &str) -> gdk::RGBA {
    let [r, g, b, a] = layout::parse_rgba(s);
    gdk::RGBA::new(r as f32, g as f32, b as f32, a as f32)
}

/// Rectangle aux coins arrondis (même tracé que le script Lua).
fn rounded(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        cr.rectangle(x, y, w, h);
        return;
    }
    use std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * PI / 2.0);
    cr.close_path();
}

const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];

/// Reflet brillant : dégradé blanc sur la moitié haute d'une forme.
fn gloss(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64, strength: f64) {
    let _ = cr.save();
    rounded(cr, x, y, w, h, r);
    cr.clip();
    cr.rectangle(x, y, w, h / 2.0);
    let _ = cr.set_source(linear(0.0, y, 0.0, y + h / 2.0, &[(0.0, WHITE, 0.55 * strength), (1.0, WHITE, 0.08 * strength)]));
    let _ = cr.fill();
    let _ = cr.restore();
}

fn draw_panel(cr: &Context, p: &Panel) {
    let (x, y, w, h) = (f64::from(p.x), f64::from(p.y), f64::from(p.width), f64::from(p.height));
    if layout::parse_rgba(&p.background)[3] > 0.0 {
        rounded(cr, x, y, w, h, p.radius);
        source(cr, &p.background, 1.0);
        let _ = cr.fill();
    }
    let s = p.effect_strength.clamp(0.0, 1.0);
    match p.effect {
        Effect::None => {}
        Effect::Gloss => {
            gloss(cr, x, y, w, h, p.radius, s);
            set(cr, WHITE, 0.6 * s);
            cr.set_line_width(1.0);
            cr.move_to(x + p.radius, y + 1.5);
            cr.line_to(x + w - p.radius, y + 1.5);
            let _ = cr.stroke();
        }
        Effect::Glass => {
            let _ = cr.save();
            rounded(cr, x, y, w, h, p.radius);
            cr.clip();
            cr.rectangle(x, y, w, h);
            let _ = cr.set_source(linear(
                x,
                y,
                x + w * 0.7,
                y + h * 0.7,
                &[(0.0, WHITE, 0.22 * s), (0.45, WHITE, 0.05 * s), (1.0, WHITE, 0.0)],
            ));
            let _ = cr.fill();
            let _ = cr.restore();
            rounded(cr, x + 0.5, y + 0.5, w - 1.0, h - 1.0, p.radius);
            let _ = cr.set_source(linear(
                0.0,
                y,
                0.0,
                y + h,
                &[(0.0, WHITE, 0.7 * s), (0.35, WHITE, 0.15 * s), (1.0, WHITE, 0.05 * s)],
            ));
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }
    }
    let bw = p.border_width;
    if bw > 0.0 && layout::parse_rgba(&p.border)[3] > 0.0 {
        rounded(cr, x + bw / 2.0, y + bw / 2.0, w - bw, h - bw, p.radius);
        source(cr, &p.border, 1.0);
        cr.set_line_width(bw);
        let _ = cr.stroke();
    }
}

fn source(cr: &Context, colour: &str, alpha: f64) {
    let [r, g, b, a] = layout::parse_rgba(colour);
    cr.set_source_rgba(r, g, b, a * alpha);
}

fn font(cr: &Context, family: &str, size: f64, bold: bool) {
    let weight = if bold { FontWeight::Bold } else { FontWeight::Normal };
    cr.select_font_face(family, FontSlant::Normal, weight);
    cr.set_font_size(size);
}

fn advance(cr: &Context, s: &str) -> f64 {
    cr.text_extents(s).map_or(0.0, |e| e.x_advance())
}

// ——— Styles (mêmes règles que le script Lua) ———

type Rgba = [f64; 4];

/// Applique le choix n° `usize` d'une liste à un élément.
type SetIndex = Box<dyn Fn(&mut Placed, usize)>;

fn mix(a: Rgba, b: Rgba, t: f64) -> Rgba {
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn set(cr: &Context, c: Rgba, alpha: f64) {
    cr.set_source_rgba(c[0], c[1], c[2], c[3] * alpha);
}

/// Couleur selon le niveau, si l'élément le demande.
fn level(p: &Placed, pct: f64, default: Rgba) -> Rgba {
    let st = &p.style;
    if st.levels {
        if pct >= st.crit_at {
            return layout::parse_rgba(&st.crit);
        }
        if pct >= st.warn_at {
            return layout::parse_rgba(&st.warn);
        }
    }
    default
}

fn linear(x0: f64, y0: f64, x1: f64, y1: f64, stops: &[(f64, Rgba, f64)]) -> cairo::LinearGradient {
    let g = cairo::LinearGradient::new(x0, y0, x1, y1);
    for (at, c, alpha) in stops {
        g.add_color_stop_rgba(*at, c[0], c[1], c[2], c[3] * alpha);
    }
    g
}

fn halo(cr: &Context, c: Rgba, shape: impl Fn(f64)) {
    for g in [3.0, 2.0, 1.0] {
        shape(g * 1.5);
        set(cr, c, 0.07);
        let _ = cr.fill();
    }
}

fn draw_bar(cr: &Context, p: &Placed, x: f64, y: f64, w: f64, h: f64, frac: f64) {
    let (ac, ac2) = (layout::parse_rgba(&p.accent), layout::parse_rgba(&p.style.accent2));
    let pct = frac * 100.0;
    let c = level(p, pct, ac);
    if p.style.bar == BarStyle::Segments {
        let n = p.style.segments.clamp(2, 100);
        let gap = 2.0;
        let sw = (w - gap * f64::from(n - 1)) / f64::from(n);
        let lit = (f64::from(n) * frac).round() as u32;
        let r = 2.0_f64.min(h / 2.0);
        for i in 0..n {
            let sx = x + f64::from(i) * (sw + gap);
            if i < lit {
                let cc = if p.style.levels {
                    level(p, 100.0 * f64::from(i + 1) / f64::from(n), ac)
                } else {
                    mix(ac, ac2, f64::from(i) / f64::from(n - 1))
                };
                if p.style.glow {
                    halo(cr, cc, |g| rounded(cr, sx - g, y - g, sw + 2.0 * g, h + 2.0 * g, r + g));
                }
                set(cr, cc, 1.0);
            } else {
                set(cr, ac, 0.15);
            }
            rounded(cr, sx, y, sw, h, r);
            let _ = cr.fill();
            if p.style.gloss && i < lit {
                gloss(cr, sx, y, sw, h, r, 1.0);
            }
        }
        return;
    }
    let r = if p.style.bar == BarStyle::Flat { 0.0 } else { h / 2.0 };
    rounded(cr, x, y, w, h, r);
    set(cr, ac, 0.18);
    let _ = cr.fill();
    let mut fw = w * frac;
    if r > 0.0 {
        fw = fw.max(h);
    }
    if p.style.glow {
        halo(cr, c, |g| rounded(cr, x - g, y - g, fw + 2.0 * g, h + 2.0 * g, r + g));
    }
    rounded(cr, x, y, fw, h, r);
    if p.style.bar == BarStyle::Gradient && !p.style.levels {
        let _ = cr.set_source(linear(x, 0.0, x + w, 0.0, &[(0.0, ac, 1.0), (1.0, ac2, 1.0)]));
    } else {
        set(cr, c, 1.0);
    }
    let _ = cr.fill();
    if p.style.gloss {
        gloss(cr, x, y, fw, h, r, 1.0);
    }
}

fn draw_graph(cr: &Context, p: &Placed, x: f64, y: f64, w: f64, h: f64) {
    let (ac, ac2) = (layout::parse_rgba(&p.accent), layout::parse_rgba(&p.style.accent2));
    set(cr, ac, 0.1);
    rounded(cr, x, y, w, h, if p.style.graph == GraphStyle::Columns { 0.0 } else { 3.0 });
    let _ = cr.fill();
    // Historique d'exemple.
    let n = ((w / 3.0).max(2.0)) as usize;
    let step = w / (n - 1) as f64;
    let pts: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let t = i as f64 / (n - 1) as f64;
            let v = (0.4 + 0.25 * (t * 9.0).sin() + 0.15 * (t * 23.0).cos()).clamp(0.02, 1.0);
            (x + i as f64 * step, y + h - h * v)
        })
        .collect();
    let last = 100.0 * (y + h - pts[n - 1].1) / h;
    let c = level(p, last, ac);
    if p.style.graph == GraphStyle::Columns {
        let cw = (step - 1.0).max(1.0);
        for (px, py) in &pts {
            let ph = y + h - py;
            let cc = if p.style.levels { level(p, 100.0 * ph / h, ac) } else { mix(ac, ac2, ph / h) };
            set(cr, cc, 1.0);
            cr.rectangle(px - cw / 2.0, *py, cw, ph);
            let _ = cr.fill();
        }
        return;
    }
    let smooth = p.style.graph == GraphStyle::Smooth;
    let path = |close: bool| {
        cr.move_to(pts[0].0, pts[0].1);
        for pair in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            if smooth {
                let mx = (x0 + x1) / 2.0;
                cr.curve_to(mx, y0, mx, y1, x1, y1);
            } else {
                cr.line_to(x1, y1);
            }
        }
        if close {
            cr.line_to(pts[n - 1].0, y + h);
            cr.line_to(pts[0].0, y + h);
            cr.close_path();
        }
    };
    if p.style.graph != GraphStyle::Line {
        path(true);
        let top = if smooth { ac2 } else { c };
        let _ = cr.set_source(linear(0.0, y, 0.0, y + h, &[(0.0, top, 0.55), (1.0, c, 0.04)]));
        let _ = cr.fill();
    }
    if p.style.glow {
        path(false);
        set(cr, c, 0.18);
        cr.set_line_width(6.0);
        let _ = cr.stroke();
    }
    path(false);
    set(cr, c, 1.0);
    cr.set_line_width(1.6);
    let _ = cr.stroke();
}

fn arc(cr: &Context, cx: f64, cy: f64, r: f64, from: f64, to: f64) {
    cr.new_sub_path();
    cr.arc(cx, cy, r, from, to);
    let _ = cr.stroke();
}

fn draw_ring(cr: &Context, p: &Placed, cx: f64, cy: f64, g: &layout::RingGeometry) {
    use std::f64::consts::PI;
    let (ac, ac2, lc) = (
        layout::parse_rgba(&p.accent),
        layout::parse_rgba(&p.style.accent2),
        layout::parse_rgba(&p.label_colour),
    );
    let (a0, a1) = ((g.start - 90.0).to_radians(), (g.end - 90.0).to_radians());
    let span = a1 - a0;
    let cap = if g.round { LineCap::Round } else { LineCap::Butt };
    for (i, (track, r)) in g.tracks.iter().zip(&g.radii).enumerate() {
        let base = if i == 0 { ac } else { lc };
        let second = if i == 0 { ac2 } else { mix(lc, ac2, 0.5) };
        let frac = track.sample;
        let c = level(p, 100.0 * frac, base);
        cr.set_line_width(g.thickness);
        if p.style.ring == RingStyle::Segments {
            let n = p.style.segments.clamp(2, 100);
            let full = span.abs() >= 2.0 * PI - 0.01;
            let gap = 4.0_f64.to_radians();
            let seg = (span - gap * f64::from(if full { n } else { n - 1 })) / f64::from(n);
            let lit = (f64::from(n) * frac).round() as u32;
            cr.set_line_cap(LineCap::Butt);
            for k in 0..n {
                let s0 = a0 + f64::from(k) * (seg + gap);
                if k < lit {
                    let cc = if p.style.levels {
                        level(p, 100.0 * f64::from(k + 1) / f64::from(n), base)
                    } else {
                        mix(base, second, f64::from(k) / f64::from((n - 1).max(1)))
                    };
                    if p.style.glow {
                        set(cr, cc, 0.12);
                        cr.set_line_width(g.thickness + 6.0);
                        arc(cr, cx, cy, *r, s0, s0 + seg);
                        cr.set_line_width(g.thickness);
                    }
                    set(cr, cc, 1.0);
                } else {
                    set(cr, base, 0.15);
                }
                arc(cr, cx, cy, *r, s0, s0 + seg);
            }
            continue;
        }
        cr.set_line_cap(cap);
        set(cr, base, 0.18);
        arc(cr, cx, cy, *r, a0, a1);
        let a = a0 + span * frac;
        if p.style.glow {
            cr.set_line_width(g.thickness + 7.0);
            set(cr, c, 0.1);
            arc(cr, cx, cy, *r, a0, a);
            cr.set_line_width(g.thickness);
        }
        if p.style.ring == RingStyle::Gradient && !p.style.levels {
            let pieces = ((a - a0).abs() / 2.0_f64.to_radians()).ceil().max(2.0) as u32;
            cr.set_line_cap(LineCap::Butt);
            for k in 0..pieces {
                let (f0, f1) = (f64::from(k) / f64::from(pieces), f64::from(k + 1) / f64::from(pieces));
                set(cr, mix(base, second, frac * (f0 + f1) / 2.0), 1.0);
                arc(cr, cx, cy, *r, a0 + (a - a0) * f0, a0 + (a - a0) * f1 + 0.004);
            }
            if g.round {
                for (angle, colour) in [(a0, base), (a, mix(base, second, frac))] {
                    set(cr, colour, 1.0);
                    cr.arc(cx + r * angle.cos(), cy + r * angle.sin(), g.thickness / 2.0, 0.0, 2.0 * PI);
                    let _ = cr.fill();
                }
            }
        } else {
            set(cr, c, 1.0);
            arc(cr, cx, cy, *r, a0, a);
        }
        if p.style.gloss {
            cr.set_line_width((g.thickness * 0.3).max(1.0));
            set(cr, WHITE, 0.35);
            arc(cr, cx, cy, r + g.thickness * 0.2, a0, a);
            cr.set_line_width(g.thickness);
        }
    }
    cr.set_line_cap(LineCap::Butt);
}

thread_local! {
    /// Images de l'aperçu, chargées une fois (`None` : illisible).
    static IMAGES: RefCell<std::collections::HashMap<String, Option<gtk::gdk_pixbuf::Pixbuf>>> = RefCell::default();
}

/// Image d'un élément, étirée à sa taille ; un cadre pointillé si elle est illisible.
fn draw_image(cr: &Context, path: &str, x: f64, y: f64, w: f64, h: f64) {
    let pixbuf = IMAGES.with(|cache| {
        cache
            .borrow_mut()
            .entry(path.to_owned())
            .or_insert_with(|| {
                let full = match path.strip_prefix("~/") {
                    Some(rest) => glib::home_dir().join(rest),
                    None => std::path::PathBuf::from(path),
                };
                // Le widget ne dessine que du PNG : l'aperçu non plus (signature vérifiée).
                let mut magic = [0u8; 8];
                let png = std::fs::File::open(&full)
                    .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic))
                    .is_ok()
                    && magic == *b"\x89PNG\r\n\x1a\n";
                if !png {
                    return None;
                }
                gtk::gdk_pixbuf::Pixbuf::from_file(full).ok()
            })
            .clone()
    });
    match pixbuf {
        Some(pb) if pb.width() > 0 && pb.height() > 0 => {
            let _ = cr.save();
            cr.translate(x, y);
            cr.scale(w / f64::from(pb.width()), h / f64::from(pb.height()));
            cr.set_source_pixbuf(&pb, 0.0, 0.0);
            let _ = cr.paint();
            let _ = cr.restore();
        }
        _ => {
            let _ = cr.save();
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.4);
            cr.set_dash(&[4.0, 3.0], 0.0);
            cr.set_line_width(1.0);
            cr.rectangle(x + 0.5, y + 0.5, w - 1.0, h - 1.0);
            let _ = cr.stroke();
            let _ = cr.restore();
        }
    }
}

/// Dessine un bloc avec des valeurs d'exemple (mêmes règles que le script Lua).
fn draw_block(cr: &Context, p: &Placed, items: &[Drawn]) {
    let (x, y, w) = (f64::from(p.x), f64::from(p.y), f64::from(p.width));
    for d in items {
        match d {
            Drawn::Text {
                y: by,
                size,
                bold,
                label,
                value,
                sample,
                label_sample,
                rule,
                anchor,
            } => {
                let base = y + by;
                font(cr, &p.font, *size, *bold);
                let label = if label.contains("${") { label_sample } else { label };
                let mut label_w = 0.0;
                if !label.is_empty() {
                    source(cr, &p.label_colour, 1.0);
                    cr.move_to(x, base);
                    let _ = cr.show_text(label);
                    label_w = advance(cr, label);
                }
                if *rule {
                    let rx = x + label_w + if label_w > 0.0 { size * 0.5 } else { 0.0 };
                    if rx < x + w {
                        source(cr, &p.accent, 1.0);
                        cr.set_line_width(1.5);
                        cr.move_to(rx, base - size * 0.3);
                        cr.line_to(x + w, base - size * 0.3);
                        let _ = cr.stroke();
                    }
                }
                if !value.is_empty() {
                    font(cr, &p.font, *size, label.is_empty() && *bold);
                    let vx = if label.is_empty() {
                        x + (w - advance(cr, sample)) * anchor
                    } else if p.align_right {
                        x + w - advance(cr, sample)
                    } else {
                        x + label_w + size * 0.4
                    };
                    source(cr, &p.colour, 1.0);
                    cr.move_to(vx, base);
                    let _ = cr.show_text(sample);
                }
            }
            Drawn::Bar { y: by, h, .. } => draw_bar(cr, p, x, y + by, w, *h, 0.6),
            Drawn::Image { y: by, h, path } => draw_image(cr, path, x, y + by, w, *h),
            Drawn::Graph { y: by, h, .. } => draw_graph(cr, p, x, y + by, w, *h),
            Drawn::Ring(g) => {
                draw_ring(cr, p, x + g.cx, y + g.cy, g);
                let (cx, cy) = (x + g.cx, y + g.cy);
                if !g.text_sample.is_empty() {
                    font(cr, &p.font, g.text_size, true);
                    source(cr, &p.colour, 1.0);
                    cr.move_to(cx - advance(cr, &g.text_sample) / 2.0, cy + g.text_y);
                    let _ = cr.show_text(&g.text_sample);
                }
                if !g.label.is_empty() {
                    font(cr, &p.font, g.label_size, false);
                    source(cr, &p.label_colour, 1.0);
                    cr.move_to(cx - advance(cr, &g.label) / 2.0, cy + g.label_y);
                    let _ = cr.show_text(&g.label);
                }
            }
            Drawn::Rule { y: by, thickness, dotted } => {
                source(cr, &p.accent, 1.0);
                let mid = y + by - thickness / 2.0;
                if *dotted {
                    let mut px = x;
                    while px < x + w {
                        cr.rectangle(px, mid, 2.0_f64.min(x + w - px), *thickness);
                        px += 5.0;
                    }
                } else {
                    cr.rectangle(x, mid, w, *thickness);
                }
                let _ = cr.fill();
            }
        }
    }
}

impl LayoutView {
    pub fn new(
        layout: Layout,
        catalog: Rc<Vec<Block>>,
        changed: impl Fn() + 'static,
        screen: impl Fn() -> Option<(u32, u32, u32)> + 'static,
        warn: impl Fn(&str) + 'static,
        place_top_left: impl Fn() + 'static,
    ) -> Rc<LayoutView> {
        let area = gtk::DrawingArea::builder()
            .hexpand(true)
            .vexpand(true)
            .focusable(true)
            .build();
        let page = adw::PreferencesPage::builder().width_request(400).build();
        let widget = gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_child(&area)
            .end_child(&page)
            .resize_end_child(false)
            .shrink_end_child(false)
            .build();
        let undo_button = gtk::Button::builder()
            .icon_name("edit-undo-symbolic")
            .tooltip_text(tr!("Undo (Ctrl+Z)"))
            .sensitive(false)
            .build();
        let redo_button = gtk::Button::builder()
            .icon_name("edit-redo-symbolic")
            .tooltip_text(tr!("Redo (Ctrl+Shift+Z)"))
            .sensitive(false)
            .build();
        let view = Rc::new(LayoutView {
            widget,
            history: RefCell::new(History {
                undo: Vec::new(),
                redo: Vec::new(),
                last: layout.clone(),
            }),
            history_pending: Rc::new(RefCell::new(None)),
            me: RefCell::new(std::rc::Weak::new()),
            undo_button: undo_button.clone(),
            redo_button: redo_button.clone(),
            layout: Rc::new(RefCell::new(layout)),
            catalog,
            area: area.clone(),
            page,
            groups: RefCell::new(Vec::new()),
            selected: Cell::new(None),
            view: Cell::new((0.0, 0.0, 1.0)),
            drag: Cell::new(None),
            changed: Box::new(changed),
            screen: Box::new(screen),
            warn: Box::new(warn),
            place_top_left: Box::new(place_top_left),
            rebuild_pending: Rc::new(RefCell::new(None)),
            convert: RefCell::new(None),
        });

        *view.me.borrow_mut() = Rc::downgrade(&view);
        let weak = Rc::downgrade(&view);
        area.set_draw_func(move |_, cr, w, h| {
            if let Some(v) = weak.upgrade() {
                v.draw(cr, f64::from(w), f64::from(h));
            }
        });

        let drag = gtk::GestureDrag::new();
        let weak = Rc::downgrade(&view);
        drag.connect_drag_begin(move |_, x, y| {
            if let Some(v) = weak.upgrade() {
                v.area.grab_focus();
                v.drag_begin(x, y);
            }
        });
        let weak = Rc::downgrade(&view);
        drag.connect_drag_update(move |_, dx, dy| {
            if let Some(v) = weak.upgrade() {
                v.drag_update(dx, dy);
            }
        });
        let weak = Rc::downgrade(&view);
        drag.connect_drag_end(move |_, _, _| {
            if let Some(v) = weak.upgrade()
                && let Some(drag) = v.drag.take()
            {
                if matches!(drag, Drag::ResizePanel { .. }) {
                    v.constrain(false);
                }
                v.rebuild();
            }
        });
        area.add_controller(drag);

        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(&view);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(v) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            v.key(key)
        });
        area.add_controller(keys);

        let weak = Rc::downgrade(&view);
        undo_button.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.undo();
            }
        });
        let weak = Rc::downgrade(&view);
        redo_button.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.redo();
            }
        });
        // Raccourcis actifs partout dans l'onglet (une zone de saisie garde
        // son propre Ctrl+Z).
        let shortcuts = gtk::ShortcutController::new();
        for (trigger, redo) in [("<Control>z", false), ("<Control><Shift>z", true), ("<Control>y", true)] {
            let weak = Rc::downgrade(&view);
            shortcuts.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(trigger),
                Some(gtk::CallbackAction::new(move |_, _| {
                    if let Some(v) = weak.upgrade() {
                        if redo { v.redo() } else { v.undo() }
                    }
                    glib::Propagation::Stop
                })),
            ));
        }
        view.widget.add_controller(shortcuts);

        view.rebuild();
        view
    }

    /// Enregistre l'état courant comme une étape (s'il a changé).
    fn commit(&self) {
        let current = self.layout.borrow().clone();
        let mut h = self.history.borrow_mut();
        if current != h.last {
            let previous = std::mem::replace(&mut h.last, current);
            h.undo.push(previous);
            if h.undo.len() > HISTORY_MAX {
                h.undo.remove(0);
            }
            h.redo.clear();
        }
        drop(h);
        self.update_history_buttons();
    }

    fn update_history_buttons(&self) {
        let h = self.history.borrow();
        let pending = *self.layout.borrow() != h.last;
        self.undo_button.set_sensitive(pending || !h.undo.is_empty());
        self.redo_button.set_sensitive(!pending && !h.redo.is_empty());
    }

    /// Oublie l'historique : l'état courant devient le point de départ.
    pub fn reset_history(&self) {
        let mut h = self.history.borrow_mut();
        h.undo.clear();
        h.redo.clear();
        h.last = self.layout.borrow().clone();
        drop(h);
        self.update_history_buttons();
    }

    pub fn undo(self: &Rc<Self>) {
        self.commit();
        let restored = {
            let mut h = self.history.borrow_mut();
            let Some(previous) = h.undo.pop() else { return };
            let current = std::mem::replace(&mut h.last, previous.clone());
            h.redo.push(current);
            previous
        };
        self.restore(restored);
    }

    pub fn redo(self: &Rc<Self>) {
        self.commit();
        let restored = {
            let mut h = self.history.borrow_mut();
            let Some(next) = h.redo.pop() else { return };
            let current = std::mem::replace(&mut h.last, next.clone());
            h.undo.push(current);
            next
        };
        self.restore(restored);
    }

    /// Affiche un état de l'historique et l'envoie au widget.
    fn restore(self: &Rc<Self>, layout: Layout) {
        *self.layout.borrow_mut() = layout;
        // La sélection peut ne plus exister.
        let valid = {
            let l = self.layout.borrow();
            match self.selected.get() {
                Some(Sel::Panel(pi)) => pi < l.panels.len(),
                Some(Sel::Element(pi, ei)) => l.panels.get(pi).is_some_and(|p| ei < p.elements.len()),
                None => true,
            }
        };
        if !valid {
            self.selected.set(None);
        }
        self.drag.set(None);
        self.area.queue_draw();
        (self.changed)();
        self.rebuild();
        self.update_history_buttons();
    }

    fn block(&self, kind: &str) -> Option<&Block> {
        self.catalog.iter().find(|b| b.id == kind)
    }

    fn height(&self, e: &Placed) -> f64 {
        layout::element_height(e, &self.catalog)
    }

    /// Redessine et prévient l'éditeur.
    fn changed(&self) {
        self.area.queue_draw();
        (self.changed)();
        self.update_history_buttons();
        // Étape d'historique une fois la modification terminée.
        let weak = self.me.borrow().clone();
        crate::window::debounce(&self.history_pending, HISTORY_DELAY, move || {
            if let Some(v) = weak.upgrade() {
                v.commit();
            }
        });
    }

    fn edit_panel(&self, pi: usize, f: impl FnOnce(&mut Panel)) {
        if let Some(p) = self.layout.borrow_mut().panels.get_mut(pi) {
            f(p);
        }
        self.changed();
    }

    fn edit_element(&self, pi: usize, ei: usize, f: impl FnOnce(&mut Placed)) {
        if let Some(e) = self.layout.borrow_mut().panels.get_mut(pi).and_then(|p| p.elements.get_mut(ei)) {
            f(e);
        }
        self.changed();
    }

    /// Après un changement de taille : blocs ramenés dans le cadre, éléments
    /// dans leur bloc, avec un avertissement. Le panneau est reconstruit tout
    /// de suite ou un peu plus tard (pour ne pas détruire la ligne en cours
    /// de saisie).
    fn constrain(self: &Rc<Self>, rebuild_now: bool) {
        let report = self.layout.borrow_mut().constrain(&self.catalog);
        if report.is_empty() {
            return;
        }
        let mut parts = Vec::new();
        if report.panels > 0 {
            parts.push(trn!(
                "{} block resized to fit the frame",
                "{} blocks resized to fit the frame",
                report.panels,
                report.panels
            ));
        }
        if report.elements > 0 {
            parts.push(trn!(
                "{} element adjusted to fit its block",
                "{} elements adjusted to fit their block",
                report.elements,
                report.elements
            ));
        }
        if report.too_tall > 0 {
            parts.push(trn!(
                "{} element is taller than its block and overflows",
                "{} elements are taller than their block and overflow",
                report.too_tall,
                report.too_tall
            ));
        }
        (self.warn)(&format!("⚠ {}", parts.join(" · ")));
        self.area.queue_draw();
        if rebuild_now {
            self.rebuild();
        } else {
            let weak = Rc::downgrade(self);
            crate::window::debounce(&self.rebuild_pending, std::time::Duration::from_millis(800), move || {
                if let Some(v) = weak.upgrade() {
                    v.rebuild();
                }
            });
        }
    }

    fn select(self: &Rc<Self>, sel: Option<Sel>) {
        self.selected.set(sel);
        self.area.queue_draw();
        self.rebuild();
    }

    fn draw(&self, cr: &Context, aw: f64, ah: f64) {
        let layout = self.layout.borrow();
        let (fw, fh) = (f64::from(layout.width.max(1)), f64::from(layout.height.max(1)));
        let z = ((aw - 2.0 * PAD) / fw).min((ah - 2.0 * PAD) / fh).clamp(0.05, 2.0);
        let (ox, oy) = (((aw - fw * z) / 2.0).max(PAD / 2.0), PAD);
        self.view.set((ox, oy, z));

        let _ = cr.save();
        cr.translate(ox, oy);
        cr.scale(z, z);
        // Cadre du widget, avec une grille légère.
        cr.set_source_rgba(0.08, 0.08, 0.09, 1.0);
        cr.rectangle(0.0, 0.0, fw, fh);
        let _ = cr.fill();
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.05);
        let mut gx = 20.0;
        while gx < fw {
            cr.rectangle(gx, 0.0, 1.0 / z, fh);
            gx += 20.0;
        }
        let mut gy = 20.0;
        while gy < fh {
            cr.rectangle(0.0, gy, fw, 1.0 / z);
            gy += 20.0;
        }
        let _ = cr.fill();

        if layout.panels.is_empty() {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.5);
            font(cr, "Sans", 14.0, false);
            let hint = tr!("Add a block, then elements inside it");
            let w = advance(cr, &hint);
            cr.move_to(((fw - w) / 2.0).max(4.0), fh / 2.0);
            let _ = cr.show_text(&hint);
        }

        let blue = |cr: &Context| cr.set_source_rgba(0.21, 0.52, 0.89, 1.0);
        let sel = self.selected.get();
        for (pi, panel) in layout.panels.iter().enumerate() {
            draw_panel(cr, panel);
            for e in &panel.elements {
                let Some(block) = self.block(&e.kind) else { continue };
                let mut abs = e.clone();
                abs.x += panel.x;
                abs.y += panel.y;
                draw_block(cr, &abs, &layout::geometry(e, block).0);
            }
            let (x, y, w, h) = (
                f64::from(panel.x),
                f64::from(panel.y),
                f64::from(panel.width),
                f64::from(panel.height),
            );
            // Contour du bloc : plein et avec poignée s'il est sélectionné.
            if sel == Some(Sel::Panel(pi)) {
                blue(cr);
                cr.set_line_width(2.0 / z);
                cr.rectangle(x - 1.0, y - 1.0, w + 2.0, h + 2.0);
                let _ = cr.stroke();
                let s = 10.0 / z;
                cr.rectangle(x + w - s / 2.0, y + h - s / 2.0, s, s);
                let _ = cr.fill();
            } else {
                cr.set_source_rgba(1.0, 1.0, 1.0, if sel.map(Sel::panel) == Some(pi) { 0.5 } else { 0.2 });
                cr.set_line_width(1.0 / z);
                cr.set_dash(&[5.0 / z, 4.0 / z], 0.0);
                cr.rectangle(x - 1.0, y - 1.0, w + 2.0, h + 2.0);
                let _ = cr.stroke();
                cr.set_dash(&[], 0.0);
            }
            if let Some(Sel::Element(spi, ei)) = sel
                && spi == pi
                && let Some(e) = panel.elements.get(ei)
            {
                let (ex, ey, ew, eh) = (x + f64::from(e.x), y + f64::from(e.y), f64::from(e.width), self.height(e));
                blue(cr);
                cr.set_line_width(2.0 / z);
                cr.rectangle(ex - 2.0, ey - 2.0, ew + 4.0, eh + 4.0);
                let _ = cr.stroke();
                let s = 8.0 / z;
                cr.rectangle(ex + ew + 2.0 - s / 2.0, ey + eh / 2.0 - s, s, 2.0 * s);
                let _ = cr.fill();
            }
        }
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.3);
        cr.set_line_width(1.0 / z);
        cr.rectangle(0.0, 0.0, fw, fh);
        let _ = cr.stroke();
        let _ = cr.restore();
    }

    /// Ce qui se trouve sous le point (coordonnées du cadre), poignées comprises.
    fn hit(&self, fx: f64, fy: f64) -> Option<(Sel, Drag)> {
        let z = self.view.get().2;
        let layout = self.layout.borrow();
        let near = |a: f64, b: f64, tol: f64| (a - b).abs() <= tol / z;
        // Poignées de la sélection.
        match self.selected.get() {
            Some(Sel::Element(pi, ei)) => {
                if let Some(p) = layout.panels.get(pi)
                    && let Some(e) = p.elements.get(ei)
                {
                    let (ex, ey) = (f64::from(p.x + e.x), f64::from(p.y + e.y));
                    if near(fx, ex + f64::from(e.width), 8.0) && fy >= ey && fy <= ey + self.height(e) {
                        return Some((Sel::Element(pi, ei), Drag::ResizeElement { width: e.width }));
                    }
                }
            }
            Some(Sel::Panel(pi)) => {
                if let Some(p) = layout.panels.get(pi)
                    && near(fx, f64::from(p.x) + f64::from(p.width), 10.0)
                    && near(fy, f64::from(p.y) + f64::from(p.height), 10.0)
                {
                    return Some((
                        Sel::Panel(pi),
                        Drag::ResizePanel {
                            width: p.width,
                            height: p.height,
                        },
                    ));
                }
            }
            None => {}
        }
        let inside = |x: f64, y: f64, w: f64, h: f64| fx >= x - 2.0 && fx <= x + w + 2.0 && fy >= y - 2.0 && fy <= y + h + 2.0;
        // Éléments d'abord (au-dessus), puis les blocs ; le dernier dessiné gagne.
        for (pi, p) in layout.panels.iter().enumerate().rev() {
            for (ei, e) in p.elements.iter().enumerate().rev() {
                let (ex, ey) = (f64::from(p.x + e.x), f64::from(p.y + e.y));
                if inside(ex, ey, f64::from(e.width), self.height(e)) {
                    return Some((Sel::Element(pi, ei), Drag::Move { x: e.x, y: e.y }));
                }
            }
            if inside(f64::from(p.x), f64::from(p.y), f64::from(p.width), f64::from(p.height)) {
                return Some((Sel::Panel(pi), Drag::Move { x: p.x, y: p.y }));
            }
        }
        None
    }

    fn drag_begin(self: &Rc<Self>, x: f64, y: f64) {
        let (ox, oy, z) = self.view.get();
        let hit = self.hit((x - ox) / z, (y - oy) / z);
        let previous = self.selected.get();
        self.selected.set(hit.map(|(s, _)| s));
        self.drag.set(hit.map(|(_, d)| d));
        self.area.queue_draw();
        if previous != self.selected.get() {
            self.rebuild();
        }
    }

    fn drag_update(&self, dx: f64, dy: f64) {
        let (Some(sel), Some(drag)) = (self.selected.get(), self.drag.get()) else { return };
        let z = self.view.get().2;
        let (fw, fh) = {
            let l = self.layout.borrow();
            (f64::from(l.width), f64::from(l.height))
        };
        match (sel, drag) {
            (Sel::Panel(pi), Drag::Move { x, y }) => self.edit_panel(pi, |p| {
                p.x = snap(f64::from(x) + dx / z).clamp(0.0, (fw - f64::from(p.width)).max(0.0)) as i32;
                p.y = snap(f64::from(y) + dy / z).clamp(0.0, (fh - f64::from(p.height)).max(0.0)) as i32;
            }),
            (Sel::Panel(pi), Drag::ResizePanel { width, height }) => self.edit_panel(pi, |p| {
                p.width = snap(f64::from(width) + dx / z).clamp(40.0, (fw - f64::from(p.x)).max(40.0)) as u32;
                p.height = snap(f64::from(height) + dy / z).clamp(30.0, (fh - f64::from(p.y)).max(30.0)) as u32;
            }),
            (Sel::Element(pi, ei), drag) => {
                let Some((pw, ph, eh)) = self.layout.borrow().panels.get(pi).and_then(|p| {
                    let e = p.elements.get(ei)?;
                    Some((f64::from(p.width), f64::from(p.height), self.height(e)))
                }) else {
                    return;
                };
                self.edit_element(pi, ei, |e| match drag {
                    Drag::Move { x, y } => {
                        e.x = snap(f64::from(x) + dx / z).clamp(0.0, (pw - f64::from(e.width)).max(0.0)) as i32;
                        e.y = snap(f64::from(y) + dy / z).clamp(0.0, (ph - eh).max(0.0)) as i32;
                    }
                    Drag::ResizeElement { width } => {
                        e.width = snap(f64::from(width) + dx / z).clamp(40.0, (pw - f64::from(e.x)).max(40.0)) as u32;
                    }
                    Drag::ResizePanel { .. } => {}
                });
            }
            _ => {}
        }
    }

    fn key(self: &Rc<Self>, key: gdk::Key) -> glib::Propagation {
        let Some(sel) = self.selected.get() else {
            return glib::Propagation::Proceed;
        };
        let (dx, dy) = match key {
            gdk::Key::Left => (-1, 0),
            gdk::Key::Right => (1, 0),
            gdk::Key::Up => (0, -1),
            gdk::Key::Down => (0, 1),
            gdk::Key::Delete | gdk::Key::KP_Delete => {
                self.remove(sel);
                return glib::Propagation::Stop;
            }
            _ => return glib::Propagation::Proceed,
        };
        match sel {
            Sel::Panel(pi) => self.edit_panel(pi, |p| {
                p.x = (p.x + dx).max(0);
                p.y = (p.y + dy).max(0);
            }),
            Sel::Element(pi, ei) => self.edit_element(pi, ei, |e| {
                e.x = (e.x + dx).max(0);
                e.y = (e.y + dy).max(0);
            }),
        }
        self.rebuild();
        glib::Propagation::Stop
    }

    fn remove(self: &Rc<Self>, sel: Sel) {
        {
            let mut l = self.layout.borrow_mut();
            match sel {
                Sel::Panel(pi) if pi < l.panels.len() => {
                    l.panels.remove(pi);
                }
                Sel::Element(pi, ei) => {
                    if let Some(p) = l.panels.get_mut(pi)
                        && ei < p.elements.len()
                    {
                        p.elements.remove(ei);
                    }
                }
                _ => {}
            }
        }
        self.changed();
        self.select(match sel {
            Sel::Element(pi, _) => Some(Sel::Panel(pi)),
            Sel::Panel(_) => None,
        });
    }

    fn duplicate(self: &Rc<Self>, sel: Sel) {
        let new = {
            let mut l = self.layout.borrow_mut();
            match sel {
                Sel::Panel(pi) => {
                    let Some(mut copy) = l.panels.get(pi).cloned() else { return };
                    copy.x += 20;
                    copy.y += 20;
                    l.panels.push(copy);
                    Sel::Panel(l.panels.len() - 1)
                }
                Sel::Element(pi, ei) => {
                    let Some(p) = l.panels.get_mut(pi) else { return };
                    let Some(mut copy) = p.elements.get(ei).cloned() else { return };
                    copy.y += 20;
                    p.elements.push(copy);
                    Sel::Element(pi, p.elements.len() - 1)
                }
            }
        };
        self.changed();
        self.select(Some(new));
    }

    /// Le cadre grandit pour contenir le bloc `pi` s'il dépasse.
    fn grow_frame(l: &mut Layout, pi: usize) {
        if let Some(p) = l.panels.get(pi) {
            l.width = l.width.max((p.x.max(0) as u32) + p.width);
            l.height = l.height.max((p.y.max(0) as u32) + p.height);
        }
    }

    fn add_panel(self: &Rc<Self>) -> usize {
        let pi = {
            let mut l = self.layout.borrow_mut();
            let bottom = l.panels.iter().map(|p| p.y + p.height as i32).max();
            let name = tr!("Block {}", l.panels.len() + 1);
            let mut panel = Panel::new(name, 10, bottom.map_or(10, |b| b + 10));
            panel.width = panel.width.min(l.width.saturating_sub(20).max(40));
            l.panels.push(panel);
            let pi = l.panels.len() - 1;
            Self::grow_frame(&mut l, pi);
            pi
        };
        self.changed();
        self.select(Some(Sel::Panel(pi)));
        pi
    }

    /// Ajoute un élément au bloc sélectionné (ou au dernier, ou à un nouveau).
    fn add_element(self: &Rc<Self>, block: &Block) {
        let pi = match self.selected.get() {
            Some(sel) => sel.panel(),
            None => match self.layout.borrow().panels.len() {
                0 => usize::MAX,
                n => n - 1,
            },
        };
        let pi = if pi == usize::MAX { self.add_panel() } else { pi };
        let ei = {
            let mut l = self.layout.borrow_mut();
            let Some(panel) = l.panels.get_mut(pi) else { return };
            let bottom = panel
                .elements
                .iter()
                .map(|e| f64::from(e.y) + self.height(e))
                .fold(0.0, f64::max);
            let mut e = Placed::new(block, 10, 0);
            e.width = e.width.min(panel.width.saturating_sub(20).max(40));
            e.y = if panel.elements.is_empty() { 10 } else { snap(bottom + 8.0) as i32 };
            // Le bloc grandit pour accueillir l'élément.
            let need = (f64::from(e.y) + self.height(&e) + 10.0).ceil() as u32;
            panel.height = panel.height.max(need);
            panel.elements.push(e);
            let ei = panel.elements.len() - 1;
            Self::grow_frame(&mut l, pi);
            ei
        };
        self.changed();
        self.select(Some(Sel::Element(pi, ei)));
    }

    /// Cadre ajusté aux blocs (avec une marge de 10 px).
    fn fit_frame(self: &Rc<Self>) {
        {
            let mut l = self.layout.borrow_mut();
            if l.panels.is_empty() {
                return;
            }
            let w = l.panels.iter().map(|p| p.x.max(0) as u32 + p.width).max().unwrap_or(0);
            let h = l.panels.iter().map(|p| p.y.max(0) as u32 + p.height).max().unwrap_or(0);
            l.width = w + 10;
            l.height = h + 10;
        }
        self.changed();
        self.rebuild();
    }

    /// Reconstruit le panneau de droite (une fois l'éditeur prêt : la taille
    /// de l'écran passe par sa session).
    pub fn refresh(self: &Rc<Self>) {
        self.rebuild();
    }

    fn rebuild(self: &Rc<Self>) {
        for g in self.groups.borrow_mut().drain(..) {
            self.page.remove(&g);
        }
        let mut groups = Vec::new();
        match self.selected.get() {
            Some(Sel::Element(pi, ei)) => groups.extend(self.element_group(pi, ei)),
            Some(Sel::Panel(pi)) => groups.extend(self.panel_group(pi)),
            None => {}
        }
        if self.layout.borrow().is_empty()
            && let Some(convert) = self.convert.borrow().clone()
        {
            groups.push(Self::convert_group(convert));
        }
        groups.push(self.add_group());
        groups.push(self.frame_group());
        for g in &groups {
            self.page.add(g);
        }
        *self.groups.borrow_mut() = groups;
    }

    /// Propose (ou retire, avec `None`) la conversion du texte du thème.
    pub fn set_convert(self: &Rc<Self>, convert: Option<Rc<dyn Fn()>>) {
        *self.convert.borrow_mut() = convert;
        self.rebuild();
        self.area.queue_draw();
    }

    fn convert_group(convert: Rc<dyn Fn()>) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::builder()
            .title(tr!("Theme content"))
            .description(tr!(
                "This theme draws its content with conky text. Convert it into elements you can move and edit here: texts, bars, graphs and images. Its variables and scripts keep working; the original config is kept as a .bak copy."
            ))
            .build();
        let button = gtk::Button::builder()
            .label(tr!("Convert into elements"))
            .valign(gtk::Align::Center)
            .css_classes(["suggested-action"])
            .build();
        button.connect_clicked(move |_| convert());
        let row = adw::ActionRow::builder()
            .title(tr!("Make the theme editable"))
            .subtitle(tr!("Positions are estimated: check them, then save"))
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("view-grid-symbolic"));
        row.add_suffix(&button);
        group.add(&row);
        group
    }

    fn spin(title: &str, min: f64, max: f64, value: f64) -> adw::SpinRow {
        let row = adw::SpinRow::with_range(min, max, 1.0);
        row.set_title(title);
        row.set_value(value);
        row
    }

    /// Boutons « dupliquer » et « supprimer » de l'en-tête d'un groupe.
    fn header_buttons(self: &Rc<Self>, sel: Sel, extra: Option<gtk::Button>) -> gtk::Box {
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        if let Some(b) = extra {
            buttons.append(&b);
        }
        let dup = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text(tr!("Duplicate"))
            .css_classes(["flat"])
            .build();
        let del = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text(tr!("Remove (Delete)"))
            .css_classes(["flat"])
            .build();
        let weak = Rc::downgrade(self);
        dup.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.duplicate(sel);
            }
        });
        let weak = Rc::downgrade(self);
        del.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.remove(sel);
            }
        });
        buttons.append(&dup);
        buttons.append(&del);
        buttons
    }

    fn colour_row(title: String, current: &str, set: impl Fn(String) + 'static) -> adw::ActionRow {
        let row = adw::ActionRow::builder().title(title).build();
        let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(true).build()));
        button.set_rgba(&hex_rgba(current));
        button.set_valign(gtk::Align::Center);
        button.connect_rgba_notify(move |b| set(rgba_hex(&b.rgba())));
        row.add_suffix(&button);
        row
    }

    fn panel_group(self: &Rc<Self>, pi: usize) -> Option<adw::PreferencesGroup> {
        let p = self.layout.borrow().panels.get(pi)?.clone();
        let group = adw::PreferencesGroup::builder()
            .title(tr!("Block"))
            .description(tr!(
                "Drag the square in its bottom-right corner to resize it. A transparent block shows the widget's own background: set the widget opacity to 0 in the main window to see the desktop through it."
            ))
            .build();
        group.set_header_suffix(Some(&self.header_buttons(Sel::Panel(pi), None)));

        let name = adw::EntryRow::builder().title(tr!("Name")).text(p.name.as_str()).build();
        let weak = Rc::downgrade(self);
        name.connect_changed(move |e| {
            let text = e.text().to_string();
            if let Some(v) = weak.upgrade() {
                v.edit_panel(pi, |p| p.name = text);
            }
        });
        group.add(&name);

        let num = |title: String, min: f64, max: f64, value: f64, set: fn(&mut Panel, f64)| {
            let row = Self::spin(&title, min, max, value);
            let weak = Rc::downgrade(self);
            row.connect_value_notify(move |r| {
                let value = r.value();
                if let Some(v) = weak.upgrade() {
                    v.edit_panel(pi, |p| set(p, value));
                    v.constrain(false);
                }
            });
            group.add(&row);
        };
        num(tr!("Position X"), 0.0, 8000.0, f64::from(p.x), |p, v| p.x = v as i32);
        num(tr!("Position Y"), 0.0, 8000.0, f64::from(p.y), |p, v| p.y = v as i32);
        num(tr!("Width"), 40.0, 8000.0, f64::from(p.width), |p, v| p.width = v as u32);
        num(tr!("Height"), 30.0, 8000.0, f64::from(p.height), |p, v| p.height = v as u32);
        for is_width in [true, false] {
            let weak = Rc::downgrade(self);
            let title = if is_width { tr!("Width in the frame") } else { tr!("Height in the frame") };
            group.add(&fractions_row(title, None, move |f| {
                let Some(v) = weak.upgrade() else { return };
                let (fw, fh) = {
                    let l = v.layout.borrow();
                    (f64::from(l.width), f64::from(l.height))
                };
                v.edit_panel(pi, |p| {
                    // Fraction du cadre ; le bloc est ramené dedans s'il dépasse.
                    if is_width {
                        p.width = (fw * f).floor().max(40.0) as u32;
                        p.x = p.x.min((fw as i32 - p.width as i32).max(0));
                    } else {
                        p.height = (fh * f).floor().max(30.0) as u32;
                        p.y = p.y.min((fh as i32 - p.height as i32).max(0));
                    }
                });
                v.constrain(true);
                v.rebuild();
            }));
        }
        num(tr!("Border thickness"), 0.0, 20.0, p.border_width, |p, v| p.border_width = v);
        num(tr!("Corner radius"), 0.0, 100.0, p.radius, |p, v| p.radius = v);

        // Couleur et opacité séparées : la couleur choisie garde l'opacité réglée.
        let colour_and_opacity = |title: String, opacity_title: String, current: &str, field: fn(&mut Panel) -> &mut String| {
            let weak = Rc::downgrade(self);
            let row = adw::ActionRow::builder().title(title).build();
            let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).build()));
            let mut opaque = hex_rgba(current);
            opaque.set_alpha(1.0);
            button.set_rgba(&opaque);
            button.set_valign(gtk::Align::Center);
            button.connect_rgba_notify(move |b| {
                let rgb = b.rgba();
                if let Some(v) = weak.upgrade() {
                    v.edit_panel(pi, |p| {
                        let colour = field(p);
                        let alpha = layout::parse_rgba(colour)[3] as f32;
                        let mut c = rgb;
                        c.set_alpha(alpha);
                        *colour = rgba_hex(&c);
                    });
                }
            });
            row.add_suffix(&button);
            group.add(&row);

            let weak = Rc::downgrade(self);
            let alpha = layout::parse_rgba(current)[3];
            group.add(&opacity_row(opacity_title, alpha, move |a| {
                if let Some(v) = weak.upgrade() {
                    v.edit_panel(pi, |p| {
                        let colour = field(p);
                        let mut c = hex_rgba(colour);
                        c.set_alpha(a as f32);
                        *colour = rgba_hex(&c);
                    });
                }
            }));
        };
        colour_and_opacity(tr!("Background"), tr!("Background opacity"), &p.background, |p| &mut p.background);
        colour_and_opacity(tr!("Border"), tr!("Border opacity"), &p.border, |p| &mut p.border);

        // Effet de matière (dessiné par-dessus le fond : quelques dégradés).
        let labels: Vec<String> = Effect::ALL.iter().map(|e| e.label()).collect();
        let strings: Vec<&str> = labels.iter().map(String::as_str).collect();
        let effect = adw::ComboRow::builder()
            .title(tr!("Effect"))
            .subtitle(tr!("Glossy highlight or glass edge, drawn over the background"))
            .model(&gtk::StringList::new(&strings))
            .selected(Effect::ALL.iter().position(|e| *e == p.effect).unwrap_or(0) as u32)
            .build();
        let weak = Rc::downgrade(self);
        effect.connect_selected_notify(move |row| {
            let chosen = Effect::ALL[(row.selected() as usize).min(Effect::ALL.len() - 1)];
            if let Some(v) = weak.upgrade() {
                v.edit_panel(pi, |p| p.effect = chosen);
                v.rebuild_soon();
            }
        });
        group.add(&effect);
        if p.effect != Effect::None {
            let weak = Rc::downgrade(self);
            group.add(&opacity_row(tr!("Effect strength"), p.effect_strength, move |s| {
                if let Some(v) = weak.upgrade() {
                    v.edit_panel(pi, |p| p.effect_strength = s);
                }
            }));
        }

        let weak = Rc::downgrade(self);
        group.add(&Self::look_row(
            tr!("Look of the block"),
            tr!("The block and all its elements"),
            tr!("Apply"),
            move |look| {
                let Some(v) = weak.upgrade() else { return };
                v.edit_panel(pi, |p| {
                    look.apply_to_panel(p);
                    for e in &mut p.elements {
                        look.apply_to_element(e);
                    }
                });
                v.rebuild_soon();
            },
        ));
        let fit = gtk::Button::builder().label(tr!("Fit")).valign(gtk::Align::Center).build();
        let row = adw::ActionRow::builder().title(tr!("Fit the block to its elements")).build();
        row.add_suffix(&fit);
        let weak = Rc::downgrade(self);
        fit.connect_clicked(move |_| {
            let Some(v) = weak.upgrade() else { return };
            let catalog = v.catalog.clone();
            v.edit_panel(pi, |p| p.fit(&catalog));
            v.rebuild();
        });
        group.add(&row);
        Some(group)
    }

    fn element_group(self: &Rc<Self>, pi: usize, ei: usize) -> Vec<adw::PreferencesGroup> {
        self.element_groups(pi, ei).unwrap_or_default()
    }

    fn element_groups(self: &Rc<Self>, pi: usize, ei: usize) -> Option<Vec<adw::PreferencesGroup>> {
        let (panel_name, p) = {
            let l = self.layout.borrow();
            let panel = l.panels.get(pi)?;
            (panel.name.clone(), panel.elements.get(ei)?.clone())
        };
        let block = self.block(&p.kind)?.clone();
        let group = adw::PreferencesGroup::builder()
            .title(block.title.as_str())
            .description(tr!("In “{}”; positions are relative to the block.", panel_name))
            .build();
        let parent = gtk::Button::builder()
            .icon_name("go-up-symbolic")
            .tooltip_text(tr!("Select its block"))
            .css_classes(["flat"])
            .build();
        let weak = Rc::downgrade(self);
        parent.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.select(Some(Sel::Panel(pi)));
            }
        });
        group.set_header_suffix(Some(&self.header_buttons(Sel::Element(pi, ei), Some(parent))));

        let num = |title: String, min: f64, max: f64, value: f64, set: fn(&mut Placed, f64)| {
            let row = Self::spin(&title, min, max, value);
            let weak = Rc::downgrade(self);
            row.connect_value_notify(move |r| {
                let value = r.value();
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |p| set(p, value));
                }
            });
            group.add(&row);
        };
        num(tr!("Position X"), 0.0, 8000.0, f64::from(p.x), |p, v| p.x = v as i32);
        num(tr!("Position Y"), 0.0, 8000.0, f64::from(p.y), |p, v| p.y = v as i32);
        num(tr!("Width"), 40.0, 8000.0, f64::from(p.width), |p, v| p.width = v as u32);
        let weak = Rc::downgrade(self);
        group.add(&fractions_row(
            tr!("Width in the block"),
            Some(tr!("Inside its 10 px margins")),
            move |f| {
                let Some(v) = weak.upgrade() else { return };
                let Some(pw) = v.layout.borrow().panels.get(pi).map(|p| i32::try_from(p.width).unwrap_or(0)) else {
                    return;
                };
                let inner = f64::from((pw - 20).max(40));
                v.edit_element(pi, ei, |e| {
                    e.width = (inner * f).floor().max(40.0) as u32;
                    let right = (pw - 10 - e.width as i32).max(0);
                    e.x = e.x.clamp(10.min(right), right.max(10.min(right)));
                });
                v.rebuild();
            },
        ));
        num(tr!("Text size (pixels)"), 6.0, 200.0, p.size, |p, v| p.size = v);

        let font_row = adw::ActionRow::builder().title(tr!("Font")).build();
        let dialog = gtk::FontDialogButton::new(Some(gtk::FontDialog::new()));
        dialog.set_level(gtk::FontLevel::Family);
        dialog.set_valign(gtk::Align::Center);
        dialog.set_font_desc(&pango::FontDescription::from_string(&p.font));
        let weak = Rc::downgrade(self);
        dialog.connect_font_desc_notify(move |b| {
            let Some(family) = b.font_desc().and_then(|d| d.family()) else { return };
            if let Some(v) = weak.upgrade() {
                v.edit_element(pi, ei, |p| p.font = family.to_string());
            }
        });
        font_row.add_suffix(&dialog);
        group.add(&font_row);

        let colour = |title: String, current: &str, set: fn(&mut Placed, String)| {
            let weak = Rc::downgrade(self);
            group.add(&Self::colour_row(title, current, move |c| {
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |p| set(p, c));
                }
            }));
        };
        colour(tr!("Value color"), &p.colour, |p, c| p.colour = c);
        colour(tr!("Label color"), &p.label_colour, |p, c| p.label_colour = c);
        colour(tr!("Bars and lines color"), &p.accent, |p, c| p.accent = c);

        let align = adw::SwitchRow::builder()
            .title(tr!("Values aligned right"))
            .active(p.align_right)
            .build();
        let weak = Rc::downgrade(self);
        align.connect_active_notify(move |s| {
            let on = s.is_active();
            if let Some(v) = weak.upgrade() {
                v.edit_element(pi, ei, |p| p.align_right = on);
            }
        });
        group.add(&align);

        let values = p.values(&block);
        for option in &block.options {
            let id = option.id;
            let current = values.get(id).cloned().unwrap_or_else(|| option.default.clone());
            let weak = Rc::downgrade(self);
            let set = move |value: OptValue| {
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |p| p.set_value(id, value));
                }
            };
            match (&option.kind, current) {
                (OptKind::Choice(choices), OptValue::Choice(cur)) => {
                    let labels: Vec<&str> = choices.iter().map(|(_, l)| l.as_str()).collect();
                    let combo = adw::ComboRow::builder()
                        .title(option.label.as_str())
                        .model(&gtk::StringList::new(&labels))
                        .selected(choices.iter().position(|(v, _)| *v == cur).unwrap_or(0) as u32)
                        .build();
                    let choices = choices.clone();
                    combo.connect_selected_notify(move |c| {
                        if let Some((v, _)) = choices.get(c.selected() as usize) {
                            set(OptValue::Choice(v.clone()));
                        }
                    });
                    group.add(&combo);
                }
                (OptKind::Bool, OptValue::Bool(cur)) => {
                    let row = adw::SwitchRow::builder()
                        .title(option.label.as_str())
                        .active(cur)
                        .build();
                    row.connect_active_notify(move |s| set(OptValue::Bool(s.is_active())));
                    group.add(&row);
                }
                (OptKind::Text, OptValue::Text(cur)) => {
                    let row = adw::EntryRow::builder()
                        .title(option.label.as_str())
                        .text(cur.as_str())
                        .build();
                    row.connect_changed(move |e| set(OptValue::Text(e.text().to_string())));
                    group.add(&row);
                }
                (OptKind::Number { min, max }, OptValue::Number(cur)) => {
                    let row = Self::spin(&option.label, *min as f64, *max as f64, cur as f64);
                    row.connect_value_notify(move |s| set(OptValue::Number(s.value().round() as i64)));
                    group.add(&row);
                }
                _ => {}
            }
        }
        let mut groups = vec![group];
        groups.extend(self.style_group(pi, ei, &p, &block));
        Some(groups)
    }

    /// Reconstruit le panneau un peu plus tard (pas pendant le signal d'un
    /// contrôle qu'il va détruire).
    fn rebuild_soon(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        crate::window::debounce(&self.rebuild_pending, std::time::Duration::from_millis(60), move || {
            if let Some(v) = weak.upgrade() {
                v.rebuild();
            }
        });
    }

    /// Liste déroulante des ambiances avec un bouton d'application.
    fn look_row(title: String, subtitle: String, button: String, apply: impl Fn(&style::Look) + 'static) -> adw::ActionRow {
        let looks = style::looks();
        let names: Vec<&str> = looks.iter().map(|l| l.name.as_str()).collect();
        let dropdown = gtk::DropDown::from_strings(&names);
        dropdown.set_valign(gtk::Align::Center);
        let go = gtk::Button::builder().label(button).valign(gtk::Align::Center).build();
        let row = adw::ActionRow::builder().title(title).subtitle(subtitle).build();
        row.add_suffix(&dropdown);
        row.add_suffix(&go);
        go.connect_clicked(move |_| {
            if let Some(look) = looks.get(dropdown.selected() as usize) {
                apply(look);
            }
        });
        row
    }

    /// Styles de l'élément : seulement ceux qui le concernent.
    fn style_group(self: &Rc<Self>, pi: usize, ei: usize, p: &Placed, block: &Block) -> Option<adw::PreferencesGroup> {
        let items = block.items(&p.values(block));
        let has_bar = items.iter().any(|i| matches!(i, blocks::Item::Bar { .. }));
        let has_graph = items.iter().any(|i| matches!(i, blocks::Item::Graph { .. }));
        let has_ring = items.iter().any(|i| matches!(i, blocks::Item::Ring(_)));
        let group = adw::PreferencesGroup::builder().title(tr!("Style")).build();

        let weak = Rc::downgrade(self);
        group.add(&Self::look_row(
            tr!("Look"),
            tr!("Colors and styles in one click"),
            tr!("Apply"),
            move |look| {
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| look.apply_to_element(e));
                    v.rebuild_soon();
                }
            },
        ));
        if !(has_bar || has_graph || has_ring) {
            return Some(group);
        }

        let st = p.style.clone();
        let weak = Rc::downgrade(self);
        group.add(&Self::colour_row(tr!("Second color (gradients)"), &st.accent2, move |c| {
            if let Some(v) = weak.upgrade() {
                v.edit_element(pi, ei, |e| e.style.accent2 = c);
            }
        }));

        // Liste de styles : (libellés, sélection, application).
        let combo = |title: String, labels: Vec<String>, selected: usize, set: SetIndex| {
            let strings: Vec<&str> = labels.iter().map(String::as_str).collect();
            let row = adw::ComboRow::builder()
                .title(title)
                .model(&gtk::StringList::new(&strings))
                .selected(selected as u32)
                .build();
            let weak = Rc::downgrade(self);
            row.connect_selected_notify(move |r| {
                let i = r.selected() as usize;
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| set(e, i));
                    v.rebuild_soon();
                }
            });
            group.add(&row);
        };
        let spin = |title: String, min: f64, max: f64, value: f64, set: fn(&mut Placed, f64)| {
            let row = Self::spin(&title, min, max, value);
            let weak = Rc::downgrade(self);
            row.connect_value_notify(move |r| {
                let value = r.value();
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| set(e, value));
                }
            });
            group.add(&row);
        };

        if has_bar {
            combo(
                tr!("Bars"),
                BarStyle::ALL.iter().map(|b| b.label()).collect(),
                BarStyle::ALL.iter().position(|b| *b == st.bar).unwrap_or(0),
                Box::new(|e, i| e.style.bar = BarStyle::ALL[i.min(BarStyle::ALL.len() - 1)]),
            );
            spin(tr!("Bar height (0: automatic)"), 0.0, 60.0, st.bar_height, |e, v| e.style.bar_height = v);
        }
        if has_graph {
            combo(
                tr!("Graphs"),
                GraphStyle::ALL.iter().map(|g| g.label()).collect(),
                GraphStyle::ALL.iter().position(|g| *g == st.graph).unwrap_or(0),
                Box::new(|e, i| e.style.graph = GraphStyle::ALL[i.min(GraphStyle::ALL.len() - 1)]),
            );
            spin(tr!("Graph height (0: automatic)"), 0.0, 400.0, st.graph_height, |e, v| e.style.graph_height = v);
        }
        if has_ring {
            combo(
                tr!("Gauge"),
                RingStyle::ALL.iter().map(|r| r.label()).collect(),
                RingStyle::ALL.iter().position(|r| *r == st.ring).unwrap_or(0),
                Box::new(|e, i| e.style.ring = RingStyle::ALL[i.min(RingStyle::ALL.len() - 1)]),
            );
        }
        if (has_bar && st.bar == BarStyle::Segments) || (has_ring && st.ring == RingStyle::Segments) {
            spin(tr!("Number of segments"), 2.0, 100.0, f64::from(st.segments), |e, v| e.style.segments = v as u32);
        }

        let switch = |title: String, subtitle: String, active: bool, set: fn(&mut Placed, bool), rebuild: bool| {
            let row = adw::SwitchRow::builder().title(title).subtitle(subtitle).active(active).build();
            let weak = Rc::downgrade(self);
            row.connect_active_notify(move |r| {
                let on = r.is_active();
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| set(e, on));
                    if rebuild {
                        v.rebuild_soon();
                    }
                }
            });
            group.add(&row);
        };
        switch(tr!("Glow"), tr!("A soft halo around bars, graphs and gauges"), st.glow, |e, on| e.style.glow = on, false);
        if has_bar || has_ring {
            switch(
                tr!("Glossy highlight"),
                tr!("A light reflection on bars and gauges"),
                st.gloss,
                |e, on| e.style.gloss = on,
                false,
            );
        }
        switch(
            tr!("Color by level"),
            tr!("Warning, then alert color above the thresholds"),
            st.levels,
            |e, on| e.style.levels = on,
            true,
        );
        if st.levels {
            spin(tr!("Warning above (%)"), 0.0, 100.0, st.warn_at, |e, v| e.style.warn_at = v);
            let weak = Rc::downgrade(self);
            group.add(&Self::colour_row(tr!("Warning color"), &st.warn, move |c| {
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| e.style.warn = c);
                }
            }));
            spin(tr!("Alert above (%)"), 0.0, 100.0, st.crit_at, |e, v| e.style.crit_at = v);
            let weak = Rc::downgrade(self);
            group.add(&Self::colour_row(tr!("Alert color"), &st.crit, move |c| {
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| e.style.crit = c);
                }
            }));
        }
        Some(group)
    }

    fn add_group(self: &Rc<Self>) -> adw::PreferencesGroup {
        let target = {
            let l = self.layout.borrow();
            let pi = match self.selected.get() {
                Some(sel) => Some(sel.panel()),
                None => l.panels.len().checked_sub(1),
            };
            pi.and_then(|pi| l.panels.get(pi)).map(|p| p.name.clone())
        };
        let group = adw::PreferencesGroup::builder()
            .title(tr!("Add"))
            .description(match &target {
                Some(name) => tr!("Elements are added to the block “{}”: select another block to fill it.", name),
                None => tr!("A first block is created with the first element."),
            })
            .build();

        let new_block = gtk::Button::builder()
            .label(tr!("New block"))
            .css_classes(["suggested-action"])
            .valign(gtk::Align::Center)
            .build();
        let row = adw::ActionRow::builder()
            .title(tr!("Block"))
            .subtitle(tr!("A frame with a background, to group elements"))
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("window-new-symbolic"));
        row.add_suffix(&new_block);
        let weak = Rc::downgrade(self);
        new_block.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.add_panel();
            }
        });
        group.add(&row);

        let elements = adw::ExpanderRow::builder()
            .title(tr!("Elements"))
            .subtitle(tr!("Clock, processor, memory, network…"))
            .expanded(true)
            .build();
        elements.add_prefix(&gtk::Image::from_icon_name("view-app-grid-symbolic"));
        for block in self.catalog.iter() {
            let row = adw::ActionRow::builder()
                .title(block.title.as_str())
                .subtitle(block.description.as_str())
                .activatable(true)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name(block.icon));
            row.add_suffix(&gtk::Image::from_icon_name("list-add-symbolic"));
            let (weak, id) = (Rc::downgrade(self), block.id);
            row.connect_activated(move |_| {
                let Some(v) = weak.upgrade() else { return };
                if let Some(block) = v.block(id).cloned() {
                    v.add_element(&block);
                }
            });
            elements.add_row(&row);
        }
        group.add(&elements);
        group
    }

    fn frame_group(self: &Rc<Self>) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::builder()
            .title(tr!("Widget frame"))
            .description(tr!(
                "Drag blocks and elements with the mouse. Arrow keys move the selection by one pixel, Delete removes it."
            ))
            .build();
        let (w, h) = {
            let l = self.layout.borrow();
            (l.width, l.height)
        };
        for (title, value, is_width) in [(tr!("Width"), w, true), (tr!("Height"), h, false)] {
            let row = Self::spin(&title, 50.0, 8000.0, f64::from(value));
            let weak = Rc::downgrade(self);
            row.connect_value_notify(move |r| {
                let Some(v) = weak.upgrade() else { return };
                {
                    let mut l = v.layout.borrow_mut();
                    if is_width {
                        l.width = r.value() as u32;
                    } else {
                        l.height = r.value() as u32;
                    }
                }
                v.constrain(false);
                v.changed();
            });
            group.add(&row);
        }
        if let Some((sw, sh, margin)) = (self.screen)() {
            for is_width in [true, false] {
                let (title, size) = if is_width {
                    (tr!("Screen width"), sw)
                } else {
                    (tr!("Screen height"), sh)
                };
                let weak = Rc::downgrade(self);
                group.add(&fractions_row(title, Some(tr!("{} px usable", size)), move |f| {
                    let Some(v) = weak.upgrade() else { return };
                    {
                        let mut l = v.layout.borrow_mut();
                        let value = layout::frame_size(size, f, margin);
                        if is_width {
                            l.width = value;
                        } else {
                            l.height = value;
                        }
                    }
                    v.constrain(true);
                    v.changed();
                    v.rebuild();
                }));
            }
            let full = gtk::Button::builder()
                .label(tr!("Full screen"))
                .valign(gtk::Align::Center)
                .build();
            let row = adw::ActionRow::builder()
                .title(tr!("Whole screen"))
                .subtitle(tr!("Fills the usable area of the screen (below the top bar) and places the widget in its top-left corner"))
                .build();
            row.add_suffix(&full);
            let weak = Rc::downgrade(self);
            full.connect_clicked(move |_| {
                let Some(v) = weak.upgrade() else { return };
                {
                    let mut l = v.layout.borrow_mut();
                    l.width = layout::frame_size(sw, 1.0, margin);
                    l.height = layout::frame_size(sh, 1.0, margin);
                }
                v.constrain(true);
                v.changed();
                (v.place_top_left)();
                v.rebuild();
            });
            group.add(&row);
        }
        let weak = Rc::downgrade(self);
        group.add(&Self::look_row(
            tr!("Look of the whole layout"),
            tr!("Blocks and all their elements"),
            tr!("Apply"),
            move |look| {
                let Some(v) = weak.upgrade() else { return };
                for p in &mut v.layout.borrow_mut().panels {
                    look.apply_to_panel(p);
                    for e in &mut p.elements {
                        look.apply_to_element(e);
                    }
                }
                v.changed();
                v.rebuild_soon();
            },
        ));
        let fit = gtk::Button::builder().label(tr!("Fit")).valign(gtk::Align::Center).build();
        let row = adw::ActionRow::builder().title(tr!("Fit the frame to the blocks")).build();
        row.add_suffix(&fit);
        let weak = Rc::downgrade(self);
        fit.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.fit_frame();
            }
        });
        group.add(&row);
        group
    }
}
