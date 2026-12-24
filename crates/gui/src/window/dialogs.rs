//! Main window dialogs: new theme, import and its summary.

use super::*;

impl Ui {
    /// New theme: name and template, then opened in the editor.
    pub(super) fn new_theme_dialog(self: &Rc<Self>) {
        let dialog = adw::AlertDialog::new(
            Some(&tr!("New theme")),
            Some(&tr!(
                "The theme is created in your themes folder and opens in the editor."
            )),
        );
        let name = adw::EntryRow::builder()
            .title(tr!("Name"))
            .text(tr!("My theme"))
            .build();
        let names = adw::PreferencesGroup::new();
        names.add(&name);
        let models = adw::PreferencesGroup::builder().title(tr!("Start from")).build();
        let templates = templates::templates();
        let mut first: Option<gtk::CheckButton> = None;
        let choices: Rc<RefCell<Vec<(gtk::CheckButton, &'static str)>>> = Rc::default();
        for t in &templates {
            let check = gtk::CheckButton::new();
            match &first {
                Some(f) => check.set_group(Some(f)),
                None => {
                    check.set_active(true);
                    first = Some(check.clone());
                }
            }
            let row = adw::ActionRow::builder()
                .title(t.name.as_str())
                .subtitle(t.description.as_str())
                .activatable_widget(&check)
                .build();
            row.add_prefix(&check);
            models.add(&row);
            choices.borrow_mut().push((check, t.id));
        }
        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.append(&names);
        content.append(&models);
        dialog.set_extra_child(Some(&content));
        dialog.add_response("cancel", &tr!("Cancel"));
        dialog.add_response("create", &tr!("Create"));
        dialog.set_response_appearance("create", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("create"));
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            if response != "create" {
                return;
            }
            let Some(ui) = weak.upgrade() else { return };
            let theme_name = name.text().to_string();
            let template = choices
                .borrow()
                .iter()
                .find(|(c, _)| c.is_active())
                .map_or("empty", |(_, id)| *id);
            let weak = Rc::downgrade(&ui);
            spawn(
                move || manager::create_theme(&theme_name, template),
                move |res| {
                    let Some(ui) = weak.upgrade() else { return };
                    match res {
                        Ok(theme) => {
                            ui.reload_themes();
                            ui.open_editor(theme);
                        }
                        Err(e) => ui.toast(&tr!("Error: {}", e)),
                    }
                },
            );
        });
        dialog.present(Some(&self.window));
    }

    /// Opens the editor in the window, above the gallery.
    /// Above the theme page when it is open: going back returns to it.
    pub(crate) fn open_editor(self: &Rc<Self>, theme: Theme) {
        let (w1, w2, w3) = (Rc::downgrade(self), Rc::downgrade(self), Rc::downgrade(self));
        let path = theme.path.clone();
        let callbacks = crate::editor::Callbacks {
            toast: Box::new(move |m| {
                if let Some(ui) = w1.upgrade() {
                    ui.toast(m);
                }
            }),
            closed: Box::new(move || {
                if let Some(ui) = w2.upgrade() {
                    ui.reload_themes();
                    // The theme page below shows the theme as it is now.
                    let open = ui.details.borrow().is_some();
                    if open
                        && let Some(t) = ui
                            .rows
                            .borrow()
                            .iter()
                            .find(|r| r.theme.path == path)
                            .map(|r| r.theme.clone())
                    {
                        ui.show_details(&t);
                    }
                }
            }),
            copied: Box::new(move || {
                if let Some(ui) = w3.upgrade() {
                    ui.reload_themes();
                }
            }),
        };
        crate::editor::open(&self.window, &self.nav, theme, None, Rc::new(callbacks));
    }

    /// File chooser to import an archive or a config.
    pub(super) fn choose_import_file(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&tr!("Conky themes (archives and configs)")));
        for suffix in [
            "zip", "tar", "gz", "tgz", "bz2", "tbz", "tbz2", "xz", "txz", "7z", "conf", "conkyrc",
        ] {
            filter.add_suffix(suffix);
        }
        let all = gtk::FileFilter::new();
        all.set_name(Some(&tr!("All files")));
        all.add_pattern("*");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        filters.append(&all);

        let weak = Rc::downgrade(self);
        gtk::FileDialog::builder()
            .title(tr!("Import a conky theme"))
            .modal(true)
            .filters(&filters)
            .default_filter(&filter)
            .build()
            .open(Some(&self.window), gio::Cancellable::NONE, move |res| {
                if let (Ok(file), Some(ui)) = (res, weak.upgrade())
                    && let Some(path) = file.path()
                {
                    ui.import_path(path);
                }
            });
    }

    /// Imports a theme in the background, then shows the summary.
    pub(super) fn import_path(self: &Rc<Self>, path: PathBuf) {
        let weak = Rc::downgrade(self);
        spawn(
            move || manager::import_theme(&path),
            move |res| {
                if std::env::var_os("CONKY_STUDIO_DEBUG").is_some() {
                    eprintln!("[import] result: {res:?}");
                }
                let Some(ui) = weak.upgrade() else { return };
                match res {
                    Ok(report) => {
                        ui.reload_themes();
                        if let Some(first) = report.configs.first() {
                            ui.expand(first);
                        }
                        ui.show_import_report(report);
                    }
                    Err(e) => ui.toast(&tr!("Import failed: {}", e)),
                }
            },
        );
    }

    /// Import summary: configs found, commands run, fonts.
    pub(super) fn show_import_report(self: &Rc<Self>, report: ImportReport) {
        let n = report.configs.len();
        let mut body = trn!("{} configuration found.", "{} configurations found.", n, n);
        if report.skipped > 0 {
            body.push('\n');
            body.push_str(&trn!(
                "{} link or special file ignored for safety.",
                "{} links or special files ignored for safety.",
                report.skipped,
                report.skipped
            ));
        }
        if report.paths_fixed > 0 {
            body.push('\n');
            body.push_str(&trn!(
                "{} path pointing to the author's installation redirected to the theme folder.",
                "{} paths pointing to the author's installation redirected to the theme folder.",
                report.paths_fixed,
                report.paths_fixed
            ));
        }
        if !report.findings.is_empty() {
            body.push_str("\n\n⚠ ");
            body.push_str(&tr!(
                "This theme will run commands once started. Check them before enabling it:"
            ));
            for f in report.findings.iter().take(8) {
                if f.line == 0 {
                    body.push_str(&format!("\n• {}: {}", f.file.display(), i18n::gettext(f.what)));
                } else {
                    body.push_str(&format!(
                        "\n• {}:{} — {}",
                        f.file.display(),
                        f.line,
                        i18n::gettext(f.what)
                    ));
                }
            }
            if report.findings.len() > 8 {
                let more = report.findings.len() - 8;
                body.push('\n');
                body.push_str(&trn!("… and {} more", "… and {} more", more, more));
            }
        }
        if !report.fonts.is_empty() {
            let n = report.fonts.len();
            body.push_str("\n\n");
            body.push_str(&trn!(
                "The theme provides {} font, often needed to display it properly.",
                "The theme provides {} fonts, often needed to display it properly.",
                n,
                n
            ));
        }

        let dialog = adw::AlertDialog::new(Some(&tr!("Theme “{}” imported", report.name)), Some(&body));
        if !report.fonts.is_empty() {
            dialog.add_response("fonts", &tr!("Install the fonts"));
            dialog.set_response_appearance("fonts", adw::ResponseAppearance::Suggested);
        }
        dialog.add_response("close", &tr!("Close"));
        dialog.set_default_response(Some("close"));
        dialog.set_close_response("close");

        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            if response != "fonts" {
                return;
            }
            let (weak, report) = (weak.clone(), report.clone());
            spawn(
                move || manager::install_imported_fonts(&report),
                move |res| {
                    let Some(ui) = weak.upgrade() else { return };
                    match res {
                        Ok(n) => ui.toast(&trn!("{} font installed", "{} fonts installed", n, n)),
                        Err(e) => ui.toast(&tr!("Fonts not installed: {}", e)),
                    }
                },
            );
        });
        dialog.present(Some(&self.window));
    }
}
