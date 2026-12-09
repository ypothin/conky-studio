//! Détection de l'environnement graphique et choix de la façon de lancer conky.

use std::env;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Façon dont conky doit s'afficher dans la session courante.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// Session X11 classique (Xfce, Cinnamon, MATE, i3…) : tout fonctionne.
    X11,
    /// Compositeur Wayland avec `zwlr_layer_shell_v1` (KDE, Hyprland, Sway, niri, COSMIC…).
    LayerShell,
    /// Wayland sans layer-shell : on passe par XWayland.
    /// `gnome` indique que l'extension GNOME Shell pourra améliorer le rendu.
    XWayland { gnome: bool },
}

impl fmt::Display for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Backend::X11 => f.write_str("X11"),
            Backend::LayerShell => f.write_str("Wayland (layer-shell)"),
            Backend::XWayland { gnome: true } => f.write_str("XWayland (GNOME)"),
            Backend::XWayland { gnome: false } => f.write_str("XWayland"),
        }
    }
}

/// Couche d'affichage d'un widget par rapport aux fenêtres.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    /// Sous les fenêtres, posé sur le bureau (comportement classique).
    /// Sous GNOME, le widget est donc caché dès qu'une fenêtre le recouvre.
    #[default]
    Desktop,
    /// Toujours visible au-dessus des fenêtres.
    Above,
}

/// Options de lancement choisies par l'utilisateur.
#[derive(Debug, Clone, Copy, Default)]
pub struct LaunchOptions {
    pub layer: Layer,
    /// Écran (index Xinerama, à partir de 0). `None` : choix de conky.
    pub screen: Option<u32>,
}

/// Hints X11 d'une fenêtre widget pour une couche donnée.
fn window_hints(layer: Layer) -> String {
    let stacking = match layer {
        Layer::Desktop => "below",
        Layer::Above => "above",
    };
    format!("'undecorated,{stacking},sticky,skip_taskbar,skip_pager'")
}

impl Backend {
    /// Le choix de couche est-il appliqué avec ce backend ?
    /// (Avec layer-shell, la couche dépend de la gestion Wayland de conky :
    /// pas encore pris en charge.)
    pub fn supports_layer(self) -> bool {
        !matches!(self, Backend::LayerShell)
    }

    /// Réglages `conky.config` forcés par conky-studio pour ce backend et ces
    /// options. Les valeurs sont des expressions Lua.
    pub fn lua_overrides(self, opts: &LaunchOptions) -> Vec<(&'static str, String)> {
        let mut o: Vec<(&'static str, String)> = Vec::new();
        let own_window = |o: &mut Vec<(&'static str, String)>| {
            o.push(("own_window", "true".into()));
            // 'desktop' et 'override' se comportent mal sous Mutter/XWayland.
            o.push(("own_window_type", "'normal'".into()));
            o.push(("own_window_hints", window_hints(opts.layer)));
        };
        match self {
            Backend::X11 => {
                o.push(("out_to_x", "true".into()));
                o.push(("out_to_wayland", "false".into()));
                // En X11, la couche « bureau » du thème fonctionne déjà :
                // on n'y touche que si l'utilisateur veut le premier plan.
                if opts.layer == Layer::Above {
                    own_window(&mut o);
                }
            }
            Backend::LayerShell => {
                o.push(("out_to_wayland", "true".into()));
                o.push(("out_to_x", "false".into()));
            }
            Backend::XWayland { .. } => {
                o.push(("out_to_x", "true".into()));
                o.push(("out_to_wayland", "false".into()));
                own_window(&mut o);
            }
        }
        if let Some(screen) = opts.screen {
            o.push(("xinerama_head", screen.to_string()));
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(o: &[(&str, String)], key: &str) -> Option<String> {
        o.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())
    }

    #[test]
    fn xwayland_layer_sets_hints() {
        let b = Backend::XWayland { gnome: true };
        let desktop = b.lua_overrides(&LaunchOptions::default());
        assert!(get(&desktop, "own_window_hints").unwrap().contains("below"));
        let above = b.lua_overrides(&LaunchOptions {
            layer: Layer::Above,
            screen: None,
        });
        assert!(get(&above, "own_window_hints").unwrap().contains("above"));
    }

    #[test]
    fn x11_keeps_theme_window_unless_above() {
        let o = Backend::X11.lua_overrides(&LaunchOptions::default());
        assert_eq!(get(&o, "own_window_type"), None);
        let o = Backend::X11.lua_overrides(&LaunchOptions {
            layer: Layer::Above,
            screen: None,
        });
        assert_eq!(get(&o, "own_window_type").as_deref(), Some("'normal'"));
    }

    #[test]
    fn screen_sets_xinerama_head() {
        let o = Backend::LayerShell.lua_overrides(&LaunchOptions {
            layer: Layer::Desktop,
            screen: Some(2),
        });
        assert_eq!(get(&o, "xinerama_head").as_deref(), Some("2"));
    }
}

/// Résultat de la détection, avec les informations brutes pour le diagnostic.
#[derive(Debug, Clone)]
pub struct Detection {
    pub session_type: Option<String>,
    pub desktop: Option<String>,
    pub wayland_display: bool,
    pub x_display: bool,
    /// `None` si le compositeur n'a pas pu être interrogé.
    pub layer_shell: Option<bool>,
    pub backend: Backend,
}

fn var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|v| !v.is_empty())
}

