//! Weather card (same drawing as `draw_weather_at` in the Lua script).

use super::*;

pub(in crate::layout_view) fn cloud_path(cr: &Context, cx: f64, cy: f64, w: f64) {
    use std::f64::consts::TAU;
    for (dx, dy, r) in [(-0.25, 0.05, 0.2), (0.02, -0.08, 0.28), (0.28, 0.07, 0.18)] {
        cr.new_sub_path();
        cr.arc(cx + dx * w, cy + dy * w, r * w, 0.0, TAU);
    }
    cr.rectangle(cx - 0.25 * w, cy, 0.53 * w, 0.25 * w);
}

pub(in crate::layout_view) fn sun(cr: &Context, ac2: Rgba, cx: f64, cy: f64, r: f64) {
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

pub(in crate::layout_view) fn moon(cr: &Context, ac2: Rgba, cx: f64, cy: f64, r: f64) {
    cr.push_group();
    set(cr, ac2, 1.0);
    disc(cr, cx, cy, r);
    cr.set_operator(cairo::Operator::Clear);
    disc(cr, cx + r * 0.55, cy - r * 0.35, r * 0.85);
    cr.set_operator(cairo::Operator::Over);
    let _ = cr.pop_group_to_source();
    let _ = cr.paint();
}

pub(in crate::layout_view) fn weather_icon(cr: &Context, p: &Placed, kind: &str, day: bool, x: f64, y: f64, sz: f64) {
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
pub(in crate::layout_view) const PREVIEW_DAYS: [(&str, f64, f64); 8] = [
    ("partly", 21.0, 12.0),
    ("clear", 23.0, 13.0),
    ("rain", 17.0, 11.0),
    ("cloudy", 16.0, 9.0),
    ("storm", 19.0, 12.0),
    ("snow", 2.0, -3.0),
    ("fog", 8.0, 4.0),
    ("drizzle", 12.0, 7.0),
];

pub(in crate::layout_view) fn draw_weather(
    cr: &Context,
    p: &Placed,
    x: f64,
    by: f64,
    w: f64,
    g: &layout::WeatherGeometry,
) {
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
