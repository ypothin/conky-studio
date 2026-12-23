//! The desktop's wallpaper: which images, how they are placed on each screen,
//! and the blurred copies kept in the cache.
//!
//! Only GNOME is read for now. Another desktop is one more [`Source`]: reading
//! its settings into a [`Wallpaper`] and reporting their changes.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::BufWriter;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gdk_pixbuf::{Colorspace, InterpType, Pixbuf};
use gio::glib;
use gio::prelude::*;

use super::{Shot, ensure_dir, render};
use crate::geometry::{Image, Rect};
use crate::style::Frost;
use crate::tr;
use crate::{Error, Result};

/// To change when the images are drawn differently: the old ones are replaced.
const FORMAT: u32 = 1;

/// How an image is placed on a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Plain colour or gradient, without an image.
    None,
    /// Repeated, from the middle of the whole desktop.
    Tiled,
    Centered,
    /// Whole image, with bars if needed.
    Scaled,
    /// Whole screen, the proportions are lost.
    Stretched,
    /// Whole screen, the image is cropped if needed.
    Zoom,
    /// One image stretched over all the screens.
    Spanned,
}

/// Colour behind the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shading {
    Solid,
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Wallpaper {
    /// Images from bottom to top, with their opacity (two while a slideshow
    /// fades from one to the next).
    pub layers: Vec<(PathBuf, u8)>,
    pub mode: Mode,
    pub shading: Shading,
    pub colours: [[u8; 3]; 2],
}

/// Where the wallpaper is read from.
pub trait Source {
    /// Current wallpaper and, for a slideshow, the time until its next change.
    fn read(&self) -> Option<(Wallpaper, Option<Duration>)>;
    /// Calls `changed` whenever the settings change, as long as `self` lives
    /// (needs a running GLib main loop).
    fn watch(&self, changed: Box<dyn Fn()>);
}

/// Source for the current desktop, if it is known.
pub fn source() -> Option<Box<dyn Source>> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    // "GNOME", "ubuntu:GNOME", "GNOME-Classic:GNOME"…
    if desktop.split(':').any(|d| d.eq_ignore_ascii_case("gnome")) {
        return Gnome::new().map(|g| Box::new(g) as Box<dyn Source>);
    }
    None
}

struct Gnome {
    background: gio::Settings,
    interface: Option<gio::Settings>,
}

impl Gnome {
    fn new() -> Option<Gnome> {
        // GSettings aborts the program for an unknown schema or key: look first.
        let open = |id: &str, keys: &[&str]| {
            let schema = gio::SettingsSchemaSource::default()?.lookup(id, true)?;
            keys.iter().all(|k| schema.has_key(k)).then(|| gio::Settings::new(id))
        };
        Some(Gnome {
            background: open(
                "org.gnome.desktop.background",
                &[
                    "picture-uri",
                    "picture-options",
                    "primary-color",
                    "secondary-color",
                    "color-shading-type",
                ],
            )?,
            interface: open("org.gnome.desktop.interface", &["color-scheme"]),
        })
    }
}

