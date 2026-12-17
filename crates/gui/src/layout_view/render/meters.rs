//! Bars, graphs and ring gauges.

use super::*;

/// Colour by level, if the element asks for it.
pub(in crate::layout_view) fn level(p: &Placed, pct: f64, default: Rgba) -> Rgba {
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

pub(in crate::layout_view) fn draw_bar(cr: &Context, p: &Placed, x: f64, y: f64, w: f64, h: f64, frac: f64) {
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
pub(in crate::layout_view) fn graph_points(w: f64) -> usize {
    (w / 3.0).max(2.0) as usize
}

/// Sample history: value (0 to 1) at `t`, from 0 (oldest) to 1.
pub(in crate::layout_view) fn graph_sample(t: f64) -> f64 {
    (0.4 + 0.25 * (t * 9.0).sin() + 0.15 * (t * 23.0).cos()).clamp(0.02, 1.0)
}

pub(in crate::layout_view) fn draw_graph(cr: &Context, p: &Placed, x: f64, y: f64, w: f64, h: f64) {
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

pub(in crate::layout_view) fn draw_ring(cr: &Context, p: &Placed, cx: f64, cy: f64, g: &layout::RingGeometry) {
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
