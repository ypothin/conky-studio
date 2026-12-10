//! Dessin de l'aperçu : le miroir en Rust de `data/layout.lua` (mêmes
//! fonctions, même ordre). Toute modification de l'un doit être reportée
//! dans l'autre.

use super::*;

/// Rectangle aux coins arrondis (même tracé que le script Lua).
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

/// Reflet brillant : dégradé blanc sur la moitié haute d'une forme.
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

// ——— Styles (mêmes règles que le script Lua) ———

pub(super) type Rgba = [f64; 4];

pub(super) fn mix(a: Rgba, b: Rgba, t: f64) -> Rgba {
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t)
}

pub(super) fn set(cr: &Context, c: Rgba, alpha: f64) {
    cr.set_source_rgba(c[0], c[1], c[2], c[3] * alpha);
}

/// Couleur selon le niveau, si l'élément le demande.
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
    /// Images de l'aperçu, chargées une fois (`None` : illisible).
    static IMAGES: RefCell<std::collections::HashMap<String, Option<gtk::gdk_pixbuf::Pixbuf>>> = RefCell::default();
}

/// Image d'un élément, étirée à sa taille ; un cadre pointillé si elle est illisible.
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
        }
    }
}
