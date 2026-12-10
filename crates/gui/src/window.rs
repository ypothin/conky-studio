//! Fenêtre principale : démarrage automatique + liste des thèmes.
//!
//! Les opérations qui lancent ou arrêtent conky peuvent bloquer quelques
//! centaines de millisecondes : elles tournent dans un thread (`spawn`) et
//! l'interface est mise à jour au retour, sur le thread principal.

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

/// Miniature de la ligne et grande image du détail d'un thème.
#[derive(Clone)]
struct PreviewWidgets {
    thumb: gtk::Stack,
    thumb_picture: gtk::Picture,
    big: gtk::Stack,
    big_picture: gtk::Picture,
    button: gtk::Button,
    /// Image affichée, ouverte en grand au clic.
    current: Rc<RefCell<Option<PathBuf>>>,
}

impl PreviewWidgets {
    fn new() -> Self {
        let thumb_picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .can_shrink(true)
            .build();
        let thumb = gtk::Stack::builder()
            .width_request(72)
            .height_request(44)
            .valign(gtk::Align::Center)
            .css_classes(["card"])
            .overflow(gtk::Overflow::Hidden)
            .build();
        thumb.add_named(&thumb_picture, Some("image"));
        thumb.add_named(
            &gtk::Image::builder()
                .icon_name("image-x-generic-symbolic")
                .css_classes(["dim-label"])
                .build(),
            Some("none"),
        );

        let big_picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .can_shrink(true)
            .height_request(160)
            .build();
        let big = gtk::Stack::builder().vexpand(false).build();
        big.add_named(&big_picture, Some("image"));
        big.add_named(
            &gtk::Label::builder()
                .label(tr!("No preview yet"))
                .css_classes(["dim-label"])
                .height_request(60)
                .build(),
            Some("none"),
        );
        let button = gtk::Button::builder()
            .label(tr!("Generate the preview"))
            .tooltip_text(tr!(
                "Captures the widget; if it is not running, starts it for a few seconds"
            ))
            .halign(gtk::Align::End)
            .build();
        let widgets = PreviewWidgets {
            thumb,
            thumb_picture,
            big,
            big_picture,
            button,
            current: Rc::new(RefCell::new(None)),
        };
        widgets.make_clickable(&widgets.thumb_picture);
        widgets.make_clickable(&widgets.big_picture);
        widgets
    }

