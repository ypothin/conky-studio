//! Fenêtre principale : démarrage automatique + liste des thèmes.
//!
//! Les opérations qui lancent ou arrêtent conky peuvent bloquer quelques
//! centaines de millisecondes : elles tournent dans un thread (`spawn`) et
//! l'interface est mise à jour au retour, sur le thread principal.

mod dialogs;
mod theme_card;
mod thumbnails;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use adw::prelude::*;
use conky_studio_core::autostart;
use conky_studio_core::history;
use conky_studio_core::import::{self, ImportReport};
use conky_studio_core::backend::{self, Alignment, Backend, Layer};
use conky_studio_core::manager::{self, Applied, Launched};
use conky_studio_core::preview;
use conky_studio_core::process;
use conky_studio_core::settings::{Settings, WidgetSettings};
use conky_studio_core::templates;
use conky_studio_core::paths;
use conky_studio_core::theme::{self, ConfigFormat, Theme};
use conky_studio_core::theme_config::{self, ThemeConfig};
use conky_studio_core::{i18n, n_, tr, trn};
use gtk::{gio, glib};

use thumbnails::PreviewWidgets;

/// Intervalle de synchronisation de l'état des widgets avec les processus.
const SYNC_INTERVAL_SECS: u32 = 2;

/// Attente après le dernier changement d'un curseur ou d'un champ numérique
/// avant d'appliquer la valeur (évite de recharger conky à chaque cran).
const DEBOUNCE: Duration = Duration::from_millis(400);

/// Planifie `f` après `delay`, en annulant l'appel précédent encore en attente.
pub(crate) fn debounce(
    slot: &Rc<RefCell<Option<glib::SourceId>>>,
    delay: Duration,
    f: impl FnOnce() + 'static,
) {
    if let Some(id) = slot.borrow_mut().take() {
        id.remove();
    }
    let pending = slot.clone();
    let id = glib::timeout_add_local_once(delay, move || {
        // Le délai est écoulé : l'identifiant ne doit plus être annulé.
        pending.borrow_mut().take();
        f();
    });
    *slot.borrow_mut() = Some(id);
}

const LAYERS: [(Layer, &str); 2] = [
    (Layer::Desktop, n_!("On the desktop")),
    (Layer::Above, n_!("Above windows")),
];

/// Une ligne de thème, gardée pour synchroniser son interrupteur et son aperçu.
struct Row {
    theme: Theme,
    expander: adw::ExpanderRow,
    switch: gtk::Switch,
    handler: glib::SignalHandlerId,
    preview: PreviewWidgets,
    /// Captures automatiques déjà tentées (widget lancé sans aperçu).
    auto_captures: Cell<u8>,
}

/// Captures automatiques au plus, par thème et par session.
const MAX_AUTO_CAPTURES: u8 = 3;

struct Ui {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    page: adw::PreferencesPage,
    themes_group: RefCell<Option<adw::PreferencesGroup>>,
    rows: RefCell<Vec<Row>>,
    backend: Backend,
}

/// Exécute `work` dans un thread, puis `done` sur le thread principal.
pub(crate) fn spawn<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(T) + 'static,
) {
    // Contexte principal explicite : pendant certains signaux (dépôt d'un
    // glisser-déposer), GTK installe un contexte temporaire comme contexte
    // courant, et une tâche qui s'y attache ne s'exécuterait jamais.
    glib::MainContext::default().spawn_local(async move {
        match gio::spawn_blocking(work).await {
            Ok(value) => done(value),
            Err(_) => eprintln!("conky-studio: {}", tr!("a background operation failed (panic)")),
        }
    });
}

/// Raccourcit le dossier personnel en `~`.
fn pretty(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME")
        && let Ok(rest) = path.strip_prefix(&home) {
            return format!("~/{}", rest.display());
        }
    path.display().to_string()
}

