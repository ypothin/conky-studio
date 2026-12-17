//! What the user does to the layout: the operations of `core::layout` on the
//! selection, the undo history, the keys.

use super::*;

/// Changes grouped into one history step (a drag, an input).
const HISTORY_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

/// Factor of one step of the "smaller / larger" buttons and keys.
pub(super) const SCALE_STEP: f64 = 1.1;

thread_local! {
    /// What Ctrl+C keeps, for Ctrl+V: shared by every editor, so an element
    /// can go from one theme to another.
    static CLIPBOARD: RefCell<Option<Clip>> = const { RefCell::new(None) };
}

impl LayoutView {
    /// Records the current state as a step (if it changed).
    pub(super) fn commit(&self) {
        self.history.borrow_mut().commit(&self.layout.borrow());
        self.update_history_buttons();
    }

    pub(super) fn update_history_buttons(&self) {
        let (undo, redo) = self.history.borrow().available(&self.layout.borrow());
        self.undo_button.set_sensitive(undo);
        self.redo_button.set_sensitive(redo);
    }

    /// Forgets the history: the current state becomes the starting point.
    pub fn reset_history(&self) {
        *self.history.borrow_mut() = History::new(self.layout.borrow().clone());
        self.update_history_buttons();
    }

    pub fn undo(self: &Rc<Self>) {
        let state = self.history.borrow_mut().undo(&self.layout.borrow());
        match state {
            Some(layout) => self.restore(layout),
            None => self.update_history_buttons(),
        }
    }

    pub fn redo(self: &Rc<Self>) {
        let state = self.history.borrow_mut().redo(&self.layout.borrow());
        match state {
            Some(layout) => self.restore(layout),
            None => self.update_history_buttons(),
        }
    }

    /// Shows a state from the history and sends it to the widget.
    pub(super) fn restore(self: &Rc<Self>, layout: Layout) {
        *self.layout.borrow_mut() = layout;
        // The selection may no longer exist.
        let lost = self.selected.get().is_some_and(|s| !self.layout.borrow().exists(s));
        if lost {
            self.selected.set(None);
        }
        self.drag.take();
        self.area.queue_draw();
        (self.changed)();
        self.rebuild();
        self.update_history_buttons();
    }

    /// Redraws and notifies the editor.
    pub(super) fn changed(&self) {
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

    pub(super) fn edit_panel(&self, pi: usize, f: impl FnOnce(&mut Panel)) {
        if let Some(p) = self.layout.borrow_mut().panels.get_mut(pi) {
            f(p);
        }
        self.changed();
    }

    pub(super) fn edit_element(&self, pi: usize, ei: usize, f: impl FnOnce(&mut Placed)) {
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

    /// Enlarges (`factor` > 1) or shrinks the selection keeping its
    /// proportions.
    pub(super) fn scale(self: &Rc<Self>, sel: Sel, factor: f64) {
        if self.refuse_locked(sel) {
            return;
        }
        let scaled = self.layout.borrow_mut().scale(sel, factor, &self.catalog);
        match scaled {
            Scaled::Done => self.changed(),
            Scaled::Nothing => return,
            Scaled::FrameFull => {
                (self.warn)(&tr!("The block already fills the frame"));
                return;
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
    pub(super) fn constrain(self: &Rc<Self>, rebuild_now: bool) {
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

    pub(super) fn key(self: &Rc<Self>, key: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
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
        self.layout.borrow_mut().nudge(sel, dx, dy, &self.catalog);
        self.changed();
        self.rebuild();
        glib::Propagation::Stop
    }

    /// Says so when `sel` is locked.
    pub(super) fn refuse_locked(&self, sel: Sel) -> bool {
        let locked = self.layout.borrow().is_locked(sel);
        if locked {
            (self.warn)(&tr!("This layer is locked: unlock it in the Layers tab"));
        }
        locked
    }

    pub(super) fn remove(self: &Rc<Self>, sel: Sel) {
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
        let next = self.layout.borrow_mut().remove(sel);
        self.changed();
        self.select(next);
    }

    /// Centers the selection horizontally and / or vertically.
    pub(super) fn center(self: &Rc<Self>, sel: Sel, h: bool, v: bool) {
        self.layout.borrow_mut().center(sel, h, v, &self.catalog);
        self.changed();
        // The position rows show the new values once the click is over.
        self.rebuild_soon();
    }

    /// Keeps the selection for [`LayoutView::paste`].
    pub(super) fn copy(self: &Rc<Self>, sel: Sel) {
        let clip = self.layout.borrow().copy(sel);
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

    /// Selects what was just added, if anything was.
    pub(super) fn show_new(self: &Rc<Self>, new: Option<Sel>) {
        if new.is_some() {
            self.changed();
            self.select(new);
        }
    }

    /// Pastes what was copied near the selection.
    pub(super) fn paste(self: &Rc<Self>) {
        let Some(clip) = CLIPBOARD.with(|c| c.borrow().clone()) else {
            (self.warn)(&tr!("Nothing to paste: copy an element or a block first (Ctrl+C)"));
            return;
        };
        let selected = self.selected.get();
        let new = self.layout.borrow_mut().paste(clip, selected, &self.catalog);
        self.show_new(new);
    }

    pub(super) fn duplicate(self: &Rc<Self>, sel: Sel) {
        let new = self.layout.borrow_mut().duplicate(sel);
        self.show_new(new);
    }

    pub(super) fn add_panel(self: &Rc<Self>) {
        let pi = self.layout.borrow_mut().add_panel();
        self.show_new(Some(Sel::Panel(pi)));
    }

    /// Adds an element, where it was dropped (`at`, frame coordinates) or near
    /// the selection.
    pub(super) fn add_element(self: &Rc<Self>, block: &Block, at: Option<(f64, f64)>) {
        let selected = self.selected.get();
        let new = self.layout.borrow_mut().add_element(block, at, selected, &self.catalog);
        self.show_new(new);
    }

    /// Frame fitted to the blocks.
    pub(super) fn fit_frame(self: &Rc<Self>) {
        if self.layout.borrow_mut().fit_frame() {
            self.changed();
            self.rebuild();
        }
    }
}