    /// Clic sur l'image : ouverture dans la visionneuse d'images du système.
    fn make_clickable(&self, picture: &gtk::Picture) {
        picture.set_cursor_from_name(Some("pointer"));
        picture.set_tooltip_text(Some(&tr!("Click to enlarge")));
        let click = gtk::GestureClick::new();
        let current = self.current.clone();
        // Sur la miniature, le clic ne doit pas aussi déplier la ligne : il
        // est réservé dès l'appui (s'il y a une image à ouvrir).
        let has_image = self.current.clone();
        click.connect_pressed(move |gesture, _, _, _| {
            if has_image.borrow().is_some() {
                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        click.connect_released(move |gesture, _, _, _| {
            let Some(path) = current.borrow().clone() else { return };
            let widget = gesture.widget();
            let window = widget.as_ref().and_then(|w| w.root()).and_downcast::<gtk::Window>();
            gtk::FileLauncher::new(Some(&gio::File::for_path(&path))).launch(
                window.as_ref(),
                gio::Cancellable::NONE,
                |res| {
                    if let Err(e) = res {
                        eprintln!("conky-studio: {}", tr!("Could not open the file: {}", e));
                    }
                },
            );
        });
        picture.add_controller(click);
    }

    /// Affiche l'image `path`, ou l'emplacement vide.
    fn show(&self, path: Option<&Path>, bundled: bool) {
        // Lecture directe du fichier : une image régénérée au même chemin
        // n'est pas resservie depuis un cache.
        let texture = path.and_then(|p| gtk::gdk::Texture::from_filename(p).ok());
        *self.current.borrow_mut() = texture.as_ref().and(path.map(Path::to_path_buf));
        let page = if texture.is_some() { "image" } else { "none" };
        self.thumb_picture.set_paintable(texture.as_ref());
        self.big_picture.set_paintable(texture.as_ref());
        self.thumb.set_visible_child_name(page);
        self.big.set_visible_child_name(page);
        // Un aperçu fourni par le thème n'est pas remplacé.
        self.button.set_visible(!bundled);
        self.button.set_label(&if texture.is_some() {
            tr!("Regenerate the preview")
        } else {
            tr!("Generate the preview")
        });
    }
}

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

    fn theme_row(
        self: &Rc<Self>,
        theme: Theme,
        w: &WidgetSettings,
        cfg: &ThemeConfig,
        running: bool,
        monitors: u32,
    ) -> adw::ExpanderRow {
        let legacy = theme.format == ConfigFormat::Legacy && !w.raw;
        let mut subtitle = pretty(&theme.path);
        if theme.format == ConfigFormat::Legacy {
            subtitle.push_str(&tr!(" · 1.9 syntax"));
        }
        let row = adw::ExpanderRow::builder()
            .title(theme.name.as_str())
            .subtitle(subtitle.as_str())
            .use_markup(false)
            .build();

        // Aperçu : miniature dans la ligne, grande image dans le détail.
        let preview = PreviewWidgets::new();
        let bundled = preview::bundled(&theme);
        preview.show(
            bundled.clone().or_else(|| preview::cached(&theme)).as_deref(),
            bundled.is_some(),
        );
        if !self.backend.supports_layer() {
            // Sans serveur X, pas de capture possible.
            preview.button.set_visible(false);
        }
        row.add_prefix(&preview.thumb);
        row.add_row(&self.preview_row(&theme, &preview));

        // Interrupteur lancé / arrêté.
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
        row.add_suffix(&switch);

        // Couche d'affichage.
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
        row.add_row(&layer_row);

        // Écran (index Xinerama à partir de 0, affiché à partir de 1).
        let count = monitors.max(w.screen.map_or(0, |s| s + 1));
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
        row.add_row(&screen_row);

        self.add_placement_rows(&row, &theme, w, cfg, legacy);

        if theme.format == ConfigFormat::Legacy {
            row.add_row(&self.convert_row(&theme));
        }

        row.add_row(&self.editor_row(&theme));

        // Le reste de la fiche (chemins cassés, polices, versions, fichiers)
        // demande des lectures de fichiers et `fc-list` : il n'est préparé qu'à
        // la première ouverture, en arrière-plan.
        let (weak, t, loaded) = (Rc::downgrade(self), theme.clone(), Cell::new(false));
        row.connect_expanded_notify(move |row| {
            if !row.is_expanded() || loaded.replace(true) {
                return;
            }
            if let Some(ui) = weak.upgrade() {
                ui.load_details(row, &t);
            }
        });

        self.rows.borrow_mut().push(Row {
            theme,
            expander: row.clone(),
            switch,
            handler,
            preview,
            auto_captures: Cell::new(0),
        });
        row
    }

    /// Grande image d'aperçu et bouton pour la (re)générer.
    fn preview_row(self: &Rc<Self>, theme: &Theme, preview: &PreviewWidgets) -> adw::PreferencesRow {
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(12)
            .margin_end(12)
            .build();
        content.append(&preview.big);
        content.append(&preview.button);
        let (weak, t, widgets) = (Rc::downgrade(self), theme.clone(), preview.clone());
        preview.button.connect_clicked(move |button| {
            button.set_sensitive(false);
            let (weak, t, widgets, button) =
                (weak.clone(), t.clone(), widgets.clone(), button.clone());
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

    /// Lignes position, décalages et opacité du fond. Une valeur non modifiée
    /// reste celle du thème (affichée en sous-titre).
    fn add_placement_rows(
        self: &Rc<Self>,
        row: &adw::ExpanderRow,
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
        row.add_row(&align_row);

        // Décalages (en pixels depuis le bord choisi).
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
            row.add_row(spin);
        }

        // Placement à la souris (X11 / XWayland).
        if !ignored && self.backend.supports_layer() {
            let combo = align_row.clone();
            let theme_alignment = cfg.alignment;
            let (gx, gy) = (gap_x.clone(), gap_y.clone());
            let (sx, sy) = (gap_x.clone(), gap_y.clone());
            row.add_row(&crate::preview::row(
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

        // Opacité du fond (le texte reste opaque).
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
            debounce(&pending, DEBOUNCE, move || apply(&weak, &t, move |w| w.opacity = Some(value)));
        });
        row.add_row(&opacity_row);

        // Retour aux valeurs du thème.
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
                    // Recrée la liste pour afficher les valeurs du thème.
                    ui.reload_themes();
                    ui.expand(&t);
                },
            );
        });
        row.add_row(&reset_row);
    }

    /// Ligne proposant de convertir une config 1.9 en syntaxe Lua.
    fn convert_row(self: &Rc<Self>, theme: &Theme) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(tr!("Old syntax (conky 1.9)"))
            .subtitle(tr!(
                "The settings above have no effect until the theme is converted. \
                 The original is kept as a backup."
            ))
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

    /// Déplie la ligne d'un thème.
    fn expand(&self, theme: &Theme) {
        if let Some(r) = self.rows.borrow().iter().find(|r| r.theme.path == theme.path) {
            r.expander.set_expanded(true);
        }
    }

    /// Ligne « Fichiers » : modifier la config, ouvrir le dossier, journal.
    /// Ouverture de l'éditeur de thème.
    fn editor_row(self: &Rc<Self>, theme: &Theme) -> adw::ActionRow {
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
            let Some(ui) = weak.upgrade() else { return };
            if t.format == ConfigFormat::Lua {
                ui.open_editor(t.clone());
                return;
            }
            // Ancienne syntaxe : conversion en Lua (copie de sauvegarde), puis éditeur.
            button.set_sensitive(false);
            let (weak, button, t) = (Rc::downgrade(&ui), button.clone(), t.clone());
            let theme = t.clone();
            spawn(
                move || manager::convert(&theme),
                move |res| {
                    button.set_sensitive(true);
                    let Some(ui) = weak.upgrade() else { return };
                    match res {
                        Ok(converted) => {
                            ui.toast(&tr!("Converted to the Lua syntax (copy kept: {})", pretty(&converted.backup)));
                            let lua = Theme {
                                format: ConfigFormat::Lua,
                                ..t.clone()
                            };
                            ui.reload_themes();
                            ui.expand(&lua);
                            ui.open_editor(lua);
                        }
                        Err(e) => ui.toast(&tr!("Error: {}", e)),
                    }
                },
            );
        });
        row.add_suffix(&button);
        row
    }

    /// Polices fournies par le thème mais pas installées : le texte serait
    /// dessiné avec une autre police, et décalé.
    /// Lignes de la fiche préparées à son ouverture : la recherche se fait en
    /// arrière-plan, les lignes sont ajoutées ensuite, dans l'ordre.
    fn load_details(self: &Rc<Self>, row: &adw::ExpanderRow, theme: &Theme) {
        let (weak, row, t) = (Rc::downgrade(self), row.clone(), theme.clone());
        let theme = theme.clone();
        spawn(
            move || {
                let broken = paths::broken_in(&theme);
                let missing = match import::imported_dir(&theme) {
                    Some(dir) => {
                        // Polices zippées (une seule fois : rien n'est écrasé).
                        import::unpack_font_zips(&dir);
                        import::missing_fonts(&theme)
                    }
                    None => Vec::new(),
                };
                let versions = history::list(&theme.path).unwrap_or_default();
                (broken, missing, versions)
            },
            move |(broken, missing, versions)| {
                let Some(ui) = weak.upgrade() else { return };
                if let Some(r) = ui.paths_row(&t, &broken) {
                    row.add_row(&r);
                }
                if let Some(r) = ui.fonts_row(&t, &missing) {
                    row.add_row(&r);
                }
                row.add_row(&ui.versions_row(&t, &versions));
                row.add_row(&ui.files_row(&t));
            },
        );
    }

    fn fonts_row(self: &Rc<Self>, theme: &Theme, missing: &[PathBuf]) -> Option<adw::ActionRow> {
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
            .subtitle(tr!("Without them, the text is drawn with another font and shifted: {}", names.join(", ")))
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
                move || import::install_theme_fonts(&theme),
                move |res| {
                    let Some(ui) = weak.upgrade() else { return };
                    match res {
                        Ok(n) => {
                            ui.toast(&trn!("{} font installed", "{} fonts installed", n, n));
                            // Relance pour que conky prenne les nouvelles polices.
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

    /// Chemins de l'installation de l'auteur qui ne mènent nulle part.
    fn paths_row(self: &Rc<Self>, theme: &Theme, broken: &[paths::Broken]) -> Option<adw::ActionRow> {
        let first = broken.first()?;
        let row = adw::ActionRow::builder()
            .title(trn!("{} file not found", "{} files not found", broken.len(), broken.len()))
            .subtitle(tr!("The theme looks for its files where its author installed it ({}). They are in its folder.", first.original))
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
            match paths::fix_theme(&t, true) {
                Ok(n) => {
                    ui.toast(&trn!("{} path repaired", "{} paths repaired", n, n));
                    // Relance le widget s'il tourne, pour qu'il retrouve ses fichiers.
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

    /// Nouveau thème : nom et modèle, puis ouverture dans l'éditeur.
    fn new_theme_dialog(self: &Rc<Self>) {
        let dialog = adw::AlertDialog::new(
            Some(&tr!("New theme")),
            Some(&tr!("The theme is created in your themes folder and opens in the editor.")),
        );
        let name = adw::EntryRow::builder().title(tr!("Name")).text(tr!("My theme")).build();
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
                move || templates::create(&theme_name, template),
                move |res| {
                    let Some(ui) = weak.upgrade() else { return };
                    match res {
                        Ok(theme) => {
                            ui.reload_themes();
                            ui.expand(&theme);
                            ui.open_editor(theme);
                        }
                        Err(e) => ui.toast(&tr!("Error: {}", e)),
                    }
                },
            );
        });
        dialog.present(Some(&self.window));
    }

    fn open_editor(self: &Rc<Self>, theme: Theme) {
        let (w1, w2, w3) = (Rc::downgrade(self), Rc::downgrade(self), Rc::downgrade(self));
        let t = theme.clone();
        let callbacks = crate::editor::Callbacks {
            toast: Box::new(move |m| {
                if let Some(ui) = w1.upgrade() {
                    ui.toast(m);
                }
            }),
            closed: Box::new(move || {
                if let Some(ui) = w2.upgrade() {
                    ui.reload_themes();
                    ui.expand(&t);
                }
            }),
            copied: Box::new(move || {
                if let Some(ui) = w3.upgrade() {
                    ui.reload_themes();
                }
            }),
        };
        crate::editor::open(&self.window, theme, None, Rc::new(callbacks));
    }

    /// Versions gardées à chaque enregistrement dans l'éditeur.
    fn versions_row(self: &Rc<Self>, theme: &Theme, versions: &[history::Version]) -> adw::ActionRow {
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

    fn versions_dialog(self: &Rc<Self>, theme: &Theme) {
        let versions = history::list(&theme.path).unwrap_or_default();
        let dialog = adw::AlertDialog::new(
            Some(&tr!("Versions of {}", theme.name)),
            Some(&tr!("Going back to a version keeps the current state in the history: you can undo it.")),
        );
        dialog.add_response("close", &tr!("Close"));
        let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
        for v in versions {
            let row = adw::ActionRow::builder()
                .title(history::local_time(v.time))
                .subtitle(if v.has_layout { tr!("Config and layout") } else { tr!("Config") })
                .build();
            let button = gtk::Button::builder().label(tr!("Restore")).valign(gtk::Align::Center).build();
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

    fn export_dialog(self: &Rc<Self>, theme: &Theme) {
        let name = theme.dir().file_name().map_or_else(|| "theme".into(), |n| n.to_string_lossy().into_owned());
        let weak = Rc::downgrade(self);
        let t = theme.clone();
        gtk::FileDialog::builder()
            .title(tr!("Export the theme"))
            .modal(true)
            .initial_name(format!("{name}.zip"))
            .build()
            .save(Some(&self.window), gio::Cancellable::NONE, move |res| {
                let (Ok(file), Some(ui)) = (res, weak.upgrade()) else { return };
                let Some(dest) = file.path() else { return };
                let weak = Rc::downgrade(&ui);
                let shown = dest.clone();
                spawn(
                    move || history::export(&t, &dest),
                    move |res| {
                        let Some(ui) = weak.upgrade() else { return };
                        match res {
                            Ok(n) => ui.toast(&trn!("{} file exported to {}", "{} files exported to {}", n, n, pretty(&shown))),
                            Err(e) => ui.toast(&tr!("Error: {}", e)),
                        }
                    },
                );
            });
    }

    fn files_row(self: &Rc<Self>, theme: &Theme) -> adw::ActionRow {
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

        let (weak, log_path) = (Rc::downgrade(self), process::log_path(theme));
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

    /// Sélecteur de fichier pour importer une archive ou une config.
    fn choose_import_file(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&tr!("Conky themes (archives and configs)")));
        for suffix in ["zip", "tar", "gz", "tgz", "bz2", "tbz", "tbz2", "xz", "txz", "7z", "conf", "conkyrc"] {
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
                    && let Some(path) = file.path() {
                        ui.import_path(path);
                    }
            });
    }

    /// Importe un thème en arrière-plan puis affiche le bilan.
    fn import_path(self: &Rc<Self>, path: PathBuf) {
        let weak = Rc::downgrade(self);
        spawn(
            move || import::import(&path),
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

    /// Bilan d'un import : configs trouvées, commandes exécutées, polices.
    fn show_import_report(self: &Rc<Self>, report: ImportReport) {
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
                    body.push_str(&format!("\n• {}:{} — {}", f.file.display(), f.line, i18n::gettext(f.what)));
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

        let dialog = adw::AlertDialog::new(
            Some(&tr!("Theme “{}” imported", report.name)),
            Some(&body),
        );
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
                move || import::install_fonts(&report),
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

    /// Demande confirmation avant de supprimer un thème importé.
    fn confirm_remove(self: &Rc<Self>, theme: &Theme) {
        let dir = import::imported_dir(theme)
            .map(|d| pretty(&d))
            .unwrap_or_default();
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