impl Source for Gnome {
    fn read(&self) -> Option<(Wallpaper, Option<Duration>)> {
        let get = |key: &str| self.background.string(key).to_string();
        let dark = self
            .interface
            .as_ref()
            .is_some_and(|i| i.string("color-scheme") == "prefer-dark");
        let has_dark = self
            .background
            .settings_schema()
            .is_some_and(|s| s.has_key("picture-uri-dark"));
        let uri = if dark && has_dark {
            get("picture-uri-dark")
        } else {
            get("picture-uri")
        };
        let mode = match get("picture-options").as_str() {
            "none" => Mode::None,
            "wallpaper" => Mode::Tiled,
            "centered" => Mode::Centered,
            "scaled" => Mode::Scaled,
            "stretched" => Mode::Stretched,
            "spanned" => Mode::Spanned,
            _ => Mode::Zoom,
        };
        let (mut layers, mut next) = (Vec::new(), None);
        if mode != Mode::None && !uri.is_empty() {
            let path = gio::File::for_commandline_arg(&uri).path()?;
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) {
                let text = fs::read_to_string(&path).ok()?;
                let now = glib::DateTime::now_local().ok()?;
                (layers, next) = slideshow(&text, &now)?;
            } else {
                layers = vec![(path, 255)];
            }
        }
        let colour = |key: &str| {
            let [r, g, b, _] = crate::layout::parse_rgba(&get(key));
            [r, g, b].map(|c| (c * 255.0).round() as u8)
        };
        let wallpaper = Wallpaper {
            layers,
            mode,
            shading: match get("color-shading-type").as_str() {
                "vertical" => Shading::Vertical,
                "horizontal" => Shading::Horizontal,
                _ => Shading::Solid,
            },
            colours: [colour("primary-color"), colour("secondary-color")],
        };
        Some((wallpaper, next))
    }

    fn watch(&self, changed: Box<dyn Fn()>) {
        let changed = std::rc::Rc::new(changed);
        let c = changed.clone();
        self.background.connect_changed(None, move |_, _| c());
        if let Some(interface) = &self.interface {
            interface.connect_changed(Some("color-scheme"), move |_, _| changed());
        }
    }
}

type Layers = Vec<(PathBuf, u8)>;

/// Images shown at `now` by a GNOME slideshow (XML), and the time left until
/// they change. Fades move by steps of 10 %: no need to follow them closely.
fn slideshow(xml: &str, now: &glib::DateTime) -> Option<(Layers, Option<Duration>)> {
    fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
        let start = text.split_once(&format!("<{name}"))?.1.split_once('>')?.1;
        Some(start.split_once(&format!("</{name}>"))?.0.trim())
    }
    /// Path of `<file>`: its text, or the first `<size>` in it.
    fn image(text: &str, name: &str) -> Option<PathBuf> {
        let inner = tag(text, name)?;
        Some(PathBuf::from(tag(inner, "size").unwrap_or(inner)))
    }
    enum Step {
        Still(PathBuf),
        Fade(PathBuf, PathBuf),
    }

    // Without the comments.
    let mut clean = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some((before, after)) = rest.split_once("<!--") {
        clean.push_str(before);
        rest = after.split_once("-->").map_or("", |(_, r)| r);
    }
    clean.push_str(rest);

    let mut steps = Vec::new();
    let mut rest = clean.as_str();
    loop {
        let next = match (rest.find("<static"), rest.find("<transition")) {
            (Some(s), Some(t)) => s.min(t),
            (Some(i), None) | (None, Some(i)) => i,
            (None, None) => break,
        };
        rest = &rest[next..];
        let name = if rest.starts_with("<static") {
            "static"
        } else {
            "transition"
        };
        let body = tag(rest, name)?;
        let seconds: f64 = tag(body, "duration")?.parse().ok()?;
        if !(seconds.is_finite() && seconds > 0.0) {
            return None;
        }
        let step = if name == "static" {
            Step::Still(image(body, "file")?)
        } else {
            Step::Fade(image(body, "from")?, image(body, "to")?)
        };
        steps.push((seconds, step));
        rest = rest.split_once(&format!("</{name}>"))?.1;
    }

    let start = tag(&clean, "starttime").and_then(|s| {
        let n = |name| tag(s, name)?.parse::<i32>().ok();
        glib::DateTime::from_local(
            n("year")?,
            n("month")?,
            n("day")?,
            n("hour")?,
            n("minute")?,
            f64::from(n("second")?),
        )
        .ok()
    });
    let total: f64 = steps.iter().map(|s| s.0).sum();
    let elapsed = start.map_or(0.0, |s| now.difference(&s).as_seconds() as f64);
    let mut at = if total > 0.0 { elapsed.rem_euclid(total) } else { 0.0 };
    let single = steps.len() == 1;
    for (seconds, step) in steps {
        if at >= seconds {
            at -= seconds;
            continue;
        }
        let left = |s: f64| Some(Duration::from_secs_f64(s.clamp(1.0, 86_400.0)));
        return Some(match step {
            Step::Still(path) => (vec![(path, 255)], if single { None } else { left(seconds - at) }),
            Step::Fade(from, to) => {
                let tenth = seconds / 10.0;
                let done = (at / tenth).floor();
                let alpha = (done * 25.5).round() as u8;
                (vec![(from, 255), (to, alpha)], left((done + 1.0) * tenth - at))
            }
        });
    }
    None
}

