//! What lies under the frosted blocks of the preview: the same images of the
//! wallpaper as conky (`core::glass`), from the same place on the screen.

use super::*;
use conky_studio_core::geometry::{Image, Rect, monitors};
use conky_studio_core::glass::{Shot, render, wallpaper};
use conky_studio_core::style::Frost;
use std::collections::{BTreeSet, HashMap};

/// Blurred image of a screen, ready to be drawn.
struct Glass {
    monitor: Rect,
    surface: cairo::ImageSurface,
}

#[derive(Default)]
pub(super) struct Backdrop {
    images: RefCell<HashMap<Frost, Vec<Glass>>>,
    /// Position of the widget's window on the screens.
    origin: Cell<(i32, i32)>,
    /// What the images were made from.
    made: RefCell<Option<(u64, BTreeSet<Frost>)>>,
    busy: Cell<bool>,
    /// The wallpaper could not be read.
    missing: Cell<bool>,
}

fn surface(pixbuf: &gtk::gdk_pixbuf::Pixbuf) -> Option<cairo::ImageSurface> {
    let surface = cairo::ImageSurface::create(cairo::Format::Rgb24, pixbuf.width(), pixbuf.height()).ok()?;
    let cr = Context::new(&surface).ok()?;
    cr.set_source_pixbuf(pixbuf, 0.0, 0.0);
    cr.paint().ok()?;
    drop(cr);
    Some(surface)
}

/// The made-up wallpaper, as large as the frame, for a frosted block.
pub(super) fn sample_pixbuf(layout: &Layout, frost: Frost) -> gtk::gdk_pixbuf::Pixbuf {
    let k = render::reduction(frost.blur);
    let (w, h) = (layout.width.max(1).div_ceil(k), layout.height.max(1).div_ceil(k));
    let Image { width, height, rgba } = render::frost(&render::sample(w, h), frost, k);
    gtk::gdk_pixbuf::Pixbuf::from_bytes(
        &glib::Bytes::from_owned(rgba),
        gtk::gdk_pixbuf::Colorspace::Rgb,
        true,
        8,
        width as i32,
        height as i32,
        width as i32 * 4,
    )
}

impl Backdrop {
    /// Made-up wallpaper filling the frame: images of the gallery and
    /// screenshots, where the user's own must not appear.
    pub(super) fn sample(layout: &Layout) -> Backdrop {
        let backdrop = Backdrop::default();
        backdrop.fill_with_sample(layout);
        backdrop
    }

    fn fill_with_sample(&self, layout: &Layout) {
        let monitor = Rect {
            x: 0,
            y: 0,
            w: layout.width.max(1),
            h: layout.height.max(1),
        };
        let mut images = HashMap::new();
        for frost in layout::frosts(layout) {
            let pixbuf = sample_pixbuf(layout, frost);
            images.extend(surface(&pixbuf).map(|surface| (frost, vec![Glass { monitor, surface }])));
        }
        self.images.replace(images);
    }

    /// Draws the image under a block (as `draw_glass` in the Lua script).
    pub(super) fn draw(&self, cr: &Context, p: &Panel) {
        let images = self.images.borrow();
        let frost = p.frost();
        // While the slider moves: the closest blur already made.
        let shots = images.get(&frost).or_else(|| {
            images
                .iter()
                .min_by_key(|(f, _)| f.blur.abs_diff(frost.blur) + f.saturation.abs_diff(frost.saturation))
                .map(|(_, shots)| shots)
        });
        let (ox, oy) = self.origin.get();
        for Glass { monitor: m, surface } in shots.into_iter().flatten() {
            let _ = cr.save();
            let (x, y, w, h) = (f64::from(p.x), f64::from(p.y), f64::from(p.width), f64::from(p.height));
            rounded(cr, x, y, w, h, p.radius);
            cr.clip();
            cr.translate(f64::from(m.x - ox), f64::from(m.y - oy));
            cr.rectangle(0.0, 0.0, f64::from(m.w), f64::from(m.h));
            cr.clip();
            cr.scale(
                f64::from(m.w) / f64::from(surface.width()),
                f64::from(m.h) / f64::from(surface.height()),
            );
            let _ = cr.set_source_surface(surface, 0.0, 0.0);
            cr.source().set_extend(cairo::Extend::Pad);
            let _ = cr.paint();
            let _ = cr.restore();
        }
    }

