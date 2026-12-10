//! Onglet « Disposition » de l'éditeur : le cadre du widget avec ses blocs
//! (cadres avec fond et bordure) et leurs éléments, que l'on glisse à la
//! souris, et les propriétés de la sélection.
//!
//! L'aperçu reprend la géométrie de `core::layout` (la même que le script
//! dessiné par conky), avec des valeurs d'exemple.

mod properties;
mod render;
mod widgets;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use conky_studio_core::blocks::{self, Block, OptKind, OptValue};
use conky_studio_core::layout::{self, Drawn, Layout, Panel, Placed};
use conky_studio_core::style::{self, BarStyle, Effect, GraphStyle, RingStyle};
use conky_studio_core::{tr, trn};
use gtk::cairo::{self, Context, FontSlant, FontWeight, LineCap};
use gtk::{gdk, glib, pango};

use render::*;
use widgets::*;
/// Pas de la grille d'aimantation, en pixels.
const SNAP: f64 = 5.0;
/// Marge autour du cadre dans l'aperçu.
const PAD: f64 = 24.0;

/// Sélection : un bloc, ou un élément d'un bloc.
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
    Move { x: i32, y: i32 },
    ResizePanel { width: u32, height: u32 },
    ResizeElement { width: u32 },
}

pub struct LayoutView {
    pub widget: gtk::Paned,
    pub layout: Rc<RefCell<Layout>>,
    catalog: Rc<Vec<Block>>,
    area: gtk::DrawingArea,
    page: adw::PreferencesPage,
    groups: RefCell<Vec<adw::PreferencesGroup>>,
    selected: Cell<Option<Sel>>,
    /// Origine et échelle du cadre dans la zone de dessin.
    view: Cell<(f64, f64, f64)>,
    drag: Cell<Option<Drag>>,
    changed: Box<dyn Fn()>,
    /// Zone utilisable de l'écran du widget et marges de conky : (largeur, hauteur, marge).
    screen: Box<dyn Fn() -> Option<(u32, u32, u32)>>,
    /// Place le widget dans le coin haut-gauche de cette zone.
    place_top_left: Box<dyn Fn()>,
    /// Avertissement à afficher (blocs redimensionnés…).
    warn: Box<dyn Fn(&str)>,
    rebuild_pending: Rc<RefCell<Option<glib::SourceId>>>,
    /// Conversion du texte du thème en éléments (proposée tant qu'il n'y a
    /// pas de disposition).
    convert: RefCell<Option<Rc<dyn Fn()>>>,
    /// Annuler / rétablir (Ctrl+Z, Ctrl+Maj+Z), placés par l'éditeur dans sa barre.
    pub undo_button: gtk::Button,
    pub redo_button: gtk::Button,
    history: RefCell<History>,
    history_pending: Rc<RefCell<Option<glib::SourceId>>>,
    /// Lien vers soi, pour les rappels différés.
    me: RefCell<std::rc::Weak<LayoutView>>,
}

/// Historique de la disposition : états précédents et annulés, et le
/// dernier état enregistré (celui affiché quand rien n'est en cours).
struct History {
    undo: Vec<Layout>,
    redo: Vec<Layout>,
    last: Layout,
}

/// Modifications regroupées en une étape d'historique (un glisser, une saisie).
const HISTORY_DELAY: std::time::Duration = std::time::Duration::from_millis(400);
const HISTORY_MAX: usize = 100;

fn snap(v: f64) -> f64 {
    (v / SNAP).round() * SNAP
}

