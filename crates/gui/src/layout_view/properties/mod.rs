//! Properties panel: widget frame, selected block or element, styles and looks.

mod block;
mod element;
mod frame;
mod style;

use super::*;
use conky_studio_core::looks;

impl LayoutView {
    pub(in crate::layout_view) fn convert_group(convert: Rc<dyn Fn()>) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::builder()
            .title(tr!("Theme content"))
            .description(tr!(
                "This theme draws its content with conky text. Convert it into elements you can move and edit here: texts, bars, graphs and images. Its variables and scripts keep working; the original config is kept as a .bak copy."
            ))
            .build();
        let button = gtk::Button::builder()
            .label(tr!("Convert into elements"))
            .valign(gtk::Align::Center)
            .css_classes(["suggested-action"])
            .build();
        button.connect_clicked(move |_| convert());
        let row = adw::ActionRow::builder()
            .title(tr!("Make the theme editable"))
            .subtitle(tr!("Positions are estimated: check them, then save"))
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("view-grid-symbolic"));
        row.add_suffix(&button);
        group.add(&row);
        group
    }

    pub(in crate::layout_view) fn spin(title: &str, min: f64, max: f64, value: f64) -> adw::SpinRow {
        let row = adw::SpinRow::with_range(min, max, 1.0);
        row.set_title(title);
        row.set_value(value);
        row
    }

    /// "Copy", "Paste" and "Remove" buttons in a group header.
    pub(in crate::layout_view) fn header_buttons(self: &Rc<Self>, sel: Sel, extra: Option<gtk::Button>) -> gtk::Box {
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        if let Some(b) = extra {
            buttons.append(&b);
        }
        let copy = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text(tr!("Copy (Ctrl+C); Ctrl+D duplicates"))
            .css_classes(["flat"])
            .build();
        let paste = gtk::Button::builder()
            .icon_name("edit-paste-symbolic")
            .tooltip_text(tr!("Paste (Ctrl+V): an element goes below the selected one"))
            .css_classes(["flat"])
            .sensitive(Self::can_paste())
            .build();
        let del = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text(tr!("Remove (Delete)"))
            .css_classes(["flat"])
            .build();
        let weak = Rc::downgrade(self);
        let p = paste.clone();
        copy.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.copy(sel);
                p.set_sensitive(true);
            }
        });
        let weak = Rc::downgrade(self);
        paste.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.paste();
            }
        });
        let weak = Rc::downgrade(self);
        del.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.remove(sel);
            }
        });
        buttons.append(&copy);
        buttons.append(&paste);
        buttons.append(&del);
        buttons
    }

    pub(in crate::layout_view) fn colour_row(
        title: String,
        current: &str,
        set: impl Fn(String) + 'static,
    ) -> adw::ActionRow {
        let row = adw::ActionRow::builder().title(title).build();
        let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(true).build()));
        button.set_rgba(&hex_rgba(current));
        button.set_valign(gtk::Align::Center);
        button.connect_rgba_notify(move |b| set(rgba_hex(&b.rgba())));
        row.add_suffix(&button);
        row
    }

    /// Drop-down list of looks with an apply button.
    pub(in crate::layout_view) fn look_row(
        title: String,
        subtitle: String,
        button: String,
        apply: impl Fn(&looks::Look) + 'static,
    ) -> adw::ActionRow {
        let looks = looks::looks();
        let names: Vec<&str> = looks.iter().map(|l| l.name.as_str()).collect();
        let dropdown = gtk::DropDown::from_strings(&names);
        dropdown.set_valign(gtk::Align::Center);
        let go = gtk::Button::builder().label(button).valign(gtk::Align::Center).build();
        let row = adw::ActionRow::builder().title(title).subtitle(subtitle).build();
        row.add_suffix(&dropdown);
        row.add_suffix(&go);
        go.connect_clicked(move |_| {
            if let Some(look) = looks.get(dropdown.selected() as usize) {
                apply(look);
            }
        });
        row
    }

    /// Rebuilds the panel a little later (not during the signal of a
    /// control it is about to destroy).
    pub(in crate::layout_view) fn rebuild_soon(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        crate::window::debounce(&self.rebuild_pending, std::time::Duration::from_millis(60), move || {
            if let Some(v) = weak.upgrade() {
                v.rebuild();
            }
        });
    }
}
