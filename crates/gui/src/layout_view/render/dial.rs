//! Analog clocks (same drawing as `draw_dial_at` in the Lua script).

use super::*;

/// A hand pointing at `deg`: `len` ahead of the center, `tail` behind it.
#[allow(clippy::too_many_arguments)]
pub(in crate::layout_view) fn hand(
    cr: &Context,
    cx: f64,
    cy: f64,
    deg: f64,
    len: f64,
    w: f64,
    tail: f64,
    shape: &str,
    c: Rgba,
    shadow: bool,
) {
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

/// Colours of the "Rings" face, outside in: day, hours, minutes, seconds.
pub(in crate::layout_view) const RINGS: [Rgba; 4] = [
    [0.36, 0.73, 0.66, 1.0],
    [0.92, 0.60, 0.0, 1.0],
    [0.57, 0.10, 0.49, 1.0],
    [0.89, 0.0, 0.11, 1.0],
];

/// "Rings" face (same drawing as `draw_rings_dial` in the Lua script):
/// arcs that fill clockwise from 12, and a plain face inside them.
pub(in crate::layout_view) fn draw_rings_dial(
    cr: &Context,
    p: &Placed,
    cx: f64,
    cy: f64,
    g: &layout::DialGeometry,
    angles: [f64; 4],
    day: &str,
) {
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

pub(in crate::layout_view) fn draw_dial(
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