fn monitor_count() -> u32 {
    gtk::gdk::Display::default()
        .map(|d| d.monitors().n_items())
        .unwrap_or(1)
        .max(1)
}

pub fn build(app: &adw::Application) {
    let backend = backend::detect().backend;

    let refresh = gtk::Button::builder()
        .icon_name("view-refresh-symbolic")
        .tooltip_text(tr!("Refresh the theme list"))
        .build();

    let menu = gio::Menu::new();
    menu.append(Some(&tr!("Import a theme folder…")), Some("win.import-folder"));
    menu.append(Some(&tr!("Restart enabled widgets")), Some("win.restore"));
    menu.append(Some(&tr!("Stop all")), Some("win.stop-all"));
    menu.append(Some(&tr!("About conky studio")), Some("win.about"));
    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&menu)
        .tooltip_text(tr!("Main menu"))
        .build();

    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&adw::WindowTitle::new(
        "conky studio",
        &tr!("Display: {}", backend),
    )));
    let import_button = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text(tr!("Import a theme (archive or config)…"))
        .build();
    let new_button = gtk::Button::builder()
        .icon_name("document-new-symbolic")
        .tooltip_text(tr!("New theme…"))
        .build();
    header.pack_start(&new_button);
    header.pack_start(&import_button);
    header.pack_start(&refresh);
    header.pack_end(&menu_button);

    let page = adw::PreferencesPage::new();
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&page));

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&toasts));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("conky studio")
        .default_width(640)
        .default_height(720)
        .content(&toolbar)
        .build();

    let ui = Rc::new(Ui {
        window: window.clone(),
        toasts,
        page,
        themes_group: RefCell::new(None),
        rows: RefCell::new(Vec::new()),
        backend,
    });

    ui.page.add(&autostart_group(&ui));

    let weak = Rc::downgrade(&ui);
    new_button.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.new_theme_dialog();
        }
    });
    let weak = Rc::downgrade(&ui);
    import_button.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.choose_import_file();
        }
    });

    // Glisser-déposer d'archives, de dossiers ou de configs sur la fenêtre.
    // Les gestionnaires de fichiers fournissent une liste de fichiers ; certaines
    // applications un seul fichier. CONKY_STUDIO_DEBUG=1 affiche ce qui est reçu.
    let debug = std::env::var_os("CONKY_STUDIO_DEBUG").is_some();
    let drop = gtk::DropTarget::new(glib::Type::INVALID, gtk::gdk::DragAction::COPY);
    // Le texte (liste d'URI) passe en premier : la liste de fichiers GTK peut
    // passer par le portail de transfert de fichiers et arriver vide.
    drop.set_types(&[
        String::static_type(),
        gtk::gdk::FileList::static_type(),
        gio::File::static_type(),
    ]);
    drop.connect_enter(move |target, _, _| {
        if debug
            && let Some(d) = target.current_drop() {
                eprintln!(
                    "[drag-and-drop] enter: formats \"{}\", offered actions {:?}",
                    d.formats().to_str(),
                    d.actions()
                );
            }
        gtk::gdk::DragAction::COPY
    });
    let weak = Rc::downgrade(&ui);
    drop.connect_drop(move |_, value, _, _| {
        if debug {
            eprintln!("[drag-and-drop] drop: type {}", value.type_());
        }
        let paths = dropped_paths(value);
        if debug {
            eprintln!("[drag-and-drop] paths: {paths:?}");
        }
        let Some(ui) = weak.upgrade() else { return false };
        if paths.is_empty() {
            ui.toast(&tr!("No local file received: use the “+” button to import"));
            return false;
        }
        for path in paths {
            ui.import_path(path);
        }
        true
    });
    toolbar.add_controller(drop);
    ui.reload_themes();

    let weak = Rc::downgrade(&ui);
    refresh.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.reload_themes();
        }
    });

    add_actions(&ui);

    let weak = Rc::downgrade(&ui);
    glib::timeout_add_seconds_local(SYNC_INTERVAL_SECS, move || match weak.upgrade() {
        Some(ui) => {
            ui.sync_switches();
            glib::ControlFlow::Continue
        }
        None => glib::ControlFlow::Break,
    });

    // Les rappels de l'interface ne gardent que des références faibles vers
    // `Ui` : c'est la fenêtre qui la maintient en vie, jusqu'à sa fermeture.
    let keep_alive = RefCell::new(Some(ui.clone()));
    window.connect_close_request(move |_| {
        keep_alive.borrow_mut().take();
        glib::Propagation::Proceed
    });

    window.present();
}

