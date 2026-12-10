//! Détection de l'environnement graphique et choix de la façon de lancer conky.

use crate::tr;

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
    /// Sens dans lequel `gap_x` / `gap_y` déplacent le widget à l'écran
    /// (+1 : vers la droite / le bas). Mesuré avec conky : depuis un bord droit,
    /// bas ou depuis le centre, augmenter le décalage rapproche du coin haut-gauche.
    pub fn gap_direction(self) -> (i32, i32) {
        use Alignment::*;
        let x = match self {
            TopLeft | MiddleLeft | BottomLeft => 1,
            _ => -1,
        };
        let y = match self {
            TopLeft | TopMiddle | TopRight => 1,
            _ => -1,
        };
        (x, y)
    }

    /// Décalages après avoir déplacé le widget de `delta` pixels à l'écran.
    pub fn drag_gaps(self, gaps: (i32, i32), delta: (i32, i32)) -> (i32, i32) {
        let (sx, sy) = self.gap_direction();
        (gaps.0 + sx * delta.0, gaps.1 + sy * delta.1)
    }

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
    pub fn label(self) -> String {
        match self {
            Alignment::TopLeft => tr!("Top left"),
            Alignment::TopMiddle => tr!("Top center"),
            Alignment::TopRight => tr!("Top right"),
            Alignment::MiddleLeft => tr!("Middle left"),
            Alignment::MiddleMiddle => tr!("Center"),
            Alignment::MiddleRight => tr!("Middle right"),
            Alignment::BottomLeft => tr!("Bottom left"),
            Alignment::BottomMiddle => tr!("Bottom center"),
            Alignment::BottomRight => tr!("Bottom right"),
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

/// Ce que conky-studio sait de conky et du thème, pour adapter les réglages.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConkyEnv {
    /// Conky récent : l'opacité du fond passe par l'alpha de `own_window_colour`
    /// (`own_window_argb_*` et `own_window_transparent` sont obsolètes).
    pub alpha_colour: bool,
    /// Couleur de fond du thème (noir par défaut).
    pub window_rgb: Option<[u8; 3]>,
    /// Le thème demande un fond totalement transparent.
    pub theme_transparent: bool,
    /// Le thème règle encore l'opacité par `own_window_argb_value` (obsolète).
    pub theme_argb_value: bool,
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
    pub fn lua_overrides(self, opts: &LaunchOptions, env: &ConkyEnv) -> Vec<(&'static str, String)> {
        let mut o: Vec<(&'static str, String)> = Vec::new();
        let own_window = |o: &mut Vec<(&'static str, String)>| {
            o.push(("own_window", "true".into()));
            // 'desktop' et 'override' se comportent mal sous Mutter/XWayland.
            // Au premier plan, 'utility' : conky rend alors la fenêtre
            // transparente aux clics (région d'entrée vide), ce qu'il ne fait
            // plus pour 'normal' + undecorated (vérifié avec conky 1.24).
            let kind = match opts.layer {
                Layer::Desktop => "'normal'",
                Layer::Above => "'utility'",
            };
            o.push(("own_window_type", kind.into()));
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
            let alpha = (opacity * 255 + 50) / 100;
            // L'opacité ne concerne que le fond : le texte reste opaque.
            if env.alpha_colour {
                let [r, g, b] = env.window_rgb.unwrap_or([0, 0, 0]);
                o.push(("own_window_colour", format!("'#{alpha:02x}{r:02x}{g:02x}{b:02x}'")));
                // Réglages obsolètes encore présents dans le thème : alignés sur la
                // même opacité, quel que soit celui que conky applique.
                if env.theme_transparent {
                    o.push(("own_window_transparent", (opacity == 0).to_string()));
                }
                if env.theme_argb_value {
                    o.push(("own_window_argb_value", alpha.to_string()));
                }
            } else {
                o.push(("own_window_argb_visual", "true".into()));
                o.push(("own_window_transparent", (opacity == 0).to_string()));
                o.push(("own_window_argb_value", alpha.to_string()));
            }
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
        let desktop = b.lua_overrides(&LaunchOptions::default(), &ConkyEnv::default());
        assert!(get(&desktop, "own_window_hints").unwrap().contains("below"));
        let above = b.lua_overrides(
            &LaunchOptions {
                layer: Layer::Above,
                ..Default::default()
            },
            &ConkyEnv::default(),
        );
        assert!(get(&above, "own_window_hints").unwrap().contains("above"));
    }

    #[test]
    fn x11_keeps_theme_window_unless_above() {
        let o = Backend::X11.lua_overrides(&LaunchOptions::default(), &ConkyEnv::default());
        assert_eq!(get(&o, "own_window_type"), None);
        let o = Backend::X11.lua_overrides(
            &LaunchOptions {
                layer: Layer::Above,
                ..Default::default()
            },
            &ConkyEnv::default(),
        );
        assert_eq!(
            get(&o, "own_window_type").as_deref(),
            Some("'utility'"),
            "premier plan : transparent aux clics"
        );
    }

    #[test]
    fn placement_and_opacity_overrides() {
        let o = Backend::XWayland { gnome: true }.lua_overrides(
            &LaunchOptions {
                alignment: Some(Alignment::BottomRight),
                gap_x: Some(-5),
                opacity: Some(50),
                ..Default::default()
            },
            &ConkyEnv::default(),
        );
        assert_eq!(get(&o, "alignment").as_deref(), Some("'bottom_right'"));
        assert_eq!(get(&o, "gap_x").as_deref(), Some("-5"));
        assert_eq!(get(&o, "gap_y"), None);
        assert_eq!(get(&o, "own_window_argb_value").as_deref(), Some("128"));
        assert_eq!(get(&o, "own_window_transparent").as_deref(), Some("false"));

        let o = Backend::X11.lua_overrides(
            &LaunchOptions {
                opacity: Some(0),
                ..Default::default()
            },
            &ConkyEnv::default(),
        );
        assert_eq!(get(&o, "own_window_transparent").as_deref(), Some("true"));
    }

    #[test]
    fn modern_conky_uses_colour_alpha() {
        let env = ConkyEnv {
            alpha_colour: true,
            window_rgb: Some([0x1e, 0x1e, 0x2e]),
            theme_transparent: true,
            theme_argb_value: false,
        };
        let o = Backend::X11.lua_overrides(
            &LaunchOptions {
                opacity: Some(50),
                ..Default::default()
            },
            &env,
        );
        assert_eq!(get(&o, "own_window_colour").as_deref(), Some("'#801e1e2e'"));
        assert_eq!(get(&o, "own_window_transparent").as_deref(), Some("false"));
        assert_eq!(get(&o, "own_window_argb_value"), None);
    }

    #[test]
    fn dragging_adjusts_gaps_by_edge() {
        assert_eq!(Alignment::TopLeft.drag_gaps((10, 10), (5, -3)), (15, 7));
        assert_eq!(Alignment::BottomRight.drag_gaps((10, 10), (5, -3)), (5, 13));
        // Centré : mesuré avec conky, un décalage positif va vers la gauche/le haut.
        assert_eq!(Alignment::MiddleMiddle.drag_gaps((0, 0), (100, 50)), (-100, -50));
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
        let o = Backend::LayerShell.lua_overrides(
            &LaunchOptions {
                screen: Some(2),
                ..Default::default()
            },
            &ConkyEnv::default(),
        );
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
