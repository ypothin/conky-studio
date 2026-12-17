//! "Layers" tab of the left-hand panel: the blocks and their elements as a
//! tree, the top one first, to select, rename, hide, lock and reorder them.

use super::*;

/// Prefix of the text carried by a dragged row (then "block" or "block:element").
const DRAG_PREFIX: &str = "conky-studio-layer:";

/// What a row shows. The list is only rebuilt when this changes: a selection
/// keeps the rows (and their scroll position, and double clicks) as they are.
#[derive(Clone, PartialEq)]
pub(super) struct Line {
    sel: Sel,
    icon: String,
    name: String,
    hidden: bool,
    locked: bool,
    /// Its block is hidden.
    faded: bool,
    /// Blocks with elements: are they folded?
    folded: Option<bool>,
}

/// Name of a row and the entry that replaces it while renaming.
#[derive(Clone)]
pub(super) struct NameCell {
    stack: gtk::Stack,
    entry: gtk::Entry,
}

fn encode(sel: Sel) -> String {
    match sel {
        Sel::Panel(pi) => format!("{DRAG_PREFIX}{pi}"),
        Sel::Element(pi, ei) => format!("{DRAG_PREFIX}{pi}:{ei}"),
    }
}

fn decode(text: &str) -> Option<Sel> {
    let mut parts = text.strip_prefix(DRAG_PREFIX)?.split(':').map(str::parse::<usize>);
    let pi = parts.next()?.ok()?;
    match parts.next() {
        Some(ei) => Some(Sel::Element(pi, ei.ok()?)),
        None => Some(Sel::Panel(pi)),
    }
}

