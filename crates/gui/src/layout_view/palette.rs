//! "Elements" tab of the left-hand panel: the elements to add (click, or
//! drag onto the frame).

use super::*;

/// Prefix of the text carried by a dragged element tile.
pub(super) const DRAG_PREFIX: &str = "conky-studio-element:";

impl LayoutView {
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

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .margin_top(4)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        content.append(&search);
        content.append(&new_block);
        content.append(
            &gtk::Label::builder()
                .label(tr!("Click to add to the selected block, or drag onto the frame."))
                .css_classes(["caption", "dim-label"])
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
        content.append(&tiles);

        gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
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
}
