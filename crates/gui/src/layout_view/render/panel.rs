//! A block: shadow, background, effect, border.

use super::*;

/// Soft shadow around a block, only outside it (as `panel_shadow` in the Lua script).
pub(in crate::layout_view) fn panel_shadow(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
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

pub(in crate::layout_view) fn draw_panel(cr: &Context, p: &Panel, backdrop: &Backdrop) {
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
