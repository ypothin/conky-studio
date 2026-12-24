//! Zoom and panning of the frame: Ctrl + wheel or pinch around the pointer,
//! Ctrl + drag, the wheel or the middle button to move around, buttons over the canvas, and the
//! position of the pointer in widget pixels.

use super::*;

/// Margin around the frame in the preview.
pub(super) const PAD: f64 = 24.0;
/// Scale limits (1.0: one widget pixel per screen pixel).
const MIN_ZOOM: f64 = 0.05;
const MAX_ZOOM: f64 = 32.0;
/// From this scale on, each widget pixel is outlined.
pub(super) const PIXEL_GRID: f64 = 8.0;
/// One step of the buttons and shortcuts.
const STEP: f64 = 1.25;

thread_local! {
    /// Where the zoom bar was moved (margins from the bottom-right corner),
    /// shared by every editor of the session.
    static BAR_PLACE: Cell<(i32, i32)> = const { Cell::new((12, 12)) };
}

/// What the user chose: the frame fitted to the area, or a scale and the
/// position of the frame in the area.
#[derive(Clone, Copy, Default)]
pub(super) enum Zoom {
    #[default]
    Fit,
    Scale {
        z: f64,
        origin: (f64, f64),
    },
}

/// Buttons over the canvas.
pub(super) struct ZoomBar {
    pub widget: gtk::Box,
    level: gtk::Button,
    pointer: gtk::Label,
}

impl ZoomBar {
    pub fn new() -> ZoomBar {
        let widget = gtk::Box::builder()
            .spacing(2)
            .halign(gtk::Align::End)
            .valign(gtk::Align::End)
            .margin_end(BAR_PLACE.get().0)
            .margin_bottom(BAR_PLACE.get().1)
            .css_classes(["osd", "toolbar", "zoom-bar"])
            .build();
        let pointer = gtk::Label::builder()
            .css_classes(["caption", "numeric", "dim-label"])
            .width_chars(13)
            .visible(false)
            .margin_start(6)
            .margin_end(4)
            .build();
        let level = gtk::Button::builder()
            .css_classes(["flat", "numeric"])
            .tooltip_text(tr!("Actual size (Ctrl+1)"))
            .width_request(64)
            .build();
        ZoomBar { widget, level, pointer }
    }
}

/// Scale that fits the whole frame in the area.
pub(super) fn fit(aw: f64, ah: f64, fw: f64, fh: f64) -> f64 {
    ((aw - 2.0 * PAD) / fw).min((ah - 2.0 * PAD) / fh).clamp(MIN_ZOOM, 2.0)
}

/// Origin of the frame in the area: centred on an axis where it fits, else
/// where the user moved it, without leaving more than a margin empty.
pub(super) fn origin(zoom: Zoom, aw: f64, ah: f64, fw: f64, fh: f64) -> (f64, f64, f64) {
    match zoom {
        Zoom::Fit => {
            let z = fit(aw, ah, fw, fh);
            (((aw - fw * z) / 2.0).max(PAD / 2.0), PAD, z)
        }
        Zoom::Scale { z, origin: (x, y) } => {
            let (w, h) = (fw * z, fh * z);
            let ox = if w + 2.0 * PAD <= aw {
                (aw - w) / 2.0
            } else {
                x.clamp(aw - w - PAD, PAD)
            };
            let oy = if h + 2.0 * PAD <= ah {
                PAD
            } else {
                y.clamp(ah - h - PAD, PAD)
            };
            (ox, oy, z)
        }
    }
}

/// The bar follows the mouse, dragged by its handle.
fn move_with_mouse(overlay: &gtk::Overlay, bar: &gtk::Box, handle: &gtk::Image) {
    let drag = gtk::GestureDrag::new();
    drag.set_propagation_phase(gtk::PropagationPhase::Capture);
    let start = Rc::new(Cell::new((0, 0)));
    let (b, h, s) = (bar.clone(), handle.clone(), start.clone());
    drag.connect_drag_begin(move |g, x, y| {
        let on_handle = b.pick(x, y, gtk::PickFlags::DEFAULT).as_ref() == Some(h.upcast_ref());
        if !on_handle {
            g.set_state(gtk::EventSequenceState::Denied);
            return;
        }
        g.set_state(gtk::EventSequenceState::Claimed);
        s.set((b.margin_end(), b.margin_bottom()));
    });
    let (b, o) = (bar.clone(), overlay.clone());
    drag.connect_drag_update(move |_, dx, dy| {
        let (end, bottom) = start.get();
        let room_x = (o.width() - b.width()).max(0);
        let room_y = (o.height() - b.height()).max(0);
        let place = (
            (end - dx.round() as i32).clamp(0, room_x),
            (bottom - dy.round() as i32).clamp(0, room_y),
        );
        b.set_margin_end(place.0);
        b.set_margin_bottom(place.1);
        BAR_PLACE.set(place);
    });
    bar.add_controller(drag);
}

