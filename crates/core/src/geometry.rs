//! Screens and actual widget positions, read from the X server (X11 or
//! XWayland), for the placement preview. Without an X server, everything is empty.

use crate::process;
use crate::theme::Theme;

/// Rectangle in X pixels, absolute coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w as i32 && y < self.y + self.h as i32
    }

    pub fn intersection(&self, other: &Rect) -> Option<Rect> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = (self.x + self.w as i32).min(other.x + other.w as i32);
        let y1 = (self.y + self.h as i32).min(other.y + other.h as i32);
        (x1 > x0 && y1 > y0).then(|| Rect {
            x: x0,
            y: y0,
            w: (x1 - x0) as u32,
            h: (y1 - y0) as u32,
        })
    }

    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w as i32 / 2, self.y + self.h as i32 / 2)
    }
}

/// Identifier of the window created by conky, from its log
/// ("drawing to created window 0x600002"): the last one, after a reload.
pub fn window_id_from_log(log: &str) -> Option<u32> {
    log.lines()
        .rev()
        .find_map(|line| line.split("created window 0x").nth(1))
        .and_then(|rest| {
            let hex: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
            u32::from_str_radix(&hex, 16).ok()
        })
}

/// RGBA image (non-premultiplied alpha), rows from top to bottom.
#[derive(Debug, Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[cfg(feature = "x11")]
mod imp {
    use super::{Image, Rect};
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::xinerama::ConnectionExt as _;
    use x11rb::protocol::xproto::ConnectionExt as _;

    /// Screens in Xinerama order, the order of `xinerama_head` in conky.
    pub fn monitors() -> Vec<Rect> {
        let Ok((conn, screen)) = x11rb::connect(None) else {
            return Vec::new();
        };
        let heads = conn
            .xinerama_query_screens()
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.screen_info)
            .unwrap_or_default();
        if !heads.is_empty() {
            return heads
                .iter()
                .map(|h| Rect {
                    x: h.x_org.into(),
                    y: h.y_org.into(),
                    w: h.width.into(),
                    h: h.height.into(),
                })
                .collect();
        }
        let root = &conn.setup().roots[screen];
        vec![Rect {
            x: 0,
            y: 0,
            w: root.width_in_pixels.into(),
            h: root.height_in_pixels.into(),
        }]
    }

    /// Content of a window (32 bits per pixel, the case for XWayland and
    /// current X servers). Depth 32: premultiplied ARGB; 24: opaque.
    pub fn capture(window: u32) -> Option<Image> {
        use x11rb::protocol::xproto::{ImageFormat, ImageOrder};
        let (conn, _) = x11rb::connect(None).ok()?;
        let geo = conn.get_geometry(window).ok()?.reply().ok()?;
        let (w, h) = (geo.width, geo.height);
        if w == 0 || h == 0 {
            return None;
        }
        let reply = conn
            .get_image(ImageFormat::Z_PIXMAP, window, 0, 0, w, h, !0)
            .ok()?
            .reply()
            .ok()?;
        let pixels = usize::from(w) * usize::from(h);
        if reply.data.len() < pixels * 4 {
            return None; // unexpected format (fewer than 32 bits per pixel)
        }
        let little = conn.setup().image_byte_order == ImageOrder::LSB_FIRST;
        let mut rgba = Vec::with_capacity(pixels * 4);
        for px in reply.data.as_chunks::<4>().0.iter().take(pixels) {
            let v = if little {
                u32::from_le_bytes([px[0], px[1], px[2], px[3]])
            } else {
                u32::from_be_bytes([px[0], px[1], px[2], px[3]])
            };
            let (r, g, b) = ((v >> 16) as u8, (v >> 8) as u8, v as u8);
            let a = if geo.depth == 32 { (v >> 24) as u8 } else { 255 };
            let un = |c: u8| {
                if a == 0 || a == 255 {
                    c
                } else {
                    ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
                }
            };
            rgba.extend_from_slice(&[un(r), un(g), un(b), a]);
        }
        Some(Image {
            width: w.into(),
            height: h.into(),
            rgba,
        })
    }

    /// Usable areas of the current desktop (screen minus bars and panels),
    /// published by the window manager: one per screen with GNOME
    /// (`_GTK_WORKAREAS_D<n>`), otherwise a single one (`_NET_WORKAREA`).
    pub fn work_areas() -> Vec<Rect> {
        use x11rb::protocol::xproto::AtomEnum;
        let Ok((conn, screen)) = x11rb::connect(None) else {
            return Vec::new();
        };
        let root = conn.setup().roots[screen].root;
        let cardinals = |name: &str| -> Option<Vec<u32>> {
            let atom = conn.intern_atom(true, name.as_bytes()).ok()?.reply().ok()?.atom;
            if atom == 0 {
                return None;
            }
            let reply = conn
                .get_property(false, root, atom, AtomEnum::CARDINAL, 0, 1024)
                .ok()?
                .reply()
                .ok()?;
            Some(reply.value32()?.collect())
        };
        let desktop = cardinals("_NET_CURRENT_DESKTOP")
            .and_then(|v| v.first().copied())
            .unwrap_or(0);
        let rects = |v: &[u32]| -> Vec<Rect> {
            v.as_chunks::<4>()
                .0
                .iter()
                .map(|c| Rect {
                    x: c[0] as i32,
                    y: c[1] as i32,
                    w: c[2],
                    h: c[3],
                })
                .collect()
        };
        if let Some(v) = cardinals(&format!("_GTK_WORKAREAS_D{desktop}"))
            && !v.is_empty()
        {
            return rects(&v);
        }
        cardinals("_NET_WORKAREA")
            .map(|v| rects(&v).into_iter().nth(desktop as usize).into_iter().collect())
            .unwrap_or_default()
    }

    /// Connection that keeps the X server running.
    pub type Session = x11rb::rust_connection::RustConnection;

    pub fn wait_for_window_manager(timeout: Duration) -> Option<Session> {
        use x11rb::protocol::xproto::AtomEnum;
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots[screen].root;
        let atom = conn
            .intern_atom(false, b"_NET_SUPPORTING_WM_CHECK")
            .ok()?
            .reply()
            .ok()?
            .atom;
        let start = Instant::now();
        while start.elapsed() < timeout {
            let check = conn
                .get_property(false, root, atom, AtomEnum::WINDOW, 0, 1)
                .ok()?
                .reply()
                .ok()?;
            if check.value_len > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Some(conn)
    }

    pub fn window_rect(window: u32) -> Option<Rect> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots[screen].root;
        let geo = conn.get_geometry(window).ok()?.reply().ok()?;
        let pos = conn.translate_coordinates(window, root, 0, 0).ok()?.reply().ok()?;
        Some(Rect {
            x: pos.dst_x.into(),
            y: pos.dst_y.into(),
            w: geo.width.into(),
            h: geo.height.into(),
        })
    }
}

