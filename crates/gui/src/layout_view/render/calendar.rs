//! Calendar dial (same drawing as `draw_calendar_at` in the Lua script).

use super::*;

/// Short names of the months and weekdays (Monday first), as the Lua script
/// reads them: locale abbreviation, final dot removed, in capitals (ASCII
/// and accented Latin letters, à → À).
pub(in crate::layout_view) fn calendar_names() -> (Vec<String>, Vec<String>) {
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
pub(in crate::layout_view) fn calendar_ring(
    cr: &Context,
    p: &Placed,
    cx: f64,
    cy: f64,
    r0: f64,
    r1: f64,
    list: &[String],
    lit: usize,
) {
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
pub(in crate::layout_view) const PREVIEW_MONTH: usize = 12;

pub(in crate::layout_view) const PREVIEW_WEEKDAY: usize = 6;

pub(in crate::layout_view) fn draw_calendar(cr: &Context, p: &Placed, cx: f64, cy: f64, g: &layout::CalendarGeometry) {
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
        set(cr, lc, 1.0);
        if g.icons {
            gauge_icon(cr, gd.icon, gx, gy - gr * 0.38, gr * 0.3, (gr * 0.075).max(1.0));
        } else {
            font(cr, &p.font, r * 0.032, false);
            cr.move_to(gx - advance(cr, &gd.label) / 2.0, gy - gr * 0.15);
            let _ = cr.show_text(&gd.label);
        }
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
                let (colour, alpha) = if k == h { (ac2, 1.0) } else { (ac, 0.85) };
                if g.gradient {
                    let pat = linear(0.0, y + bh, 0.0, y, &[(0.0, colour, alpha), (1.0, colour, 0.2)]);
                    let _ = cr.set_source(&pat);
                } else {
                    set(cr, colour, alpha);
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

/// Icon of a small gauge (same drawing as `gauge_icon` in the Lua script),
/// centered on (x, y), `u` half its height, in the current colour.
pub(in crate::layout_view) fn gauge_icon(cr: &Context, kind: &str, x: f64, y: f64, u: f64, lw: f64) {
    use std::f64::consts::{PI, TAU};
    let ellipse = |cy: f64, rx: f64, ry: f64, a0: f64, a1: f64| {
        let _ = cr.save();
        cr.translate(x, cy);
        cr.scale(rx, ry);
        cr.new_sub_path();
        cr.arc(0.0, 0.0, 1.0, a0, a1);
        let _ = cr.restore();
    };
    let line = |x0: f64, y0: f64, x1: f64, y1: f64| {
        cr.move_to(x0, y0);
        cr.line_to(x1, y1);
    };
    cr.set_line_width(lw);
    match kind {
        "disk" => {
            let (w, e) = (u * 0.8, u * 0.28);
            let (top, bottom) = (y - u + e, y + u - e);
            ellipse(top, w, e, 0.0, TAU);
            ellipse(y, w, e, 0.0, PI);
            ellipse(bottom, w, e, 0.0, PI);
            line(x - w, top, x - w, bottom);
            line(x + w, top, x + w, bottom);
            let _ = cr.stroke();
        }
        "memory" => {
            cr.rectangle(x - u, y - u * 0.45, u * 2.0, u * 0.8);
            for k in [-0.6, -0.2, 0.2, 0.6] {
                line(x + k * u, y + u * 0.35, x + k * u, y + u * 0.8);
            }
            let _ = cr.stroke();
        }
        "temp" => {
            rounded(cr, x - u * 0.22, y - u, u * 0.44, u * 1.3, u * 0.22);
            let _ = cr.stroke();
            disc(cr, x, y + u * 0.55, u * 0.4);
        }
        "battery" => {
            rounded(cr, x - u * 0.55, y - u * 0.75, u * 1.1, u * 1.6, u * 0.12);
            let _ = cr.stroke();
            cr.rectangle(x - u * 0.22, y - u, u * 0.44, u * 0.2);
            cr.rectangle(x - u * 0.32, y + u * 0.05, u * 0.64, u * 0.5);
            let _ = cr.fill();
        }
        _ => {
            cr.rectangle(x - u * 0.55, y - u * 0.55, u * 1.1, u * 1.1);
            for k in [-0.25, 0.25] {
                line(x + k * u, y - u * 0.55, x + k * u, y - u * 0.9);
                line(x + k * u, y + u * 0.55, x + k * u, y + u * 0.9);
                line(x - u * 0.55, y + k * u, x - u * 0.9, y + k * u);
                line(x + u * 0.55, y + k * u, x + u * 0.9, y + k * u);
            }
            let _ = cr.stroke();
            cr.rectangle(x - u * 0.25, y - u * 0.25, u * 0.5, u * 0.5);
            let _ = cr.fill();
        }
    }
}