fn add_actions(ui: &Rc<Ui>) {
    let about = gio::ActionEntry::builder("about")
        .activate(|window: &adw::ApplicationWindow, _, _| {
            adw::AboutDialog::builder()
                .application_name("conky studio")
                .version(env!("CARGO_PKG_VERSION"))
                .comments(tr!("Conky theme manager for X11, Wayland and GNOME"))
                .license_type(gtk::License::Gpl30)
                .build()
                .present(Some(window));
        })
        .build();

    let weak = Rc::downgrade(ui);
    let stop_all = gio::ActionEntry::builder("stop-all")
        .activate(move |_: &adw::ApplicationWindow, _, _| {
            let weak = weak.clone();
            spawn(manager::stop_all, move |res| {
                let Some(ui) = weak.upgrade() else { return };
                match res {
                    Ok(n) => ui.toast(&trn!("{} conky stopped", "{} conky stopped", n, n)),
                    Err(e) => ui.toast(&tr!("Error: {}", e)),
                }
                ui.sync_switches();
            });
        })
        .build();

    let weak = Rc::downgrade(ui);
    let restore = gio::ActionEntry::builder("restore")
        .activate(move |_: &adw::ApplicationWindow, _, _| {
            let weak = weak.clone();
            spawn(manager::restore, move |res| {
                let Some(ui) = weak.upgrade() else { return };
                match res {
                    Ok(r) if r.is_empty() => ui.toast(&tr!("No enabled widget to restart")),
                    Ok(r) => {
                        for (path, e) in &r.failed {
                            ui.toast(&format!("{}: {e}", pretty(path)));
                        }
                        ui.toast(&tr!(
                            "{} started, {} already running",
                            r.started.len(),
                            r.already_running
                        ));
                    }
                    Err(e) => ui.toast(&tr!("Error: {}", e)),
                }
                ui.sync_switches();
            });
        })
        .build();

    let weak = Rc::downgrade(ui);
    let import_folder = gio::ActionEntry::builder("import-folder")
        .activate(move |window: &adw::ApplicationWindow, _, _| {
            let weak = weak.clone();
            gtk::FileDialog::builder()
                .title(tr!("Import a conky theme folder"))
                .modal(true)
                .build()
                .select_folder(Some(window), gio::Cancellable::NONE, move |res| {
                    if let (Ok(folder), Some(ui)) = (res, weak.upgrade())
                        && let Some(path) = folder.path() {
                            ui.import_path(path);
                        }
                });
        })
        .build();

    ui.window.add_action_entries([about, stop_all, restore, import_folder]);
}

