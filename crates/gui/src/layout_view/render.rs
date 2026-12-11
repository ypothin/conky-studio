//! Preview drawing: the Rust mirror of `data/layout.lua` (same
//! functions, same order). Any change to one must be carried over
//! to the other.

use super::*;

/// Rounded rectangle (same path as the Lua script).
pub(super) fn rounded(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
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

pub(super) const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];

/// Glossy highlight: white gradient on the top half of a shape.
pub(super) fn gloss(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64, strength: f64) {
    let _ = cr.save();
    rounded(cr, x, y, w, h, r);
    cr.clip();
    cr.rectangle(x, y, w, h / 2.0);
    let _ = cr.set_source(linear(
        0.0,
        y,
        0.0,
        y + h / 2.0,
        &[(0.0, WHITE, 0.55 * strength), (1.0, WHITE, 0.08 * strength)],
    ));
    let _ = cr.fill();
    let _ = cr.restore();
}

pub(super) fn draw_panel(cr: &Context, p: &Panel) {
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

pub(super) fn source(cr: &Context, colour: &str, alpha: f64) {
    let [r, g, b, a] = layout::parse_rgba(colour);
    cr.set_source_rgba(r, g, b, a * alpha);
}

pub(super) fn font(cr: &Context, family: &str, size: f64, bold: bool) {
    let weight = if bold { FontWeight::Bold } else { FontWeight::Normal };
    cr.select_font_face(family, FontSlant::Normal, weight);
    cr.set_font_size(size);
}

pub(super) fn advance(cr: &Context, s: &str) -> f64 {
    cr.text_extents(s).map_or(0.0, |e| e.x_advance())
}

// ——— Styles (same rules as the Lua script) ———

pub(super) type Rgba = [f64; 4];

pub(super) fn mix(a: Rgba, b: Rgba, t: f64) -> Rgba {
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t)
}

pub(super) fn set(cr: &Context, c: Rgba, alpha: f64) {
    cr.set_source_rgba(c[0], c[1], c[2], c[3] * alpha);
}