impl LayoutView {
    /// The canvas with its zoom buttons, and the mouse and touchpad controls.
    pub(super) fn zoomable(self: &Rc<Self>) -> gtk::Overlay {
        let overlay = gtk::Overlay::builder().child(&self.area).build();
        let bar = &self.zoom_bar;
        let out = gtk::Button::builder()
            .icon_name("zoom-out-symbolic")
            .tooltip_text(tr!("Zoom out (Ctrl+−)"))
            .css_classes(["flat"])
            .build();
        let into = gtk::Button::builder()
            .icon_name("zoom-in-symbolic")
            .tooltip_text(tr!("Zoom in (Ctrl++, or Ctrl + wheel)"))
            .css_classes(["flat"])
            .build();
        let fit = gtk::Button::builder()
            .icon_name("zoom-fit-best-symbolic")
            .tooltip_text(tr!("Fit to the window (Ctrl+0)"))
            .css_classes(["flat"])
            .build();
        let handle = gtk::Image::builder()
            .icon_name("list-drag-handle-symbolic")
            .css_classes(["drag-handle"])
            .cursor(&gdk::Cursor::from_name("grab", None).expect("cursor"))
            .tooltip_text(tr!("Drag to move the zoom bar"))
            .build();
        bar.widget.append(&handle);
        bar.widget.append(&bar.pointer);
        bar.widget.append(&out);
        bar.widget.append(&bar.level);
        bar.widget.append(&into);
        bar.widget.append(&fit);
        overlay.add_overlay(&bar.widget);
        move_with_mouse(&overlay, &bar.widget, &handle);

        for (button, action) in [(&out, 0), (&into, 1), (&fit, 2), (&bar.level, 3)] {
            let weak = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(v) = weak.upgrade() {
                    match action {
                        0 => v.zoom_by(1.0 / STEP, None),
                        1 => v.zoom_by(STEP, None),
                        2 => v.zoom_fit(),
                        _ => v.zoom_to(1.0, None),
                    }
                }
            });
        }

        // Pointer: its position, for zooming around it.
        let motion = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            if let Some(v) = weak.upgrade() {
                v.pointer.set(Some((x, y)));
                v.show_pointer();
            }
        });
        let weak = Rc::downgrade(self);
        motion.connect_leave(move |_| {
            if let Some(v) = weak.upgrade() {
                v.pointer.set(None);
                v.show_pointer();
            }
        });
        self.area.add_controller(motion);

        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
        let weak = Rc::downgrade(self);
        scroll.connect_scroll(move |c, dx, dy| {
            let Some(v) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let wheel = c.unit() == gdk::ScrollUnit::Wheel;
            if c.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) {
                let factor = if wheel { 1.2_f64.powf(-dy) } else { 1.01_f64.powf(-dy) };
                v.zoom_by(factor, v.pointer.get());
                return glib::Propagation::Stop;
            }
            let speed = if wheel { 40.0 } else { 1.0 };
            if v.pan_by(-dx * speed, -dy * speed) {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        self.area.add_controller(scroll);

        // Pinch on a touchpad or a touch screen.
        let pinch = gtk::GestureZoom::new();
        let start = Rc::new(Cell::new(1.0));
        let weak = Rc::downgrade(self);
        let s = start.clone();
        pinch.connect_begin(move |_, _| {
            if let Some(v) = weak.upgrade() {
                s.set(v.view.get().2);
            }
        });
        let weak = Rc::downgrade(self);
        pinch.connect_scale_changed(move |g, scale| {
            if let Some(v) = weak.upgrade() {
                v.zoom_to(start.get() * scale, g.bounding_box_center());
            }
        });
        self.area.add_controller(pinch);

        // Middle button: moves the view, like Ctrl + drag.
        let pan = gtk::GestureDrag::builder().button(gdk::BUTTON_MIDDLE).build();
        let weak = Rc::downgrade(self);
        pan.connect_drag_begin(move |_, _, _| {
            if let Some(v) = weak.upgrade() {
                v.pan_begin();
            }
        });
        let weak = Rc::downgrade(self);
        pan.connect_drag_update(move |_, dx, dy| {
            if let Some(v) = weak.upgrade() {
                v.pan_update(dx, dy);
            }
        });
        let weak = Rc::downgrade(self);
        pan.connect_drag_end(move |_, _, _| {
            if let Some(v) = weak.upgrade() {
                v.pan_end();
            }
        });
        self.area.add_controller(pan);

        self.show_level();
        overlay
    }

    /// Start of a move of the view (Ctrl + drag, middle button).
    pub(super) fn pan_begin(&self) {
        let (ox, oy, z) = self.view.get();
        self.zoom.set(Zoom::Scale { z, origin: (ox, oy) });
        self.panning.set(Some((ox, oy)));
        self.area.set_cursor_from_name(Some("grabbing"));
    }

    pub(super) fn pan_update(&self, dx: f64, dy: f64) {
        let (Some((x, y)), Zoom::Scale { z, .. }) = (self.panning.get(), self.zoom.get()) else {
            return;
        };
        self.zoom.set(Zoom::Scale {
            z,
            origin: (x + dx, y + dy),
        });
        self.update_view();
        self.area.queue_draw();
        self.show_pointer();
    }

    /// End of a move of the view; false if none was going on.
    pub(super) fn pan_end(&self) -> bool {
        self.area.set_cursor(None::<&gdk::Cursor>);
        self.panning.take().is_some()
    }

    /// Zoom by `factor` around `anchor` (area coordinates; the centre if none).
    pub(super) fn zoom_by(&self, factor: f64, anchor: Option<(f64, f64)>) {
        self.zoom_to(self.view.get().2 * factor, anchor);
    }

    /// Scale `z`, the point under `anchor` staying in place.
    pub(super) fn zoom_to(&self, z: f64, anchor: Option<(f64, f64)>) {
        let (ox, oy, old) = self.view.get();
        let z = z.clamp(MIN_ZOOM, MAX_ZOOM);
        let (ax, ay) = anchor.unwrap_or((f64::from(self.area.width()) / 2.0, f64::from(self.area.height()) / 2.0));
        let (fx, fy) = ((ax - ox) / old, (ay - oy) / old);
        self.zoom.set(Zoom::Scale {
            z,
            origin: (ax - fx * z, ay - fy * z),
        });
        // Drawn now, so that the next step starts from this one.
        self.update_view();
        self.area.queue_draw();
        self.show_level();
        self.show_pointer();
    }

    /// Scale `z` around a point of the frame (screenshots).
    #[cfg(debug_assertions)]
    pub(crate) fn zoom_at(&self, z: f64, (fx, fy): (f64, f64)) {
        self.update_view();
        let (ox, oy, old) = self.view.get();
        self.zoom_to(z, Some((ox + fx * old, oy + fy * old)));
    }

    pub(super) fn zoom_fit(&self) {
        self.zoom.set(Zoom::Fit);
        self.update_view();
        self.area.queue_draw();
        self.show_level();
    }

    /// Moves the frame when it is larger than the area; false if there is
    /// nothing to move.
    fn pan_by(&self, dx: f64, dy: f64) -> bool {
        let (ox, oy, z) = self.view.get();
        let (fw, fh) = self.frame_size();
        let (aw, ah) = (f64::from(self.area.width()), f64::from(self.area.height()));
        if fw * z + 2.0 * PAD <= aw && fh * z + 2.0 * PAD <= ah {
            return false;
        }
        self.zoom.set(Zoom::Scale {
            z,
            origin: (ox + dx, oy + dy),
        });
        self.update_view();
        self.area.queue_draw();
        self.show_pointer();
        true
    }

    pub(super) fn frame_size(&self) -> (f64, f64) {
        let layout = self.layout.borrow();
        (f64::from(layout.width.max(1)), f64::from(layout.height.max(1)))
    }

    /// Origin and scale for the current size of the area.
    pub(super) fn update_view(&self) {
        let (fw, fh) = self.frame_size();
        let (aw, ah) = (f64::from(self.area.width()), f64::from(self.area.height()));
        if aw > 0.0 && ah > 0.0 {
            self.view.set(origin(self.zoom.get(), aw, ah, fw, fh));
        }
    }

    pub(super) fn show_level(&self) {
        let z = self.view.get().2;
        let label = tr!("{}%", format!("{:.0}", z * 100.0));
        if self.zoom_bar.level.label().as_deref() != Some(label.as_str()) {
            self.zoom_bar.level.set_label(&label);
        }
    }

    /// Position of the pointer in widget pixels, while it is over the frame.
    fn show_pointer(&self) {
        let (ox, oy, z) = self.view.get();
        let (fw, fh) = self.frame_size();
        let text = self
            .pointer
            .get()
            .map(|(x, y)| (((x - ox) / z).floor(), ((y - oy) / z).floor()))
            .filter(|&(x, y)| (0.0..fw).contains(&x) && (0.0..fh).contains(&y))
            .map(|(x, y)| format!("x {x:.0}  y {y:.0}"))
            .unwrap_or_default();
        self.zoom_bar.pointer.set_visible(!text.is_empty());
        self.zoom_bar.pointer.set_label(&text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fitted_frame_is_centred() {
        let (ox, oy, z) = origin(Zoom::Fit, 600.0, 400.0, 200.0, 100.0);
        assert_eq!(z, 2.0);
        assert_eq!((ox, oy), (100.0, PAD));
    }

    #[test]
    fn a_zoomed_frame_stays_in_view() {
        // 400 × 400 at ×4: far larger than the area, pushed too far right.
        let (ox, oy, _) = origin(
            Zoom::Scale {
                z: 4.0,
                origin: (500.0, -9000.0),
            },
            600.0,
            400.0,
            400.0,
            400.0,
        );
        assert_eq!(ox, PAD);
        assert_eq!(oy, 400.0 - 1600.0 - PAD);
        // Small enough on an axis: centred on it.
        let (ox, _, _) = origin(
            Zoom::Scale {
                z: 0.5,
                origin: (-50.0, 0.0),
            },
            600.0,
            400.0,
            400.0,
            2000.0,
        );
        assert_eq!(ox, 200.0);
    }
}