impl Wallpaper {
    /// Images that can be read, with what tells a new version of a file.
    fn stamp(&self) -> Vec<(u64, u64, i64, i64)> {
        self.layers
            .iter()
            .map(|(path, _)| fs::metadata(path).map_or((0, 0, 0, 0), |m| (m.ino(), m.len(), m.mtime(), m.mtime_nsec())))
            .collect()
    }

    /// Identifies the wallpaper as placed on these screens.
    pub fn key(&self, monitors: &[Rect]) -> u64 {
        let mut h = DefaultHasher::new();
        (FORMAT, self, self.stamp()).hash(&mut h);
        for m in monitors {
            (m.x, m.y, m.w, m.h).hash(&mut h);
        }
        h.finish()
    }
}

/// Where an image of `tw` × `th` goes on `monitor`: (x, y, width, height) from
/// its corner. Same rules as GNOME, compared with screenshots of version 51.
fn placement(mode: Mode, (tw, th): (f64, f64), monitor: &Rect, all: &[Rect]) -> (f64, f64, f64, f64) {
    let (mw, mh) = (f64::from(monitor.w), f64::from(monitor.h));
    let fitted = |w: f64, h: f64, cover: bool| {
        let (sx, sy) = (w / tw, h / th);
        let s = if cover { sx.max(sy) } else { sx.min(sy) };
        let (iw, ih) = (tw * s, th * s);
        ((w - iw) / 2.0, (h - ih) / 2.0, iw, ih)
    };
    let x0 = all.iter().map(|m| m.x).min().unwrap_or(monitor.x);
    let y0 = all.iter().map(|m| m.y).min().unwrap_or(monitor.y);
    let x1 = all.iter().map(|m| m.x + m.w as i32).max().unwrap_or(0);
    let y1 = all.iter().map(|m| m.y + m.h as i32).max().unwrap_or(0);
    // The whole desktop, from the corner of this screen.
    let (dx, dy) = (f64::from(x0 - monitor.x), f64::from(y0 - monitor.y));
    let (dw, dh) = (f64::from(x1 - x0), f64::from(y1 - y0));
    match mode {
        Mode::Stretched | Mode::None => (0.0, 0.0, mw, mh),
        Mode::Centered => (((mw - tw) / 2.0).trunc(), ((mh - th) / 2.0).trunc(), tw, th),
        Mode::Tiled => (dx + ((dw - tw) / 2.0).trunc(), dy + ((dh - th) / 2.0).trunc(), tw, th),
        Mode::Scaled => fitted(mw, mh, false),
        Mode::Zoom => fitted(mw, mh, true),
        Mode::Spanned => (dx, dy, dw, dh),
    }
}

/// Draws the wallpapers, the files being read only once and only if needed.
pub struct Painter {
    wallpaper: Wallpaper,
    monitors: Vec<Rect>,
    key: u64,
    images: Option<Vec<(Pixbuf, u8)>>,
}

impl Painter {
    pub fn new(wallpaper: Wallpaper, monitors: Vec<Rect>) -> Painter {
        Painter {
            key: wallpaper.key(&monitors),
            wallpaper,
            monitors,
            images: None,
        }
    }

