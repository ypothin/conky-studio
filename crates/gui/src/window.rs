//! Fenêtre principale : démarrage automatique + liste des thèmes.
//!
//! Les opérations qui lancent ou arrêtent conky peuvent bloquer quelques
//! centaines de millisecondes : elles tournent dans un thread (`spawn`) et
//! l'interface est mise à jour au retour, sur le thread principal.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::{Rc, Weak};
use std::time::Duration;

use adw::prelude::*;
use conky_studio_core::autostart;
use conky_studio_core::backend::{self, Alignment, Backend, Layer};
use conky_studio_core::manager::{self, Applied, Launched};
use conky_studio_core::process;
use conky_studio_core::settings::{Settings, WidgetSettings};
use conky_studio_core::theme::{self, ConfigFormat, Theme};
use conky_studio_core::theme_config::{self, ThemeConfig};
use gtk::{gio, glib};

/// Intervalle de synchronisation de l'état des widgets avec les processus.
const SYNC_INTERVAL_SECS: u32 = 2;

/// Attente après le dernier changement d'un curseur ou d'un champ numérique
/// avant d'appliquer la valeur (évite de recharger conky à chaque cran).
const DEBOUNCE: Duration = Duration::from_millis(400);

/// Planifie `f` après [`DEBOUNCE`], en annulant l'appel précédent encore en attente.
fn debounce(slot: &Rc<RefCell<Option<glib::SourceId>>>, f: impl FnOnce() + 'static) {
    if let Some(id) = slot.borrow_mut().take() {
        id.remove();
    }
    let pending = slot.clone();
    let id = glib::timeout_add_local_once(DEBOUNCE, move || {
        // Le délai est écoulé : l'identifiant ne doit plus être annulé.
        pending.borrow_mut().take();
        f();
    });
    *slot.borrow_mut() = Some(id);
}

const LAYERS: [(Layer, &str); 2] = [
    (Layer::Desktop, "Sur le bureau"),
    (Layer::Above, "Au premier plan"),
];

/// Une ligne de thème, gardée pour synchroniser son interrupteur.
struct Row {
    theme: Theme,
    expander: adw::ExpanderRow,
    switch: gtk::Switch,
    handler: glib::SignalHandlerId,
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
fn spawn<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(T) + 'static,
) {
    glib::spawn_future_local(async move {
        if let Ok(value) = gio::spawn_blocking(work).await {
            done(value);
        }
    });
}

/// Raccourcit le dossier personnel en `~`.
fn pretty(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME") {
        if let Ok(rest) = path.strip_prefix(&home) {
            return format!("~/{}", rest.display());
        }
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
        .tooltip_text("Actualiser la liste des thèmes")
        .build();

    let menu = gio::Menu::new();
    menu.append(Some("Relancer les widgets actifs"), Some("win.restore"));
    menu.append(Some("Tout arrêter"), Some("win.stop-all"));
    menu.append(Some("À propos de conky-studio"), Some("win.about"));
    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&menu)
        .tooltip_text("Menu principal")
        .build();

    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&adw::WindowTitle::new(
        "conky-studio",
        &format!("Affichage : {backend}"),
    )));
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
        .title("conky-studio")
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

    window.present();
}

fn add_actions(ui: &Rc<Ui>) {
    let about = gio::ActionEntry::builder("about")
        .activate(|window: &adw::ApplicationWindow, _, _| {
            adw::AboutDialog::builder()
                .application_name("conky-studio")
                .version(env!("CARGO_PKG_VERSION"))
                .comments("Gestionnaire de thèmes Conky pour X11, Wayland et GNOME")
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
                    Ok(n) => ui.toast(&format!("{n} conky arrêté(s)")),
                    Err(e) => ui.toast(&format!("Erreur : {e}")),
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
                    Ok(r) if r.is_empty() => ui.toast("Aucun widget actif à relancer"),
                    Ok(r) => {
                        for (path, e) in &r.failed {
                            ui.toast(&format!("{} : {e}", pretty(path)));
                        }
                        ui.toast(&format!(
                            "{} lancé(s), {} déjà en cours",
                            r.started.len(),
                            r.already_running
                        ));
                    }
                    Err(e) => ui.toast(&format!("Erreur : {e}")),
                }
                ui.sync_switches();
            });
        })
        .build();

    ui.window.add_action_entries([about, stop_all, restore]);
}

