//! Theme card of the gallery, and its dialog: placement settings, editor,
//! repairs, versions, files.

use super::*;
use conky_studio_core::runtime;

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
        screen_row.connect_selected_notify(move |combo| {
            let screen = combo.selected().checked_sub(1);
            apply(&weak, &t, move |w| w.screen = screen);
        });
        display.add(&screen_row);
        self.add_placement_rows(&display, &theme, &w, &cfg, legacy);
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

    /// Position, gaps and background opacity rows. A value left unchanged
    /// stays the theme's (shown as a subtitle).
    pub(super) fn add_placement_rows(
        self: &Rc<Self>,
        row: &adw::PreferencesGroup,
        theme: &Theme,
        w: &WidgetSettings,
        cfg: &ThemeConfig,
        ignored: bool,
    ) {
        // Position.
        let theme_alignment = cfg
            .alignment
            .map_or_else(|| tr!("default"), |a| a.label().to_lowercase());
        let mut names = vec![tr!("Like the theme ({})", theme_alignment)];
        names.extend(Alignment::ALL.iter().map(|a| a.label()));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let selected = w
            .alignment
            .and_then(|a| Alignment::ALL.iter().position(|x| *x == a))
            .map_or(0, |i| i as u32 + 1);
        let align_row = adw::ComboRow::builder()
            .title(tr!("Position"))
            .model(&gtk::StringList::new(&names))
            .selected(selected)
            .sensitive(!ignored)
            .build();
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        align_row.connect_selected_notify(move |combo| {
            let alignment = combo
                .selected()
                .checked_sub(1)
                .and_then(|i| Alignment::ALL.get(i as usize).copied());
            apply(&weak, &t, move |w| w.alignment = alignment);
        });
        row.add(&align_row);

        // Gaps (in pixels from the chosen edge).
        let gap_row = |title: &str, current: Option<i32>, theme_value: Option<i32>| {
            let spin = adw::SpinRow::with_range(-2000.0, 8000.0, 1.0);
            spin.set_title(title);
            spin.set_subtitle(&tr!("Theme: {} px", theme_value.unwrap_or(0)));
            spin.set_value(f64::from(current.or(theme_value).unwrap_or(0)));
            spin.set_sensitive(!ignored);
            spin
        };
        let gap_x = gap_row(&tr!("Horizontal offset"), w.gap_x, cfg.gap_x);
        let gap_y = gap_row(&tr!("Vertical offset"), w.gap_y, cfg.gap_y);
        for (spin, horizontal) in [(&gap_x, true), (&gap_y, false)] {
            let (weak, t) = (Rc::downgrade(self), theme.clone());
            let pending = Rc::new(RefCell::new(None));
            spin.connect_value_notify(move |spin| {
                let value = spin.value().round() as i32;
                let (weak, t) = (weak.clone(), t.clone());
                debounce(&pending, DEBOUNCE, move || {
                    apply(&weak, &t, move |w| {
                        if horizontal {
                            w.gap_x = Some(value);
                        } else {
                            w.gap_y = Some(value);
                        }
                    });
                });
            });
            row.add(spin);
        }

        // Placement with the mouse (X11 / XWayland).
        if !ignored && self.backend.supports_layer() {
            let combo = align_row.clone();
            let theme_alignment = cfg.alignment;
            let (gx, gy) = (gap_x.clone(), gap_y.clone());
            let (sx, sy) = (gap_x.clone(), gap_y.clone());
            row.add(&crate::preview::row(
                theme,
                move || {
                    combo
                        .selected()
                        .checked_sub(1)
                        .and_then(|i| Alignment::ALL.get(i as usize).copied())
                        .or(theme_alignment)
                        .unwrap_or(Alignment::TopLeft)
                },
                move || (gx.value().round() as i32, gy.value().round() as i32),
                move |(x, y)| {
                    sx.set_value(f64::from(x));
                    sy.set_value(f64::from(y));
                },
            ));
        }

        // Background opacity (the text stays opaque).
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 5.0);
        scale.set_value(f64::from(w.opacity.unwrap_or_else(|| cfg.opacity())));
        scale.set_digits(0);
        scale.set_draw_value(true);
        scale.set_value_pos(gtk::PositionType::Left);
        scale.set_width_request(220);
        scale.set_valign(gtk::Align::Center);
        scale.set_sensitive(!ignored);
        let opacity_row = adw::ActionRow::builder()
            .title(tr!("Background opacity"))
            .subtitle(tr!("In %, theme: {} %", cfg.opacity()))
            .build();
        opacity_row.add_suffix(&scale);
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        let pending = Rc::new(RefCell::new(None));
        scale.connect_value_changed(move |scale| {
            let value = scale.value().round().clamp(0.0, 100.0) as u8;
            let (weak, t) = (weak.clone(), t.clone());
            debounce(&pending, DEBOUNCE, move || {
                apply(&weak, &t, move |w| w.opacity = Some(value))
            });
        });
        row.add(&opacity_row);

        // Back to the theme's values.
        let reset = gtk::Button::builder()
            .label(tr!("Reset"))
            .valign(gtk::Align::Center)
            .sensitive(!ignored)
            .build();
        let reset_row = adw::ActionRow::builder()
            .title(tr!("Theme position and transparency"))
            .subtitle(tr!("Forget the settings above"))
            .build();
        reset_row.add_suffix(&reset);
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        reset.connect_clicked(move |_| {
            let (weak, t) = (weak.clone(), t.clone());
            spawn(
                {
                    let t = t.clone();
                    move || manager::update(&t, WidgetSettings::reset_placement)
                },
                move |res| {
                    let Some(ui) = weak.upgrade() else { return };
                    if let Err(e) = res {
                        ui.toast(&tr!("Error: {}", e));
                    }
                    // Rebuild the list to show the theme's values.
                    ui.reload_themes();
                    ui.expand(&t);
                },
            );
        });
        row.add(&reset_row);
    }

    /// Row offering to convert a 1.9 config to the Lua syntax.
    pub(super) fn convert_row(self: &Rc<Self>, theme: &Theme) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(tr!("Old syntax (conky 1.9)"))
            .subtitle(tr!("The settings above have no effect until the theme is converted. \
                 The original is kept as a backup."))
            .use_markup(false)
            .build();
        let button = gtk::Button::builder()
            .label(tr!("Convert"))
            .valign(gtk::Align::Center)
            .css_classes(["suggested-action"])
            .build();
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        button.connect_clicked(move |button| {
            button.set_sensitive(false);
            let (weak, t, button) = (weak.clone(), t.clone(), button.clone());
            spawn(
                {
                    let t = t.clone();
                    move || manager::convert(&t)
                },
                move |res| {
                    button.set_sensitive(true);
                    let Some(ui) = weak.upgrade() else { return };
                    match res {
                        Ok(converted) => {
                            if let Some(launched) = &converted.restarted {
                                ui.show_warnings(launched);
                            }
                            ui.toast(&trn!(
                                "Theme converted ({} setting) — original: {}",
                                "Theme converted ({} settings) — original: {}",
                                converted.settings,
                                converted.settings,
                                converted
                                    .backup
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default()
                            ));
                            ui.reload_themes();
                            ui.expand(&t);
                        }
                        Err(e) => ui.toast(&tr!("Conversion failed: {}", e)),
                    }
                },
            );
        });
        row.add_suffix(&button);
        row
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

    pub(super) fn fonts_row(self: &Rc<Self>, theme: &Theme, missing: &[PathBuf]) -> Option<adw::ActionRow> {
        if missing.is_empty() {
            return None;
        }
        let names: Vec<String> = missing
            .iter()
            .filter_map(|f| f.file_stem().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        let row = adw::ActionRow::builder()
            .title(trn!(
                "{} font of the theme is not installed",
                "{} fonts of the theme are not installed",
                missing.len(),
                missing.len()
            ))
            .subtitle(tr!(
                "Without them, the text is drawn with another font and shifted: {}",
                names.join(", ")
            ))
            .subtitle_lines(3)
            .use_markup(false)
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("font-x-generic-symbolic"));
        let button = gtk::Button::builder()
            .label(tr!("Install"))
            .valign(gtk::Align::Center)
            .tooltip_text(tr!("Copy them into your fonts folder (for you only)"))
            .build();
        button.add_css_class("suggested-action");
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        button.connect_clicked(move |button| {
            button.set_sensitive(false);
            let (weak, t) = (weak.clone(), t.clone());
            let theme = t.clone();
            spawn(
                move || manager::install_theme_fonts(&theme),
                move |res| {
                    let Some(ui) = weak.upgrade() else { return };
                    match res {
                        Ok(n) => {
                            ui.toast(&trn!("{} font installed", "{} fonts installed", n, n));
                            // Restart so conky picks up the new fonts.
                            apply(&Rc::downgrade(&ui), &t, |_| {});
                            ui.reload_themes();
                            ui.expand(&t);
                        }
                        Err(e) => ui.toast(&tr!("Error: {}", e)),
                    }
                },
            );
        });
        row.add_suffix(&button);
        Some(row)
    }

    /// Paths of the author's installation that lead nowhere.
    pub(super) fn paths_row(self: &Rc<Self>, theme: &Theme, broken: &[paths::Broken]) -> Option<adw::ActionRow> {
        let first = broken.first()?;
        let row = adw::ActionRow::builder()
            .title(trn!(
                "{} file not found",
                "{} files not found",
                broken.len(),
                broken.len()
            ))
            .subtitle(tr!(
                "The theme looks for its files where its author installed it ({}). They are in its folder.",
                first.original
            ))
            .subtitle_lines(3)
            .use_markup(false)
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
        let button = gtk::Button::builder()
            .label(tr!("Repair"))
            .valign(gtk::Align::Center)
            .tooltip_text(tr!("Point the paths to the theme folder (a copy is kept as .bak)"))
            .build();
        button.add_css_class("suggested-action");
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        button.connect_clicked(move |_| {
            let Some(ui) = weak.upgrade() else { return };
            match manager::repair_paths(&t) {
                Ok(n) => {
                    ui.toast(&trn!("{} path repaired", "{} paths repaired", n, n));
                    // Restarts the widget if it is running, so it finds its files again.
                    apply(&Rc::downgrade(&ui), &t, |_| {});
                    ui.reload_themes();
                    ui.expand(&t);
                }
                Err(e) => ui.toast(&tr!("Error: {}", e)),
            }
        });
        row.add_suffix(&button);
        Some(row)
    }

    /// Versions kept at each save in the editor.
    pub(super) fn versions_row(self: &Rc<Self>, theme: &Theme, versions: &[history::Version]) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(tr!("Versions"))
            .subtitle(if versions.is_empty() {
                tr!("A version is kept each time the theme is saved in the editor")
            } else {
                trn!(
                    "{} saved version, the latest from {}",
                    "{} saved versions, the latest from {}",
                    versions.len(),
                    versions.len(),
                    history::local_time(versions[0].time)
                )
            })
            .build();
        let button = gtk::Button::builder()
            .label(tr!("Show"))
            .valign(gtk::Align::Center)
            .sensitive(!versions.is_empty())
            .build();
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        button.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.versions_dialog(&t);
            }
        });
        row.add_suffix(&button);
        row
    }

    pub(super) fn versions_dialog(self: &Rc<Self>, theme: &Theme) {
        let versions = history::list(&theme.path).unwrap_or_default();
        let dialog = adw::AlertDialog::new(
            Some(&tr!("Versions of {}", theme.name)),
            Some(&tr!(
                "Going back to a version keeps the current state in the history: you can undo it."
            )),
        );
        dialog.add_response("close", &tr!("Close"));
        let list = gtk::ListBox::builder()
            .css_classes(["boxed-list"])
            .selection_mode(gtk::SelectionMode::None)
            .build();
        for v in versions {
            let row = adw::ActionRow::builder()
                .title(history::local_time(v.time))
                .subtitle(if v.has_layout {
                    tr!("Config and layout")
                } else {
                    tr!("Config")
                })
                .build();
            let button = gtk::Button::builder()
                .label(tr!("Restore"))
                .valign(gtk::Align::Center)
                .build();
            let (weak, t, d, id) = (Rc::downgrade(self), theme.clone(), dialog.clone(), v.id.clone());
            button.connect_clicked(move |_| {
                d.close();
                let Some(ui) = weak.upgrade() else { return };
                let (weak, t, id) = (Rc::downgrade(&ui), t.clone(), id.clone());
                let theme = t.clone();
                spawn(
                    move || manager::restore_version(&theme, &id),
                    move |res| {
                        let Some(ui) = weak.upgrade() else { return };
                        match res {
                            Ok(launched) => {
                                if let Some(l) = &launched {
                                    ui.show_warnings(l);
                                }
                                ui.toast(&tr!("Version restored"));
                                ui.reload_themes();
                                ui.expand(&t);
                            }
                            Err(e) => ui.toast(&tr!("Error: {}", e)),
                        }
                    },
                );
            });
            row.add_suffix(&button);
            list.append(&row);
        }
        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(360)
            .child(&list)
            .build();
        dialog.set_extra_child(Some(&scrolled));
        dialog.present(Some(&self.window));
    }

    pub(super) fn export_dialog(self: &Rc<Self>, theme: &Theme) {
        let name = conky_studio_core::history::export_name(theme);
        let weak = Rc::downgrade(self);
        let t = theme.clone();
        gtk::FileDialog::builder()
            .title(tr!("Export the theme"))
            .modal(true)
            .initial_name(format!("{name}.zip"))
            .build()
            .save(Some(&self.window), gio::Cancellable::NONE, move |res| {
                let (Ok(file), Some(ui)) = (res, weak.upgrade()) else {
                    return;
                };
                let Some(dest) = file.path() else { return };
                let weak = Rc::downgrade(&ui);
                let shown = dest.clone();
                spawn(
                    move || manager::export_theme(&t, &dest),
                    move |res| {
                        let Some(ui) = weak.upgrade() else { return };
                        match res {
                            Ok(done) => {
                                ui.toast(&trn!(
                                    "{} file exported to {}",
                                    "{} files exported to {}",
                                    done.files,
                                    done.files,
                                    pretty(&shown)
                                ));
                                if done.config_only {
                                    ui.toast(&tr!(
                                        "Only the configuration was exported: its folder is shared with other files"
                                    ));
                                }
                            }
                            Err(e) => ui.toast(&tr!("Error: {}", e)),
                        }
                    },
                );
            });
    }

    pub(super) fn files_row(self: &Rc<Self>, theme: &Theme) -> adw::ActionRow {
        let row = adw::ActionRow::builder().title(tr!("Files")).build();

        let button = |icon: &str, tooltip: &str| {
            gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(tooltip)
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build()
        };

        let edit = button("text-editor-symbolic", &tr!("Open the config in a text editor"));
        let folder = button("folder-open-symbolic", &tr!("Open the theme folder"));
        let log = button("utilities-terminal-symbolic", &tr!("Show the conky log"));
        let export = button("document-send-symbolic", &tr!("Export the theme to a zip archive"));
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        export.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.export_dialog(&t);
            }
        });

        let (weak, path) = (Rc::downgrade(self), theme.path.clone());
        edit.connect_clicked(move |_| {
            let Some(ui) = weak.upgrade() else { return };
            ui.open_file(&path);
        });

        let (weak, path) = (Rc::downgrade(self), theme.path.clone());
        folder.connect_clicked(move |_| {
            let Some(ui) = weak.upgrade() else { return };
            let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&path)));
            let weak = Rc::downgrade(&ui);
            launcher.open_containing_folder(Some(&ui.window), gio::Cancellable::NONE, move |res| {
                if let (Err(e), Some(ui)) = (res, weak.upgrade()) {
                    ui.toast(&tr!("Could not open the folder: {}", e));
                }
            });
        });

        let (weak, log_path) = (Rc::downgrade(self), runtime::log_path(theme));
        log.connect_clicked(move |_| {
            let Some(ui) = weak.upgrade() else { return };
            if log_path.is_file() {
                ui.open_file(&log_path);
            } else {
                ui.toast(&tr!("No log yet: start the widget first"));
            }
        });

        row.add_suffix(&edit);
        row.add_suffix(&folder);
        row.add_suffix(&log);
        row.add_suffix(&export);

        if import::imported_dir(theme).is_some() {
            let delete = button("user-trash-symbolic", &tr!("Delete this imported theme"));
            delete.add_css_class("error");
            let (weak, t) = (Rc::downgrade(self), theme.clone());
            delete.connect_clicked(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.confirm_remove(&t);
                }
            });
            row.add_suffix(&delete);
        }
        row
    }

    /// Asks for confirmation before removing an imported theme.
    pub(super) fn confirm_remove(self: &Rc<Self>, theme: &Theme) {
        let dir = import::imported_dir(theme).map(|d| pretty(&d)).unwrap_or_default();
        let dialog = adw::AlertDialog::new(
            Some(&tr!("Delete this theme?")),
            Some(&tr!(
                "The folder {} and its fonts will be deleted, and its widgets stopped.",
                dir
            )),
        );
        dialog.add_response("cancel", &tr!("Cancel"));
        dialog.add_response("delete", &tr!("Delete"));
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");

        let (weak, t) = (Rc::downgrade(self), theme.clone());
        dialog.connect_response(None, move |_, response| {
            if response != "delete" {
                return;
            }
            let (weak, t) = (weak.clone(), t.clone());
            spawn(
                move || manager::remove_imported(&t),
                move |res| {
                    let Some(ui) = weak.upgrade() else { return };
                    match res {
                        Ok(dir) => ui.toast(&tr!("Theme deleted: {}", pretty(&dir))),
                        Err(e) => ui.toast(&tr!("Could not delete: {}", e)),
                    }
                    ui.reload_themes();
                },
            );
        });
        dialog.present(Some(&self.window));
    }
}

/// Name shown on a card: "Sidebar/sidebar" becomes "Sidebar".
fn display_name(theme: &Theme) -> String {
    match theme.name.split_once('/') {
        Some((folder, file)) if folder.eq_ignore_ascii_case(file) => folder.to_owned(),
        _ => theme.name.clone(),
    }
}

/// Theme installed with the system (read-only for the user).
fn is_system(path: &Path) -> bool {
    path.starts_with("/etc") || path.starts_with("/usr")
}
