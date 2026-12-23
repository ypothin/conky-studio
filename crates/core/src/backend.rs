//! Detects the graphical environment and chooses how to start conky.

use crate::tr;

use std::env;
use std::fmt;

use serde::{Deserialize, Serialize};

/// How conky should be displayed in the current session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// Classic X11 session (Xfce, Cinnamon, MATE, i3…): everything works.
    X11,
    /// Wayland compositor with `zwlr_layer_shell_v1` (KDE, Hyprland, Sway, niri, COSMIC…).
    LayerShell,
    /// Wayland without layer-shell: go through XWayland.
    /// `gnome` means the GNOME Shell extension could improve rendering.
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

/// Display layer of a widget relative to the windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    /// Below the windows, on the desktop (classic behaviour).
    /// On GNOME, the widget is therefore hidden as soon as a window covers it.
    #[default]
    Desktop,
    /// Always visible above the windows.
    Above,
}

/// Position of a widget on screen (conky's `alignment` setting).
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
    /// Direction in which `gap_x` / `gap_y` move the widget on screen
    /// (+1: to the right / down). Measured with conky: from a right or bottom
    /// edge, or from the center, increasing the gap moves towards the top-left corner.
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

    /// Gaps after moving the widget by `delta` pixels on screen.
    pub fn drag_gaps(self, gaps: (i32, i32), delta: (i32, i32)) -> (i32, i32) {
        let (sx, sy) = self.gap_direction();
        (gaps.0 + sx * delta.0, gaps.1 + sy * delta.1)
    }

    /// Corner of a widget of this size aligned in `area` (x, y, width, height).
    pub fn origin(self, area: (i32, i32, i32, i32), size: (i32, i32), gaps: (i32, i32)) -> (i32, i32) {
        let name = self.conky_name();
        let axis = |start: i32, extent: i32, size: i32, gap: i32, first: bool, last: bool| {
            if first {
                start + gap
            } else if last {
                start + extent - size - gap
            } else {
                start + (extent - size) / 2 - gap
            }
        };
        let (left, right) = (name.ends_with("left"), name.ends_with("right"));
        let (top, bottom) = (name.starts_with("top"), name.starts_with("bottom"));
        (
            axis(area.0, area.2, size.0, gaps.0, left, right),
            axis(area.1, area.3, size.1, gaps.1, top, bottom),
        )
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

    /// Name used by conky.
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

    /// Translated label.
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

    /// Parses a conky value, including the short forms (`tr`, `bl`…).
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

/// Launch options chosen by the user. `None`: the theme's value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LaunchOptions {
    pub layer: Layer,
    /// Screen (Xinerama index, from 0). `None`: conky's choice.
    pub screen: Option<u32>,
    pub alignment: Option<Alignment>,
    /// Horizontal / vertical gaps from the edge, in pixels.
    pub gap_x: Option<i32>,
    pub gap_y: Option<i32>,
    /// Background opacity, from 0 (transparent) to 100 % (opaque).
    pub opacity: Option<u8>,
}

/// What conky-studio knows about conky and the theme, to adapt the settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConkyEnv {
    /// Recent conky: background opacity goes through the alpha of `own_window_colour`
    /// (`own_window_argb_*` and `own_window_transparent` are deprecated).
    pub alpha_colour: bool,
    /// Background colour of the theme (black by default).
    pub window_rgb: Option<[u8; 3]>,
    /// The theme asks for a fully transparent background.
    pub theme_transparent: bool,
    /// The theme still sets the opacity with `own_window_argb_value` (deprecated).
    pub theme_argb_value: bool,
}

/// X11 hints of a widget window for a given layer.
fn window_hints(layer: Layer) -> String {
    let stacking = match layer {
        Layer::Desktop => "below",
        Layer::Above => "above",
    };
    format!("'undecorated,{stacking},sticky,skip_taskbar,skip_pager'")
}

impl Backend {
    /// Is the layer choice applied with this backend?
    /// (With layer-shell, the layer depends on conky's Wayland support:
    /// not handled yet.)
    pub fn supports_layer(self) -> bool {
        !matches!(self, Backend::LayerShell)
    }

    /// `conky.config` settings forced by conky-studio for this backend and these
    /// options. The values are Lua expressions.
    pub fn lua_overrides(self, opts: &LaunchOptions, env: &ConkyEnv) -> Vec<(&'static str, String)> {
        let mut o: Vec<(&'static str, String)> = Vec::new();
        let own_window = |o: &mut Vec<(&'static str, String)>| {
            o.push(("own_window", "true".into()));
            // 'desktop' and 'override' misbehave under Mutter/XWayland.
            // In the foreground, 'utility': conky then makes the window
            // click-through (empty input region), which it no longer does
            // for 'normal' + undecorated (checked with conky 1.24).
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
                // On X11, the theme's "desktop" layer already works:
                // only change it if the user wants the foreground.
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
        o.extend(self.placement_overrides(opts, env));
        o
    }

    /// The part of [`Backend::lua_overrides`] about the position and the
    /// background opacity, which a theme can also hold itself.
    pub(crate) fn placement_overrides(self, opts: &LaunchOptions, env: &ConkyEnv) -> Vec<(&'static str, String)> {
        let mut o = Vec::new();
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
            // Opacity only applies to the background: the text stays opaque.
            if env.alpha_colour {
                let [r, g, b] = env.window_rgb.unwrap_or([0, 0, 0]);
                o.push(("own_window_colour", format!("'#{alpha:02x}{r:02x}{g:02x}{b:02x}'")));
                // Deprecated settings still present in the theme: set to the
                // same opacity, whichever one conky applies.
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
        // Centered: measured with conky, a positive gap goes left/up.
        assert_eq!(Alignment::MiddleMiddle.drag_gaps((0, 0), (100, 50)), (-100, -50));
    }

    #[test]
    fn origin_of_an_aligned_widget() {
        let at = |a: Alignment| a.origin((100, 0, 1000, 800), (200, 100), (10, 20));
        assert_eq!(at(Alignment::TopLeft), (110, 20));
        assert_eq!(at(Alignment::BottomRight), (890, 680));
        assert_eq!(at(Alignment::MiddleMiddle), (490, 330));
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

/// Detection result, with the raw information for diagnostics.
#[derive(Debug, Clone)]
pub struct Detection {
    pub session_type: Option<String>,
    pub desktop: Option<String>,
    pub wayland_display: bool,
    pub x_display: bool,
    /// `None` if the compositor could not be queried.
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

/// Without the `wayland` feature, guess from the desktop name.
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

    /// Lists the global interfaces announced by the compositor.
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
