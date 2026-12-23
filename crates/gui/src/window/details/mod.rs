//! Dialog of a theme: preview, placement settings, repairs, versions, files.

mod files;
mod placement;
mod repairs;

use super::theme_card::display_name;
use super::*;
use placement::ScreenChoice;

impl Ui {
    /// Settings and details of a theme, in a dialog: preview, display
    /// layer, screen, position, editor, repairs, versions, files.
    pub(super) fn show_details(self: &Rc<Self>, theme: &Theme) {
        // Taken out first: closing it runs its "closed" handler at once.
        let old = self.details.borrow_mut().take();
        if let Some(old) = old {
            old.close();
        }
        let Some(preview) = self
            .rows
            .borrow()
            .iter()
            .find(|r| r.theme.path == theme.path)
            .map(|r| r.preview.clone())
        else {
            return;
        };
        let theme = self
            .rows
            .borrow()
            .iter()
            .find(|r| r.theme.path == theme.path)
            .map(|r| r.theme.clone())
            .unwrap_or_else(|| theme.clone());
        let settings = Settings::load().unwrap_or_default();
        let w = settings.get_or_default(&theme.path);
        let cfg = theme_config::read(&theme);
        let legacy = theme.format == ConfigFormat::Legacy && !w.raw;

        let page = adw::PreferencesPage::new();
        let top = adw::PreferencesGroup::builder()
            .description(pretty(&theme.path))
            .build();
        top.add(&self.preview_row(&theme, &preview));
        page.add(&top);

        let display = adw::PreferencesGroup::builder().title(tr!("Display")).build();
        let layer_names: Vec<String> = LAYERS.iter().map(|(_, n)| i18n::gettext(n)).collect();
        let layer_names: Vec<&str> = layer_names.iter().map(String::as_str).collect();
        let layer_row = adw::ComboRow::builder()
            .title(tr!("Layer"))
            .model(&gtk::StringList::new(&layer_names))
            .selected(LAYERS.iter().position(|(l, _)| *l == w.layer).unwrap_or(0) as u32)
            .sensitive(!legacy)
            .build();
        let weak = Rc::downgrade(self);
        let t = theme.clone();
        layer_row.connect_selected_notify(move |combo| {
            let layer = LAYERS
                .get(combo.selected() as usize)
                .map_or(Layer::Desktop, |(l, _)| *l);
            apply(&weak, &t, move |w| w.layer = layer);
        });
        display.add(&layer_row);

        // Screen (Xinerama index from 0, shown from 1).
        let count = monitor_count().max(w.screen.map_or(0, |s| s + 1));
        let mut screens = vec![tr!("Automatic")];
        screens.extend((1..=count).map(|n| tr!("Screen {}", n)));
        let screen_names: Vec<&str> = screens.iter().map(String::as_str).collect();
        let screen_row = adw::ComboRow::builder()
            .title(tr!("Screen"))
            .model(&gtk::StringList::new(&screen_names))
            .selected(w.screen.map_or(0, |s| s + 1))
            .sensitive(!legacy)
            .build();
        let weak = Rc::downgrade(self);
        let t = theme.clone();
        let dropped = Rc::new(Cell::new(None));
        let gaps = dropped.clone();
        screen_row.connect_selected_notify(move |combo| {
            let screen = combo.selected().checked_sub(1);
            let gaps = gaps.take();
            apply(&weak, &t, move |w| {
                w.screen = screen;
                if let Some((x, y)) = gaps {
                    (w.gap_x, w.gap_y) = (Some(x), Some(y));
                }
            });
        });
        display.add(&screen_row);
        let screen = ScreenChoice {
            row: screen_row,
            dropped,
        };
        self.add_placement_rows(&display, &theme, &w, &cfg, legacy, &screen);
        page.add(&display);

        let theme_group = adw::PreferencesGroup::builder().title(tr!("Theme")).build();
        if theme.format == ConfigFormat::Legacy {
            theme_group.add(&self.convert_row(&theme));
        }
        theme_group.add(&self.editor_row(&theme));
        page.add(&theme_group);
        // Repairs, versions and files need file reads and `fc-list`: they
        // are added in the background.
        self.load_details(&theme_group, &theme);

        let header = adw::HeaderBar::new();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&page));
        let dialog = adw::Dialog::builder()
            .title(display_name(&theme))
            .content_width(620)
            .content_height(720)
            .child(&toolbar)
            .build();
        let weak = Rc::downgrade(self);
        dialog.connect_closed(move |d| {
            if let Some(ui) = weak.upgrade()
                && let Ok(mut open) = ui.details.try_borrow_mut()
                && open.as_ref() == Some(d)
            {
                open.take();
            }
        });
        dialog.present(Some(&self.window));
        *self.details.borrow_mut() = Some(dialog);
    }

    /// Large preview image and a button to (re)generate it.
    pub(super) fn preview_row(self: &Rc<Self>, theme: &Theme, preview: &PreviewWidgets) -> adw::PreferencesRow {
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(12)
            .margin_end(12)
            .build();
        // The image and its button come from the previous dialog, if any.
        for w in [preview.big.upcast_ref::<gtk::Widget>(), preview.button.upcast_ref()] {
            if let Some(parent) = w.parent().and_downcast::<gtk::Box>() {
                parent.remove(w);
            }
        }
        content.append(&preview.big);
        content.append(&preview.button);
        let (weak, t, widgets) = (Rc::downgrade(self), theme.clone(), preview.clone());
        preview.button.connect_clicked(move |button| {
            button.set_sensitive(false);
            let (weak, t, widgets, button) = (weak.clone(), t.clone(), widgets.clone(), button.clone());
            spawn(
                {
                    let t = t.clone();
                    move || manager::generate_preview(&t)
                },
                move |res| {
                    button.set_sensitive(true);
                    let Some(ui) = weak.upgrade() else { return };
                    match res {
                        Ok(path) => widgets.show(Some(&path), false),
                        Err(e) => ui.toast(&e.to_string()),
                    }
                    ui.sync_switches();
                },
            );
        });
        adw::PreferencesRow::builder()
            .activatable(false)
            .focusable(false)
            .child(&content)
            .build()
    }

    /// Row that opens the theme editor.
    pub(super) fn editor_row(self: &Rc<Self>, theme: &Theme) -> adw::ActionRow {
        let lua = theme.format == ConfigFormat::Lua;
        let row = adw::ActionRow::builder()
            .title(tr!("Theme editor"))
            .subtitle(if lua {
                tr!("Settings form and code, with the widget updated live")
            } else {
                tr!("The theme is first converted to the Lua syntax (a copy is kept)")
            })
            .build();
        let button = gtk::Button::builder()
            .label(if lua { tr!("Edit") } else { tr!("Convert and edit") })
            .valign(gtk::Align::Center)
            .build();
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        button.connect_clicked(move |button| {
            if let Some(ui) = weak.upgrade() {
                ui.edit_theme(&t, button);
            }
        });
        row.add_suffix(&button);
        row
    }

    /// Card rows prepared when it is first opened: the lookup runs in the
    /// background, then the rows are added, in order.
    pub(super) fn load_details(self: &Rc<Self>, row: &adw::PreferencesGroup, theme: &Theme) {
        let (weak, row, t) = (Rc::downgrade(self), row.clone(), theme.clone());
        let theme = theme.clone();
        spawn(
            move || manager::details(&theme),
            move |d| {
                let Some(ui) = weak.upgrade() else { return };
                if let Some(r) = ui.paths_row(&t, &d.broken_paths) {
                    row.add(&r);
                }
                if let Some(r) = ui.fonts_row(&t, &d.missing_fonts) {
                    row.add(&r);
                }
                row.add(&ui.versions_row(&t, &d.versions));
                row.add(&ui.files_row(&t));
            },
        );
    }
}