/// Applique le choix n° `usize` d'une liste à un élément.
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
        let widget = gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_child(&area)
            .end_child(&page)
            .resize_end_child(false)
            .shrink_end_child(false)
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
        let view = Rc::new(LayoutView {
            widget,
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
            changed: Box::new(changed),
            screen: Box::new(screen),
            warn: Box::new(warn),
            place_top_left: Box::new(place_top_left),
            rebuild_pending: Rc::new(RefCell::new(None)),
            convert: RefCell::new(None),
        });

        *view.me.borrow_mut() = Rc::downgrade(&view);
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
                if matches!(drag, Drag::ResizePanel { .. }) {
                    v.constrain(false);
                }
                v.rebuild();
            }
        });
        area.add_controller(drag);

        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(&view);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(v) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            v.key(key)
        });
        area.add_controller(keys);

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
        // Raccourcis actifs partout dans l'onglet (une zone de saisie garde
        // son propre Ctrl+Z).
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

        view.rebuild();
        view
    }

    /// Enregistre l'état courant comme une étape (s'il a changé).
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

    /// Oublie l'historique : l'état courant devient le point de départ.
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

    /// Affiche un état de l'historique et l'envoie au widget.
    fn restore(self: &Rc<Self>, layout: Layout) {
        *self.layout.borrow_mut() = layout;
        // La sélection peut ne plus exister.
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

    /// Redessine et prévient l'éditeur.
    fn changed(&self) {
        self.area.queue_draw();
        (self.changed)();
        self.update_history_buttons();
        // Étape d'historique une fois la modification terminée.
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
        self.changed();
    }

    /// Après un changement de taille : blocs ramenés dans le cadre, éléments
    /// dans leur bloc, avec un avertissement. Le panneau est reconstruit tout
    /// de suite ou un peu plus tard (pour ne pas détruire la ligne en cours
    /// de saisie).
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
        // Cadre du widget, avec une grille légère.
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
            draw_panel(cr, panel);
            for e in &panel.elements {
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
            // Contour du bloc : plein et avec poignée s'il est sélectionné.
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
                cr.rectangle(ex + ew + 2.0 - s / 2.0, ey + eh / 2.0 - s, s, 2.0 * s);
                let _ = cr.fill();
            }
        }
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.3);
        cr.set_line_width(1.0 / z);
        cr.rectangle(0.0, 0.0, fw, fh);
        let _ = cr.stroke();
        let _ = cr.restore();
    }

    /// Ce qui se trouve sous le point (coordonnées du cadre), poignées comprises.
    fn hit(&self, fx: f64, fy: f64) -> Option<(Sel, Drag)> {
        let z = self.view.get().2;
        let layout = self.layout.borrow();
        let near = |a: f64, b: f64, tol: f64| (a - b).abs() <= tol / z;
        // Poignées de la sélection.
        match self.selected.get() {
            Some(Sel::Element(pi, ei)) => {
                if let Some(p) = layout.panels.get(pi)
                    && let Some(e) = p.elements.get(ei)
                {
                    let (ex, ey) = (f64::from(p.x + e.x), f64::from(p.y + e.y));
                    if near(fx, ex + f64::from(e.width), 8.0) && fy >= ey && fy <= ey + self.height(e) {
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
        // Éléments d'abord (au-dessus), puis les blocs ; le dernier dessiné gagne.
        for (pi, p) in layout.panels.iter().enumerate().rev() {
            for (ei, e) in p.elements.iter().enumerate().rev() {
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
        match (sel, drag) {
            (Sel::Panel(pi), Drag::Move { x, y }) => self.edit_panel(pi, |p| {
                p.x = snap(f64::from(x) + dx / z).clamp(0.0, (fw - f64::from(p.width)).max(0.0)) as i32;
                p.y = snap(f64::from(y) + dy / z).clamp(0.0, (fh - f64::from(p.height)).max(0.0)) as i32;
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
                self.edit_element(pi, ei, |e| match drag {
                    Drag::Move { x, y } => {
                        e.x = snap(f64::from(x) + dx / z).clamp(0.0, (pw - f64::from(e.width)).max(0.0)) as i32;
                        e.y = snap(f64::from(y) + dy / z).clamp(0.0, (ph - eh).max(0.0)) as i32;
                    }
                    Drag::ResizeElement { width } => {
                        e.width = snap(f64::from(width) + dx / z).clamp(40.0, (pw - f64::from(e.x)).max(40.0)) as u32;
                    }
                    Drag::ResizePanel { .. } => {}
                });
            }
            _ => {}
        }
    }

    fn key(self: &Rc<Self>, key: gdk::Key) -> glib::Propagation {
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
            _ => return glib::Propagation::Proceed,
        };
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

    fn remove(self: &Rc<Self>, sel: Sel) {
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

    fn duplicate(self: &Rc<Self>, sel: Sel) {
        let new = {
            let mut l = self.layout.borrow_mut();
            match sel {
                Sel::Panel(pi) => {
                    let Some(mut copy) = l.panels.get(pi).cloned() else {
                        return;
                    };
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
                    copy.y += 20;
                    p.elements.push(copy);
                    Sel::Element(pi, p.elements.len() - 1)
                }
            }
        };
        self.changed();
        self.select(Some(new));
    }

    /// Le cadre grandit pour contenir le bloc `pi` s'il dépasse.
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

    /// Ajoute un élément au bloc sélectionné (ou au dernier, ou à un nouveau).
    fn add_element(self: &Rc<Self>, block: &Block) {
        let pi = match self.selected.get() {
            Some(sel) => sel.panel(),
            None => match self.layout.borrow().panels.len() {
                0 => usize::MAX,
                n => n - 1,
            },
        };
        let pi = if pi == usize::MAX { self.add_panel() } else { pi };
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
            e.y = if panel.elements.is_empty() {
                10
            } else {
                snap(bottom + 8.0) as i32
            };
            // Le bloc grandit pour accueillir l'élément.
            let need = (f64::from(e.y) + self.height(&e) + 10.0).ceil() as u32;
            panel.height = panel.height.max(need);
            panel.elements.push(e);
            let ei = panel.elements.len() - 1;
            Self::grow_frame(&mut l, pi);
            ei
        };
        self.changed();
        self.select(Some(Sel::Element(pi, ei)));
    }

    /// Cadre ajusté aux blocs (avec une marge de 10 px).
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

    /// Reconstruit le panneau de droite (une fois l'éditeur prêt : la taille
    /// de l'écran passe par sa session).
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
        groups.push(self.add_group());
        groups.push(self.frame_group());
        for g in &groups {
            self.page.add(g);
        }
        *self.groups.borrow_mut() = groups;
    }

    /// Propose (ou retire, avec `None`) la conversion du texte du thème.
    pub fn set_convert(self: &Rc<Self>, convert: Option<Rc<dyn Fn()>>) {
        *self.convert.borrow_mut() = convert;
        self.rebuild();
        self.area.queue_draw();
    }
}
