//! Shapes, colours and text shared by all the drawings.

use super::*;

/// Rounded rectangle (same path as the Lua script).
pub(in crate::layout_view) fn rounded(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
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

pub(in crate::layout_view) const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];

/// Glossy highlight: white gradient on the top half of a shape.
pub(in crate::layout_view) fn gloss(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64, strength: f64) {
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

pub(in crate::layout_view) fn source(cr: &Context, colour: &str, alpha: f64) {
    let [r, g, b, a] = layout::parse_rgba(colour);
    cr.set_source_rgba(r, g, b, a * alpha);
}

pub(in crate::layout_view) fn font(cr: &Context, family: &str, size: f64, bold: bool) {
    let weight = if bold { FontWeight::Bold } else { FontWeight::Normal };
    cr.select_font_face(family, FontSlant::Normal, weight);
    cr.set_font_size(size);
}

pub(in crate::layout_view) fn advance(cr: &Context, s: &str) -> f64 {
    cr.text_extents(s).map_or(0.0, |e| e.x_advance())
}

pub(in crate::layout_view) type Rgba = [f64; 4];

pub(in crate::layout_view) fn mix(a: Rgba, b: Rgba, t: f64) -> Rgba {
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t)
}

pub(in crate::layout_view) fn set(cr: &Context, c: Rgba, alpha: f64) {
    cr.set_source_rgba(c[0], c[1], c[2], c[3] * alpha);
}

pub(in crate::layout_view) fn linear(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    stops: &[(f64, Rgba, f64)],
) -> cairo::LinearGradient {
    let g = cairo::LinearGradient::new(x0, y0, x1, y1);
    for (at, c, alpha) in stops {
        g.add_color_stop_rgba(*at, c[0], c[1], c[2], c[3] * alpha);
    }
    g
}

pub(in crate::layout_view) fn halo(cr: &Context, c: Rgba, shape: impl Fn(f64)) {
    for g in [3.0, 2.0, 1.0] {
        shape(g * 1.5);
        set(cr, c, 0.07);
        let _ = cr.fill();
    }
}

pub(in crate::layout_view) fn arc(cr: &Context, cx: f64, cy: f64, r: f64, from: f64, to: f64) {
    cr.new_sub_path();
    cr.arc(cx, cy, r, from, to);
    let _ = cr.stroke();
}

pub(in crate::layout_view) fn polar(cx: f64, cy: f64, r: f64, deg: f64) -> (f64, f64) {
    let a = deg.to_radians();
    (cx + r * a.sin(), cy - r * a.cos())
}

/// Straight stroke along the radius at `deg`, from r0 to r1, shifted by dx.
#[allow(clippy::too_many_arguments)]
pub(in crate::layout_view) fn radial(cr: &Context, cx: f64, cy: f64, deg: f64, r0: f64, r1: f64, w: f64, dx: f64) {
    let _ = cr.save();
    cr.translate(cx, cy);
    cr.rotate(deg.to_radians());
    cr.set_line_width(w);
    cr.move_to(dx, -r0);
    cr.line_to(dx, -r1);
    let _ = cr.stroke();
    let _ = cr.restore();
}

pub(in crate::layout_view) fn disc(cr: &Context, cx: f64, cy: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
    let _ = cr.fill();
}