#[cfg(not(feature = "x11"))]
mod imp {
    use super::{Image, Rect};
    pub type Session = ();
    pub fn wait_for_window_manager(_: std::time::Duration) -> Option<Session> {
        None
    }
    pub fn capture(_: u32) -> Option<Image> {
        None
    }
    pub fn monitors() -> Vec<Rect> {
        Vec::new()
    }
    pub fn window_rect(_: u32) -> Option<Rect> {
        None
    }
    pub fn work_areas() -> Vec<Rect> {
        Vec::new()
    }
}

/// Screens known to the X server (empty without an X server).
pub fn monitors() -> Vec<Rect> {
    imp::monitors()
}

/// Usable part of a screen: its largest intersection with the usable
/// areas of the desktop (the whole screen if nothing is known).
pub fn usable_area(monitor: &Rect, work_areas: &[Rect]) -> Rect {
    work_areas
        .iter()
        .filter_map(|a| monitor.intersection(a))
        .max_by_key(|r| u64::from(r.w) * u64::from(r.h))
        .unwrap_or(*monitor)
}

/// Usable areas of the current desktop (empty without an X server).
pub fn work_areas() -> Vec<Rect> {
    imp::work_areas()
}

/// Waits until a window manager handles the X windows (EWMH, at most
/// `timeout`; at once in an open session). Keep the result until the
/// widget's window is created.
///
/// GNOME only starts XWayland for the first X program. If that is conky, its
/// window exists before Mutter manages the X windows, and is never shown.
pub fn wait_for_window_manager(timeout: std::time::Duration) -> Option<imp::Session> {
    imp::wait_for_window_manager(timeout)
}

/// Current window of a theme's widget, from its log.
pub fn widget_window(theme: &Theme) -> Option<u32> {
    let log = std::fs::read_to_string(process::log_path(theme)).ok()?;
    window_id_from_log(&log)
}

/// Captures the content of a running theme's widget.
pub fn capture_widget(theme: &Theme) -> Option<Image> {
    if !process::is_running(theme) {
        return None;
    }
    imp::capture(widget_window(theme)?)
}

/// Current position and size of a theme's widget, if it is running.
pub fn widget_rect(theme: &Theme) -> Option<Rect> {
    if !process::is_running(theme) {
        return None;
    }
    let log = std::fs::read_to_string(process::log_path(theme)).ok()?;
    imp::window_rect(window_id_from_log(&log)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usable_area_of_a_monitor() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        let laptop = r(0, 0, 1920, 1080);
        let big = r(1920, 0, 3440, 1440);
        // GNOME: one area per screen, 38 px top bar.
        let areas = [r(0, 38, 1920, 1042), r(1920, 38, 3440, 1402)];
        assert_eq!(usable_area(&laptop, &areas), r(0, 38, 1920, 1042));
        assert_eq!(usable_area(&big, &areas), r(1920, 38, 3440, 1402));
        // Nothing known: the whole screen.
        assert_eq!(usable_area(&laptop, &[]), laptop);
    }

    #[test]
    fn last_window_in_log() {
        let log = "[info ] drawing to created window 0x600002\n\
                   [info ] reloading\n\
                   [info ] [src/output/x11.cc:814] drawing to created window 0xa00003\n\
                   [info ] drawing to double buffer\n";
        assert_eq!(window_id_from_log(log), Some(0xa00003));
        assert_eq!(window_id_from_log("rien"), None);
    }

    #[test]
    fn rect_helpers() {
        let r = Rect {
            x: 10,
            y: 20,
            w: 100,
            h: 50,
        };
        assert!(r.contains(10, 20) && !r.contains(110, 20));
        assert_eq!(r.center(), (60, 45));
    }
}
