//! Where a widget goes: moving it to another screen, and writing its
//! position and background opacity in the theme itself.

use crate::backend::{Alignment, Backend, ConkyEnv, LaunchOptions};
use crate::config::{config_value, set_config};
use crate::geometry::Rect;
use crate::{Error, Result, tr};

/// Screen the gaps are counted from: the chosen one, otherwise the first
/// (measured with conky 1.24, whatever the alignment).
pub fn reference_screen(monitors: &[Rect], screen: Option<u32>) -> Option<(u32, Rect)> {
    let index = screen.filter(|i| (*i as usize) < monitors.len()).unwrap_or(0);
    monitors.get(index as usize).map(|m| (index, *m))
}

/// Screen and gaps of a widget moved by `delta` pixels from `start`, where it
/// was shown with `gaps`. The screen is `Some` only if it changes: the center
/// of the widget is then on another one than the one the gaps are counted from.
pub fn moved(
    monitors: &[Rect],
    screen: Option<u32>,
    alignment: Alignment,
    gaps: (i32, i32),
    start: &Rect,
    delta: (i32, i32),
) -> (Option<u32>, (i32, i32)) {
    let same = (None, alignment.drag_gaps(gaps, delta));
    let Some((from, from_area)) = reference_screen(monitors, screen) else {
        return same;
    };
    let (x, y) = start.center();
    let center = (x + delta.0, y + delta.1);
    if from_area.contains(center.0, center.1) {
        return same;
    }
    let Some(to) = monitors.iter().position(|m| m.contains(center.0, center.1)) else {
        return same;
    };
    if to == from as usize {
        return same;
    }
    // The same gaps on the other screen would move the widget by the distance
    // between the two reference points: only the rest goes into the gaps.
    let size = (start.w as i32, start.h as i32);
    let point = |r: &Rect| alignment.origin((r.x, r.y, r.w as i32, r.h as i32), size, (0, 0));
    let (a, b) = (point(&from_area), point(&monitors[to]));
    let rest = (delta.0 + a.0 - b.0, delta.1 + a.1 - b.1);
    (Some(to as u32), alignment.drag_gaps(gaps, rest))
}

/// Writes the position and background opacity of `opts` in the text of a
/// theme. The rest of the text (comments, formatting) is kept.
pub(crate) fn write_in_theme(src: &str, backend: Backend, opts: &LaunchOptions, env: &ConkyEnv) -> Result<String> {
    let mut out = src.to_owned();
    for (key, value) in backend.placement_overrides(opts, env) {
        // Set again further down, the value written in the table would be lost.
        if src.contains(&format!("conky.config.{key}")) {
            return Err(Error::InvalidConfig(tr!("the theme sets “{}” in its code", key)));
        }
        out = set_config(&out, key, Some(&value))?;
        // The other spelling accepted by conky would compete with this one.
        if key == "own_window_colour" && config_value(&out, "own_window_color").is_some() {
            out = set_config(&out, "own_window_color", None)?;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme_config::parse_lua;

    const SCREENS: [Rect; 2] = [
        Rect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        },
        Rect {
            x: 1920,
            y: 0,
            w: 1280,
            h: 1024,
        },
    ];

    /// Positions measured with conky 1.24 on these two screens, gaps (30, 40).
    #[test]
    fn same_place_on_the_other_screen_keeps_the_gaps() {
        for (alignment, first, second) in [
            (Alignment::TopLeft, (25, 35), (1945, 35)),
            (Alignment::BottomRight, (1684, 935), (2964, 879)),
            (Alignment::MiddleMiddle, (825, 445), (2425, 417)),
        ] {
            let at = |(x, y)| Rect { x, y, w: 211, h: 110 };
            let delta = (second.0 - first.0, second.1 - first.1);
            let gaps = (30, 40);
            let there = moved(&SCREENS, None, alignment, gaps, &at(first), delta);
            assert_eq!(there, (Some(1), gaps), "{alignment:?}");
            let back = moved(&SCREENS, Some(1), alignment, gaps, &at(second), (-delta.0, -delta.1));
            assert_eq!(back, (Some(0), gaps), "{alignment:?}");
        }
    }

    #[test]
    fn screen_changes_only_when_the_center_leaves_it() {
        let start = Rect {
            x: 1700,
            y: 100,
            w: 200,
            h: 100,
        };
        let drag = |dx| moved(&SCREENS, None, Alignment::TopLeft, (1700, 100), &start, (dx, 0));
        assert_eq!(drag(100), (None, (1800, 100)));
        assert_eq!(drag(150), (Some(1), (-70, 100)));
        // Outside every screen, or a screen that is no longer there.
        assert_eq!(drag(5000), (None, (6700, 100)));
        assert_eq!(reference_screen(&SCREENS, Some(7)).map(|(i, _)| i), Some(0));
        assert_eq!(
            moved(&[], None, Alignment::TopLeft, (1, 2), &start, (3, 4)),
            (None, (4, 6))
        );
    }

    fn options() -> LaunchOptions {
        LaunchOptions {
            screen: Some(1),
            alignment: Some(Alignment::BottomRight),
            gap_x: Some(-12),
            opacity: Some(50),
            ..Default::default()
        }
    }

    #[test]
    fn theme_takes_the_placement_and_keeps_the_rest() {
        let src = "-- mine\nconky.config = {\n    gap_x = 5, -- edge\n    gap_y = 7,\n    own_window_color = '1e1e2e',\n}\nconky.text = [[x]]\n";
        let env = ConkyEnv {
            alpha_colour: true,
            window_rgb: Some([0x1e, 0x1e, 0x2e]),
            ..Default::default()
        };
        let out = write_in_theme(src, Backend::X11, &options(), &env).unwrap();
        let cfg = parse_lua(&out);
        assert_eq!(cfg.alignment, Some(Alignment::BottomRight));
        assert_eq!((cfg.gap_x, cfg.gap_y), (Some(-12), Some(7)));
        assert_eq!(cfg.opacity(), 50);
        assert!(out.starts_with("-- mine\n") && out.contains("-- edge") && out.ends_with("conky.text = [[x]]\n"));
        // The screen depends on the computer; the window settings on the desktop.
        for absent in ["xinerama_head", "out_to_x", "own_window_hints", "own_window_color "] {
            assert!(!out.contains(absent), "{absent}: {out}");
        }
    }

    #[test]
    fn values_set_by_code_are_refused() {
        let src = "conky.config = { gap_x = 5 }\nconky.config.gap_x = 9\n";
        assert!(write_in_theme(src, Backend::X11, &options(), &ConkyEnv::default()).is_err());
        let computed = "local t = {}\nconky.config = t\n";
        assert!(write_in_theme(computed, Backend::X11, &options(), &ConkyEnv::default()).is_err());
    }
}
