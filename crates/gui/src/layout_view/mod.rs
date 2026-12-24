//! "Layout" tab of the editor: the widget frame with its blocks
//! (frames with a background and border) and their elements, dragged with the
//! mouse, and the properties of the selection.
//!
//! The preview uses the geometry of `core::layout` (the same as the script
//! drawn by conky), with sample values.

mod actions;
mod backdrop;
mod canvas;
mod layers;
mod palette;
#[cfg(test)]
mod parity;
mod properties;
mod render;
mod widgets;
mod zoom;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use adw::prelude::*;
use conky_studio_core::blocks::{self, Block, OptKind, OptValue};
use conky_studio_core::layout::{self, Clip, Drag, Drawn, History, Layout, Panel, Placed, Scaled, Sel};
use conky_studio_core::style::{BarStyle, Effect, GraphStyle, RingStyle};
use conky_studio_core::{tr, trn};
use gtk::cairo::{self, Context, FontSlant, FontWeight, LineCap};
use gtk::{gdk, glib, pango};

use backdrop::Backdrop;
pub(crate) use render::render_png;
use render::*;
use widgets::*;
use zoom::{Zoom, ZoomBar};
thread_local! {
    /// Centre guides shown, shared by every editor of the session.
    static GUIDES: Cell<bool> = const { Cell::new(true) };
    /// Side panels shown (elements and layers; properties), for the session.
    static LEFT_PANEL: Cell<bool> = const { Cell::new(true) };
    static RIGHT_PANEL: Cell<bool> = const { Cell::new(true) };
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
    /// Fitted, or the scale and position the user chose.
    zoom: Cell<Zoom>,
    zoom_bar: ZoomBar,
    /// Where the pointer is over the area.
    pointer: Cell<Option<(f64, f64)>>,
    /// Origin of the frame when a Ctrl + drag of the view started.
    panning: Cell<Option<(f64, f64)>>,
    drag: RefCell<Option<Drag>>,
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
    /// Show or fold the side panels, placed by the editor in its bar.
    pub left_button: gtk::ToggleButton,
    pub right_button: gtk::ToggleButton,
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

/// Position on the screens of the widget, for a frame of this size.
type OriginOf = Box<dyn Fn((u32, u32)) -> (i32, i32)>;

/// Zoom shortcut of the canvas.
type ZoomAction = fn(&LayoutView);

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
        let left_button = gtk::ToggleButton::builder()
            .icon_name("sidebar-show-symbolic")
            .tooltip_text(tr!("Elements and layers panel (F9)"))
            .active(LEFT_PANEL.get())
            .build();
        let right_button = gtk::ToggleButton::builder()
            .icon_name("sidebar-show-right-symbolic")
            .tooltip_text(tr!("Properties panel (Shift+F9)"))
            .active(RIGHT_PANEL.get())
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
            left_button: left_button.clone(),
            right_button: right_button.clone(),
            backdrop: Backdrop::default(),
            wallpaper: std::cell::OnceCell::new(),
            origin: RefCell::new(None),
            history: RefCell::new(History::new(layout.clone())),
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
            zoom: Cell::new(Zoom::Fit),
            zoom_bar: ZoomBar::new(),
            pointer: Cell::new(None),
            panning: Cell::new(None),
            drag: RefCell::new(None),
            changed: Box::new(changed),
            screen: Box::new(screen),
            warn: Box::new(warn),
            place_top_left: Box::new(place_top_left),
            rebuild_pending: Rc::new(RefCell::new(None)),
            convert: RefCell::new(None),
        });

        *view.me.borrow_mut() = Rc::downgrade(&view);
        let sidebar = view.sidebar();
        let separator = gtk::Separator::new(gtk::Orientation::Vertical);
        widget.append(&sidebar);
        widget.append(&separator);
        for w in [&sidebar, separator.upcast_ref()] {
            left_button.bind_property("active", w, "visible").sync_create().build();
        }
        right_button
            .bind_property("active", &view.page, "visible")
            .sync_create()
            .build();
        left_button.connect_toggled(|b| LEFT_PANEL.set(b.is_active()));
        right_button.connect_toggled(|b| RIGHT_PANEL.set(b.is_active()));
        paned.set_start_child(Some(&view.zoomable()));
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
        drag.connect_drag_begin(move |g, x, y| {
            if let Some(v) = weak.upgrade() {
                v.area.grab_focus();
                // Ctrl + drag moves the view, not the selection.
                if g.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) {
                    v.pan_begin();
                } else {
                    v.drag_begin(x, y);
                }
            }
        });
        let weak = Rc::downgrade(&view);
        drag.connect_drag_update(move |_, dx, dy| {
            if let Some(v) = weak.upgrade() {
                if v.panning.get().is_some() {
                    v.pan_update(dx, dy);
                } else {
                    v.drag_update(dx, dy);
                }
            }
        });
        let weak = Rc::downgrade(&view);
        drag.connect_drag_end(move |_, _, _| {
            if let Some(v) = weak.upgrade()
                && !v.pan_end()
                && let Some(drag) = v.drag.take()
            {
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
        for (trigger, right) in [("F9", false), ("<Shift>F9", true)] {
            let weak = Rc::downgrade(&view);
            shortcuts.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(trigger),
                Some(gtk::CallbackAction::new(move |_, _| {
                    if let Some(v) = weak.upgrade() {
                        let b = if right { &v.right_button } else { &v.left_button };
                        b.set_active(!b.is_active());
                    }
                    glib::Propagation::Stop
                })),
            ));
        }
        let zooms: [(&str, ZoomAction); 7] = [
            ("<Control>plus", |v| v.zoom_by(1.25, None)),
            ("<Control>equal", |v| v.zoom_by(1.25, None)),
            ("<Control>KP_Add", |v| v.zoom_by(1.25, None)),
            ("<Control>minus", |v| v.zoom_by(0.8, None)),
            ("<Control>KP_Subtract", |v| v.zoom_by(0.8, None)),
            ("<Control>0", |v| v.zoom_fit()),
            ("<Control>1", |v| v.zoom_to(1.0, None)),
        ];
        for (trigger, zoom) in zooms {
            let weak = Rc::downgrade(&view);
            shortcuts.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(trigger),
                Some(gtk::CallbackAction::new(move |_, _| {
                    if let Some(v) = weak.upgrade() {
                        zoom(&v);
                    }
                    glib::Propagation::Stop
                })),
            ));
        }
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

    fn block(&self, kind: &str) -> Option<&Block> {
        self.catalog.iter().find(|b| b.id == kind)
    }

    fn height(&self, e: &Placed) -> f64 {
        layout::element_height(e, &self.catalog)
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
