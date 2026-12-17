//! Preview drawing: the Rust mirror of `data/layout.lua` (same
//! functions, same order). Any change to one must be carried over
//! to the other: the tests of `parity.rs` compare the two images.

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

/// Soft shadow around a block, only outside it (as `panel_shadow` in the Lua script).
fn panel_shadow(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let _ = cr.save();
    cr.set_fill_rule(cairo::FillRule::EvenOdd);
    cr.rectangle(x - 40.0, y - 40.0, w + 80.0, h + 80.0);
    rounded(cr, x, y, w, h, r);
    cr.clip();
    cr.set_fill_rule(cairo::FillRule::Winding);
    for i in 1..=10 {
        let i = f64::from(i);
        rounded(cr, x - i, y - i + 3.0, w + 2.0 * i, h + 2.0 * i, r + i);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.045 * (1.0 - i / 11.0));
        let _ = cr.fill();
    }
    let _ = cr.restore();
}

pub(super) fn draw_panel(cr: &Context, p: &Panel, backdrop: &Backdrop) {
    let (x, y, w, h) = (f64::from(p.x), f64::from(p.y), f64::from(p.width), f64::from(p.height));
    if p.shadow {
        panel_shadow(cr, x, y, w, h, p.radius);
    }
    if p.effect == Effect::Frosted {
        backdrop.draw(cr, p);
    }
    let bg2 = (!p.background2.is_empty()).then(|| layout::parse_rgba(&p.background2));
    if layout::parse_rgba(&p.background)[3] > 0.0 || bg2.is_some_and(|c| c[3] > 0.0) {
        rounded(cr, x, y, w, h, p.radius);
        match bg2 {
            Some(c2) => {
                let c1 = layout::parse_rgba(&p.background);
                let _ = cr.set_source(linear(0.0, y, 0.0, y + h, &[(0.0, c1, 1.0), (1.0, c2, 1.0)]));
            }
            None => source(cr, &p.background, 1.0),
        }
        let _ = cr.fill();
    }
    let s = p.effect_strength.clamp(0.0, 1.0);
    match p.effect {
        Effect::None => {}
        Effect::Neon => {
            let bc = layout::parse_rgba(&p.border);
            if bc[3] > 0.0 {
                let bw = p.border_width.max(1.0);
                for g in (1..=4).rev() {
                    rounded(cr, x + bw / 2.0, y + bw / 2.0, w - bw, h - bw, p.radius);
                    set(cr, bc, 0.12 * s);
                    cr.set_line_width(bw + f64::from(g) * 3.0);
                    let _ = cr.stroke();
                }
            }
        }
        Effect::Frosted => {
            rounded(cr, x + 0.5, y + 0.5, w - 1.0, h - 1.0, p.radius);
            let _ = cr.set_source(linear(
                0.0,
                y,
                0.0,
                y + h,
                &[(0.0, WHITE, 0.75 * s), (0.5, WHITE, 0.15 * s), (1.0, WHITE, 0.35 * s)],
            ));
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }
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

/// A whole layout, from the bottom layer up.
pub(super) fn draw_layout(cr: &Context, layout: &Layout, catalog: &[Block], backdrop: &Backdrop) {
    for panel in layout.panels.iter().filter(|p| !p.hidden) {
        draw_panel(cr, panel, backdrop);
        for e in panel.elements.iter().filter(|e| !e.hidden) {
            let Some(block) = catalog.iter().find(|b| b.id == e.kind) else {
                continue;
            };
            let mut abs = e.clone();
            abs.x += panel.x;
            abs.y += panel.y;
            draw_block(cr, &abs, &layout::geometry(e, block).0);
        }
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

/// Number of values kept by a graph of this width.
pub(super) fn graph_points(w: f64) -> usize {
    (w / 3.0).max(2.0) as usize
}

/// Sample history: value (0 to 1) at `t`, from 0 (oldest) to 1.
pub(super) fn graph_sample(t: f64) -> f64 {
    (0.4 + 0.25 * (t * 9.0).sin() + 0.15 * (t * 23.0).cos()).clamp(0.02, 1.0)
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
    let n = graph_points(w);
    let step = w / (n - 1) as f64;
    let pts: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let v = graph_sample(i as f64 / (n - 1) as f64);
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
            Drawn::Calendar(g) => draw_calendar(cr, p, x + g.cx, y + g.cy, g),
            Drawn::Weather(g) => draw_weather(cr, p, x, y, w, g),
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

/// Colours of the "Rings" face, outside in: day, hours, minutes, seconds.
const RINGS: [Rgba; 4] = [
    [0.36, 0.73, 0.66, 1.0],
    [0.92, 0.60, 0.0, 1.0],
    [0.57, 0.10, 0.49, 1.0],
    [0.89, 0.0, 0.11, 1.0],
];

/// "Rings" face (same drawing as `draw_rings_dial` in the Lua script):
/// arcs that fill clockwise from 12, and a plain face inside them.
fn draw_rings_dial(cr: &Context, p: &Placed, cx: f64, cy: f64, g: &layout::DialGeometry, angles: [f64; 4], day: &str) {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let r = g.r;
    let n = if g.seconds { 4 } else { 3 };
    let (t, gap) = (r * 0.075, r * 0.035);
    let (c, lc, ac, ac2) = (
        layout::parse_rgba(&p.colour),
        layout::parse_rgba(&p.label_colour),
        layout::parse_rgba(&p.accent),
        layout::parse_rgba(&p.style.accent2),
    );
    cr.set_line_cap(LineCap::Butt);
    cr.set_line_width(t);
    for k in 0..n {
        let rk = r - t / 2.0 - k as f64 * (t + gap);
        let colour = RINGS[k];
        set(cr, colour, 0.15);
        cr.new_sub_path();
        cr.arc(cx, cy, rk, 0.0, TAU);
        let _ = cr.stroke();
        let a = angles[k];
        if a > 0.5 {
            let (a0, a1) = (-FRAC_PI_2, -FRAC_PI_2 + a.to_radians());
            if p.style.glow {
                set(cr, colour, 0.25);
                cr.set_line_width(t + 6.0);
                cr.new_sub_path();
                cr.arc(cx, cy, rk, a0, a1);
                let _ = cr.stroke();
                cr.set_line_width(t);
            }
            set(cr, colour, 1.0);
            cr.new_sub_path();
            cr.arc(cx, cy, rk, a0, a1);
            let _ = cr.stroke();
        }
    }

    let rf = r - n as f64 * (t + gap) - gap;
    if g.fill {
        let pat = cairo::RadialGradient::new(cx, cy - rf * 0.35, rf * 0.05, cx, cy, rf);
        pat.add_color_stop_rgba(0.0, ac[0], ac[1], ac[2], 0.28 * ac[3]);
        pat.add_color_stop_rgba(1.0, ac2[0], ac2[1], ac2[2], 0.10 * ac2[3]);
        cr.new_sub_path();
        cr.arc(cx, cy, rf, 0.0, TAU);
        let _ = cr.set_source(&pat);
        let _ = cr.fill();
    }
    set(cr, c, 1.0);
    for q in 0..4 {
        if !(g.date && q == 1) {
            radial(
                cr,
                cx,
                cy,
                f64::from(q) * 90.0,
                rf * 0.88,
                rf * 0.72,
                (rf * 0.035).max(1.2),
                0.0,
            );
        }
    }
    if g.date {
        let (w, h) = (rf * 0.3, rf * 0.2);
        let x = cx + rf * 0.62 - w / 2.0;
        rounded(cr, x, cy - h / 2.0, w, h, rf * 0.04);
        set(cr, c, 0.12);
        let _ = cr.fill();
        font(cr, &p.font, h * 0.7, true);
        set(cr, c, 1.0);
        cr.move_to(x + (w - advance(cr, day)) / 2.0, cy + h * 0.25);
        let _ = cr.show_text(day);
    }
    if !g.label.is_empty() {
        font(cr, &p.font, g.label_size, false);
        set(cr, lc, 1.0);
        cr.move_to(cx - advance(cr, &g.label) / 2.0, cy + rf * 0.45);
        let _ = cr.show_text(&g.label);
    }
    cr.set_line_cap(LineCap::Round);
    set(cr, c, 1.0);
    radial(cr, cx, cy, angles[1], 0.0, rf * 0.45, (rf * 0.05).max(1.5), 0.0);
    radial(cr, cx, cy, angles[2], 0.0, rf * 0.7, (rf * 0.04).max(1.2), 0.0);
    disc(cr, cx, cy, (rf * 0.07).max(2.0));
    cr.set_line_cap(LineCap::Butt);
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
    let day24 = (hour + minute / 60.0) * 15.0;
    let (hour, minute, second) = (
        (hour % 12.0 + minute / 60.0 + second / 3600.0) * 30.0,
        (minute + second / 60.0) * 6.0,
        second * 6.0,
    );
    if g.face == "rings" {
        draw_rings_dial(cr, p, cx, cy, g, [day24, hour, minute, second], day);
        return;
    }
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

// ——— Calendar dial (same drawing as `draw_calendar_at` in the Lua script) ———

/// Short names of the months and weekdays (Monday first), as the Lua script
/// reads them: locale abbreviation, final dot removed, in capitals (ASCII
/// and accented Latin letters, à → À).
fn calendar_names() -> (Vec<String>, Vec<String>) {
    let upper = |c: char| match c {
        'à'..='þ' if c != '÷' => char::from_u32(c as u32 - 0x20).unwrap_or(c),
        _ => c.to_ascii_uppercase(),
    };
    let short = |month: i32, day: i32, fmt: &str| {
        glib::DateTime::from_local(2024, month, day, 12, 0, 0.0)
            .ok()
            .and_then(|d| d.format(fmt).ok())
            .map(|s| s.trim_end_matches('.').chars().map(upper).collect())
            .unwrap_or_default()
    };
    // 1 January 2024 was a Monday.
    (
        (1..=12).map(|m| short(m, 15, "%b")).collect(),
        (1..=7).map(|d| short(1, d, "%a")).collect(),
    )
}

/// Ring of segments between r0 and r1 (outside), segment `lit` (from 0) lit.
#[allow(clippy::too_many_arguments)]
fn calendar_ring(cr: &Context, p: &Placed, cx: f64, cy: f64, r0: f64, r1: f64, list: &[String], lit: usize) {
    let (c, lc, ac) = (
        layout::parse_rgba(&p.colour),
        layout::parse_rgba(&p.label_colour),
        layout::parse_rgba(&p.accent),
    );
    let n = list.len() as f64;
    let gap = ((r1 * 0.012).max(1.5) / r1).to_degrees();
    let step = 360.0 / n;
    let (mid, size) = ((r0 + r1) / 2.0, (r1 - r0) * 0.42);
    font(cr, &p.font, size, false);
    for (k, name) in list.iter().enumerate() {
        let (d0, d1) = (k as f64 * step + gap / 2.0, (k as f64 + 1.0) * step - gap / 2.0);
        let (a0, a1) = ((d0 - 90.0).to_radians(), (d1 - 90.0).to_radians());
        cr.new_sub_path();
        cr.arc(cx, cy, r1, a0, a1);
        cr.arc_negative(cx, cy, r0, a1, a0);
        cr.close_path();
        if k == lit {
            if p.style.glow {
                let _ = cr.save();
                set(cr, ac, 0.25);
                cr.set_line_width(6.0);
                let _ = cr.stroke_preserve();
                let _ = cr.restore();
            }
            set(cr, ac, 1.0);
        } else {
            set(cr, lc, 0.12);
        }
        let _ = cr.fill();
        let deg = (d0 + d1) / 2.0;
        let w = advance(cr, name);
        let _ = cr.save();
        cr.translate(cx, cy);
        if deg > 90.0 && deg < 270.0 {
            cr.rotate((deg + 180.0).to_radians());
            cr.move_to(-w / 2.0, mid + size * 0.35);
        } else {
            cr.rotate(deg.to_radians());
            cr.move_to(-w / 2.0, -mid + size * 0.35);
        }
        if k == lit {
            set(cr, c, 1.0);
        } else {
            set(cr, lc, 0.8);
        }
        let _ = cr.show_text(name);
        let _ = cr.restore();
    }
}

/// Date shown in the preview, with [`PREVIEW_TIME`]: December, a Saturday.
const PREVIEW_MONTH: usize = 12;
const PREVIEW_WEEKDAY: usize = 6;

fn draw_calendar(cr: &Context, p: &Placed, cx: f64, cy: f64, g: &layout::CalendarGeometry) {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let r = g.r;
    let (c, lc, ac, ac2) = (
        layout::parse_rgba(&p.colour),
        layout::parse_rgba(&p.label_colour),
        layout::parse_rgba(&p.accent),
        layout::parse_rgba(&p.style.accent2),
    );
    let (hour, min, sec, _) = PREVIEW_TIME;
    let (months, days) = calendar_names();
    cr.set_line_cap(LineCap::Butt);
    set(cr, lc, 0.35);
    for m in 0..60 {
        let long = m % 5 == 0;
        radial(
            cr,
            cx,
            cy,
            f64::from(m) * 6.0,
            r * if long { 0.85 } else { 0.865 },
            r * 0.9,
            (r * if long { 0.008 } else { 0.005 }).max(0.8),
            0.0,
        );
    }
    if g.seconds {
        font(cr, &p.font, r * 0.045, true);
        for (v, colour) in [(min, ac), (sec, ac2)] {
            let deg = v * 6.0;
            set(cr, colour, 1.0);
            radial(cr, cx, cy, deg, r * 0.84, r * 0.92, (r * 0.014).max(1.5), 0.0);
            let s = format!("{v:02}");
            let (x, y) = polar(cx, cy, r * 0.96, deg);
            cr.move_to(x - advance(cr, &s) / 2.0, y + r * 0.016);
            let _ = cr.show_text(&s);
        }
    }
    calendar_ring(cr, p, cx, cy, r * 0.71, r * 0.83, &months, PREVIEW_MONTH - 1);
    calendar_ring(cr, p, cx, cy, r * 0.59, r * 0.69, &days, PREVIEW_WEEKDAY - 1);

    let n = g.gauges.len() as f64;
    let lw = (r * 0.018).max(1.5);
    for (i, gd) in g.gauges.iter().enumerate() {
        let (gx, gy, gr) = (
            cx + (i as f64 + 1.0 - (n + 1.0) / 2.0) * r * 0.26,
            cy - r * 0.3,
            r * 0.095,
        );
        let frac = gd.sample.clamp(0.0, 1.0);
        cr.set_line_width(lw);
        set(cr, ac, 0.18);
        arc(cr, gx, gy, gr, 0.0, TAU);
        if frac > 0.0 {
            let colour = level(p, 100.0 * frac, ac);
            if p.style.glow {
                cr.set_line_width(lw + 5.0);
                set(cr, colour, 0.15);
                arc(cr, gx, gy, gr, -FRAC_PI_2, -FRAC_PI_2 + TAU * frac);
                cr.set_line_width(lw);
            }
            set(cr, colour, 1.0);
            arc(cr, gx, gy, gr, -FRAC_PI_2, -FRAC_PI_2 + TAU * frac);
        }
        font(cr, &p.font, r * 0.032, false);
        set(cr, lc, 1.0);
        cr.move_to(gx - advance(cr, &gd.label) / 2.0, gy - gr * 0.15);
        let _ = cr.show_text(&gd.label);
        font(cr, &p.font, r * 0.046, true);
        set(cr, c, 1.0);
        cr.move_to(gx - advance(cr, &gd.text_sample) / 2.0, gy + gr * 0.5);
        let _ = cr.show_text(&gd.text_sample);
    }

    let h = hour as i32;
    let time = if g.twelve {
        format!("{:02}:{:02}", (h + 11) % 12 + 1, min)
    } else {
        format!("{h:02}:{min:02}")
    };
    font(cr, &p.font, r * 0.2, false);
    let tw = advance(cr, &time);
    set(cr, c, 1.0);
    let ty = cy + r * if g.hours { 0.07 } else { 0.12 };
    cr.move_to(cx - tw / 2.0, ty);
    let _ = cr.show_text(&time);
    if g.twelve {
        let ampm = if h < 12 { "AM" } else { "PM" };
        font(cr, &p.font, r * 0.045, true);
        set(cr, lc, 1.0);
        cr.move_to(cx + tw / 2.0 + r * 0.015, ty);
        let _ = cr.show_text(ampm);
    }

    if g.hours {
        let (span, bh, bw) = (r * 0.62, r * 0.07, (r * 0.02).max(1.5));
        let step = span / 12.0;
        font(cr, &p.font, r * 0.026, false);
        for k in 0..24 {
            let (col, row) = (f64::from(k % 12), f64::from(k / 12));
            let x = cx - span / 2.0 + (col + 0.5) * step;
            let y = cy + r * 0.13 + row * r * 0.15;
            rounded(cr, x - bw / 2.0, y, bw, bh, bw / 2.0);
            set(cr, lc, 0.18);
            let _ = cr.fill();
            let f = if k < h {
                1.0
            } else if k == h {
                min / 60.0
            } else {
                0.0
            };
            if f > 0.0 {
                let fh = (bh * f).max(bw);
                rounded(cr, x - bw / 2.0, y + bh - fh, bw, fh, bw / 2.0);
                if k == h {
                    set(cr, ac2, 1.0);
                } else {
                    set(cr, ac, 0.85);
                }
                let _ = cr.fill();
            }
            let s = k.to_string();
            set(cr, lc, if k == h { 1.0 } else { 0.6 });
            cr.move_to(x - advance(cr, &s) / 2.0, y + bh + r * 0.04);
            let _ = cr.show_text(&s);
        }
    }
}

// ——— Weather (same drawing as `draw_weather_at` in the Lua script) ———

fn cloud_path(cr: &Context, cx: f64, cy: f64, w: f64) {
    use std::f64::consts::TAU;
    for (dx, dy, r) in [(-0.25, 0.05, 0.2), (0.02, -0.08, 0.28), (0.28, 0.07, 0.18)] {
        cr.new_sub_path();
        cr.arc(cx + dx * w, cy + dy * w, r * w, 0.0, TAU);
    }
    cr.rectangle(cx - 0.25 * w, cy, 0.53 * w, 0.25 * w);
}

fn sun(cr: &Context, ac2: Rgba, cx: f64, cy: f64, r: f64) {
    set(cr, ac2, 1.0);
    cr.set_line_cap(LineCap::Round);
    for k in 0..8 {
        radial(
            cr,
            cx,
            cy,
            f64::from(k) * 45.0,
            r * 1.4,
            r * 1.8,
            (r * 0.22).max(1.0),
            0.0,
        );
    }
    cr.set_line_cap(LineCap::Butt);
    disc(cr, cx, cy, r);
}

fn moon(cr: &Context, ac2: Rgba, cx: f64, cy: f64, r: f64) {
    cr.push_group();
    set(cr, ac2, 1.0);
    disc(cr, cx, cy, r);
    cr.set_operator(cairo::Operator::Clear);
    disc(cr, cx + r * 0.55, cy - r * 0.35, r * 0.85);
    cr.set_operator(cairo::Operator::Over);
    let _ = cr.pop_group_to_source();
    let _ = cr.paint();
}

fn weather_icon(cr: &Context, p: &Placed, kind: &str, day: bool, x: f64, y: f64, sz: f64) {
    let (c, lc, ac, ac2) = (
        layout::parse_rgba(&p.colour),
        layout::parse_rgba(&p.label_colour),
        layout::parse_rgba(&p.accent),
        layout::parse_rgba(&p.style.accent2),
    );
    match kind {
        "clear" => {
            if day {
                sun(cr, ac2, x + sz / 2.0, y + sz / 2.0, sz * 0.2);
            } else {
                moon(cr, ac2, x + sz / 2.0, y + sz / 2.0, sz * 0.32);
            }
            return;
        }
        "partly" => {
            if day {
                sun(cr, ac2, x + sz * 0.64, y + sz * 0.36, sz * 0.14);
            } else {
                moon(cr, ac2, x + sz * 0.64, y + sz * 0.34, sz * 0.22);
            }
            cloud_path(cr, x + sz * 0.44, y + sz * 0.56, sz * 0.72);
            set(cr, c, 0.95);
            let _ = cr.fill();
            return;
        }
        "cloudy" => {
            cloud_path(cr, x + sz * 0.62, y + sz * 0.38, sz * 0.55);
            set(cr, lc, 0.7);
            let _ = cr.fill();
            cloud_path(cr, x + sz * 0.44, y + sz * 0.52, sz * 0.8);
            set(cr, c, 0.95);
            let _ = cr.fill();
            return;
        }
        "wait" => {
            cloud_path(cr, x + sz * 0.5, y + sz * 0.45, sz * 0.85);
            set(cr, lc, 0.3);
            let _ = cr.fill();
            return;
        }
        _ => {}
    }
    let cy = if kind == "fog" { 0.34 } else { 0.4 };
    cloud_path(cr, x + sz * 0.5, y + sz * cy, sz * 0.85);
    set(cr, c, 0.95);
    let _ = cr.fill();
    cr.set_line_cap(LineCap::Round);
    cr.set_line_width((sz * 0.055).max(1.2));
    match kind {
        "rain" | "drizzle" => {
            set(cr, ac, 1.0);
            let len = if kind == "rain" { 0.2 } else { 0.07 };
            for k in 0..3 {
                let px = x + sz * (0.3 + f64::from(k) * 0.2);
                cr.move_to(px, y + sz * 0.7);
                cr.line_to(px - sz * len * 0.4, y + sz * (0.7 + len));
                let _ = cr.stroke();
            }
        }
        "snow" => {
            set(cr, c, 1.0);
            for k in 0..3 {
                let py = y + sz * if k == 1 { 0.86 } else { 0.76 };
                disc(cr, x + sz * (0.3 + f64::from(k) * 0.2), py, sz * 0.045);
            }
        }
        "storm" => {
            set(cr, ac2, 1.0);
            let pts = [
                (0.54, 0.6),
                (0.38, 0.8),
                (0.5, 0.8),
                (0.42, 0.98),
                (0.66, 0.72),
                (0.53, 0.72),
                (0.62, 0.6),
            ];
            for (i, (px, py)) in pts.iter().enumerate() {
                if i == 0 {
                    cr.move_to(x + sz * px, y + sz * py);
                } else {
                    cr.line_to(x + sz * px, y + sz * py);
                }
            }
            cr.close_path();
            let _ = cr.fill();
        }
        "fog" => {
            set(cr, lc, 0.8);
            for k in 0..3 {
                let py = y + sz * (0.66 + f64::from(k) * 0.12);
                let inset = f64::from(k % 2) * 0.08;
                cr.move_to(x + sz * (0.18 + inset), py);
                cr.line_to(x + sz * (0.82 - inset), py);
                let _ = cr.stroke();
            }
        }
        _ => {}
    }
    cr.set_line_cap(LineCap::Butt);
}

/// Weather shown in the preview: (kind, max, min) for today and the next days.
pub(super) const PREVIEW_DAYS: [(&str, f64, f64); 8] = [
    ("partly", 21.0, 12.0),
    ("clear", 23.0, 13.0),
    ("rain", 17.0, 11.0),
    ("cloudy", 16.0, 9.0),
    ("storm", 19.0, 12.0),
    ("snow", 2.0, -3.0),
    ("fog", 8.0, 4.0),
    ("drizzle", 12.0, 7.0),
];

fn draw_weather(cr: &Context, p: &Placed, x: f64, by: f64, w: f64, g: &layout::WeatherGeometry) {
    let (c, lc) = (layout::parse_rgba(&p.colour), layout::parse_rgba(&p.label_colour));
    let names: std::collections::HashMap<&str, String> = blocks::weather_kinds().into_iter().collect();
    let deg = |v: f64| format!("{}°", v.round() as i64);
    let wt = &g.weather;
    let s = g.s;
    let mut y = by + g.y;
    if wt.show_place {
        font(cr, &p.font, s * 0.95, true);
        set(cr, lc, 1.0);
        cr.move_to(x, y + s);
        let _ = cr.show_text(&wt.place);
        y += g.place_h;
    }
    let has_data = !wt.place.is_empty();
    let kind = if has_data { PREVIEW_DAYS[0].0 } else { "wait" };
    weather_icon(cr, p, kind, true, x, y, g.icon);
    let tx = x + g.icon + s * 0.8;
    font(cr, &p.font, g.icon * 0.5, false);
    set(cr, c, 1.0);
    let temp = if has_data { deg(18.0) } else { "—°".to_owned() };
    cr.move_to(tx, y + g.icon * 0.52);
    let _ = cr.show_text(&temp);
    font(cr, &p.font, s, false);
    set(cr, c, 0.9);
    cr.move_to(tx, y + g.icon * 0.52 + s * 1.5);
    let _ = cr.show_text(names.get(kind).map_or("", String::as_str));
    if has_data {
        // Details: highest / lowest of the day, humidity (drop), wind (lines).
        let (dy, ds) = (y + g.icon * 0.52 + s * 2.8, s * 0.85);
        let mut px = tx;
        let piece = |px: &mut f64, text: &str, colour: Rgba, bold: bool| {
            font(cr, &p.font, ds, bold);
            set(cr, colour, 1.0);
            cr.move_to(*px, dy);
            let _ = cr.show_text(text);
            *px += advance(cr, text);
        };
        let (_, max, min) = PREVIEW_DAYS[0];
        piece(&mut px, &deg(max), c, true);
        piece(&mut px, &format!(" / {}", deg(min)), lc, false);
        px += ds;
        let h = ds * 0.9;
        set(cr, layout::parse_rgba(&p.accent), 1.0);
        cr.move_to(px + h * 0.35, dy - h);
        cr.curve_to(px + h * 0.8, dy - h * 0.5, px + h * 0.75, dy, px + h * 0.35, dy);
        cr.curve_to(px - h * 0.05, dy, px - h * 0.1, dy - h * 0.5, px + h * 0.35, dy - h);
        let _ = cr.fill();
        px += h * 0.9;
        piece(&mut px, "64%", lc, false);
        px += ds;
        set(cr, lc, 1.0);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_width((h * 0.14).max(1.0));
        for (k, len) in [0.75, 1.0, 0.55].into_iter().enumerate() {
            let ly = dy - h + (k as f64 + 0.5) * h / 3.0;
            cr.move_to(px, ly);
            cr.line_to(px + h * len, ly);
            let _ = cr.stroke();
        }
        cr.set_line_cap(LineCap::Butt);
        px += h * 1.3;
        let wind = format!("12 {}", if wt.imperial { "mph" } else { "km/h" });
        piece(&mut px, &wind, lc, false);
    }
    if wt.days < 1 {
        return;
    }
    y += g.icon + s * 0.8;
    let n = f64::from(wt.days);
    let gap = s * 0.4;
    let tw = (w - gap * (n - 1.0)) / n;
    let th = s * 2.7 + g.day_icon;
    for k in 0..wt.days as usize {
        let d = PREVIEW_DAYS.get(k + 1).filter(|_| has_data);
        let tx0 = x + k as f64 * (tw + gap);
        rounded(cr, tx0, y, tw, th, (s * 0.7).min(10.0));
        set(cr, lc, 0.08);
        let _ = cr.fill();
        let cx = tx0 + tw / 2.0;
        // The day after the preview date (Saturday 12 December).
        let name = d
            .and_then(|_| glib::DateTime::from_local(2026, 12, 13 + k as i32, 12, 0, 0.0).ok())
            .and_then(|t| t.format("%a").ok())
            .map_or("—".to_owned(), |n| n.trim_end_matches('.').to_owned());
        font(cr, &p.font, s * 0.8, true);
        set(cr, lc, 1.0);
        cr.move_to(cx - advance(cr, &name) / 2.0, y + s * 1.1);
        let _ = cr.show_text(&name);
        weather_icon(
            cr,
            p,
            d.map_or("wait", |d| d.0),
            true,
            cx - g.day_icon / 2.0,
            y + s * 1.35,
            g.day_icon,
        );
        let (hi, lo) = d.map_or((String::new(), String::new()), |d| (deg(d.1), deg(d.2)));
        font(cr, &p.font, s * 0.85, true);
        let hw = advance(cr, &hi);
        font(cr, &p.font, s * 0.85, false);
        let lw = advance(cr, &lo);
        let sx = cx - (hw + lw + s * 0.4) / 2.0;
        font(cr, &p.font, s * 0.85, true);
        set(cr, c, 1.0);
        cr.move_to(sx, y + th - s * 0.55);
        let _ = cr.show_text(&hi);
        font(cr, &p.font, s * 0.85, false);
        set(cr, lc, 0.8);
        cr.move_to(sx + hw + s * 0.4, y + th - s * 0.55);
        let _ = cr.show_text(&lo);
    }
}
