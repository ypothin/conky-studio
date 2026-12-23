//! Preview drawing: the Rust mirror of `data/layout.lua` (same
//! functions, same order). Any change to one must be carried over
//! to the other: the tests of `parity.rs` compare the two images.

mod calendar;
mod dial;
mod drives;
mod meters;
mod panel;
mod shapes;
mod weather;

use super::*;
use calendar::*;
use dial::*;
use drives::*;
pub(super) use meters::*;
pub(super) use panel::*;
pub(super) use shapes::*;
pub(super) use weather::*;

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
            Drawn::Drives(g) => draw_drives(cr, p, x, y, w, g),
        }
    }
}

/// Time shown in the preview: (hour, minute, second, day), the watchmakers' 10:09.
pub(super) const PREVIEW_TIME: (f64, f64, f64, &str) = (10.0, 9.0, 36.0, "12");

/// Draws a layout, with the sample values of the editor, into a PNG file:
/// preview of the theme in the gallery, without starting conky.
pub(crate) fn render_png(layout: &Layout, catalog: &[Block], path: &std::path::Path) -> Result<(), String> {
    // Room around the frame for the shadows of the blocks.
    const MARGIN: f64 = 12.0;
    let (w, h) = (f64::from(layout.width.max(1)), f64::from(layout.height.max(1)));
    let surface = cairo::ImageSurface::create(
        cairo::Format::ARgb32,
        (w + 2.0 * MARGIN) as i32,
        (h + 2.0 * MARGIN) as i32,
    )
    .map_err(|e| e.to_string())?;
    let cr = Context::new(&surface).map_err(|e| e.to_string())?;
    cr.translate(MARGIN, MARGIN);
    draw_layout(&cr, layout, catalog, &Backdrop::sample(layout));
    drop(cr);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // cairo's PNG support is not built in: the pixels go through a GDK texture.
    let (width, height, stride) = (surface.width(), surface.height(), surface.stride() as usize);
    let data = surface.take_data().map_err(|e| e.to_string())?;
    let texture = gdk::MemoryTexture::new(
        width,
        height,
        gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &glib::Bytes::from(&data[..]),
        stride,
    );
    texture.save_to_png(path).map_err(|e| e.to_string())
}
