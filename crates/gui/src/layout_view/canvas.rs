//! The drawing area: the widget frame, the selection and its handles, the mouse.

use super::*;

/// Margin around the frame in the preview.
const PAD: f64 = 24.0;

/// Distance (screen pixels) under which a dragged block or element
/// sticks to the centre of its frame or block, while the guides are shown.
const MAGNET: f64 = 6.0;

impl LayoutView {
    pub(super) fn draw(&self, cr: &Context, aw: f64, ah: f64) {
        let layout = self.layout.borrow();
        let (fw, fh) = (f64::from(layout.width.max(1)), f64::from(layout.height.max(1)));
        let z = ((aw - 2.0 * PAD) / fw).min((ah - 2.0 * PAD) / fh).clamp(0.05, 2.0);
        let (ox, oy) = (((aw - fw * z) / 2.0).max(PAD / 2.0), PAD);
        self.view.set((ox, oy, z));

        let _ = cr.save();
        cr.translate(ox, oy);
        cr.scale(z, z);
        // Widget frame, with a light grid.
        cr.set_source_rgba(0.08, 0.08, 0.09, 1.0);
        cr.rectangle(0.0, 0.0, fw, fh);
        let _ = cr.fill();
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.05);
        let mut gx = 20.0;
        while gx < fw {
            cr.rectangle(gx, 0.0, 1.0 / z, fh);
            gx += 20.0;
        }
        let mut gy = 20.0;
        while gy < fh {
            cr.rectangle(0.0, gy, fw, 1.0 / z);
            gy += 20.0;
        }
        let _ = cr.fill();

        if layout.panels.is_empty() {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.5);
            font(cr, "Sans", 14.0, false);
            let hint = tr!("Add a block, then elements inside it");
            let w = advance(cr, &hint);
            cr.move_to(((fw - w) / 2.0).max(4.0), fh / 2.0);
            let _ = cr.show_text(&hint);
        }

        let blue = |cr: &Context| cr.set_source_rgba(0.21, 0.52, 0.89, 1.0);
        let sel = self.selected.get();
        for (pi, panel) in layout.panels.iter().enumerate() {
            // Hidden: only its outline, while it is in use.
            if panel.hidden && sel.map(Sel::panel) != Some(pi) {
                continue;
            }
            if !panel.hidden {
                draw_panel(cr, panel, &self.backdrop);
            }
            for e in panel.elements.iter().filter(|e| !e.hidden && !panel.hidden) {
                let Some(block) = self.block(&e.kind) else { continue };
                let mut abs = e.clone();
                abs.x += panel.x;
                abs.y += panel.y;
                draw_block(cr, &abs, &layout::geometry(e, block).0);
            }
            let (x, y, w, h) = (
                f64::from(panel.x),
                f64::from(panel.y),
                f64::from(panel.width),
                f64::from(panel.height),
            );
            // Block outline: solid and with a handle if it is selected.
            if sel == Some(Sel::Panel(pi)) {
                blue(cr);
                cr.set_line_width(2.0 / z);
                cr.rectangle(x - 1.0, y - 1.0, w + 2.0, h + 2.0);
                let _ = cr.stroke();
                let s = 10.0 / z;
                cr.rectangle(x + w - s / 2.0, y + h - s / 2.0, s, s);
                let _ = cr.fill();
            } else {
                cr.set_source_rgba(1.0, 1.0, 1.0, if sel.map(Sel::panel) == Some(pi) { 0.5 } else { 0.2 });
                cr.set_line_width(1.0 / z);
                cr.set_dash(&[5.0 / z, 4.0 / z], 0.0);
                cr.rectangle(x - 1.0, y - 1.0, w + 2.0, h + 2.0);
                let _ = cr.stroke();
                cr.set_dash(&[], 0.0);
            }
            if let Some(Sel::Element(spi, ei)) = sel
                && spi == pi
                && let Some(e) = panel.elements.get(ei)
            {
                let (ex, ey, ew, eh) = (
                    x + f64::from(e.x),
                    y + f64::from(e.y),
                    f64::from(e.width),
                    self.height(e),
                );
                blue(cr);
                cr.set_line_width(2.0 / z);
                cr.rectangle(ex - 2.0, ey - 2.0, ew + 4.0, eh + 4.0);
                let _ = cr.stroke();
                let s = 8.0 / z;
                // Width only (right edge) and proportional (corner).
                cr.rectangle(ex + ew + 2.0 - s / 2.0, ey + eh / 2.0 - s, s, 2.0 * s);
                let c = 10.0 / z;
                cr.rectangle(ex + ew + 2.0 - c / 2.0, ey + eh + 2.0 - c / 2.0, c, c);
                let _ = cr.fill();
            }
        }
        if self.guides_button.is_active() {
            self.draw_guides(cr, &layout, z);
        }
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.3);
        cr.set_line_width(1.0 / z);
        cr.rectangle(0.0, 0.0, fw, fh);
        let _ = cr.stroke();
        let _ = cr.restore();
    }

    /// Centre lines of the frame and of the block in use; a line turns solid
    /// when the selection sits exactly on it.
    pub(super) fn draw_guides(&self, cr: &Context, layout: &Layout, z: f64) {
        cr.set_line_width(1.0 / z);
        for guide in layout.guides(self.selected.get(), &self.catalog) {
            if guide.centred {
                cr.set_source_rgba(0.93, 0.27, 0.6, 0.95);
                cr.set_dash(&[], 0.0);
            } else {
                cr.set_source_rgba(0.93, 0.27, 0.6, 0.45);
                cr.set_dash(&[6.0 / z, 4.0 / z], 0.0);
            }
            cr.move_to(guide.from.0, guide.from.1);
            cr.line_to(guide.to.0, guide.to.1);
            let _ = cr.stroke();
        }
        cr.set_dash(&[], 0.0);
    }

    /// What lies under the point (frame coordinates), handles included.
    pub(super) fn hit(&self, x: f64, y: f64) -> Option<(Sel, Drag)> {
        let zoom = self.view.get().2;
        self.layout
            .borrow()
            .hit((x, y), zoom, self.selected.get(), &self.catalog)
    }

    pub(super) fn drag_begin(self: &Rc<Self>, x: f64, y: f64) {
        let (ox, oy, z) = self.view.get();
        let (sel, drag) = self.hit((x - ox) / z, (y - oy) / z).unzip();
        let previous = self.selected.replace(sel);
        self.drag.replace(drag);
        self.area.queue_draw();
        if previous != sel {
            self.rebuild();
        }
    }

    pub(super) fn drag_update(&self, dx: f64, dy: f64) {
        let z = self.view.get().2;
        // Pull towards the centre, only while the guides show it.
        let magnet = self.guides_button.is_active().then_some(MAGNET / z);
        let moved = match (self.selected.get(), &*self.drag.borrow()) {
            (Some(sel), Some(drag)) => {
                let delta = (dx / z, dy / z);
                self.layout.borrow_mut().drag(sel, drag, delta, magnet, &self.catalog)
            }
            _ => false,
        };
        if moved {
            self.changed();
        }
    }
}