    /// Identifies what is drawn: wallpaper, files and screens.
    pub fn key(&self) -> u64 {
        self.key
    }

    /// Forgets the decoded files.
    pub fn unload(&mut self) {
        self.images = None;
    }

    fn load(&mut self) -> Result<&[(Pixbuf, u8)]> {
        if self.images.is_none() {
            let mut images = Vec::new();
            for (path, alpha) in &self.wallpaper.layers {
                let image = Pixbuf::from_file(path).map_err(|e| Error::Preview(e.to_string()))?;
                // Photos turned by the camera.
                let image = image.apply_embedded_orientation().unwrap_or(image);
                images.push((image, *alpha));
            }
            self.images = Some(images);
        }
        Ok(self.images.as_deref().unwrap_or_default())
    }

    /// The wallpaper as seen on a screen, reduced by `reduction`.
    pub fn screen(&mut self, monitor: &Rect, reduction: u32) -> Result<Image> {
        let failed = || Error::Preview(tr!("not enough memory for the wallpaper"));
        let k = reduction.max(1);
        let (w, h) = (monitor.w.div_ceil(k).max(1), monitor.h.div_ceil(k).max(1));
        let (mode, shading, colours) = (self.wallpaper.mode, self.wallpaper.shading, self.wallpaper.colours);
        let monitors = self.monitors.clone();
        let canvas = Pixbuf::new(Colorspace::Rgb, true, 8, w as i32, h as i32).ok_or_else(failed)?;
        let hex = |c: [u8; 3]| u32::from_be_bytes([c[0], c[1], c[2], 255]);
        canvas.fill(hex(colours[0]));
        if shading != Shading::Solid {
            let n = if shading == Shading::Vertical { h } else { w };
            for i in 0..n {
                // GNOME stretches two pixels: plain at both ends.
                let t = ((f64::from(i) + 0.5) / f64::from(n) * 2.0 - 0.5).clamp(0.0, 1.0);
                let c = [0, 1, 2].map(|j| {
                    (f64::from(colours[0][j]) + (f64::from(colours[1][j]) - f64::from(colours[0][j])) * t).round() as u8
                });
                let line = if shading == Shading::Vertical {
                    canvas.new_subpixbuf(0, i as i32, w as i32, 1)
                } else {
                    canvas.new_subpixbuf(i as i32, 0, 1, h as i32)
                };
                line.fill(hex(c));
            }
        }
        // Reduced pixels per screen pixel.
        let (rx, ry) = (f64::from(w) / f64::from(monitor.w), f64::from(h) / f64::from(monitor.h));
        for (image, alpha) in self.load()? {
            if *alpha == 0 || mode == Mode::None {
                continue;
            }
            let size = |p: &Pixbuf| (f64::from(p.width()), f64::from(p.height()));
            let tiled = mode == Mode::Tiled;
            // The corner of the middle tile does not depend on the grouping below.
            let (x, y, iw, ih) = placement(mode, size(image), monitor, &monitors);
            let (mut image, mut iw, mut ih) = (image.clone(), iw, ih);
            if tiled {
                // Tiny tiles grouped into a larger one first.
                let (tw, th) = (image.width(), image.height());
                let (nx, ny) = ((256 + tw - 1) / tw, (256 + th - 1) / th);
                if nx * ny > 1 {
                    let group =
                        Pixbuf::new(Colorspace::Rgb, image.has_alpha(), 8, tw * nx, th * ny).ok_or_else(failed)?;
                    for i in 0..nx * ny {
                        image.copy_area(0, 0, tw, th, &group, (i % nx) * tw, (i / nx) * th);
                    }
                    image = group;
                    (iw, ih) = size(&image);
                }
            }
            let (sx, sy) = (iw * rx / f64::from(image.width()), ih * ry / f64::from(image.height()));
            let paint = |x: f64, y: f64| {
                let (px, py) = (x * rx, y * ry);
                let x0 = (px.round() as i32).clamp(0, w as i32);
                let y0 = (py.round() as i32).clamp(0, h as i32);
                let x1 = ((px + iw * rx).round() as i32).clamp(0, w as i32);
                let y1 = ((py + ih * ry).round() as i32).clamp(0, h as i32);
                if x1 > x0 && y1 > y0 {
                    let filter = InterpType::Bilinear;
                    let alpha = i32::from(*alpha);
                    image.composite(&canvas, x0, y0, x1 - x0, y1 - y0, px, py, sx, sy, filter, alpha);
                }
            };
            if tiled {
                let (mw, mh) = (f64::from(monitor.w), f64::from(monitor.h));
                let (x0, y0) = (x - (x / iw).ceil() * iw, y - (y / ih).ceil() * ih);
                let mut ty = y0;
                while ty < mh {
                    let mut tx = x0;
                    while tx < mw {
                        paint(tx, ty);
                        tx += iw;
                    }
                    ty += ih;
                }
            } else {
                paint(x, y);
            }
        }
        let bytes = canvas.read_pixel_bytes();
        let stride = canvas.rowstride() as usize;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            rgba.extend_from_slice(&bytes[y * stride..][..w as usize * 4]);
        }
        Ok(Image {
            width: w,
            height: h,
            rgba,
        })
    }

    /// Blurred images of every screen, from the cache or made now.
    pub fn shots(&mut self, frost: Frost) -> Result<Vec<Shot>> {
        let dir = ensure_dir()?;
        let mut shots = Vec::new();
        for (i, monitor) in self.monitors.clone().into_iter().enumerate() {
            let path = dir.join(format!("{:016x}-{i}-{}-{}.png", self.key, frost.blur, frost.saturation));
            if !path.is_file() {
                let reduction = render::reduction(frost.blur);
                let image = render::frost(&self.screen(&monitor, reduction)?, frost, reduction);
                write_png(&path, &image)?;
            }
            shots.push(Shot { frost, monitor, path });
        }
        Ok(shots)
    }
}

