//! "Layout" tab of the editor: the widget frame with its blocks
//! (frames with a background and border) and their elements, dragged with the
//! mouse, and the properties of the selection.
//!
//! The preview uses the geometry of `core::layout` (the same as the script
//! drawn by conky), with sample values.

mod backdrop;
mod layers;
mod palette;
mod properties;
mod render;
mod widgets;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use adw::prelude::*;
use conky_studio_core::blocks::{self, Block, OptKind, OptValue};
use conky_studio_core::layout::{self, Drawn, Layout, Panel, Placed};
use conky_studio_core::style::{self, BarStyle, Effect, GraphStyle, RingStyle};
use conky_studio_core::{tr, trn};
use gtk::cairo::{self, Context, FontSlant, FontWeight, LineCap};
use gtk::{gdk, glib, pango};

use backdrop::Backdrop;
use render::*;
use widgets::*;
/// Snapping grid step, in pixels.
const SNAP: f64 = 5.0;
/// Margin around the frame in the preview.
const PAD: f64 = 24.0;

/// What Ctrl+C keeps, for Ctrl+V: shared by every editor, so an element
/// can go from one theme to another.
#[derive(Clone)]
enum Clip {
    Element(Placed),
    Panel(Panel),
}

thread_local! {
    static CLIPBOARD: RefCell<Option<Clip>> = const { RefCell::new(None) };
    /// Centre guides shown, shared by every editor of the session.
    static GUIDES: Cell<bool> = const { Cell::new(true) };
}

/// Distance (screen pixels) under which a dragged block or element
/// sticks to the centre of its frame or block, while the guides are shown.
const MAGNET: f64 = 6.0;

/// Start of a span of length `size` in `extent`, pulled to the centre when close.
fn magnet(start: f64, size: f64, extent: f64, tol: f64) -> f64 {
    let centred = ((extent - size) / 2.0).round();
    if (start - centred).abs() <= tol { centred } else { start }
}

/// Selection: a block, or an element of a block.
#[derive(Clone, Copy, PartialEq)]
enum Sel {
    Panel(usize),
    Element(usize, usize),
}

