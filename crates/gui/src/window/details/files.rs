//! Versions of a theme, its files, its export and its removal.

use super::*;
use conky_studio_core::runtime;

impl Ui {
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
