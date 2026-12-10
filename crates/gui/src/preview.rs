//! Aperçu de placement : les écrans en miniature et le widget, que l'on fait
//! glisser à la souris. Le glisser modifie les décalages (gap_x / gap_y) du
//! bord choisi ; conky recharge sa config et l'aperçu suit la vraie fenêtre.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use conky_studio_core::backend::Alignment;
use conky_studio_core::geometry::{self, Rect};
use conky_studio_core::theme::Theme;
use conky_studio_core::tr;
use gtk::glib;

/// Fréquence de lecture de la position réelle (seulement quand l'aperçu est visible).
const REFRESH: Duration = Duration::from_millis(700);
/// Délai au-delà duquel on cesse d'attendre que conky ait déplacé la fenêtre.
const SETTLE: Duration = Duration::from_secs(3);
/// Taille minimale de la zone cliquable du widget, en pixels d'aperçu.
const MIN_HIT: f64 = 14.0;

#[derive(Default)]
struct State {
    monitors: Vec<Rect>,
    widget: Option<Rect>,
    /// Déplacement affiché par-dessus la position réelle, en pixels X : pendant
    /// le glisser, puis jusqu'à ce que conky ait effectivement déplacé la fenêtre.
    offset: (i32, i32),
    /// Position réelle au début du glisser.
    base: Option<Rect>,
    released: Option<Instant>,
    start_gaps: (i32, i32),
    alignment: Option<Alignment>,
}

/// Correspondance pixels X → pixels de l'aperçu.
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

/// Zone cliquable du widget, agrandie s'il est minuscule à l'échelle.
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

/// Construit la ligne d'aperçu.
///
/// `alignment` donne le bord de référence actuel ; `gaps` lit les décalages
/// affichés et `set_gaps` les modifie (ce qui applique la nouvelle position).
pub fn row(
    theme: &Theme,
    alignment: impl Fn() -> Alignment + 'static,
    gaps: impl Fn() -> (i32, i32) + 'static,
    set_gaps: impl Fn((i32, i32)) + 'static,
) -> adw::PreferencesRow {
    let state = Rc::new(RefCell::new(State::default()));

    let hint = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(["dim-label", "caption"])
        .build();
    let area = gtk::DrawingArea::builder()
        .content_height(170)
        .hexpand(true)
        .build();
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(12)
        .margin_end(12)
        .build();
    let title = gtk::Label::builder().label(tr!("Place with the mouse")).xalign(0.0).build();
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
            // Couleur d'accentuation de libadwaita.
            let r = hit_box(layout.rect(w, st.offset));
            rounded(cr, r, 3.0);
            cr.set_source_rgba(0.21, 0.52, 0.89, 0.85);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(0.11, 0.33, 0.65, 1.0);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }
    });

    // Glisser.
    let drag = gtk::GestureDrag::new();
    {
        let (s, area) = (state.clone(), area.clone());
        drag.connect_drag_begin(move |gesture, x, y| {
            let mut st = s.borrow_mut();
            let layout = Layout::new(
                &st.monitors,
                f64::from(area.width()),
                f64::from(area.height()),
            );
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
            // Repartir de la position affichée (un glisser précédent peut ne
            // pas encore être appliqué par conky).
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
        });
    }
    {
        let (s, area) = (state.clone(), area.clone());
        drag.connect_drag_update(move |_, ox, oy| {
            let new_gaps = {
                let mut st = s.borrow_mut();
                let Some(alignment) = st.alignment else { return };
                let Some(layout) = Layout::new(
                    &st.monitors,
                    f64::from(area.width()),
                    f64::from(area.height()),
                ) else {
                    return;
                };
                st.offset = ((ox / layout.scale).round() as i32, (oy / layout.scale).round() as i32);
                alignment.drag_gaps(st.start_gaps, st.offset)
            };
            area.queue_draw();
            set_gaps(new_gaps);
        });
    }
    {
        let s = state.clone();
        drag.connect_drag_end(move |_, _, _| {
            let mut st = s.borrow_mut();
            if st.alignment.take().is_some() {
                st.released = Some(Instant::now());
            }
        });
    }
    area.add_controller(drag);

    // Lecture périodique des écrans et de la position réelle.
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
            let widget = geometry::widget_rect(&theme);
            {
                let mut st = s.borrow_mut();
                let dragging = st.alignment.is_some();
                if !dragging {
                    if let Some(base) = st.base {
                        // conky a appliqué la position voulue (ou on cesse d'attendre).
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
                    (Some(_), false) => tr!(
                        "Drag the blue rectangle: the widget moves on screen. \
                         Offsets are counted from the edge chosen in “Position”."
                    ),
                });
            }
            area.queue_draw();
            glib::ControlFlow::Continue
        }
    };
    let first = refresh.clone();
    // Premier affichage dès que l'aperçu est visible.
    area.connect_map(move |_| {
        let _ = first();
    });
    glib::timeout_add_local(REFRESH, refresh);

    row
}