/// Opaque PNG, written atomically (conky and the editor can be reading it).
fn write_png(path: &Path, image: &Image) -> Result<()> {
    let failed = |e: png::EncodingError| Error::Preview(e.to_string());
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut encoder = png::Encoder::new(BufWriter::new(fs::File::create(&tmp)?), image.width, image.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let rgb: Vec<u8> = image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(&rgb).map_err(failed)?;
    writer.finish().map_err(failed)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: fn(i32, i32, u32, u32) -> Rect = |x, y, w, h| Rect { x, y, w, h };

    #[test]
    fn placement_of_each_mode() {
        let (big, small) = (R(0, 0, 1920, 1080), R(1920, 0, 1280, 1024));
        let all = [big, small];
        let p = |mode, size| placement(mode, size, &big, &all);
        assert_eq!(p(Mode::Zoom, (400.0, 400.0)), (0.0, -420.0, 1920.0, 1920.0));
        assert_eq!(p(Mode::Scaled, (400.0, 400.0)), (420.0, 0.0, 1080.0, 1080.0));
        assert_eq!(p(Mode::Stretched, (400.0, 400.0)), (0.0, 0.0, 1920.0, 1080.0));
        assert_eq!(p(Mode::Centered, (400.0, 400.0)), (760.0, 340.0, 400.0, 400.0));
        // One image over both screens: the second one shows its right part.
        assert_eq!(
            placement(Mode::Spanned, (700.0, 300.0), &small, &all),
            (-1920.0, 0.0, 3200.0, 1080.0)
        );
        assert_eq!(
            placement(Mode::Tiled, (700.0, 300.0), &small, &all),
            (1250.0 - 1920.0, 390.0, 700.0, 300.0)
        );
    }

    fn wallpaper(dir: &Path, mode: Mode) -> Wallpaper {
        // Four plain quarters: red, green / blue, white.
        let px = |x: u32, y: u32| match (x < 4, y < 4) {
            (true, true) => [255, 0, 0, 255],
            (false, true) => [0, 255, 0, 255],
            (true, false) => [0, 0, 255, 255],
            (false, false) => [255, 255, 255, 255],
        };
        let path = dir.join("w.png");
        let rgba = (0..64).flat_map(|i| px(i % 8, i / 8)).collect();
        write_png(
            &path,
            &Image {
                width: 8,
                height: 8,
                rgba,
            },
        )
        .unwrap();
        Wallpaper {
            layers: vec![(path, 255)],
            mode,
            shading: Shading::Solid,
            colours: [[10, 20, 30], [0, 0, 0]],
        }
    }

    #[test]
    fn screens_are_composed() {
        let dir = tempfile::tempdir().unwrap();
        let m = R(0, 0, 64, 32);
        let at = |mode, x: u32, y: u32| {
            let image = Painter::new(wallpaper(dir.path(), mode), vec![m])
                .screen(&m, 1)
                .unwrap();
            let i = ((y * image.width + x) * 4) as usize;
            [image.rgba[i], image.rgba[i + 1], image.rgba[i + 2]]
        };
        // Bars of the background colour on the sides.
        assert_eq!(at(Mode::Scaled, 2, 16), [10, 20, 30]);
        assert_eq!(at(Mode::Scaled, 18, 2), [255, 0, 0]);
        assert_eq!(at(Mode::Centered, 2, 2), [10, 20, 30]);
        assert_eq!(at(Mode::Centered, 29, 13), [255, 0, 0]);
        assert_eq!(at(Mode::Stretched, 62, 30), [255, 255, 255]);
        assert_eq!(at(Mode::None, 5, 5), [10, 20, 30]);
        // Tiles from the middle: a corner at (28, 12), every 8 pixels.
        assert_eq!(at(Mode::Tiled, 29, 13), [255, 0, 0]);
        assert_eq!(at(Mode::Tiled, 33, 13), [0, 255, 0]);
        assert_eq!(at(Mode::Tiled, 5, 5), [255, 0, 0]);
    }

    #[test]
    fn slideshow_follows_the_time() {
        let xml = "<background><starttime><year>2026</year><month>10</month><day>20</day>
            <hour>8</hour><minute>00</minute><second>00</second></starttime>
            <!-- <static> ignored -->
            <static><duration>36000.0</duration><file>/day.jxl</file></static>
            <transition type=\"overlay\"><duration>7200.0</duration><from>/day.jxl</from><to>/night.jxl</to></transition>
            <static><duration>43200.0</duration><file><size width=\"8\" height=\"8\">/night.jxl</size></file></static>
            </background>";
        let at = |h, m| slideshow(xml, &glib::DateTime::from_local(2026, 12, 1, h, m, 0.0).unwrap()).unwrap();
        // Winter time: the elapsed time is one hour more than the clock shows.
        let shift = {
            let d = |mo, h| glib::DateTime::from_local(2026, mo, 20, h, 0, 0.0).unwrap();
            (d(10, 8).utc_offset().as_seconds() - d(12, 8).utc_offset().as_seconds()) as i32 / 3600
        };
        let (layers, next) = at(12 - shift, 0);
        assert_eq!(layers, [(PathBuf::from("/day.jxl"), 255)]);
        assert_eq!(next, Some(Duration::from_secs(6 * 3600)));
        let (layers, next) = at(19 - shift, 0);
        assert_eq!(layers[1], (PathBuf::from("/night.jxl"), 128));
        assert_eq!(next, Some(Duration::from_secs(720)));
        assert_eq!(at(23 - shift, 0).0, [(PathBuf::from("/night.jxl"), 255)]);
        assert!(slideshow("<background></background>", &glib::DateTime::now_local().unwrap()).is_none());
    }
}