pub fn detect() -> Detection {
    let session_type = var("XDG_SESSION_TYPE");
    let desktop = var("XDG_CURRENT_DESKTOP");
    let wayland_display = var("WAYLAND_DISPLAY").is_some();
    let x_display = var("DISPLAY").is_some();

    let is_wayland = wayland_display || session_type.as_deref() == Some("wayland");
    let is_gnome = desktop
        .as_deref()
        .is_some_and(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("gnome")));

    let (layer_shell, backend) = if is_wayland {
        let layer_shell = has_layer_shell(desktop.as_deref());
        let backend = if layer_shell == Some(true) {
            Backend::LayerShell
        } else {
            Backend::XWayland { gnome: is_gnome }
        };
        (layer_shell, backend)
    } else {
        (None, Backend::X11)
    };

    Detection {
        session_type,
        desktop,
        wayland_display,
        x_display,
        layer_shell,
        backend,
    }
}

#[cfg(feature = "wayland")]
fn has_layer_shell(_desktop: Option<&str>) -> Option<bool> {
    wayland::globals().map(|g| g.iter().any(|i| i == "zwlr_layer_shell_v1"))
}

/// Sans la feature `wayland`, on devine à partir du nom du bureau.
#[cfg(not(feature = "wayland"))]
fn has_layer_shell(desktop: Option<&str>) -> Option<bool> {
    const KNOWN: &[&str] = &["kde", "hyprland", "sway", "niri", "cosmic", "river", "wayfire"];
    let desktop = desktop?.to_lowercase();
    Some(KNOWN.iter().any(|k| desktop.contains(k)))
}

#[cfg(feature = "wayland")]
mod wayland {
    use wayland_client::protocol::wl_registry;
    use wayland_client::{Connection, Dispatch, QueueHandle};

    struct Globals(Vec<String>);

    impl Dispatch<wl_registry::WlRegistry, ()> for Globals {
        fn event(
            state: &mut Self,
            _: &wl_registry::WlRegistry,
            event: wl_registry::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global { interface, .. } = event {
                state.0.push(interface);
            }
        }
    }

    /// Liste les interfaces globales annoncées par le compositeur.
    pub fn globals() -> Option<Vec<String>> {
        let conn = Connection::connect_to_env().ok()?;
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        let _registry = conn.display().get_registry(&qh, ());
        let mut globals = Globals(Vec::new());
        queue.roundtrip(&mut globals).ok()?;
        Some(globals.0)
    }
}