/// Groupe « Démarrage automatique ».
fn autostart_group(ui: &Rc<Ui>) -> adw::PreferencesGroup {
    let status = autostart::status().ok();
    let enabled = status.as_ref().is_some_and(|s| s.is_enabled());
    let subtitle = match &status {
        Some(s) if s.unit_file.is_some() && enabled => "Service utilisateur systemd".to_owned(),
        Some(s) if s.desktop_file.is_some() => "Fichier XDG autostart".to_owned(),
        _ => format!("Méthode : {}", autostart::recommended_method()),
    };

    let row = adw::SwitchRow::builder()
        .title("Lancer les widgets à l'ouverture de session")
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
                    let cli = autostart::find_cli().ok_or(
                        "programme conky-studio introuvable : installe-le avec \
                         `cargo install --path crates/cli --root ~/.local`",
                    )?;
                    let method = autostart::recommended_method();
                    autostart::enable(method, &cli).map_err(|e| e.to_string())?;
                    Ok(format!("Méthode : {method}"))
                } else {
                    autostart::disable().map_err(|e| e.to_string())?;
                    Ok(format!("Méthode : {}", autostart::recommended_method()))
                }
            },
            move |res| {
                row.set_sensitive(true);
                match res {
                    Ok(subtitle) => row.set_subtitle(&subtitle),
                    Err(e) => {
                        if let Some(ui) = weak.upgrade() {
                            ui.toast(&format!("Erreur : {e}"));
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
        .title("Démarrage automatique")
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

        let group = adw::PreferencesGroup::builder().title("Thèmes").build();
        if let Backend::XWayland { gnome: true } = self.backend {
            group.set_description(Some(
                "Sous GNOME, un widget « sur le bureau » est caché par les fenêtres : \
                 choisis « au premier plan » pour le garder visible.",
            ));
        }

        let settings = match Settings::load() {
            Ok(s) => s,
            Err(e) => {
                self.toast(&format!("Réglages illisibles : {e}"));
                Settings::default()
            }
        };
        let themes = theme::discover();
        if themes.is_empty() {
            let dirs: Vec<String> = theme::search_paths().iter().map(|p| pretty(p)).collect();
            group.add(
                &adw::ActionRow::builder()
                    .title("Aucun thème trouvé")
                    .subtitle(format!("Dossiers parcourus : {}", dirs.join(", ")))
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
            subtitle.push_str(" · syntaxe 1.9");
        }
        let row = adw::ExpanderRow::builder()
            .title(theme.name.as_str())
            .subtitle(subtitle.as_str())
            .use_markup(false)
            .build();

        // Interrupteur lancé / arrêté.
        let switch = gtk::Switch::builder()
            .valign(gtk::Align::Center)
            .active(running)
            .state(running)
            .tooltip_text("Lancer ou arrêter ce widget")
            .build();
        let weak = Rc::downgrade(self);
        let t = theme.clone();
        let handler = switch.connect_state_set(move |sw, want| {
            on_switch(&weak, &t, sw, want);
            glib::Propagation::Stop
        });
        row.add_suffix(&switch);

        // Couche d'affichage.
        let layer_names: Vec<&str> = LAYERS.iter().map(|(_, n)| *n).collect();
        let layer_row = adw::ComboRow::builder()
            .title("Affichage")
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
        let mut screens = vec!["Automatique".to_owned()];
        screens.extend((1..=count).map(|n| format!("Écran {n}")));
        let screen_names: Vec<&str> = screens.iter().map(String::as_str).collect();
        let screen_row = adw::ComboRow::builder()
            .title("Écran")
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

        if legacy {
            row.add_row(
                &adw::ActionRow::builder()
                    .title("Réglages sans effet")
                    .subtitle("Une config à l'ancienne syntaxe 1.9 est lancée telle quelle.")
                    .use_markup(false)
                    .build(),
            );
        }

        row.add_row(&self.files_row(&theme));

        self.rows.borrow_mut().push(Row {
            theme,
            expander: row.clone(),
            switch,
            handler,
        });
        row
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
            .map_or("par défaut".to_owned(), |a| a.label().to_lowercase());
        let mut names = vec![format!("Comme le thème ({theme_alignment})")];
        names.extend(Alignment::ALL.iter().map(|a| a.label().to_owned()));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let selected = w
            .alignment
            .and_then(|a| Alignment::ALL.iter().position(|x| *x == a))
            .map_or(0, |i| i as u32 + 1);
        let align_row = adw::ComboRow::builder()
            .title("Position")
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
            spin.set_subtitle(&format!("Thème : {} px", theme_value.unwrap_or(0)));
            spin.set_value(f64::from(current.or(theme_value).unwrap_or(0)));
            spin.set_sensitive(!ignored);
            spin
        };
        let gap_x = gap_row("Décalage horizontal", w.gap_x, cfg.gap_x);
        let gap_y = gap_row("Décalage vertical", w.gap_y, cfg.gap_y);
        for (spin, horizontal) in [(&gap_x, true), (&gap_y, false)] {
            let (weak, t) = (Rc::downgrade(self), theme.clone());
            let pending = Rc::new(RefCell::new(None));
            spin.connect_value_notify(move |spin| {
                let value = spin.value().round() as i32;
                let (weak, t) = (weak.clone(), t.clone());
                debounce(&pending, move || {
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
            .title("Opacité du fond")
            .subtitle(format!("En %, thème : {} %", cfg.opacity()))
            .build();
        opacity_row.add_suffix(&scale);
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        let pending = Rc::new(RefCell::new(None));
        scale.connect_value_changed(move |scale| {
            let value = scale.value().round().clamp(0.0, 100.0) as u8;
            let (weak, t) = (weak.clone(), t.clone());
            debounce(&pending, move || apply(&weak, &t, move |w| w.opacity = Some(value)));
        });
        row.add_row(&opacity_row);

        // Retour aux valeurs du thème.
        let reset = gtk::Button::builder()
            .label("Réinitialiser")
            .valign(gtk::Align::Center)
            .sensitive(!ignored)
            .build();
        let reset_row = adw::ActionRow::builder()
            .title("Position et transparence du thème")
            .subtitle("Oublie les réglages ci-dessus")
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
                        ui.toast(&format!("Erreur : {e}"));
                    }
                    // Recrée la liste pour afficher les valeurs du thème.
                    ui.reload_themes();
                    ui.expand(&t);
                },
            );
        });
        row.add_row(&reset_row);
    }

    /// Déplie la ligne d'un thème.
    fn expand(&self, theme: &Theme) {
        if let Some(r) = self.rows.borrow().iter().find(|r| r.theme.path == theme.path) {
            r.expander.set_expanded(true);
        }
    }

    /// Ligne « Fichiers » : modifier la config, ouvrir le dossier, journal.
    fn files_row(self: &Rc<Self>, theme: &Theme) -> adw::ActionRow {
        let row = adw::ActionRow::builder().title("Fichiers").build();

        let button = |icon: &str, tooltip: &str| {
            gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(tooltip)
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build()
        };

        let edit = button("document-edit-symbolic", "Modifier la config");
        let folder = button("folder-open-symbolic", "Ouvrir le dossier du thème");
        let log = button("utilities-terminal-symbolic", "Voir le journal de conky");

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
                    ui.toast(&format!("Impossible d'ouvrir le dossier : {e}"));
                }
            });
        });

        let (weak, log_path) = (Rc::downgrade(self), process::log_path(theme));
        log.connect_clicked(move |_| {
            let Some(ui) = weak.upgrade() else { return };
            if log_path.is_file() {
                ui.open_file(&log_path);
            } else {
                ui.toast("Pas encore de journal : lance le widget d'abord");
            }
        });

        row.add_suffix(&edit);
        row.add_suffix(&folder);
        row.add_suffix(&log);
        row
    }

    fn open_file(self: &Rc<Self>, path: &Path) {
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
        let weak = Rc::downgrade(self);
        launcher.launch(Some(&self.window), gio::Cancellable::NONE, move |res| {
            if let (Err(e), Some(ui)) = (res, weak.upgrade()) {
                ui.toast(&format!("Impossible d'ouvrir le fichier : {e}"));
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
                Err(e) => ui.toast(&format!("Erreur : {e}")),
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
                    ui.toast("Widget relancé avec les nouveaux réglages");
                }
                // Appliqué à chaud ou simplement enregistré : rien à signaler.
                Ok((_, Applied::Reloaded | Applied::Saved)) => {}
                Err(e) => ui.toast(&format!("Erreur : {e}")),
            }
            ui.sync_switches();
        },
    );
}
