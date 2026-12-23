//! Placement preview: the screens in miniature and the widget, dragged
//! with the mouse. Dragging changes the gaps (gap_x / gap_y) from the
//! chosen edge; dropped on another screen, the widget goes to that one. conky reloads its config and the preview follows the real window.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use conky_studio_core::backend::Alignment;
use conky_studio_core::geometry::{self, Rect};
use conky_studio_core::placement;
use conky_studio_core::theme::Theme;
use conky_studio_core::tr;
use conky_studio_core::window;
use gtk::glib;

/// How often the actual position is read (only while the preview is visible).
const REFRESH: Duration = Duration::from_millis(700);
/// Delay after which we stop waiting for conky to move the window.
const SETTLE: Duration = Duration::from_secs(3);
/// Minimum size of the widget's clickable area, in preview pixels.
const MIN_HIT: f64 = 14.0;

#[derive(Default)]
struct State {
    monitors: Vec<Rect>,
    widget: Option<Rect>,
    /// Offset shown over the actual position, in X pixels: during
    /// the drag, then until conky has actually moved the window.
    offset: (i32, i32),
    /// Actual position at the start of the drag.
    base: Option<Rect>,
    released: Option<Instant>,
    start_gaps: (i32, i32),
    alignment: Option<Alignment>,
    /// Screen chosen at the start of the drag (`None`: conky's choice).
    screen: Option<u32>,
}

impl State {
    /// Where the drag leads: another screen, if it changes, and the gaps.
    fn target(&self) -> Option<(Option<u32>, (i32, i32))> {
        let (alignment, base) = (self.alignment?, self.base?);
        Some(placement::moved(
            &self.monitors,
            self.screen,
            alignment,
            self.start_gaps,
            &base,
            self.offset,
        ))
    }
}

/// Mapping from X pixels to preview pixels.
struct Layout {
    scale: f64,
    dx: f64,
    dy: f64,
}

impl Layout {
    fn new(monitors: &[Rect], width: f64, height: f64) -> Option<Self> {
        let min_x = monitors.iter().map(|m| m.x).min()?;
        let min_y = monitors.iter().map(|m| m.y).min()?;
        let max_x = monitors.iter().map(|m| m.x + m.w as i32).max()?;
        let max_y = monitors.iter().map(|m| m.y + m.h as i32).max()?;
        let (bw, bh) = (f64::from(max_x - min_x), f64::from(max_y - min_y));
        if bw <= 0.0 || bh <= 0.0 {
            return None;
        }
        let margin = 8.0;
        let scale = ((width - 2.0 * margin) / bw).min((height - 2.0 * margin) / bh);
        Some(Layout {
            scale,
            dx: (width - bw * scale) / 2.0 - f64::from(min_x) * scale,
            dy: (height - bh * scale) / 2.0 - f64::from(min_y) * scale,
        })
    }

    fn rect(&self, r: &Rect, offset: (i32, i32)) -> (f64, f64, f64, f64) {
        (
            self.dx + f64::from(r.x + offset.0) * self.scale,
            self.dy + f64::from(r.y + offset.1) * self.scale,
            f64::from(r.w) * self.scale,
            f64::from(r.h) * self.scale,
        )
    }
}

/// Clickable area of the widget, enlarged if it is tiny at this scale.
fn hit_box((x, y, w, h): (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    let (gw, gh) = ((MIN_HIT - w).max(0.0) / 2.0, (MIN_HIT - h).max(0.0) / 2.0);
    (x - gw, y - gh, w + 2.0 * gw, h + 2.0 * gh)
}

fn rounded(cr: &gtk::cairo::Context, (x, y, w, h): (f64, f64, f64, f64), r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -90f64.to_radians(), 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, 90f64.to_radians());
    cr.arc(x + r, y + h - r, r, 90f64.to_radians(), 180f64.to_radians());
    cr.arc(x + r, y + r, r, 180f64.to_radians(), 270f64.to_radians());
    cr.close_path();
}

