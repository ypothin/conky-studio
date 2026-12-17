//! Repairs offered for a theme: old syntax, missing fonts, broken paths.

use super::*;

impl Ui {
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
}
