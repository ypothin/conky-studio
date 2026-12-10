//! Écrans et position réelle des widgets, lus auprès du serveur X (X11 ou
//! XWayland), pour l'aperçu de placement. Sans serveur X, tout est vide.

use crate::process;
use crate::theme::Theme;

/// Rectangle en pixels X, coordonnées absolues.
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

/// Identifiant de la fenêtre créée par conky, d'après son journal
/// (« drawing to created window 0x600002 ») : la dernière, après un rechargement.
pub fn window_id_from_log(log: &str) -> Option<u32> {
    log.lines()
        .rev()
        .find_map(|line| line.split("created window 0x").nth(1))
        .and_then(|rest| {
            let hex: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
            u32::from_str_radix(&hex, 16).ok()
        })
}

/// Image RGBA (alpha non prémultiplié), lignes de haut en bas.
#[derive(Debug, Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[cfg(feature = "x11")]
mod imp {
    use super::{Image, Rect};
    use x11rb::connection::Connection;
    use x11rb::protocol::xinerama::ConnectionExt as _;
    use x11rb::protocol::xproto::ConnectionExt as _;

    /// Écrans dans l'ordre de Xinerama, celui de `xinerama_head` dans conky.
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

    /// Contenu d'une fenêtre (32 bits par pixel, cas de XWayland et des
    /// serveurs X actuels). Profondeur 32 : ARGB prémultiplié ; 24 : opaque.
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
            return None; // format inattendu (moins de 32 bits par pixel)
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

    /// Zones utilisables du bureau courant (écran moins barres et panneaux),
    /// publiées par le gestionnaire de fenêtres : une par écran avec GNOME
    /// (`_GTK_WORKAREAS_D<n>`), sinon une seule (`_NET_WORKAREA`).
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

/// Écrans connus du serveur X (vide sans serveur X).
pub fn monitors() -> Vec<Rect> {
    imp::monitors()
}

/// Partie utilisable d'un écran : sa plus grande intersection avec les zones
/// utilisables du bureau (l'écran entier si on n'en sait rien).
pub fn usable_area(monitor: &Rect, work_areas: &[Rect]) -> Rect {
    work_areas
        .iter()
        .filter_map(|a| monitor.intersection(a))
        .max_by_key(|r| u64::from(r.w) * u64::from(r.h))
        .unwrap_or(*monitor)
}

/// Zones utilisables du bureau courant (vide sans serveur X).
pub fn work_areas() -> Vec<Rect> {
    imp::work_areas()
}

/// Fenêtre actuelle du widget d'un thème, d'après son journal.
pub fn widget_window(theme: &Theme) -> Option<u32> {
    let log = std::fs::read_to_string(process::log_path(theme)).ok()?;
    window_id_from_log(&log)
}

/// Capture le contenu du widget d'un thème qui tourne.
pub fn capture_widget(theme: &Theme) -> Option<Image> {
    if !process::is_running(theme) {
        return None;
    }
    imp::capture(widget_window(theme)?)
}

/// Position et taille actuelles du widget d'un thème, s'il tourne.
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
        // GNOME : une zone par écran, barre du haut de 38 px.
        let areas = [r(0, 38, 1920, 1042), r(1920, 38, 3440, 1402)];
        assert_eq!(usable_area(&laptop, &areas), r(0, 38, 1920, 1042));
        assert_eq!(usable_area(&big, &areas), r(1920, 38, 3440, 1402));
        // Rien de connu : l'écran entier.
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