/// Colour by level, if the element asks for it.
pub(super) fn level(p: &Placed, pct: f64, default: Rgba) -> Rgba {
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

pub(super) fn linear(x0: f64, y0: f64, x1: f64, y1: f64, stops: &[(f64, Rgba, f64)]) -> cairo::LinearGradient {
    let g = cairo::LinearGradient::new(x0, y0, x1, y1);
    for (at, c, alpha) in stops {
        g.add_color_stop_rgba(*at, c[0], c[1], c[2], c[3] * alpha);
    }
    g
}

pub(super) fn halo(cr: &Context, c: Rgba, shape: impl Fn(f64)) {
    for g in [3.0, 2.0, 1.0] {
        shape(g * 1.5);
        set(cr, c, 0.07);
        let _ = cr.fill();
    }
}

pub(super) fn draw_bar(cr: &Context, p: &Placed, x: f64, y: f64, w: f64, h: f64, frac: f64) {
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

pub(super) fn draw_graph(cr: &Context, p: &Placed, x: f64, y: f64, w: f64, h: f64) {
    let (ac, ac2) = (layout::parse_rgba(&p.accent), layout::parse_rgba(&p.style.accent2));
    set(cr, ac, 0.1);
    rounded(
        cr,
        x,
        y,
        w,
        h,
        if p.style.graph == GraphStyle::Columns { 0.0 } else { 3.0 },
    );
    let _ = cr.fill();
    // Sample history.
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
            let cc = if p.style.levels {
                level(p, 100.0 * ph / h, ac)
            } else {
                mix(ac, ac2, ph / h)
            };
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

pub(super) fn arc(cr: &Context, cx: f64, cy: f64, r: f64, from: f64, to: f64) {
    cr.new_sub_path();
    cr.arc(cx, cy, r, from, to);
    let _ = cr.stroke();
}

pub(super) fn draw_ring(cr: &Context, p: &Placed, cx: f64, cy: f64, g: &layout::RingGeometry) {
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
                    cr.arc(
                        cx + r * angle.cos(),
                        cy + r * angle.sin(),
                        g.thickness / 2.0,
                        0.0,
                        2.0 * PI,
                    );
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
    /// Preview images, loaded once (`None`: unreadable).
    static IMAGES: RefCell<std::collections::HashMap<String, Option<gtk::gdk_pixbuf::Pixbuf>>> = RefCell::default();
}

/// Image of an element, stretched to its size; a dotted frame if it is unreadable.
pub(super) fn draw_image(cr: &Context, path: &str, x: f64, y: f64, w: f64, h: f64) {
    let pixbuf = IMAGES.with(|cache| {
        cache
            .borrow_mut()
            .entry(path.to_owned())
            .or_insert_with(|| {
                let full = match path.strip_prefix("~/") {
                    Some(rest) => glib::home_dir().join(rest),
                    None => std::path::PathBuf::from(path),
                };
                // The widget only draws PNG: neither does the preview (signature checked).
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

/// Draws a block with sample values (same rules as the Lua script).
pub(super) fn draw_block(cr: &Context, p: &Placed, items: &[Drawn]) {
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
            Drawn::Rule {
                y: by,
                thickness,
                dotted,
            } => {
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
            Drawn::Dial(g) => draw_dial(cr, p, x + g.cx, y + g.cy, g, PREVIEW_TIME),
        }
    }
}

// ——— Analog clock (same drawing as `draw_dial_at` in the Lua script) ———

/// Time shown in the preview: (hour, minute, second, day), the watchmakers' 10:09.
const PREVIEW_TIME: (f64, f64, f64, &str) = (10.0, 9.0, 36.0, "12");

fn polar(cx: f64, cy: f64, r: f64, deg: f64) -> (f64, f64) {
    let a = deg.to_radians();
    (cx + r * a.sin(), cy - r * a.cos())
}

/// Straight stroke along the radius at `deg`, from r0 to r1, shifted by dx.
#[allow(clippy::too_many_arguments)]
fn radial(cr: &Context, cx: f64, cy: f64, deg: f64, r0: f64, r1: f64, w: f64, dx: f64) {
    let _ = cr.save();
    cr.translate(cx, cy);
    cr.rotate(deg.to_radians());
    cr.set_line_width(w);
    cr.move_to(dx, -r0);
    cr.line_to(dx, -r1);
    let _ = cr.stroke();
    let _ = cr.restore();
}

/// A hand pointing at `deg`: `len` ahead of the center, `tail` behind it.
#[allow(clippy::too_many_arguments)]
fn hand(cr: &Context, cx: f64, cy: f64, deg: f64, len: f64, w: f64, tail: f64, shape: &str, c: Rgba, shadow: bool) {
    let _ = cr.save();
    cr.translate(cx, cy);
    cr.rotate(deg.to_radians());
    if shape == "baton" {
        cr.set_line_cap(LineCap::Round);
        cr.set_line_width(w);
        cr.move_to(0.0, tail);
        cr.line_to(0.0, -len);
        set(cr, c, 1.0);
        let _ = cr.stroke();
        if !shadow {
            // Luminous strip along the hand.
            cr.set_line_width(w * 0.38);
            cr.move_to(0.0, -len * 0.35);
            cr.line_to(0.0, -len * 0.92);
            set(cr, WHITE, 0.4);
            let _ = cr.stroke();
        }
    } else {
        cr.move_to(0.0, tail);
        cr.line_to(-w / 2.0, -len * 0.22);
        cr.line_to(0.0, -len);
        cr.line_to(w / 2.0, -len * 0.22);
        cr.close_path();
        set(cr, c, 1.0);
        let _ = cr.fill();
        if !shadow {
            // Two facets: the right half catches less light.
            cr.move_to(0.0, tail);
            cr.line_to(w / 2.0, -len * 0.22);
            cr.line_to(0.0, -len);
            cr.close_path();
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.25);
            let _ = cr.fill();
        }
    }
    let _ = cr.restore();
}

fn disc(cr: &Context, cx: f64, cy: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
    let _ = cr.fill();
}

pub(super) fn draw_dial(
    cr: &Context,
    p: &Placed,
    cx: f64,
    cy: f64,
    g: &layout::DialGeometry,
    (hour, minute, second, day): (f64, f64, f64, &str),
) {
    use std::f64::consts::TAU;
    let r = g.r;
    let (c, lc, ac, ac2) = (
        layout::parse_rgba(&p.colour),
        layout::parse_rgba(&p.label_colour),
        layout::parse_rgba(&p.accent),
        layout::parse_rgba(&p.style.accent2),
    );
    let (hour, minute, second) = (
        (hour % 12.0 + minute / 60.0 + second / 3600.0) * 30.0,
        (minute + second / 60.0) * 6.0,
        second * 6.0,
    );
    cr.set_line_cap(LineCap::Butt);
    // Tinted face: radial gradient of the two accent colours.
    if g.fill {
        let pat = cairo::RadialGradient::new(cx, cy - r * 0.35, r * 0.05, cx, cy, r);
        pat.add_color_stop_rgba(0.0, ac[0], ac[1], ac[2], 0.28 * ac[3]);
        pat.add_color_stop_rgba(1.0, ac2[0], ac2[1], ac2[2], 0.10 * ac2[3]);
        cr.arc(cx, cy, r, 0.0, TAU);
        let _ = cr.set_source(&pat);
        let _ = cr.fill();
    }
    // Bevelled rim: light at the top, darker at the bottom.
    let _ = cr.set_source(linear(
        0.0,
        cy - r,
        0.0,
        cy + r,
        &[(0.0, mix(lc, WHITE, 0.6), 0.95), (1.0, lc, 0.3)],
    ));
    cr.set_line_width((r * 0.035).max(1.0));
    cr.new_sub_path();
    cr.arc(cx, cy, r * 0.98, 0.0, TAU);
    let _ = cr.stroke();

    // Hour and minute marks.
    let ro = r * 0.9;
    for i in 0..60 {
        let (deg, is_hour) = (f64::from(i) * 6.0, i % 5 == 0);
        if g.face == "minimal" {
            if is_hour {
                let (x, y) = polar(cx, cy, ro - r * 0.04, deg);
                set(cr, if i % 15 == 0 { c } else { lc }, 1.0);
                disc(cr, x, y, if i % 15 == 0 { r * 0.04 } else { r * 0.025 });
            }
        } else if is_hour {
            set(cr, lc, 1.0);
            if g.face == "modern" {
                let w = (r * 0.035).max(1.5);
                cr.set_line_cap(LineCap::Round);
                if i == 0 {
                    radial(cr, cx, cy, deg, ro, ro - r * 0.15, w, -w * 0.9);
                    radial(cr, cx, cy, deg, ro, ro - r * 0.15, w, w * 0.9);
                } else {
                    radial(cr, cx, cy, deg, ro, ro - r * 0.12, w, 0.0);
                }
                cr.set_line_cap(LineCap::Butt);
            } else {
                radial(cr, cx, cy, deg, ro, ro - r * 0.09, (r * 0.025).max(1.2), 0.0);
            }
        } else {
            set(cr, lc, 0.55);
            radial(cr, cx, cy, deg, ro, ro - r * 0.04, (r * 0.008).max(0.6), 0.0);
        }
    }

    // Numerals (the date window takes the place of 3).
    if g.face == "classic" || g.face == "roman" {
        let roman = g.face == "roman";
        let size = r * if roman { 0.16 } else { 0.15 };
        font(cr, &p.font, size, roman);
        set(cr, c, 1.0);
        for h in 0..12 {
            let s = if roman {
                match h {
                    0 => "XII",
                    3 => "III",
                    6 => "VI",
                    9 => "IX",
                    _ => continue,
                }
                .to_owned()
            } else {
                (if h == 0 { 12 } else { h }).to_string()
            };
            if g.date && h == 3 {
                continue;
            }
            let (x, y) = polar(cx, cy, r * 0.68, f64::from(h) * 30.0);
            cr.move_to(x - advance(cr, &s) / 2.0, y + size * 0.36);
            let _ = cr.show_text(&s);
        }
    }

    if g.date {
        let (w, h) = (r * 0.27, r * 0.17);
        let (x, y) = (cx + r * 0.52 - w / 2.0, cy - h / 2.0);
        rounded(cr, x, y, w, h, r * 0.03);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.35);
        let _ = cr.fill_preserve();
        set(cr, ac, 1.0);
        cr.set_line_width((r * 0.012).max(0.8));
        let _ = cr.stroke();
        font(cr, &p.font, h * 0.7, true);
        set(cr, c, 1.0);
        cr.move_to(x + (w - advance(cr, day)) / 2.0, cy + h * 0.25);
        let _ = cr.show_text(day);
    }

    if !g.label.is_empty() {
        font(cr, &p.font, g.label_size, false);
        set(cr, lc, 1.0);
        cr.move_to(cx - advance(cr, &g.label) / 2.0, cy + r * 0.38);
        let _ = cr.show_text(&g.label);
    }

    // Hands, each with its shadow slightly below and to the right.
    let (sx, sy) = (r * 0.012, r * 0.025);
    let shade: Rgba = [0.0, 0.0, 0.0, 0.35];
    for (dx, dy, shadow) in [(sx, sy, true), (0.0, 0.0, false)] {
        let colour = if shadow { shade } else { c };
        hand(
            cr,
            cx + dx,
            cy + dy,
            hour,
            r * 0.5,
            r * 0.085,
            r * 0.1,
            &g.hands,
            colour,
            shadow,
        );
        hand(
            cr,
            cx + dx,
            cy + dy,
            minute,
            r * 0.76,
            r * 0.06,
            r * 0.12,
            &g.hands,
            colour,
            shadow,
        );
    }
    if g.seconds {
        let w = (r * 0.014).max(1.0);
        cr.set_line_cap(LineCap::Round);
        if p.style.glow {
            set(cr, ac, 0.15);
            radial(cr, cx, cy, second, -r * 0.2, r * 0.86, w + 5.0, 0.0);
        }
        set(cr, shade, 1.0);
        radial(cr, cx + sx, cy + sy, second, -r * 0.2, r * 0.86, w, 0.0);
        set(cr, ac, 1.0);
        radial(cr, cx, cy, second, -r * 0.2, r * 0.86, w, 0.0);
        // Counterweight.
        let (x, y) = polar(cx, cy, -r * 0.15, second);
        disc(cr, x, y, r * 0.035);
        cr.set_line_cap(LineCap::Butt);
    }
    // Center cap.
    set(cr, c, 1.0);
    disc(cr, cx, cy, r * 0.055);
    set(cr, ac, 1.0);
    disc(cr, cx, cy, r * 0.032);

    if p.style.gloss {
        // Glass over the dial: light on the top half.
        let _ = cr.save();
        cr.new_sub_path();
        cr.arc(cx, cy, r * 0.95, 0.0, TAU);
        cr.clip();
        cr.rectangle(cx - r, cy - r, 2.0 * r, r);
        let _ = cr.set_source(linear(0.0, cy - r, 0.0, cy, &[(0.0, WHITE, 0.3), (1.0, WHITE, 0.0)]));
        let _ = cr.fill();
        let _ = cr.restore();
    }
}