impl Sel {
    fn panel(self) -> usize {
        match self {
            Sel::Panel(p) | Sel::Element(p, _) => p,
        }
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Move {
        x: i32,
        y: i32,
    },
    ResizePanel {
        width: u32,
        height: u32,
    },
    ResizeElement {
        width: u32,
    },
    /// Corner handle: the element grows or shrinks keeping its proportions.
    ScaleElement {
        width: u32,
        height: f64,
    },
}

pub struct LayoutView {
    pub widget: gtk::Box,
    /// "Layers" tab: its rows, what they show, the buttons that act on the
    /// selection, the folded blocks, and whether a row is being renamed.
    outline: gtk::ListBox,
    lines: RefCell<Vec<layers::Line>>,
    layer_names: RefCell<Vec<layers::NameCell>>,
    layer_tools: gtk::Box,
    folded: RefCell<BTreeSet<usize>>,
    renaming: Cell<bool>,
    pub layout: Rc<RefCell<Layout>>,
    catalog: Rc<Vec<Block>>,
    area: gtk::DrawingArea,
    page: adw::PreferencesPage,
    groups: RefCell<Vec<adw::PreferencesGroup>>,
    selected: Cell<Option<Sel>>,
    /// Origin and scale of the frame in the drawing area.
    view: Cell<(f64, f64, f64)>,
    drag: Cell<Option<Drag>>,
    /// Element as it was when a proportional resize started.
    scale_from: RefCell<Option<Placed>>,
    changed: Box<dyn Fn()>,
    /// Usable area of the widget's screen and conky's margins: (width, height, margin).
    screen: Box<dyn Fn() -> Option<(u32, u32, u32)>>,
    /// Places the widget in the top-left corner of that area.
    place_top_left: Box<dyn Fn()>,
    /// Warning to show (blocks resized…).
    warn: Box<dyn Fn(&str)>,
    rebuild_pending: Rc<RefCell<Option<glib::SourceId>>>,
    /// Conversion of the theme's text into elements (offered as long as there is
    /// no layout).
    convert: RefCell<Option<Rc<dyn Fn()>>>,
    /// Undo / redo (Ctrl+Z, Ctrl+Shift+Z), placed by the editor in its bar.
    pub undo_button: gtk::Button,
    pub redo_button: gtk::Button,
    /// Shows the centre lines of the frame and of the selected block.
    pub guides_button: gtk::ToggleButton,
    /// Wallpaper under the frosted blocks, where it is read, and where the
    /// widget of a given size is on the screens.
    backdrop: Backdrop,
    wallpaper: std::cell::OnceCell<Option<Box<dyn conky_studio_core::glass::wallpaper::Source>>>,
    origin: RefCell<Option<OriginOf>>,
    history: RefCell<History>,
    history_pending: Rc<RefCell<Option<glib::SourceId>>>,
    /// Link to self, for deferred callbacks.
    me: RefCell<std::rc::Weak<LayoutView>>,
}

/// Layout history: previous and undone states, and the
/// last recorded state (the one shown when nothing is in progress).
struct History {
    undo: Vec<Layout>,
    redo: Vec<Layout>,
    last: Layout,
}

/// Changes grouped into one history step (a drag, an input).
const HISTORY_DELAY: std::time::Duration = std::time::Duration::from_millis(400);
const HISTORY_MAX: usize = 100;

/// Factor of one step of the "smaller / larger" buttons and keys.
const SCALE_STEP: f64 = 1.1;

fn snap(v: f64) -> f64 {
    (v / SNAP).round() * SNAP
}

/// Position on the screens of the widget, for a frame of this size.
type OriginOf = Box<dyn Fn((u32, u32)) -> (i32, i32)>;

/// Applies choice number `usize` of a list to an element.
type SetIndex = Box<dyn Fn(&mut Placed, usize)>;

impl LayoutView {
    pub fn new(
        layout: Layout,
        catalog: Rc<Vec<Block>>,
        changed: impl Fn() + 'static,
        screen: impl Fn() -> Option<(u32, u32, u32)> + 'static,
        warn: impl Fn(&str) + 'static,
        place_top_left: impl Fn() + 'static,
    ) -> Rc<LayoutView> {
        let area = gtk::DrawingArea::builder()
            .hexpand(true)
            .vexpand(true)
            .focusable(true)
            .build();
        let page = adw::PreferencesPage::builder().width_request(400).build();
        let paned = gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_child(&area)
            .end_child(&page)
            .resize_end_child(false)
            .shrink_end_child(false)
            .hexpand(true)
            .build();
        // Elements to add and layers on the left, filled once the view exists.
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let outline = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .css_classes(["navigation-sidebar"])
            .build();
        let undo_button = gtk::Button::builder()
            .icon_name("edit-undo-symbolic")
            .tooltip_text(tr!("Undo (Ctrl+Z)"))
            .sensitive(false)
            .build();
        let redo_button = gtk::Button::builder()
            .icon_name("edit-redo-symbolic")
            .tooltip_text(tr!("Redo (Ctrl+Shift+Z)"))
            .sensitive(false)
            .build();
        let guides_button = gtk::ToggleButton::builder()
            .icon_name("view-grid-symbolic")
            .tooltip_text(tr!(
                "Center guides: show the middle of the frame and of the selected block (G)"
            ))
            .active(GUIDES.get())
            .build();
        let view = Rc::new(LayoutView {
            widget: widget.clone(),
            outline,
            lines: RefCell::new(Vec::new()),
            layer_names: RefCell::new(Vec::new()),
            layer_tools: gtk::Box::new(gtk::Orientation::Horizontal, 2),
            folded: RefCell::new(BTreeSet::new()),
            renaming: Cell::new(false),
            guides_button: guides_button.clone(),
            backdrop: Backdrop::default(),
            wallpaper: std::cell::OnceCell::new(),
            origin: RefCell::new(None),
            history: RefCell::new(History {
                undo: Vec::new(),
                redo: Vec::new(),
                last: layout.clone(),
            }),
            history_pending: Rc::new(RefCell::new(None)),
            me: RefCell::new(std::rc::Weak::new()),
            undo_button: undo_button.clone(),
            redo_button: redo_button.clone(),
            layout: Rc::new(RefCell::new(layout)),
            catalog,
            area: area.clone(),
            page,
            groups: RefCell::new(Vec::new()),
            selected: Cell::new(None),
            view: Cell::new((0.0, 0.0, 1.0)),
            drag: Cell::new(None),
            scale_from: RefCell::new(None),
            changed: Box::new(changed),
            screen: Box::new(screen),
            warn: Box::new(warn),
            place_top_left: Box::new(place_top_left),
            rebuild_pending: Rc::new(RefCell::new(None)),
            convert: RefCell::new(None),
        });

        *view.me.borrow_mut() = Rc::downgrade(&view);
        widget.append(&view.sidebar());
        widget.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        widget.append(&paned);
        view.accept_drops();
        let weak = Rc::downgrade(&view);
        area.set_draw_func(move |_, cr, w, h| {
            if let Some(v) = weak.upgrade() {
                v.draw(cr, f64::from(w), f64::from(h));
            }
        });

        let drag = gtk::GestureDrag::new();
        let weak = Rc::downgrade(&view);
        drag.connect_drag_begin(move |_, x, y| {
            if let Some(v) = weak.upgrade() {
                v.area.grab_focus();
                v.drag_begin(x, y);
            }
        });
        let weak = Rc::downgrade(&view);
        drag.connect_drag_update(move |_, dx, dy| {
            if let Some(v) = weak.upgrade() {
                v.drag_update(dx, dy);
            }
        });
        let weak = Rc::downgrade(&view);
        drag.connect_drag_end(move |_, _, _| {
            if let Some(v) = weak.upgrade()
                && let Some(drag) = v.drag.take()
            {
                v.scale_from.take();
                if matches!(drag, Drag::ResizePanel { .. }) {
                    v.constrain(false);
                }
                v.rebuild();
            }
        });
        area.add_controller(drag);

        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(&view);
        keys.connect_key_pressed(move |_, key, _, state| {
            let Some(v) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            v.key(key, state)
        });
        area.add_controller(keys);

        let weak = Rc::downgrade(&view);
        guides_button.connect_toggled(move |b| {
            GUIDES.set(b.is_active());
            if let Some(v) = weak.upgrade() {
                v.area.queue_draw();
            }
        });
        let weak = Rc::downgrade(&view);
        undo_button.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.undo();
            }
        });
        let weak = Rc::downgrade(&view);
        redo_button.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.redo();
            }
        });
        // Shortcuts active everywhere in the tab (an entry keeps
        // its own Ctrl+Z).
        let shortcuts = gtk::ShortcutController::new();
        for (trigger, redo) in [("<Control>z", false), ("<Control><Shift>z", true), ("<Control>y", true)] {
            let weak = Rc::downgrade(&view);
            shortcuts.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(trigger),
                Some(gtk::CallbackAction::new(move |_, _| {
                    if let Some(v) = weak.upgrade() {
                        if redo { v.redo() } else { v.undo() }
                    }
                    glib::Propagation::Stop
                })),
            ));
        }
        view.widget.add_controller(shortcuts);

        view.follow_backdrop();
        view.rebuild();
        view
    }

    /// Left-hand panel: the elements to add, and the layers (shown first when
    /// the theme has some).
    fn sidebar(self: &Rc<Self>) -> gtk::Widget {
        let stack = gtk::Stack::builder().vexpand(true).build();
        stack.add_titled(&self.palette(), Some("elements"), &tr!("Elements"));
        stack.add_titled(&self.layers(), Some("layers"), &tr!("Layers"));
        if !self.layout.borrow().is_empty() {
            stack.set_visible_child_name("layers");
        }
        let switcher = gtk::StackSwitcher::builder()
            .stack(&stack)
            .halign(gtk::Align::Fill)
            .margin_top(10)
            .margin_bottom(8)
            .margin_start(12)
            .margin_end(12)
            .build();
        let side = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .width_request(264)
            // The buttons inside expand: not the panel.
            .hexpand(false)
            .build();
        side.set_hexpand_set(true);
        side.append(&switcher);
        side.append(&stack);
        side.upcast()
    }

    /// Gives the position of the widget, for the wallpaper under its blocks.
    pub fn set_origin(self: &Rc<Self>, origin: impl Fn((u32, u32)) -> (i32, i32) + 'static) {
        *self.origin.borrow_mut() = Some(Box::new(origin));
        self.update_backdrop();
    }

    /// Records the current state as a step (if it changed).
    fn commit(&self) {
        let current = self.layout.borrow().clone();
        let mut h = self.history.borrow_mut();
        if current != h.last {
            let previous = std::mem::replace(&mut h.last, current);
            h.undo.push(previous);
            if h.undo.len() > HISTORY_MAX {
                h.undo.remove(0);
            }
            h.redo.clear();
        }
        drop(h);
        self.update_history_buttons();
    }

    fn update_history_buttons(&self) {
        let h = self.history.borrow();
        let pending = *self.layout.borrow() != h.last;
        self.undo_button.set_sensitive(pending || !h.undo.is_empty());
        self.redo_button.set_sensitive(!pending && !h.redo.is_empty());
    }

    /// Forgets the history: the current state becomes the starting point.
    pub fn reset_history(&self) {
        let mut h = self.history.borrow_mut();
        h.undo.clear();
        h.redo.clear();
        h.last = self.layout.borrow().clone();
        drop(h);
        self.update_history_buttons();
    }

    pub fn undo(self: &Rc<Self>) {
        self.commit();
        let restored = {
            let mut h = self.history.borrow_mut();
            let Some(previous) = h.undo.pop() else { return };
            let current = std::mem::replace(&mut h.last, previous.clone());
            h.redo.push(current);
            previous
        };
        self.restore(restored);
    }

    pub fn redo(self: &Rc<Self>) {
        self.commit();
        let restored = {
            let mut h = self.history.borrow_mut();
            let Some(next) = h.redo.pop() else { return };
            let current = std::mem::replace(&mut h.last, next.clone());
            h.undo.push(current);
            next
        };
        self.restore(restored);
    }

    /// Shows a state from the history and sends it to the widget.
    fn restore(self: &Rc<Self>, layout: Layout) {
        *self.layout.borrow_mut() = layout;
        // The selection may no longer exist.
        let valid = {
            let l = self.layout.borrow();
            match self.selected.get() {
                Some(Sel::Panel(pi)) => pi < l.panels.len(),
                Some(Sel::Element(pi, ei)) => l.panels.get(pi).is_some_and(|p| ei < p.elements.len()),
                None => true,
            }
        };
        if !valid {
            self.selected.set(None);
        }
        self.drag.set(None);
        self.area.queue_draw();
        (self.changed)();
        self.rebuild();
        self.update_history_buttons();
    }

    fn block(&self, kind: &str) -> Option<&Block> {
        self.catalog.iter().find(|b| b.id == kind)
    }

    fn height(&self, e: &Placed) -> f64 {
        layout::element_height(e, &self.catalog)
    }

    /// Redraws and notifies the editor.
    fn changed(&self) {
        self.area.queue_draw();
        // Another blur: at once; the rest is followed every second.
        if let Some(v) = self.me.borrow().upgrade()
            && !v.backdrop.has(&v.layout.borrow())
        {
            v.update_backdrop();
        }
        (self.changed)();
        self.update_history_buttons();
        // History step once the change is finished.
        let weak = self.me.borrow().clone();
        crate::window::debounce(&self.history_pending, HISTORY_DELAY, move || {
            if let Some(v) = weak.upgrade() {
                v.commit();
            }
        });
    }

    fn edit_panel(&self, pi: usize, f: impl FnOnce(&mut Panel)) {
        if let Some(p) = self.layout.borrow_mut().panels.get_mut(pi) {
            f(p);
        }
        self.changed();
    }

    fn edit_element(&self, pi: usize, ei: usize, f: impl FnOnce(&mut Placed)) {
        if let Some(e) = self
            .layout
            .borrow_mut()
            .panels
            .get_mut(pi)
            .and_then(|p| p.elements.get_mut(ei))
        {
            f(e);
        }
        // An element that grows makes its block grow (and moves the ones below).
        self.layout.borrow_mut().fit_block_to_element(pi, ei, &self.catalog);
        self.changed();
    }

    fn element(&self, pi: usize, ei: usize) -> Option<Placed> {
        self.layout.borrow().panels.get(pi)?.elements.get(ei).cloned()
    }

    /// Enlarges (`factor` > 1) or shrinks the selection keeping its
    /// proportions: an element (its block grows with it), a block with its
    /// elements within the frame.
    fn scale(self: &Rc<Self>, sel: Sel, factor: f64) {
        if self.refuse_locked(sel) {
            return;
        }
        match sel {
            Sel::Element(pi, ei) => {
                let Some(e) = self.element(pi, ei) else { return };
                let Some(block) = self.block(&e.kind) else { return };
                let scaled = e.scaled(block, factor);
                self.edit_element(pi, ei, |e| *e = scaled);
            }
            Sel::Panel(pi) => {
                let fit = {
                    let l = self.layout.borrow();
                    let Some(p) = l.panels.get(pi) else { return };
                    ((f64::from(l.width) - f64::from(p.x)) / f64::from(p.width))
                        .min((f64::from(l.height) - f64::from(p.y)) / f64::from(p.height))
                };
                let f = if factor > 1.0 { factor.min(fit.max(1.0)) } else { factor };
                if (f - 1.0).abs() < 1e-3 {
                    (self.warn)(&tr!("The block already fills the frame"));
                    return;
                }
                let catalog = self.catalog.clone();
                self.edit_panel(pi, |p| *p = p.scaled(&catalog, f));
            }
        }
        // Called from a button of the panel: rebuilt once the click is over.
        self.constrain(false);
        self.rebuild_soon();
    }

    /// After a size change: blocks brought back inside the frame, elements
    /// inside their block, with a warning. The panel is rebuilt right
    /// away or a little later (so as not to destroy the row being
    /// edited).
    fn constrain(self: &Rc<Self>, rebuild_now: bool) {
        let report = self.layout.borrow_mut().constrain(&self.catalog);
        if report.is_empty() {
            return;
        }
        let mut parts = Vec::new();
        if report.panels > 0 {
            parts.push(trn!(
                "{} block resized to fit the frame",
                "{} blocks resized to fit the frame",
                report.panels,
                report.panels
            ));
        }
        if report.elements > 0 {
            parts.push(trn!(
                "{} element adjusted to fit its block",
                "{} elements adjusted to fit their block",
                report.elements,
                report.elements
            ));
        }
        if report.too_tall > 0 {
            parts.push(trn!(
                "{} element is taller than its block and overflows",
                "{} elements are taller than their block and overflow",
                report.too_tall,
                report.too_tall
            ));
        }
        (self.warn)(&format!("⚠ {}", parts.join(" · ")));
        self.area.queue_draw();
        if rebuild_now {
            self.rebuild();
        } else {
            let weak = Rc::downgrade(self);
            crate::window::debounce(
                &self.rebuild_pending,
                std::time::Duration::from_millis(800),
                move || {
                    if let Some(v) = weak.upgrade() {
                        v.rebuild();
                    }
                },
            );
        }
    }

    /// Selects an element (screenshots of the editor).
    #[cfg(debug_assertions)]
    pub fn select_element(self: &Rc<Self>, panel: usize, element: usize) {
        self.select(Some(Sel::Element(panel, element)));
    }

    fn select(self: &Rc<Self>, sel: Option<Sel>) {
        self.selected.set(sel);
        self.area.queue_draw();
        self.rebuild();
    }

    fn draw(&self, cr: &Context, aw: f64, ah: f64) {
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
    fn draw_guides(&self, cr: &Context, layout: &Layout, z: f64) {
        let (fw, fh) = (f64::from(layout.width), f64::from(layout.height));
        let sel = self.selected.get();
        let panel = sel.and_then(|s| layout.panels.get(s.panel()));
        // Centre of the selection, to know which line it sits on.
        let centre = match sel {
            Some(Sel::Panel(_)) => panel.map(|p| {
                (
                    f64::from(p.x) + f64::from(p.width) / 2.0,
                    f64::from(p.y) + f64::from(p.height) / 2.0,
                )
            }),
            Some(Sel::Element(_, ei)) => panel.and_then(|p| {
                let e = p.elements.get(ei)?;
                Some((
                    f64::from(p.x + e.x) + f64::from(e.width) / 2.0,
                    f64::from(p.y + e.y) + self.height(e) / 2.0,
                ))
            }),
            None => None,
        };
        let on = |a: f64, b: f64| (a - b).abs() <= 0.5;
        // (x0, y0, x1, y1, centred) for each line; frame first, then the block.
        let mut lines = Vec::new();
        let mut area = |x: f64, y: f64, w: f64, h: f64, mine: bool| {
            let (mx, my) = (x + w / 2.0, y + h / 2.0);
            let hit = |f: fn((f64, f64)) -> f64, m: f64| mine && centre.is_some_and(|c| on(f(c), m));
            lines.push((mx, y, mx, y + h, hit(|c| c.0, mx)));
            lines.push((x, my, x + w, my, hit(|c| c.1, my)));
        };
        area(0.0, 0.0, fw, fh, matches!(sel, Some(Sel::Panel(_))));
        if let Some(p) = panel {
            area(
                f64::from(p.x),
                f64::from(p.y),
                f64::from(p.width),
                f64::from(p.height),
                matches!(sel, Some(Sel::Element(..))),
            );
        }
        cr.set_line_width(1.0 / z);
        for (x0, y0, x1, y1, centred) in lines {
            if centred {
                cr.set_source_rgba(0.93, 0.27, 0.6, 0.95);
                cr.set_dash(&[], 0.0);
            } else {
                cr.set_source_rgba(0.93, 0.27, 0.6, 0.45);
                cr.set_dash(&[6.0 / z, 4.0 / z], 0.0);
            }
            cr.move_to(x0, y0);
            cr.line_to(x1, y1);
            let _ = cr.stroke();
        }
        cr.set_dash(&[], 0.0);
    }

    /// What lies under the point (frame coordinates), handles included.
    fn hit(&self, fx: f64, fy: f64) -> Option<(Sel, Drag)> {
        let z = self.view.get().2;
        let layout = self.layout.borrow();
        let near = |a: f64, b: f64, tol: f64| (a - b).abs() <= tol / z;
        // Handles of the selection.
        match self.selected.get().filter(|s| !self.is_locked(*s)) {
            Some(Sel::Element(pi, ei)) => {
                if let Some(p) = layout.panels.get(pi)
                    && let Some(e) = p.elements.get(ei)
                {
                    let (ex, ey) = (f64::from(p.x + e.x), f64::from(p.y + e.y));
                    let (ew, eh) = (f64::from(e.width), self.height(e));
                    if near(fx, ex + ew + 2.0, 8.0) && near(fy, ey + eh + 2.0, 8.0) {
                        return Some((
                            Sel::Element(pi, ei),
                            Drag::ScaleElement {
                                width: e.width,
                                height: eh,
                            },
                        ));
                    }
                    if near(fx, ex + ew, 8.0) && fy >= ey && fy <= ey + eh {
                        return Some((Sel::Element(pi, ei), Drag::ResizeElement { width: e.width }));
                    }
                }
            }
            Some(Sel::Panel(pi)) => {
                if let Some(p) = layout.panels.get(pi)
                    && near(fx, f64::from(p.x) + f64::from(p.width), 10.0)
                    && near(fy, f64::from(p.y) + f64::from(p.height), 10.0)
                {
                    return Some((
                        Sel::Panel(pi),
                        Drag::ResizePanel {
                            width: p.width,
                            height: p.height,
                        },
                    ));
                }
            }
            None => {}
        }
        let inside =
            |x: f64, y: f64, w: f64, h: f64| fx >= x - 2.0 && fx <= x + w + 2.0 && fy >= y - 2.0 && fy <= y + h + 2.0;
        // Elements first (on top), then the blocks; the last one drawn wins.
        // Hidden and locked layers let the click through.
        for (pi, p) in layout.panels.iter().enumerate().rev() {
            if p.hidden || p.locked {
                continue;
            }
            for (ei, e) in p.elements.iter().enumerate().rev() {
                if e.hidden || e.locked {
                    continue;
                }
                let (ex, ey) = (f64::from(p.x + e.x), f64::from(p.y + e.y));
                if inside(ex, ey, f64::from(e.width), self.height(e)) {
                    return Some((Sel::Element(pi, ei), Drag::Move { x: e.x, y: e.y }));
                }
            }
            if inside(f64::from(p.x), f64::from(p.y), f64::from(p.width), f64::from(p.height)) {
                return Some((Sel::Panel(pi), Drag::Move { x: p.x, y: p.y }));
            }
        }
        None
    }

    fn drag_begin(self: &Rc<Self>, x: f64, y: f64) {
        let (ox, oy, z) = self.view.get();
        let hit = self.hit((x - ox) / z, (y - oy) / z);
        let previous = self.selected.get();
        self.selected.set(hit.map(|(s, _)| s));
        self.drag.set(hit.map(|(_, d)| d));
        *self.scale_from.borrow_mut() = match hit {
            Some((Sel::Element(pi, ei), Drag::ScaleElement { .. })) => self.element(pi, ei),
            _ => None,
        };
        self.area.queue_draw();
        if previous != self.selected.get() {
            self.rebuild();
        }
    }

    fn drag_update(&self, dx: f64, dy: f64) {
        let (Some(sel), Some(drag)) = (self.selected.get(), self.drag.get()) else {
            return;
        };
        let z = self.view.get().2;
        let (fw, fh) = {
            let l = self.layout.borrow();
            (f64::from(l.width), f64::from(l.height))
        };
        // Pull towards the centre, only while the guides show it.
        let tol = if self.guides_button.is_active() {
            MAGNET / z
        } else {
            -1.0
        };
        match (sel, drag) {
            (Sel::Panel(pi), Drag::Move { x, y }) => self.edit_panel(pi, |p| {
                let (w, h) = (f64::from(p.width), f64::from(p.height));
                let nx = magnet(f64::from(x) + dx / z, w, fw, tol);
                let ny = magnet(f64::from(y) + dy / z, h, fh, tol);
                let pull = |n: f64, raw: f64| if n == raw { snap(n) } else { n };
                p.x = pull(nx, f64::from(x) + dx / z).clamp(0.0, (fw - w).max(0.0)) as i32;
                p.y = pull(ny, f64::from(y) + dy / z).clamp(0.0, (fh - h).max(0.0)) as i32;
            }),
            (Sel::Panel(pi), Drag::ResizePanel { width, height }) => self.edit_panel(pi, |p| {
                p.width = snap(f64::from(width) + dx / z).clamp(40.0, (fw - f64::from(p.x)).max(40.0)) as u32;
                p.height = snap(f64::from(height) + dy / z).clamp(30.0, (fh - f64::from(p.y)).max(30.0)) as u32;
            }),
            (Sel::Element(pi, ei), drag) => {
                let Some((pw, ph, eh)) = self.layout.borrow().panels.get(pi).and_then(|p| {
                    let e = p.elements.get(ei)?;
                    Some((f64::from(p.width), f64::from(p.height), self.height(e)))
                }) else {
                    return;
                };
                if let Drag::ScaleElement { width, height } = drag {
                    // Drag projected on the diagonal of the element.
                    let (w, h) = (f64::from(width), height.max(1.0));
                    let f = 1.0 + (dx / z * w + dy / z * h) / (w * w + h * h);
                    // Snapped width; the block grows if needed.
                    let nw = snap(w * f).max(layout::MIN_ELEMENT_WIDTH);
                    let f = nw / w;
                    let scaled = self
                        .scale_from
                        .borrow()
                        .as_ref()
                        .and_then(|o| Some(o.scaled(self.block(&o.kind)?, f)));
                    if let Some(scaled) = scaled {
                        self.edit_element(pi, ei, |e| *e = scaled);
                    }
                    return;
                }
                self.edit_element(pi, ei, |e| match drag {
                    Drag::Move { x, y } => {
                        let w = f64::from(e.width);
                        let (rx, ry) = (f64::from(x) + dx / z, f64::from(y) + dy / z);
                        let (nx, ny) = (magnet(rx, w, pw, tol), magnet(ry, eh, ph, tol));
                        let pull = |n: f64, raw: f64| if n == raw { snap(n) } else { n };
                        e.x = pull(nx, rx).clamp(0.0, (pw - w).max(0.0)) as i32;
                        e.y = pull(ny, ry).clamp(0.0, (ph - eh).max(0.0)) as i32;
                    }
                    Drag::ResizeElement { width } => {
                        e.width = snap(f64::from(width) + dx / z).clamp(40.0, (pw - f64::from(e.x)).max(40.0)) as u32;
                    }
                    Drag::ResizePanel { .. } | Drag::ScaleElement { .. } => {}
                });
            }
            _ => {}
        }
    }

    fn key(self: &Rc<Self>, key: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        if state.contains(gdk::ModifierType::CONTROL_MASK) {
            let sel = self.selected.get();
            match (key.to_lower(), sel) {
                (gdk::Key::c, Some(sel)) => self.copy(sel),
                (gdk::Key::x, Some(sel)) => {
                    self.copy(sel);
                    self.remove(sel);
                }
                (gdk::Key::v, _) => self.paste(),
                (gdk::Key::d, Some(sel)) => self.duplicate(sel),
                _ => return glib::Propagation::Proceed,
            }
            return glib::Propagation::Stop;
        }
        if key.to_lower() == gdk::Key::g && !state.contains(gdk::ModifierType::ALT_MASK) {
            self.guides_button.set_active(!self.guides_button.is_active());
            return glib::Propagation::Stop;
        }
        let Some(sel) = self.selected.get() else {
            return glib::Propagation::Proceed;
        };
        let (dx, dy) = match key {
            gdk::Key::Left => (-1, 0),
            gdk::Key::Right => (1, 0),
            gdk::Key::Up => (0, -1),
            gdk::Key::Down => (0, 1),
            gdk::Key::Delete | gdk::Key::KP_Delete => {
                self.remove(sel);
                return glib::Propagation::Stop;
            }
            gdk::Key::plus | gdk::Key::KP_Add | gdk::Key::equal => {
                self.scale(sel, SCALE_STEP);
                return glib::Propagation::Stop;
            }
            gdk::Key::minus | gdk::Key::KP_Subtract => {
                self.scale(sel, 1.0 / SCALE_STEP);
                return glib::Propagation::Stop;
            }
            _ => return glib::Propagation::Proceed,
        };
        if self.refuse_locked(sel) {
            return glib::Propagation::Stop;
        }
        match sel {
            Sel::Panel(pi) => self.edit_panel(pi, |p| {
                p.x = (p.x + dx).max(0);
                p.y = (p.y + dy).max(0);
            }),
            Sel::Element(pi, ei) => self.edit_element(pi, ei, |e| {
                e.x = (e.x + dx).max(0);
                e.y = (e.y + dy).max(0);
            }),
        }
        self.rebuild();
        glib::Propagation::Stop
    }

    /// Says so when `sel` is locked.
    fn refuse_locked(&self, sel: Sel) -> bool {
        let locked = self.is_locked(sel);
        if locked {
            (self.warn)(&tr!("This layer is locked: unlock it in the Layers tab"));
        }
        locked
    }

    fn remove(self: &Rc<Self>, sel: Sel) {
        if self.refuse_locked(sel) {
            return;
        }
        if let Sel::Panel(pi) = sel {
            let folded = self.folded.take();
            self.folded.replace(
                folded
                    .into_iter()
                    .filter(|i| *i != pi)
                    .map(|i| if i > pi { i - 1 } else { i })
                    .collect(),
            );
        }
        {
            let mut l = self.layout.borrow_mut();
            match sel {
                Sel::Panel(pi) if pi < l.panels.len() => {
                    l.panels.remove(pi);
                }
                Sel::Element(pi, ei) => {
                    if let Some(p) = l.panels.get_mut(pi)
                        && ei < p.elements.len()
                    {
                        p.elements.remove(ei);
                    }
                }
                _ => {}
            }
        }
        self.changed();
        self.select(match sel {
            Sel::Element(pi, _) => Some(Sel::Panel(pi)),
            Sel::Panel(_) => None,
        });
    }

    /// Centers the selection horizontally and / or vertically: an element
    /// in its block, a block in the frame.
    fn center(self: &Rc<Self>, sel: Sel, h: bool, v: bool) {
        let mid = |outer: f64, inner: f64| ((outer - inner) / 2.0).round().max(0.0) as i32;
        match sel {
            Sel::Element(pi, ei) => {
                let Some((pw, ph)) = self
                    .layout
                    .borrow()
                    .panels
                    .get(pi)
                    .map(|p| (f64::from(p.width), f64::from(p.height)))
                else {
                    return;
                };
                let eh = match self.element(pi, ei) {
                    Some(e) => self.height(&e),
                    None => return,
                };
                self.edit_element(pi, ei, |e| {
                    if h {
                        e.x = mid(pw, f64::from(e.width));
                    }
                    if v {
                        e.y = mid(ph, eh);
                    }
                });
            }
            Sel::Panel(pi) => {
                let (fw, fh) = {
                    let l = self.layout.borrow();
                    (f64::from(l.width), f64::from(l.height))
                };
                self.edit_panel(pi, |p| {
                    if h {
                        p.x = mid(fw, f64::from(p.width));
                    }
                    if v {
                        p.y = mid(fh, f64::from(p.height));
                    }
                });
            }
        }
        // The position rows show the new values once the click is over.
        self.rebuild_soon();
    }

    /// Keeps the selection for [`LayoutView::paste`].
    fn copy(self: &Rc<Self>, sel: Sel) {
        let clip = {
            let l = self.layout.borrow();
            match sel {
                Sel::Panel(pi) => l.panels.get(pi).cloned().map(Clip::Panel),
                Sel::Element(pi, ei) => l
                    .panels
                    .get(pi)
                    .and_then(|p| p.elements.get(ei))
                    .cloned()
                    .map(Clip::Element),
            }
        };
        if let Some(clip) = clip {
            (self.warn)(&match clip {
                Clip::Panel(_) => tr!("Block copied: Ctrl+V to paste it"),
                Clip::Element(_) => tr!("Element copied: Ctrl+V to paste it, as many times as needed"),
            });
            CLIPBOARD.with(|c| *c.borrow_mut() = Some(clip));
            // The "Paste" buttons become available.
            self.rebuild_soon();
        }
    }

    pub(super) fn can_paste() -> bool {
        CLIPBOARD.with(|c| c.borrow().is_some())
    }

    /// Pastes what was copied: an element right below the selected one (so
    /// pasting again stacks them) or at the bottom of the selected block; a
    /// block below the others. Blocks and frame grow to fit.
    fn paste(self: &Rc<Self>) {
        let Some(clip) = CLIPBOARD.with(|c| c.borrow().clone()) else {
            (self.warn)(&tr!("Nothing to paste: copy an element or a block first (Ctrl+C)"));
            return;
        };
        let new = match clip {
            Clip::Panel(mut panel) => {
                panel.locked = false;
                let mut l = self.layout.borrow_mut();
                let bottom = l.panels.iter().map(|p| p.y + p.height as i32).max();
                panel.y = bottom.map_or(10, |b| b + 10);
                l.panels.push(panel);
                let pi = l.panels.len() - 1;
                Self::grow_frame(&mut l, pi);
                Sel::Panel(pi)
            }
            Clip::Element(mut e) => {
                let pi = match self.selected.get() {
                    Some(sel) => sel.panel(),
                    None => match self.layout.borrow().panels.len() {
                        0 => usize::MAX,
                        n => n - 1,
                    },
                };
                let pi = if pi == usize::MAX { self.add_panel() } else { pi };
                let mut l = self.layout.borrow_mut();
                let Some(panel) = l.panels.get_mut(pi) else { return };
                let (x, y) = match self.selected.get().and_then(|s| match s {
                    Sel::Element(_, ei) => panel.elements.get(ei),
                    Sel::Panel(_) => None,
                }) {
                    Some(under) => (under.x, f64::from(under.y) + self.height(under) + 8.0),
                    None => {
                        let bottom = panel
                            .elements
                            .iter()
                            .map(|o| f64::from(o.y) + self.height(o))
                            .fold(0.0, f64::max);
                        (10, if panel.elements.is_empty() { 10.0 } else { bottom + 8.0 })
                    }
                };
                e.locked = false;
                e.x = x;
                e.y = snap(y) as i32;
                panel.elements.push(e);
                let ei = panel.elements.len() - 1;
                l.fit_block_to_element(pi, ei, &self.catalog);
                Sel::Element(pi, ei)
            }
        };
        self.changed();
        self.select(Some(new));
    }

    fn duplicate(self: &Rc<Self>, sel: Sel) {
        let new = {
            let mut l = self.layout.borrow_mut();
            match sel {
                Sel::Panel(pi) => {
                    let Some(mut copy) = l.panels.get(pi).cloned() else {
                        return;
                    };
                    copy.locked = false;
                    copy.x += 20;
                    copy.y += 20;
                    l.panels.push(copy);
                    Sel::Panel(l.panels.len() - 1)
                }
                Sel::Element(pi, ei) => {
                    let Some(p) = l.panels.get_mut(pi) else { return };
                    let Some(mut copy) = p.elements.get(ei).cloned() else {
                        return;
                    };
                    copy.locked = false;
                    copy.y += 20;
                    p.elements.push(copy);
                    Sel::Element(pi, p.elements.len() - 1)
                }
            }
        };
        self.changed();
        self.select(Some(new));
    }

    /// The frame grows to contain block `pi` if it overflows.
    fn grow_frame(l: &mut Layout, pi: usize) {
        if let Some(p) = l.panels.get(pi) {
            l.width = l.width.max((p.x.max(0) as u32) + p.width);
            l.height = l.height.max((p.y.max(0) as u32) + p.height);
        }
    }

    fn add_panel(self: &Rc<Self>) -> usize {
        let pi = {
            let mut l = self.layout.borrow_mut();
            let bottom = l.panels.iter().map(|p| p.y + p.height as i32).max();
            let name = tr!("Block {}", l.panels.len() + 1);
            let mut panel = Panel::new(name, 10, bottom.map_or(10, |b| b + 10));
            panel.width = panel.width.min(l.width.saturating_sub(20).max(40));
            l.panels.push(panel);
            let pi = l.panels.len() - 1;
            Self::grow_frame(&mut l, pi);
            pi
        };
        self.changed();
        self.select(Some(Sel::Panel(pi)));
        pi
    }

    /// Adds an element. `at` (frame coordinates, from a drop): in the block
    /// under that point, there; outside any block, in a new block there.
    /// Otherwise: below the others in the selected block (or the last one,
    /// or a new one).
    fn add_element(self: &Rc<Self>, block: &Block, at: Option<(f64, f64)>) {
        let under = at.and_then(|(fx, fy)| {
            let l = self.layout.borrow();
            l.panels
                .iter()
                .rposition(|p| {
                    fx >= f64::from(p.x)
                        && fy >= f64::from(p.y)
                        && fx < f64::from(p.x) + f64::from(p.width)
                        && fy < f64::from(p.y) + f64::from(p.height)
                })
                .map(|pi| (pi, fx - f64::from(l.panels[pi].x), fy - f64::from(l.panels[pi].y)))
        });
        let (pi, spot) = match (under, at) {
            (Some((pi, x, y)), _) => (pi, Some((x, y))),
            (None, Some((fx, fy))) => {
                let pi = self.add_panel();
                if let Some(p) = self.layout.borrow_mut().panels.get_mut(pi) {
                    p.x = snap(fx.max(0.0)) as i32;
                    p.y = snap(fy.max(0.0)) as i32;
                }
                (pi, Some((10.0, 10.0)))
            }
            (None, None) => {
                let pi = match self.selected.get() {
                    Some(sel) => Some(sel.panel()),
                    None => self.layout.borrow().panels.len().checked_sub(1),
                };
                (pi.unwrap_or_else(|| self.add_panel()), None)
            }
        };
        let ei = {
            let mut l = self.layout.borrow_mut();
            let Some(panel) = l.panels.get_mut(pi) else { return };
            let bottom = panel
                .elements
                .iter()
                .map(|e| f64::from(e.y) + self.height(e))
                .fold(0.0, f64::max);
            let mut e = Placed::new(block, 10, 0);
            e.width = e.width.min(panel.width.saturating_sub(20).max(40));
            match spot {
                Some((x, y)) => {
                    e.x = snap(x).clamp(0.0, f64::from(panel.width.saturating_sub(e.width))) as i32;
                    e.y = snap(y.max(0.0)) as i32;
                }
                None => {
                    e.y = if panel.elements.is_empty() {
                        10
                    } else {
                        snap(bottom + 8.0) as i32
                    };
                }
            }
            panel.elements.push(e);
            panel.elements.len() - 1
        };
        // The block grows to fit the element, and the frame to fit the block.
        self.layout.borrow_mut().fit_block_to_element(pi, ei, &self.catalog);
        self.changed();
        self.select(Some(Sel::Element(pi, ei)));
    }

    /// Frame fitted to the blocks (with a 10 px margin).
    fn fit_frame(self: &Rc<Self>) {
        {
            let mut l = self.layout.borrow_mut();
            if l.panels.is_empty() {
                return;
            }
            let w = l.panels.iter().map(|p| p.x.max(0) as u32 + p.width).max().unwrap_or(0);
            let h = l.panels.iter().map(|p| p.y.max(0) as u32 + p.height).max().unwrap_or(0);
            l.width = w + 10;
            l.height = h + 10;
        }
        self.changed();
        self.rebuild();
    }

    /// Rebuilds the right-hand panel (once the editor is ready: the screen
    /// size comes through its session).
    pub fn refresh(self: &Rc<Self>) {
        self.rebuild();
    }

    fn rebuild(self: &Rc<Self>) {
        for g in self.groups.borrow_mut().drain(..) {
            self.page.remove(&g);
        }
        let mut groups = Vec::new();
        match self.selected.get() {
            Some(Sel::Element(pi, ei)) => groups.extend(self.element_group(pi, ei)),
            Some(Sel::Panel(pi)) => groups.extend(self.panel_group(pi)),
            None => {}
        }
        if self.layout.borrow().is_empty()
            && let Some(convert) = self.convert.borrow().clone()
        {
            groups.push(Self::convert_group(convert));
        }
        groups.push(self.frame_group());
        for g in &groups {
            self.page.add(g);
        }
        *self.groups.borrow_mut() = groups;
        self.rebuild_layers();
    }

    /// Offers (or withdraws, with `None`) the conversion of the theme's text.
    pub fn set_convert(self: &Rc<Self>, convert: Option<Rc<dyn Fn()>>) {
        *self.convert.borrow_mut() = convert;
        self.rebuild();
        self.area.queue_draw();
    }
}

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
    let backdrop = Backdrop::sample(layout);
    for panel in layout.panels.iter().filter(|p| !p.hidden) {
        draw_panel(&cr, panel, &backdrop);
        for e in panel.elements.iter().filter(|e| !e.hidden) {
            let Some(block) = catalog.iter().find(|b| b.id == e.kind) else {
                continue;
            };
            let mut abs = e.clone();
            abs.x += panel.x;
            abs.y += panel.y;
            draw_block(&cr, &abs, &layout::geometry(e, block).0);
        }
    }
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