/// Groupe « Démarrage automatique ».
fn autostart_group(ui: &Rc<Ui>) -> adw::PreferencesGroup {
    let status = autostart::status().ok();
    let enabled = status.as_ref().is_some_and(|s| s.is_enabled());
    let subtitle = match &status {
        Some(s) if s.unit_file.is_some() && enabled => tr!("systemd user service"),
        Some(s) if s.desktop_file.is_some() => tr!("XDG autostart file"),
        _ => tr!("Method: {}", autostart::recommended_method()),
    };

    let row = adw::SwitchRow::builder()
        .title(tr!("Start the widgets at login"))
        .subtitle(subtitle.as_str())
        .active(enabled)
        .build();

    // Évite de relancer l'action quand on remet l'interrupteur après une erreur.
    let reverting = Rc::new(Cell::new(false));
    let weak = Rc::downgrade(ui);
    row.connect_active_notify(move |row| {
        if reverting.get() {
            return;
        }
        let want = row.is_active();
        row.set_sensitive(false);
        let (row, weak, reverting) = (row.clone(), weak.clone(), reverting.clone());
        spawn(
            move || -> Result<String, String> {
                if want {
                    let cli = autostart::find_cli().ok_or_else(|| {
                        tr!(
                            "conky-studio command not found: install it with {}",
                            "./install.sh"
                        )
                    })?;
                    let method = autostart::recommended_method();
                    autostart::enable(method, &cli).map_err(|e| e.to_string())?;
                    Ok(tr!("Method: {}", method))
                } else {
                    autostart::disable().map_err(|e| e.to_string())?;
                    Ok(tr!("Method: {}", autostart::recommended_method()))
                }
            },
            move |res| {
                row.set_sensitive(true);
                match res {
                    Ok(subtitle) => row.set_subtitle(&subtitle),
                    Err(e) => {
                        if let Some(ui) = weak.upgrade() {
                            ui.toast(&tr!("Error: {}", e));
                        }
                        reverting.set(true);
                        row.set_active(!want);
                        reverting.set(false);
                    }
                }
            },
        );
    });

    let group = adw::PreferencesGroup::builder()
        .title(tr!("Autostart"))
        .build();
    group.add(&row);
    group
}

impl Ui {
    fn toast(&self, message: &str) {
        self.toasts.add_toast(
            adw::Toast::builder()
                .title(message)
                .use_markup(false)
                .timeout(4)
                .build(),
        );
    }

    fn show_warnings(&self, launched: &Launched) {
        for w in &launched.warnings {
            self.toast(&w.to_string());
        }
    }

    /// Recrée la liste des thèmes.
    fn reload_themes(self: &Rc<Self>) {
        if let Some(old) = self.themes_group.borrow_mut().take() {
            self.page.remove(&old);
        }
        self.rows.borrow_mut().clear();

        let group = adw::PreferencesGroup::builder().title(tr!("Themes")).build();
        if let Backend::XWayland { gnome: true } = self.backend {
            group.set_description(Some(&tr!(
                "On GNOME, a widget “on the desktop” is hidden by windows: choose “above windows” to keep it visible."
            )));
        }

        let settings = match Settings::load() {
            Ok(s) => s,
            Err(e) => {
                self.toast(&tr!("Unreadable settings: {}", e));
                Settings::default()
            }
        };
        let themes = theme::discover();
        if themes.is_empty() {
            let dirs: Vec<String> = theme::search_paths().iter().map(|p| pretty(p)).collect();
            group.add(
                &adw::ActionRow::builder()
                    .title(tr!("No theme found"))
                    .subtitle(tr!("Folders searched: {}", dirs.join(", ")))
                    .use_markup(false)
                    .build(),
            );
        }

        let running = process::running();
        let monitors = monitor_count();
        for t in themes {
            let on = running
                .iter()
                .any(|r| r.config.as_deref() == Some(t.path.as_path()));
            let w = settings.get_or_default(&t.path);
            let cfg = theme_config::read(&t);
            group.add(&self.theme_row(t, &w, &cfg, on, monitors));
        }

        self.page.add(&group);
        *self.themes_group.borrow_mut() = Some(group);
    }

    /// Déplie la ligne d'un thème.
    fn expand(&self, theme: &Theme) {
        if let Some(r) = self.rows.borrow().iter().find(|r| r.theme.path == theme.path) {
            r.expander.set_expanded(true);
        }
    }

    fn open_file(self: &Rc<Self>, path: &Path) {
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
        let weak = Rc::downgrade(self);
        launcher.launch(Some(&self.window), gio::Cancellable::NONE, move |res| {
            if let (Err(e), Some(ui)) = (res, weak.upgrade()) {
                ui.toast(&tr!("Could not open the file: {}", e));
            }
        });
    }