    /// Are the images of this layout made?
    pub(super) fn has(&self, layout: &Layout) -> bool {
        let frosts = layout::frosts(layout);
        frosts.is_empty() || self.made.borrow().as_ref().is_some_and(|(_, made)| *made == frosts)
    }

    /// The wallpaper of this desktop cannot be read.
    pub(super) fn is_missing(&self) -> bool {
        self.missing.get()
    }
}

impl LayoutView {
    /// Follows the wallpaper, the position of the widget and the settings of
    /// the blocks, while the tab is shown and a block uses the effect.
    pub(super) fn follow_backdrop(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(std::time::Duration::from_millis(1000), move || match weak.upgrade() {
            Some(v) => {
                if v.area.is_mapped() {
                    v.update_backdrop();
                }
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
    }

    pub(super) fn update_backdrop(self: &Rc<Self>) {
        let frosts = layout::frosts(&self.layout.borrow());
        if frosts.is_empty() || self.backdrop.busy.get() {
            return;
        }
        #[cfg(debug_assertions)]
        if crate::screenshot::folder().is_some() {
            self.backdrop.fill_with_sample(&self.layout.borrow());
            self.area.queue_draw();
            return;
        }
        let size = {
            let l = self.layout.borrow();
            (l.width, l.height)
        };
        let origin = self.origin.borrow().as_ref().map_or((0, 0), |origin| origin(size));
        if self.backdrop.origin.replace(origin) != origin {
            self.area.queue_draw();
        }

        let wallpaper = self
            .wallpaper
            .get_or_init(wallpaper::source)
            .as_ref()
            .and_then(|s| s.read());
        let missing = wallpaper.is_none();
        if self.backdrop.missing.replace(missing) != missing {
            self.rebuild_soon();
        }
        let Some((wallpaper, _)) = wallpaper else {
            self.backdrop.images.borrow_mut().clear();
            self.backdrop.made.take();
            self.area.queue_draw();
            return;
        };
        let monitors = monitors();
        let wanted = (wallpaper.key(&monitors), frosts.clone());
        if self.backdrop.made.borrow().as_ref() == Some(&wanted) {
            return;
        }
        self.backdrop.busy.set(true);
        let weak = Rc::downgrade(self);
        crate::window::spawn(
            move || {
                let mut painter = wallpaper::Painter::new(wallpaper, monitors);
                frosts
                    .into_iter()
                    .map(|f| painter.shots(f))
                    .collect::<Result<Vec<Vec<Shot>>, _>>()
                    .map(|shots| shots.concat())
            },
            move |shots| {
                let Some(v) = weak.upgrade() else { return };
                let mut images: HashMap<Frost, Vec<Glass>> = HashMap::new();
                for shot in shots.iter().flatten() {
                    let pixbuf = gtk::gdk_pixbuf::Pixbuf::from_file(&shot.path).ok();
                    if let Some(surface) = pixbuf.as_ref().and_then(surface) {
                        images.entry(shot.frost).or_default().push(Glass {
                            monitor: shot.monitor,
                            surface,
                        });
                    }
                }
                v.backdrop.busy.set(false);
                if v.backdrop.missing.replace(shots.is_err()) != shots.is_err() {
                    v.rebuild_soon();
                }
                v.backdrop.images.replace(images);
                v.backdrop.made.replace(Some(wanted));
                v.area.queue_draw();
                // Changed again meanwhile (slider).
                v.update_backdrop();
            },
        );
    }
}
