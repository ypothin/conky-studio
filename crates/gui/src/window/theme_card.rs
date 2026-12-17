//! Theme card of the gallery.

use super::*;

impl Ui {
    /// Card of the gallery: large preview, name, origin, buttons to edit
    /// and to open the settings, and the started / stopped switch.
    pub(super) fn theme_card(self: &Rc<Self>, theme: Theme, running: bool) -> gtk::Box {
        let preview = PreviewWidgets::new();
        let bundled = preview::bundled(&theme);
        preview.show(
            bundled.clone().or_else(|| preview::cached(&theme)).as_deref(),
            bundled.is_some(),
        );
        if !self.backend.supports_layer() {
            // Without an X server, no capture is possible.
            preview.button.set_visible(false);
        }

        let switch = gtk::Switch::builder()
            .valign(gtk::Align::Center)
            .active(running)
            .state(running)
            .tooltip_text(tr!("Start or stop this widget"))
            .build();
        let weak = Rc::downgrade(self);
        let t = theme.clone();
        let handler = switch.connect_state_set(move |sw, want| {
            on_switch(&weak, &t, sw, want);
            glib::Propagation::Stop
        });

        let mut origin = if is_system(&theme.path) {
            tr!("System")
        } else {
            tr!("Personal")
        };
        if theme.format == ConfigFormat::Legacy {
            origin.push_str(&tr!(" · 1.9 syntax"));
        }
        let names = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        names.append(
            &gtk::Label::builder()
                .label(display_name(&theme))
                .css_classes(["heading"])
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .xalign(0.0)
                .build(),
        );
        names.append(
            &gtk::Label::builder()
                .label(origin)
                .css_classes(["caption", "dim-label"])
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .xalign(0.0)
                .tooltip_text(pretty(&theme.path))
                .build(),
        );

        let edit = gtk::Button::builder()
            .icon_name("document-edit-symbolic")
            .tooltip_text(if theme.format == ConfigFormat::Lua {
                tr!("Edit the theme")
            } else {
                tr!("Convert to the Lua syntax (a copy is kept) and edit")
            })
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular"])
            .build();
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        edit.connect_clicked(move |button| {
            if let Some(ui) = weak.upgrade() {
                ui.edit_theme(&t, button);
            }
        });
        let settings = gtk::Button::builder()
            .icon_name("emblem-system-symbolic")
            .tooltip_text(tr!("Display settings, preview and details"))
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular"])
            .build();
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        settings.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.show_details(&t);
            }
        });

        let bar = gtk::Box::builder()
            .spacing(4)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(14)
            .margin_end(10)
            .build();
        bar.append(&names);
        bar.append(&edit);
        bar.append(&settings);
        bar.append(&switch);

        // The image opens the editor. An old theme is converted first: that
        // is left to the button that says so.
        let lua = theme.format == ConfigFormat::Lua;
        preview.thumb.set_cursor_from_name(Some("pointer"));
        preview.thumb.set_tooltip_text(Some(&if lua {
            tr!("Edit the theme")
        } else {
            tr!("Display settings, preview and details")
        }));
        let click = gtk::GestureClick::new();
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        click.connect_released(move |_, _, _, _| {
            let Some(ui) = weak.upgrade() else { return };
            if lua {
                ui.open_editor(t.clone());
            } else {
                ui.show_details(&t);
            }
        });
        preview.thumb.add_controller(click);
        preview.thumb.remove_css_class("card");
        preview.thumb.add_css_class("theme-preview");
        preview.thumb.set_size_request(240, 160);
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["card"])
            .overflow(gtk::Overflow::Hidden)
            .build();
        card.append(&preview.thumb);
        card.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        card.append(&bar);

        self.rows.borrow_mut().push(Row {
            theme,
            switch,
            handler,
            preview,
            auto_captures: Cell::new(0),
        });
        card
    }

    /// Opens the editor; a theme in the old syntax is first converted to
    /// Lua (a copy is kept).
    pub(super) fn edit_theme(self: &Rc<Self>, theme: &Theme, button: &gtk::Button) {
        if theme.format == ConfigFormat::Lua {
            self.open_editor(theme.clone());
            return;
        }
        button.set_sensitive(false);
        let (weak, button, t) = (Rc::downgrade(self), button.clone(), theme.clone());
        let theme = t.clone();
        spawn(
            move || manager::convert(&theme),
            move |res| {
                button.set_sensitive(true);
                let Some(ui) = weak.upgrade() else { return };
                match res {
                    Ok(converted) => {
                        ui.toast(&tr!(
                            "Converted to the Lua syntax (copy kept: {})",
                            pretty(&converted.backup)
                        ));
                        let lua = Theme {
                            format: ConfigFormat::Lua,
                            ..t.clone()
                        };
                        ui.reload_themes();
                        ui.open_editor(lua);
                    }
                    Err(e) => ui.toast(&tr!("Error: {}", e)),
                }
            },
        );
    }
}

/// Name shown on a card: "Sidebar/sidebar" becomes "Sidebar".
pub(super) fn display_name(theme: &Theme) -> String {
    match theme.name.split_once('/') {
        Some((folder, file)) if folder.eq_ignore_ascii_case(file) => folder.to_owned(),
        _ => theme.name.clone(),
    }
}

/// Theme installed with the system (read-only for the user).
fn is_system(path: &Path) -> bool {
    path.starts_with("/etc") || path.starts_with("/usr")
}