    /// Aligne les interrupteurs sur les processus réellement en cours
    /// (un conky peut être lancé ou arrêté en dehors de l'interface).
    fn sync_switches(&self) {
        let running = process::running();
        for row in self.rows.borrow().iter() {
            let on = running
                .iter()
                .any(|r| r.config.as_deref() == Some(row.theme.path.as_path()));
            // Widget lancé sans aperçu : capture discrète (rien n'est lancé).
            if on
                && self.backend.supports_layer()
                && row.auto_captures.get() < MAX_AUTO_CAPTURES
                && row.switch.is_sensitive()
                && preview::find(&row.theme).is_none()
            {
                row.auto_captures.set(row.auto_captures.get() + 1);
                let (t, widgets) = (row.theme.clone(), row.preview.clone());
                spawn(
                    move || preview::capture_running(&t),
                    move |res| {
                        if let Ok(path) = res {
                            widgets.show(Some(&path), false);
                        }
                    },
                );
            }
            // Une opération est en cours sur cette ligne : on n'y touche pas.
            if !row.switch.is_sensitive() || (row.switch.state() == on && row.switch.is_active() == on)
            {
                continue;
            }
            row.switch.block_signal(&row.handler);
            row.switch.set_active(on);
            row.switch.set_state(on);
            row.switch.unblock_signal(&row.handler);
        }
    }
}

/// Chemins locaux contenus dans un dépôt : texte (URI ou chemins, une par
/// ligne), liste de fichiers ou fichier seul.
fn dropped_paths(value: &glib::Value) -> Vec<PathBuf> {
    if let Ok(text) = value.get::<String>() {
        return text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| {
                if l.starts_with("file://") {
                    gio::File::for_uri(l).path()
                } else if l.starts_with('/') {
                    Some(PathBuf::from(l))
                } else {
                    None
                }
            })
            .collect();
    }
    let files = if let Ok(list) = value.get::<gtk::gdk::FileList>() {
        list.files()
    } else if let Ok(file) = value.get::<gio::File>() {
        vec![file]
    } else {
        Vec::new()
    };
    files.iter().filter_map(|f| f.path()).collect()
}

/// Lance ou arrête un widget depuis son interrupteur.
fn on_switch(weak: &Weak<Ui>, theme: &Theme, sw: &gtk::Switch, want: bool) {
    sw.set_sensitive(false);
    let (weak, sw, t) = (weak.clone(), sw.clone(), theme.clone());
    spawn(
        move || {
            if want {
                manager::start(&t, |_| {}).map(|(l, _)| Some(l))
            } else {
                manager::stop(&t).map(|_| None)
            }
        },
        move |res| {
            sw.set_sensitive(true);
            let Some(ui) = weak.upgrade() else { return };
            match res {
                Ok(Some(launched)) => ui.show_warnings(&launched),
                Ok(None) => {}
                Err(e) => ui.toast(&tr!("Error: {}", e)),
            }
            ui.sync_switches();
        },
    );
}

/// Modifie les réglages d'un widget (et le relance s'il tourne).
fn apply(weak: &Weak<Ui>, theme: &Theme, edit: impl FnOnce(&mut WidgetSettings) + Send + 'static) {
    let (weak, t) = (weak.clone(), theme.clone());
    spawn(
        move || manager::update(&t, edit),
        move |res| {
            let Some(ui) = weak.upgrade() else { return };
            match res {
                Ok((_, Applied::Restarted(launched))) => {
                    ui.show_warnings(&launched);
                    ui.toast(&tr!("Widget restarted with the new settings"));
                }
                // Appliqué à chaud ou simplement enregistré : rien à signaler.
                Ok((_, Applied::Reloaded | Applied::Saved)) => {}
                Err(e) => ui.toast(&tr!("Error: {}", e)),
            }
            ui.sync_switches();
        },
    );
}
