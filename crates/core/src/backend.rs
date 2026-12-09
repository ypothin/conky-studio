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

/// Position d'un widget à l'écran (réglage `alignment` de conky).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    TopLeft,
    TopMiddle,
    TopRight,
    MiddleLeft,
    MiddleMiddle,
    MiddleRight,
    BottomLeft,
    BottomMiddle,
    BottomRight,
}

impl Alignment {
    pub const ALL: [Alignment; 9] = [
        Alignment::TopLeft,
        Alignment::TopMiddle,
        Alignment::TopRight,
        Alignment::MiddleLeft,
        Alignment::MiddleMiddle,
        Alignment::MiddleRight,
        Alignment::BottomLeft,
        Alignment::BottomMiddle,
        Alignment::BottomRight,
    ];

    /// Nom utilisé par conky.
    pub fn conky_name(self) -> &'static str {
        match self {
            Alignment::TopLeft => "top_left",
            Alignment::TopMiddle => "top_middle",
            Alignment::TopRight => "top_right",
            Alignment::MiddleLeft => "middle_left",
            Alignment::MiddleMiddle => "middle_middle",
            Alignment::MiddleRight => "middle_right",
            Alignment::BottomLeft => "bottom_left",
            Alignment::BottomMiddle => "bottom_middle",
            Alignment::BottomRight => "bottom_right",
        }
    }

    /// Libellé en français.
    pub fn label(self) -> &'static str {
        match self {
            Alignment::TopLeft => "En haut à gauche",
            Alignment::TopMiddle => "En haut au centre",
            Alignment::TopRight => "En haut à droite",
            Alignment::MiddleLeft => "Au milieu à gauche",
            Alignment::MiddleMiddle => "Au centre",
            Alignment::MiddleRight => "Au milieu à droite",
            Alignment::BottomLeft => "En bas à gauche",
            Alignment::BottomMiddle => "En bas au centre",
            Alignment::BottomRight => "En bas à droite",
        }
    }

    /// Lit une valeur conky, y compris les formes courtes (`tr`, `bl`…).
    pub fn from_conky(s: &str) -> Option<Self> {
        Some(match s.trim() {
            "top_left" | "tl" => Alignment::TopLeft,
            "top_middle" | "tm" => Alignment::TopMiddle,
            "top_right" | "tr" => Alignment::TopRight,
            "middle_left" | "ml" => Alignment::MiddleLeft,
            "middle_middle" | "mm" => Alignment::MiddleMiddle,
            "middle_right" | "mr" => Alignment::MiddleRight,
            "bottom_left" | "bl" => Alignment::BottomLeft,
            "bottom_middle" | "bm" => Alignment::BottomMiddle,
            "bottom_right" | "br" => Alignment::BottomRight,
            _ => return None,
        })
    }
}

/// Options de lancement choisies par l'utilisateur. `None` : valeur du thème.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LaunchOptions {
    pub layer: Layer,
    /// Écran (index Xinerama, à partir de 0). `None` : choix de conky.
    pub screen: Option<u32>,
    pub alignment: Option<Alignment>,
    /// Décalages horizontal / vertical depuis le bord, en pixels.
    pub gap_x: Option<i32>,
    pub gap_y: Option<i32>,
    /// Opacité du fond, de 0 (transparent) à 100 % (opaque).
    pub opacity: Option<u8>,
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
        if let Some(alignment) = opts.alignment {
            o.push(("alignment", format!("'{}'", alignment.conky_name())));
        }
        if let Some(x) = opts.gap_x {
            o.push(("gap_x", x.to_string()));
        }
        if let Some(y) = opts.gap_y {
            o.push(("gap_y", y.to_string()));
        }
        if let Some(opacity) = opts.opacity {
            let opacity = u32::from(opacity.min(100));
            // Le fond ARGB n'affecte que l'arrière-plan : le texte reste opaque.
            o.push(("own_window_argb_visual", "true".into()));
            o.push(("own_window_transparent", (opacity == 0).to_string()));
            o.push(("own_window_argb_value", ((opacity * 255 + 50) / 100).to_string()));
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
            ..Default::default()
        });
        assert!(get(&above, "own_window_hints").unwrap().contains("above"));
    }

    #[test]
    fn x11_keeps_theme_window_unless_above() {
        let o = Backend::X11.lua_overrides(&LaunchOptions::default());
        assert_eq!(get(&o, "own_window_type"), None);
        let o = Backend::X11.lua_overrides(&LaunchOptions {
            layer: Layer::Above,
            ..Default::default()
        });
        assert_eq!(get(&o, "own_window_type").as_deref(), Some("'normal'"));
    }

    #[test]
    fn placement_and_opacity_overrides() {
        let o = Backend::XWayland { gnome: true }.lua_overrides(&LaunchOptions {
            alignment: Some(Alignment::BottomRight),
            gap_x: Some(-5),
            opacity: Some(50),
            ..Default::default()
        });
        assert_eq!(get(&o, "alignment").as_deref(), Some("'bottom_right'"));
        assert_eq!(get(&o, "gap_x").as_deref(), Some("-5"));
        assert_eq!(get(&o, "gap_y"), None);
        assert_eq!(get(&o, "own_window_argb_value").as_deref(), Some("128"));
        assert_eq!(get(&o, "own_window_transparent").as_deref(), Some("false"));

        let o = Backend::X11.lua_overrides(&LaunchOptions {
            opacity: Some(0),
            ..Default::default()
        });
        assert_eq!(get(&o, "own_window_transparent").as_deref(), Some("true"));
    }

    #[test]
    fn alignment_names_roundtrip() {
        for a in Alignment::ALL {
            assert_eq!(Alignment::from_conky(a.conky_name()), Some(a));
        }
        assert_eq!(Alignment::from_conky("br"), Some(Alignment::BottomRight));
        assert_eq!(Alignment::from_conky("none"), None);
    }

    #[test]
    fn screen_sets_xinerama_head() {
        let o = Backend::LayerShell.lua_overrides(&LaunchOptions {
            screen: Some(2),
            ..Default::default()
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
