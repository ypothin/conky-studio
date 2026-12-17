//! Left-hand panel of the layout editor: the elements to add (click, or
//! drag onto the frame) and the outline of the blocks and their elements.

use super::*;

/// Prefix of the text carried by a dragged element tile.
pub(super) const DRAG_PREFIX: &str = "conky-studio-element:";

impl LayoutView {
    /// Builds the panel; the outline is filled by `rebuild_outline`.
    pub(super) fn palette(self: &Rc<Self>) -> gtk::Widget {
        let search = gtk::SearchEntry::builder()
            .placeholder_text(tr!("Search elements"))
            .build();

        let new_block = gtk::Button::builder()
            .child(
                &adw::ButtonContent::builder()
                    .icon_name("list-add-symbolic")
                    .label(tr!("New block"))
                    .build(),
            )
            .tooltip_text(tr!("A frame with a background, to group elements"))
            .build();
        let weak = Rc::downgrade(self);
        new_block.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.add_panel();
            }
        });

        let tiles = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .homogeneous(true)
            .min_children_per_line(2)
            .max_children_per_line(2)
            .column_spacing(6)
            .row_spacing(6)
            .build();
        for block in self.catalog.iter() {
            tiles.append(&self.tile(block));
        }
        let catalog = self.catalog.clone();
        tiles.set_filter_func({
            let search = search.clone();
            move |child| {
                let query = search.text().to_lowercase();
                if query.is_empty() {
                    return true;
                }
                let Some(block) = catalog.get(child.index() as usize) else {
                    return true;
                };
                block.title.to_lowercase().contains(&query) || block.description.to_lowercase().contains(&query)
            }
        });
        let t = tiles.clone();
        search.connect_search_changed(move |_| t.invalidate_filter());

        let heading = |text: String| {
            gtk::Label::builder()
                .label(text)
                .css_classes(["heading"])
                .xalign(0.0)
                .margin_top(6)
                .build()
        };
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        content.append(&search);
        content.append(&new_block);
        content.append(&heading(tr!("Elements")));
        content.append(
            &gtk::Label::builder()
                .label(tr!("Click to add to the selected block, or drag onto the frame."))
                .css_classes(["caption", "dim-label"])
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
        content.append(&tiles);
        content.append(&heading(tr!("Blocks")));
        content.append(&self.outline);

        let weak = Rc::downgrade(self);
        self.outline.connect_row_activated(move |_, row| {
            let Some(v) = weak.upgrade() else { return };
            let name = row.widget_name();
            let mut parts = name.split(':').skip(1).map(|n| n.parse::<usize>().ok());
            let sel = match (parts.next().flatten(), parts.next().flatten()) {
                (Some(pi), Some(ei)) => Sel::Element(pi, ei),
                (Some(pi), None) => Sel::Panel(pi),
                _ => return,
            };
            v.area.grab_focus();
            v.select(Some(sel));
        });

        gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .width_request(250)
            .child(&content)
            .build()
            .upcast()
    }

    /// A tile of the palette: icon and name; click adds, drag drops.
    fn tile(self: &Rc<Self>, block: &Block) -> gtk::Button {
        let inner = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(8)
            .margin_bottom(8)
            .build();
        inner.append(&gtk::Image::builder().icon_name(block.icon).pixel_size(24).build());
        inner.append(
            &gtk::Label::builder()
                .label(block.title.as_str())
                .css_classes(["caption"])
                .wrap(true)
                .justify(gtk::Justification::Center)
                .max_width_chars(12)
                .build(),
        );
        let button = gtk::Button::builder()
            .child(&inner)
            .tooltip_text(block.description.as_str())
            .css_classes(["palette-tile"])
            .build();
        let (weak, id) = (Rc::downgrade(self), block.id);
        button.connect_clicked(move |_| {
            let Some(v) = weak.upgrade() else { return };
            if let Some(block) = v.block(id).cloned() {
                v.add_element(&block, None);
            }
        });
        let source = gtk::DragSource::builder().actions(gtk::gdk::DragAction::COPY).build();
        let id = block.id;
        source.connect_prepare(move |_, _, _| {
            Some(gtk::gdk::ContentProvider::for_value(
                &format!("{DRAG_PREFIX}{id}").to_value(),
            ))
        });
        let icon = block.icon;
        source.connect_drag_begin(move |source, _| {
            let Some(widget) = source.widget() else { return };
            let paintable = gtk::IconTheme::for_display(&widget.display()).lookup_icon(
                icon,
                &[],
                32,
                1,
                gtk::TextDirection::None,
                gtk::IconLookupFlags::empty(),
            );
            source.set_icon(Some(&paintable), 16, 16);
        });
        button.add_controller(source);
        button
    }

    /// Accepts the element tiles dropped onto the frame.
    pub(super) fn accept_drops(self: &Rc<Self>) {
        let target = gtk::DropTarget::new(String::static_type(), gtk::gdk::DragAction::COPY);
        let weak = Rc::downgrade(self);
        target.connect_drop(move |_, value, x, y| {
            let (Some(v), Ok(text)) = (weak.upgrade(), value.get::<String>()) else {
                return false;
            };
            let Some(block) = text.strip_prefix(DRAG_PREFIX).and_then(|id| v.block(id).cloned()) else {
                return false;
            };
            let (ox, oy, z) = v.view.get();
            v.add_element(&block, Some(((x - ox) / z, (y - oy) / z)));
            v.area.grab_focus();
            true
        });
        self.area.add_controller(target);
    }

    /// Lists the blocks and their elements, the selection highlighted.
    pub(super) fn rebuild_outline(&self) {
        while let Some(child) = self.outline.first_child() {
            self.outline.remove(&child);
        }
        let layout = self.layout.borrow();
        let sel = self.selected.get();
        if layout.panels.is_empty() {
            let row = gtk::ListBoxRow::builder()
                .activatable(false)
                .selectable(false)
                .child(
                    &gtk::Label::builder()
                        .label(tr!("No block yet"))
                        .css_classes(["dim-label"])
                        .margin_top(10)
                        .margin_bottom(10)
                        .build(),
                )
                .build();
            self.outline.append(&row);
            return;
        }
        let line = |icon: &str, text: &str, indent: i32, bold: bool, name: String| {
            let b = gtk::Box::builder()
                .spacing(8)
                .margin_top(6)
                .margin_bottom(6)
                .margin_start(8 + indent)
                .margin_end(8)
                .build();
            b.append(&gtk::Image::from_icon_name(icon));
            let label = gtk::Label::builder()
                .label(text)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .xalign(0.0)
                .build();
            if bold {
                label.add_css_class("heading");
            }
            b.append(&label);
            gtk::ListBoxRow::builder().child(&b).name(name).build()
        };
        for (pi, panel) in layout.panels.iter().enumerate() {
            let row = line("window-new-symbolic", &panel.name, 0, true, format!("sel:{pi}"));
            self.outline.append(&row);
            if sel == Some(Sel::Panel(pi)) {
                self.outline.select_row(Some(&row));
            }
            for (ei, e) in panel.elements.iter().enumerate() {
                let (icon, title) = self
                    .block(&e.kind)
                    .map_or(("image-missing-symbolic", e.kind.as_str()), |b| {
                        (b.icon, b.title.as_str())
                    });
                let row = line(icon, title, 20, false, format!("sel:{pi}:{ei}"));
                self.outline.append(&row);
                if sel == Some(Sel::Element(pi, ei)) {
                    self.outline.select_row(Some(&row));
                }
            }
        }
    }
}
