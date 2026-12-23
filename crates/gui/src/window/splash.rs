//! Launch screen: the logo inside a spinning ring, the name, a progress bar
//! and the step in progress, shown while the themes and their previews load.

use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use conky_studio_core::tr;
use gtk::glib;

/// Shortest time the screen stays, so that it does not just flash.
const MIN_SHOWN: Duration = Duration::from_millis(1100);
/// One turn of the ring.
const TURN_SECS: f64 = 1.6;

pub(super) struct Splash {
    pub root: gtk::WindowHandle,
    progress: gtk::ProgressBar,
    status: gtk::Label,
    animation: RefCell<Option<adw::TimedAnimation>>,
    /// Where the bar is going: it never goes back.
    target: Cell<f64>,
    started: Instant,
}

impl Splash {
    pub fn new() -> Rc<Self> {
        let ring = gtk::DrawingArea::builder()
            .content_width(200)
            .content_height(200)
            .build();
        let start = Rc::new(RefCell::new(None::<i64>));
        let first = start.clone();
        ring.set_draw_func(move |area, cr, w, h| {
            let t = match (area.frame_clock(), *first.borrow()) {
                (Some(clock), Some(first)) => (clock.frame_time() - first) as f64 / 1e6,
                _ => 0.0,
            };
            draw_ring(cr, f64::from(w), f64::from(h), t);
        });
        if gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations()) {
            ring.add_tick_callback(move |area, clock| {
                start.borrow_mut().get_or_insert(clock.frame_time());
                area.queue_draw();
                glib::ControlFlow::Continue
            });
        }

        let logo = gtk::Image::builder()
            .icon_name(crate::APP_ID)
            .pixel_size(104)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .css_classes(["splash-logo"])
            .build();
        let emblem = gtk::Overlay::builder().child(&ring).halign(gtk::Align::Center).build();
        emblem.add_overlay(&logo);

        let title = gtk::Label::builder()
            .label("conky studio")
            .css_classes(["splash-title"])
            .build();
        let tagline = gtk::Label::builder()
            .label(tr!("Design, place and start your Conky widgets"))
            .css_classes(["splash-tagline"])
            .build();
        let progress = gtk::ProgressBar::builder()
            .width_request(300)
            .halign(gtk::Align::Center)
            .margin_top(26)
            .build();
        let status = gtk::Label::builder().css_classes(["splash-status"]).build();
        let version = gtk::Label::builder()
            .label(format!("v{}", env!("CARGO_PKG_VERSION")))
            .css_classes(["splash-status"])
            .valign(gtk::Align::End)
            .margin_bottom(18)
            .build();

        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .valign(gtk::Align::Center)
            .vexpand(true)
            .build();
        for w in [
            emblem.upcast_ref::<gtk::Widget>(),
            title.upcast_ref(),
            tagline.upcast_ref(),
        ] {
            column.append(w);
        }
        column.append(&progress);
        column.append(&status);

        let page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["splash"])
            .build();
        page.append(&column);
        page.append(&version);

        Rc::new(Splash {
            root: gtk::WindowHandle::builder().child(&page).build(),
            progress,
            status,
            animation: RefCell::new(None),
            target: Cell::new(0.0),
            started: Instant::now(),
        })
    }

    /// Shows a step and moves the bar towards `fraction`, smoothly. A step
    /// that comes after a later one (loading was quicker) is ignored.
    pub fn step(&self, fraction: f64, label: &str) {
        if fraction <= self.target.get() {
            return;
        }
        self.status.set_label(label);
        self.animate_to(fraction, 650, None::<fn()>);
    }

    /// Fills the bar until the screen was seen long enough, then calls `done`.
    pub fn finish(&self, done: impl FnOnce() + 'static) {
        // Screenshots of the screen itself need it longer.
        #[cfg(debug_assertions)]
        let shown = if crate::screenshot::folder().is_some() {
            Duration::from_secs(4)
        } else {
            MIN_SHOWN
        };
        #[cfg(not(debug_assertions))]
        let shown = MIN_SHOWN;
        let left = shown.saturating_sub(self.started.elapsed()).as_millis();
        let status = self.status.clone();
        self.animate_to(
            1.0,
            left.clamp(350, 5000) as u32,
            Some(move || {
                status.set_label(&tr!("Ready"));
                glib::timeout_add_local_once(Duration::from_millis(120), done);
            }),
        );
    }

    fn animate_to(&self, fraction: f64, ms: u32, done: Option<impl FnOnce() + 'static>) {
        if let Some(previous) = self.animation.borrow_mut().take() {
            previous.pause();
        }
        self.target.set(fraction);
        let bar = self.progress.clone();
        let target = adw::CallbackAnimationTarget::new(move |v| bar.set_fraction(v));
        let animation = adw::TimedAnimation::builder()
            .widget(&self.progress)
            .value_from(self.progress.fraction())
            .value_to(fraction)
            .duration(ms)
            .easing(adw::Easing::EaseOutCubic)
            .target(&target)
            .build();
        if let Some(done) = done {
            let done = RefCell::new(Some(done));
            animation.connect_done(move |_| {
                if let Some(done) = done.borrow_mut().take() {
                    done();
                }
            });
        }
        animation.play();
        *self.animation.borrow_mut() = Some(animation);
    }
}

/// A faint track, and a bright arc that turns and breathes around the logo.
fn draw_ring(cr: &gtk::cairo::Context, w: f64, h: f64, t: f64) {
    let (cx, cy) = (w / 2.0, h / 2.0);
    let r = w.min(h) / 2.0 - 10.0;
    cr.set_line_width(5.0);
    cr.set_line_cap(gtk::cairo::LineCap::Round);

    cr.set_source_rgba(1.0, 1.0, 1.0, 0.07);
    cr.arc(cx, cy, r, 0.0, 2.0 * PI);
    let _ = cr.stroke();

    let head = t / TURN_SECS * 2.0 * PI - PI / 2.0;
    let length = PI * (0.55 + 0.35 * (t * 1.7).sin());
    // The arc is drawn in small steps, from transparent to bright.
    const STEPS: usize = 48;
    for i in 0..STEPS {
        let k = i as f64 / STEPS as f64;
        let a0 = head - length * (1.0 - k);
        let a1 = head - length * (1.0 - (k + 1.0 / STEPS as f64));
        // From the teal of the logo to its blue.
        let (r0, g0, b0) = (0x5e as f64 / 255.0, 0xea as f64 / 255.0, 0xd4 as f64 / 255.0);
        let (r1, g1, b1) = (0x38 as f64 / 255.0, 0xbd as f64 / 255.0, 0xf8 as f64 / 255.0);
        cr.set_source_rgba(r0 + (r1 - r0) * k, g0 + (g1 - g0) * k, b0 + (b1 - b0) * k, k * k);
        cr.arc(cx, cy, r, a0, a1);
        let _ = cr.stroke();
    }

    // The head of the arc, with a glow.
    let (hx, hy) = (cx + r * head.cos(), cy + r * head.sin());
    let glow = gtk::cairo::RadialGradient::new(hx, hy, 0.0, hx, hy, 14.0);
    glow.add_color_stop_rgba(0.0, 0.62, 0.85, 0.96, 0.75);
    glow.add_color_stop_rgba(1.0, 0.22, 0.74, 0.97, 0.0);
    let _ = cr.set_source(&glow);
    cr.arc(hx, hy, 14.0, 0.0, 2.0 * PI);
    let _ = cr.fill();
    cr.set_source_rgb(0.93, 0.98, 1.0);
    cr.arc(hx, hy, 3.2, 0.0, 2.0 * PI);
    let _ = cr.fill();
}