impl LayoutView {
    /// Builds the tab; the rows are filled by `rebuild_layers`.
    pub(super) fn layers(self: &Rc<Self>) -> gtk::Widget {
        let button = |icon: &str, tip: String, run: fn(&Rc<LayoutView>)| {
            let b = gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(tip)
                .css_classes(["flat"])
                .build();
            let weak = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(v) = weak.upgrade() {
                    run(&v);
                }
            });
            b
        };
        let tools = gtk::Box::builder()
            .spacing(2)
            .margin_start(6)
            .margin_end(6)
            .margin_bottom(4)
            .build();
        tools.append(&button("list-add-symbolic", tr!("New block"), |v| {
            v.add_panel();
        }));
        self.layer_tools.set_hexpand(true);
        self.layer_tools.set_halign(gtk::Align::End);
        self.layer_tools
            .append(&button("go-up-symbolic", tr!("Bring forward"), |v| v.raise(true)));
        self.layer_tools
            .append(&button("go-down-symbolic", tr!("Send backward"), |v| v.raise(false)));
        self.layer_tools
            .append(&button("edit-copy-symbolic", tr!("Duplicate (Ctrl+D)"), |v| {
                if let Some(sel) = v.selected.get() {
                    v.duplicate(sel);
                }
            }));
        self.layer_tools
            .append(&button("user-trash-symbolic", tr!("Remove (Delete)"), |v| {
                if let Some(sel) = v.selected.get() {
                    v.remove(sel);
                }
            }));
        tools.append(&self.layer_tools);

        self.outline.set_placeholder(Some(
            &gtk::Label::builder()
                .label(tr!("No block yet: add one, or pick an element in the other tab."))
                .css_classes(["dim-label"])
                .wrap(true)
                .justify(gtk::Justification::Center)
                .margin_top(24)
                .margin_start(16)
                .margin_end(16)
                .build(),
        ));
        let weak = Rc::downgrade(self);
        self.outline.connect_row_activated(move |_, row| {
            let Some(v) = weak.upgrade() else { return };
            let sel = v.lines.borrow().get(row.index() as usize).map(|l| l.sel);
            if sel.is_some() && sel != v.selected.get() {
                v.select(sel);
            }
        });
        // Keys of the canvas, except the arrows (they move in the list).
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, state| {
            let Some(v) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if v.renaming.get() || matches!(key, gdk::Key::Up | gdk::Key::Down | gdk::Key::Left | gdk::Key::Right) {
                return glib::Propagation::Proceed;
            }
            if key == gdk::Key::F2 {
                let index = v.lines.borrow().iter().position(|l| Some(l.sel) == v.selected.get());
                if let Some(i) = index {
                    v.start_rename(i);
                }
                return glib::Propagation::Stop;
            }
            v.key(key, state)
        });
        self.outline.add_controller(keys);

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&tools);
        content.append(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .child(&self.outline)
                .build(),
        );
        content.append(
            &gtk::Label::builder()
                .label(tr!(
                    "The top one covers the others. Drag to reorder, double-click to rename."
                ))
                .css_classes(["caption", "dim-label"])
                .wrap(true)
                .width_chars(20)
                .max_width_chars(30)
                .xalign(0.0)
                .margin_top(6)
                .margin_bottom(10)
                .margin_start(12)
                .margin_end(12)
                .build(),
        );
        content.upcast()
    }

    /// Rows to show, the top layer first.
    fn layer_lines(&self) -> Vec<Line> {
        let layout = self.layout.borrow();
        let folded = self.folded.borrow();
        let mut lines = Vec::new();
        for (pi, p) in layout.panels.iter().enumerate().rev() {
            let closed = folded.contains(&pi);
            lines.push(Line {
                sel: Sel::Panel(pi),
                icon: "window-new-symbolic".into(),
                name: if p.name.trim().is_empty() {
                    tr!("Unnamed block")
                } else {
                    p.name.clone()
                },
                hidden: p.hidden,
                locked: p.locked,
                faded: false,
                folded: (!p.elements.is_empty()).then_some(closed),
            });
            if closed {
                continue;
            }
            for (ei, e) in p.elements.iter().enumerate().rev() {
                let (icon, title) = self.block(&e.kind).map_or_else(
                    || ("image-missing-symbolic".to_owned(), e.kind.clone()),
                    |b| (b.icon.to_string(), b.title.clone()),
                );
                lines.push(Line {
                    sel: Sel::Element(pi, ei),
                    icon,
                    name: if e.name.is_empty() { title } else { e.name.clone() },
                    hidden: e.hidden,
                    locked: e.locked,
                    faded: p.hidden,
                    folded: None,
                });
            }
        }
        lines
    }

    /// Updates the list, the selection highlighted.
    pub(super) fn rebuild_layers(self: &Rc<Self>) {
        let sel = self.selected.get();
        // A selected element is always visible.
        if let Some(Sel::Element(pi, _)) = sel {
            self.folded.borrow_mut().remove(&pi);
        }
        self.layer_tools.set_sensitive(sel.is_some());
        let lines = self.layer_lines();
        if lines != *self.lines.borrow() {
            self.renaming.set(false);
            while let Some(row) = self.outline.row_at_index(0) {
                self.outline.remove(&row);
            }
            let mut names = Vec::new();
            for (i, line) in lines.iter().enumerate() {
                let (row, name) = self.layer_row(i, line);
                self.outline.append(&row);
                names.push(name);
            }
            *self.layer_names.borrow_mut() = names;
            *self.lines.borrow_mut() = lines;
        }
        let index = self.lines.borrow().iter().position(|l| Some(l.sel) == sel);
        match index.and_then(|i| self.outline.row_at_index(i as i32)) {
            Some(row) => self.outline.select_row(Some(&row)),
            None => self.outline.unselect_all(),
        }
    }

    fn layer_row(self: &Rc<Self>, index: usize, line: &Line) -> (gtk::ListBoxRow, NameCell) {
        let sel = line.sel;
        let element = matches!(sel, Sel::Element(..));
        let content = gtk::Box::builder()
            .spacing(6)
            .margin_start(if element { 26 } else { 0 })
            .build();

        // Fold / unfold a block.
        if let Some(folded) = line.folded {
            let fold = gtk::Button::builder()
                .icon_name(if folded {
                    "pan-end-symbolic"
                } else {
                    "pan-down-symbolic"
                })
                .tooltip_text(if folded { tr!("Show its elements") } else { tr!("Fold") })
                .css_classes(["flat", "layer-button"])
                .valign(gtk::Align::Center)
                .build();
            let weak = Rc::downgrade(self);
            fold.connect_clicked(move |_| {
                let Some(v) = weak.upgrade() else { return };
                let pi = sel.panel();
                if folded {
                    v.folded.borrow_mut().remove(&pi);
                } else {
                    // The selection stays in a visible row.
                    if matches!(v.selected.get(), Some(Sel::Element(s, _)) if s == pi) {
                        v.selected.set(Some(Sel::Panel(pi)));
                        v.area.queue_draw();
                    }
                    v.folded.borrow_mut().insert(pi);
                }
                v.rebuild_soon();
            });
            content.append(&fold);
        } else if !element {
            content.set_margin_start(26);
        }

        let dim = line.hidden || line.faded;
        let icon = gtk::Image::from_icon_name(&line.icon);
        let label = gtk::Label::builder()
            .label(line.name.as_str())
            .ellipsize(pango::EllipsizeMode::End)
            .xalign(0.0)
            .hexpand(true)
            .build();
        if !element {
            label.add_css_class("heading");
        }
        if dim {
            icon.add_css_class("dim-label");
            label.add_css_class("dim-label");
        }
        let entry = gtk::Entry::builder().hexpand(true).width_chars(8).build();
        let stack = gtk::Stack::builder().hexpand(true).hhomogeneous(false).build();
        stack.add_named(&label, Some("name"));
        stack.add_named(&entry, Some("entry"));
        content.append(&icon);
        content.append(&stack);

        content.append(&self.layer_toggle(
            sel,
            line.locked,
            ["changes-prevent-symbolic", "changes-allow-symbolic"],
            [
                tr!("Locked: the mouse ignores it. Click to unlock"),
                tr!("Lock: the mouse will ignore it"),
            ],
            |hidden_locked| hidden_locked.1,
        ));
        content.append(&self.layer_toggle(
            sel,
            line.hidden,
            ["view-conceal-symbolic", "view-reveal-symbolic"],
            [tr!("Hidden: click to show it"), tr!("Hide")],
            |hidden_locked| hidden_locked.0,
        ));

        let row = gtk::ListBoxRow::builder()
            .child(&content)
            .css_classes(["layer-row"])
            .build();

        // Double click: rename.
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(self);
        click.connect_pressed(move |_, n, _, _| {
            if n == 2
                && let Some(v) = weak.upgrade()
            {
                v.start_rename(index);
            }
        });
        stack.add_controller(click);
        let weak = Rc::downgrade(self);
        entry.connect_activate(move |_| {
            if let Some(v) = weak.upgrade() {
                v.end_rename(index, true);
            }
        });
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(self);
        focus.connect_leave(move |_| {
            if let Some(v) = weak.upgrade() {
                v.end_rename(index, true);
            }
        });
        entry.add_controller(focus);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape
                && let Some(v) = weak.upgrade()
            {
                v.end_rename(index, false);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        entry.add_controller(keys);

        // Drag a row onto another: just above or below it, or into a block.
        let source = gtk::DragSource::builder().actions(gdk::DragAction::MOVE).build();
        source.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&encode(sel).to_value())));
        let weak_row = row.downgrade();
        source.connect_drag_begin(move |source, _| {
            if let Some(row) = weak_row.upgrade() {
                source.set_icon(Some(&gtk::WidgetPaintable::new(Some(&row))), 12, 12);
            }
        });
        content.add_controller(source);
        let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::MOVE);
        let weak = Rc::downgrade(self);
        target.connect_drop(move |target, value, _, y| {
            let (Some(v), Ok(text)) = (weak.upgrade(), value.get::<String>()) else {
                return false;
            };
            let Some(from) = decode(&text) else { return false };
            let above = target.widget().is_some_and(|w| y < f64::from(w.height()) / 2.0);
            // Once the drop is over: the rows are rebuilt.
            glib::idle_add_local_once(move || v.drop_layer(from, sel, above));
            true
        });
        row.add_controller(target);

        (row, NameCell { stack, entry })
    }

    /// Small button of a row that switches "hidden" or "locked".
    fn layer_toggle(
        self: &Rc<Self>,
        sel: Sel,
        on: bool,
        icons: [&str; 2],
        tips: [String; 2],
        field: for<'a> fn((&'a mut bool, &'a mut bool)) -> &'a mut bool,
    ) -> gtk::Button {
        let i = usize::from(!on);
        let button = gtk::Button::builder()
            .icon_name(icons[i])
            .tooltip_text(tips[i].as_str())
            .valign(gtk::Align::Center)
            .css_classes(["flat", "layer-button"])
            .build();
        if !on {
            button.add_css_class("dim-label");
        }
        let weak = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            let Some(v) = weak.upgrade() else { return };
            match sel {
                Sel::Panel(pi) => v.edit_panel(pi, |p| *field((&mut p.hidden, &mut p.locked)) = !on),
                Sel::Element(pi, ei) => {
                    v.edit_element(pi, ei, |e| *field((&mut e.hidden, &mut e.locked)) = !on);
                }
            }
            v.rebuild_soon();
        });
        button
    }

    fn start_rename(self: &Rc<Self>, index: usize) {
        let Some(cell) = self.layer_names.borrow().get(index).cloned() else {
            return;
        };
        let Some(name) = self.lines.borrow().get(index).map(|l| l.name.clone()) else {
            return;
        };
        cell.entry.set_text(&name);
        cell.stack.set_visible_child_name("entry");
        cell.entry.grab_focus();
        self.renaming.set(true);
    }

    fn end_rename(self: &Rc<Self>, index: usize, keep: bool) {
        if !self.renaming.replace(false) {
            return;
        }
        let Some(cell) = self.layer_names.borrow().get(index).cloned() else {
            return;
        };
        let Some(line) = self.lines.borrow().get(index).cloned() else {
            return;
        };
        cell.stack.set_visible_child_name("name");
        let name = cell.entry.text().trim().to_owned();
        if !keep || name == line.name {
            return;
        }
        match line.sel {
            Sel::Panel(_) if name.is_empty() => return,
            Sel::Panel(pi) => self.edit_panel(pi, |p| p.name = name),
            // Emptied: back to the name of its kind.
            Sel::Element(pi, ei) => self.edit_element(pi, ei, |e| e.name = name),
        }
        self.rebuild_soon();
    }

    /// Moves the selection one step up or down in its block, or a block
    /// among the others.
    fn raise(self: &Rc<Self>, up: bool) {
        let Some(sel) = self.selected.get() else { return };
        let i = match sel {
            Sel::Panel(i) | Sel::Element(_, i) => i,
        };
        // Slots are counted with the layer still in place.
        let slot = if up { Some(i + 2) } else { i.checked_sub(1) };
        if let Some(slot) = slot {
            self.move_layer(sel, sel.panel(), slot);
        }
    }

    /// Row `from` dropped on the upper or lower half of row `target`.
    fn drop_layer(self: &Rc<Self>, from: Sel, target: Sel, above: bool) {
        let pi = target.panel();
        // The list shows the last drawn first: above is after.
        let slot = match (from, target) {
            (Sel::Panel(_), Sel::Panel(p)) => p + usize::from(above),
            (Sel::Panel(_), Sel::Element(p, _)) => p,
            (Sel::Element(..), Sel::Element(_, e)) => e + usize::from(above),
            // On a block: on top of its elements.
            (Sel::Element(..), Sel::Panel(_)) => usize::MAX,
        };
        self.move_layer(from, pi, slot);
    }

    fn move_layer(self: &Rc<Self>, from: Sel, pi: usize, slot: usize) {
        let new = match from {
            Sel::Panel(p) => {
                let to = self.layout.borrow_mut().move_panel(p, slot);
                // The folded blocks follow.
                let moved = |i: usize| match i {
                    i if i == p => to,
                    i if p < i && i <= to => i - 1,
                    i if to <= i && i < p => i + 1,
                    i => i,
                };
                let folded = self.folded.take().into_iter().map(moved).collect();
                self.folded.replace(folded);
                Sel::Panel(to)
            }
            Sel::Element(p, e) => {
                let (p, e) = self.layout.borrow_mut().move_element((p, e), (pi, slot), &self.catalog);
                Sel::Element(p, e)
            }
        };
        self.changed();
        self.select(Some(new));
    }

    /// Locked, itself or with its block?
    pub(super) fn is_locked(&self, sel: Sel) -> bool {
        let l = self.layout.borrow();
        let Some(p) = l.panels.get(sel.panel()) else {
            return false;
        };
        p.locked || matches!(sel, Sel::Element(_, ei) if p.elements.get(ei).is_some_and(|e| e.locked))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragged_rows_are_read_back() {
        for sel in [Sel::Panel(3), Sel::Element(1, 12)] {
            assert!(decode(&encode(sel)) == Some(sel));
        }
        // Tiles of the palette and other texts are not layers.
        assert!(decode("conky-studio-element:clock").is_none());
        assert!(decode("conky-studio-layer:x").is_none());
        assert!(decode("conky-studio-layer:1:x").is_none());
    }

    /// Needs a display: `cargo test -p conky-studio-gui -- --ignored`.
    #[test]
    #[ignore = "needs a display"]
    fn layers_panel() {
        adw::init().unwrap();
        let catalog = Rc::new(blocks::catalog());
        let placed = |kind: &str, y| Placed::new(catalog.iter().find(|b| b.id == kind).unwrap(), 10, y);
        let mut layout = Layout::default();
        for (name, y, kinds) in [("A", 0, vec!["clock", "cpu"]), ("B", 200, vec!["memory"])] {
            let mut p = Panel::new(name.into(), 0, y);
            p.elements = kinds
                .iter()
                .enumerate()
                .map(|(i, k)| placed(k, 10 + 60 * i as i32))
                .collect();
            layout.panels.push(p);
        }
        let start = layout.clone();
        let v = LayoutView::new(layout, catalog, || {}, || None, |_| {}, || {});
        let rows = |v: &LayoutView| v.lines.borrow().iter().map(|l| l.sel).collect::<Vec<_>>();
        let (p, e) = (Sel::Panel, Sel::Element);
        // The last drawn is the first row.
        assert!(rows(&v) == [p(1), e(1, 0), p(0), e(0, 1), e(0, 0)]);

        // Selecting keeps the rows and highlights the right one.
        let first = v.outline.row_at_index(0);
        v.select(Some(e(0, 1)));
        assert_eq!(v.outline.row_at_index(0), first);
        assert_eq!(v.outline.selected_row().map(|r| r.index()), Some(3));

        // An element dropped on a block goes on top of its elements.
        v.drop_layer(e(0, 0), p(1), true);
        assert!(v.selected.get() == Some(e(1, 1)));
        assert_eq!(v.layout.borrow().panels[1].elements[1].kind, "clock");
        v.undo();
        assert!(*v.layout.borrow() == start);

        // A block dropped below another; the folded state follows it.
        v.select(None);
        v.folded.borrow_mut().insert(1);
        v.drop_layer(p(1), p(0), false);
        assert_eq!(v.layout.borrow().panels[0].name, "B");
        assert!(rows(&v) == [p(1), e(1, 1), e(1, 0), p(0)]);
        v.raise(true);
        assert_eq!(v.layout.borrow().panels[1].name, "B");
        v.raise(true);
        assert_eq!(v.layout.borrow().panels[1].name, "B", "already on top");

        // Rename, then empty the name: back to the name of the kind.
        v.select(Some(e(0, 0)));
        let row = rows(&v).iter().position(|s| *s == e(0, 0)).unwrap();
        let title = v.lines.borrow()[row].name.clone();
        for (text, shown) in [("My clock", "My clock"), ("", title.as_str())] {
            v.start_rename(row);
            v.layer_names.borrow()[row].entry.set_text(text);
            v.end_rename(row, true);
            v.rebuild();
            assert_eq!(v.lines.borrow()[row].name, shown);
        }

        // Locked: the mouse and the keys leave it alone; hidden too.
        v.view.set((0.0, 0.0, 1.0));
        v.select(None);
        let at = |v: &LayoutView| v.hit(15.0, 15.0).map(|(s, _)| s);
        assert!(at(&v) == Some(e(0, 0)));
        v.edit_element(0, 0, |e| e.locked = true);
        assert!(at(&v) == Some(p(0)));
        v.remove(e(0, 0));
        assert_eq!(v.layout.borrow().panels[0].elements.len(), 2);
        v.edit_panel(0, |p| p.hidden = true);
        assert!(at(&v).is_none());
    }
}