/// Builds the preview row.
///
/// `alignment` gives the current reference edge; `gaps` reads the gaps
/// shown and `set_gaps` changes them (which applies the new position).
/// `screen` gives the chosen screen and `set_screen` changes it with the gaps.
pub fn row(
    theme: &Theme,
    alignment: impl Fn() -> Alignment + 'static,
    gaps: impl Fn() -> (i32, i32) + 'static,
    set_gaps: impl Fn((i32, i32)) + 'static,
    screen: impl Fn() -> Option<u32> + 'static,
    set_screen: impl Fn(u32, (i32, i32)) + 'static,
) -> adw::PreferencesRow {
    let state = Rc::new(RefCell::new(State::default()));

    let hint = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(["dim-label", "caption"])
        .build();
    let area = gtk::DrawingArea::builder().content_height(170).hexpand(true).build();
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(12)
        .margin_end(12)
        .build();
    let title = gtk::Label::builder()
        .label(tr!("Place with the mouse"))
        .xalign(0.0)
        .build();
    content.append(&title);
    content.append(&hint);
    content.append(&area);
    let row = adw::PreferencesRow::builder()
        .activatable(false)
        .focusable(false)
        .child(&content)
        .build();

    let s = state.clone();
    area.set_draw_func(move |area, cr, width, height| {
        let st = s.borrow();
        let Some(layout) = Layout::new(&st.monitors, f64::from(width), f64::from(height)) else {
            return;
        };
        let fg = area.color();
        let widget_center = st.widget.map(|w| w.center());
        for m in &st.monitors {
            let active = widget_center.is_some_and(|(x, y)| m.contains(x, y));
            rounded(cr, layout.rect(m, (0, 0)), 6.0);
            cr.set_source_rgba(
                f64::from(fg.red()),
                f64::from(fg.green()),
                f64::from(fg.blue()),
                if active { 0.12 } else { 0.06 },
            );
            let _ = cr.fill_preserve();
            cr.set_source_rgba(f64::from(fg.red()), f64::from(fg.green()), f64::from(fg.blue()), 0.35);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }
        if let Some(w) = &st.widget {
            // libadwaita accent colour.
            let r = hit_box(layout.rect(w, st.offset));
            rounded(cr, r, 3.0);
            cr.set_source_rgba(0.21, 0.52, 0.89, 0.85);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(0.11, 0.33, 0.65, 1.0);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }
    });

    // Drag.
    let drag = gtk::GestureDrag::new();
    {
        let (s, area) = (state.clone(), area.clone());
        drag.connect_drag_begin(move |gesture, x, y| {
            let mut st = s.borrow_mut();
            let layout = Layout::new(&st.monitors, f64::from(area.width()), f64::from(area.height()));
            let hit = match (layout, &st.widget) {
                (Some(layout), Some(w)) => {
                    let (rx, ry, rw, rh) = hit_box(layout.rect(w, st.offset));
                    x >= rx && x <= rx + rw && y >= ry && y <= ry + rh
                }
                _ => false,
            };
            if !hit {
                gesture.set_state(gtk::EventSequenceState::Denied);
                return;
            }
            gesture.set_state(gtk::EventSequenceState::Claimed);
            // Start from the displayed position (a previous drag may not
            // have been applied by conky yet).
            st.base = st.widget.map(|w| Rect {
                x: w.x + st.offset.0,
                y: w.y + st.offset.1,
                ..w
            });
            st.widget = st.base;
            st.offset = (0, 0);
            st.released = None;
            st.start_gaps = gaps();
            st.alignment = Some(alignment());
            st.screen = screen();
        });
    }
    {
        let (s, area) = (state.clone(), area.clone());
        drag.connect_drag_update(move |_, ox, oy| {
            let target = {
                let mut st = s.borrow_mut();
                if st.alignment.is_none() {
                    return;
                }
                let Some(layout) = Layout::new(&st.monitors, f64::from(area.width()), f64::from(area.height())) else {
                    return;
                };
                st.offset = ((ox / layout.scale).round() as i32, (oy / layout.scale).round() as i32);
                st.target()
            };
            area.queue_draw();
            // Over another screen, the widget only moves when it is dropped.
            if let Some((None, gaps)) = target {
                set_gaps(gaps);
            }
        });
    }
    {
        let s = state.clone();
        drag.connect_drag_end(move |_, _, _| {
            let target = {
                let mut st = s.borrow_mut();
                let target = st.target();
                if st.alignment.take().is_some() {
                    st.released = Some(Instant::now());
                }
                target
            };
            if let Some((Some(screen), gaps)) = target {
                set_screen(screen, gaps);
            }
        });
    }
    area.add_controller(drag);

    // Periodic reading of the screens and of the actual position.
    let refresh = {
        let (s, area, hint, theme) = (state.clone(), area.downgrade(), hint.clone(), theme.clone());
        move || -> glib::ControlFlow {
            let Some(area) = area.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !area.is_mapped() {
                return glib::ControlFlow::Continue;
            }
            let monitors = geometry::monitors();
            let widget = window::widget_rect(&theme);
            {
                let mut st = s.borrow_mut();
                let dragging = st.alignment.is_some();
                if !dragging {
                    if let Some(base) = st.base {
                        // conky applied the requested position (or we stop waiting).
                        let target = (base.x + st.offset.0, base.y + st.offset.1);
                        let arrived = widget.is_some_and(|w| (w.x, w.y) == target);
                        let expired = st.released.is_some_and(|t| t.elapsed() > SETTLE);
                        if arrived || expired || widget.is_none() {
                            st.base = None;
                            st.offset = (0, 0);
                            st.released = None;
                        }
                    }
                    st.widget = widget;
                }
                st.monitors = monitors;
                hint.set_label(&match (&st.widget, st.monitors.is_empty()) {
                    (_, true) => tr!("Preview unavailable: no X server (XWayland) reachable."),
                    (None, false) => tr!("Start the widget to place it with the mouse."),
                    (Some(_), false) => tr!("Drag the blue rectangle: the widget moves on screen. \
                         Offsets are counted from the edge chosen in “Position”. \
                         Drop it on another screen to move it there."),
                });
            }
            area.queue_draw();
            glib::ControlFlow::Continue
        }
    };
    let first = refresh.clone();
    // First display as soon as the preview is visible.
    area.connect_map(move |_| {
        let _ = first();
    });
    glib::timeout_add_local(REFRESH, refresh);

    row
}
