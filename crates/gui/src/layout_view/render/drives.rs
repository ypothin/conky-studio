//! List of the disks, with the sample `df` of the preview (`draw_drives` in
//! `data/layout.lua`).

use super::*;
use conky_studio_core::blocks::{self, SAMPLE_DF};
use conky_studio_core::layout::DrivesGeometry;

pub(super) fn draw_drives(cr: &Context, p: &Placed, x: f64, y: f64, w: f64, g: &DrivesGeometry) {
    let d = &g.drives;
    let shown: Vec<_> = blocks::parse_df(SAMPLE_DF)
        .into_iter()
        .filter(|drive| drive.external || !d.external_only)
        .take(d.rows as usize)
        .collect();
    let text = |cr: &Context, p: &Placed, y: f64, label: String, value: String| {
        let line = Drawn::Text {
            y,
            size: g.s,
            bold: false,
            label_sample: label.clone(),
            label,
            value: value.clone(),
            sample: value,
            rule: false,
            anchor: 0.0,
        };
        draw_block(cr, p, &[line]);
    };
    if shown.is_empty() {
        text(cr, p, g.y + g.s, d.none.clone(), String::new());
        return;
    }
    for (i, drive) in shown.iter().enumerate() {
        let top = g.y + i as f64 * g.row_h;
        let name = blocks::drive_name(&drive.mount, &d.system);
        let mut tp = p.clone();
        if d.mark && drive.external {
            // Dot of the accent colour, the name after it.
            let shift = (g.s * 0.7 + 0.5).floor() as u32;
            source(cr, &p.accent, 1.0);
            cr.arc(
                x + g.s * 0.25,
                y + top + g.s * 0.65,
                g.s * 0.22,
                0.0,
                2.0 * std::f64::consts::PI,
            );
            let _ = cr.fill();
            tp.x += shift as i32;
            tp.width = tp.width.saturating_sub(shift);
        }
        let value = format!(
            "{} / {}",
            blocks::format_kib(drive.used_kib),
            blocks::format_kib(drive.size_kib)
        );
        text(cr, &tp, top + g.s, name, value);
        if d.bars {
            draw_bar(
                cr,
                p,
                x,
                y + top + g.s * 1.55,
                w,
                g.bar_h,
                f64::from(drive.percent) / 100.0,
            );
        }
    }
}
