//! Screenshots of the interface for the README (development builds only).
//!
//! `CONKY_STUDIO_SCREENSHOTS=<folder>` makes the application save its main
//! window, the settings dialog and the editor of a theme (`CONKY_STUDIO_SCREENSHOTS_THEME`,
//! "Sidebar" by default) on each tab, as PNG files, and quit. Run it with a
//! throwaway HOME holding sample themes, so no personal data shows up.

use std::path::PathBuf;
use std::time::Duration;

use adw::prelude::*;
use gtk::{glib, graphene};

/// Folder to save the screenshots in, when the mode is on.
pub fn folder() -> Option<PathBuf> {
    std::env::var_os("CONKY_STUDIO_SCREENSHOTS").map(PathBuf::from)
}

/// Name of the theme whose editor is captured.
pub fn theme() -> String {
    std::env::var("CONKY_STUDIO_SCREENSHOTS_THEME").unwrap_or_else(|_| "Sidebar".into())
}

/// Delay that lets the window draw itself (thumbnails, previews).
pub const SETTLE: Duration = Duration::from_millis(2500);

/// Saves what `widget` shows into `<folder>/<name>.png`.
pub fn save(widget: &impl IsA<gtk::Widget>, name: &str) {
    let Some(dir) = folder() else { return };
    let widget = widget.as_ref();
    let (w, h) = (widget.width() as f32, widget.height() as f32);
    let snapshot = gtk::Snapshot::new();
    gtk::WidgetPaintable::new(Some(widget)).snapshot(&snapshot, f64::from(w), f64::from(h));
    let Some(node) = snapshot.to_node() else {
        // Not drawn yet (size being allocated): try again a little later.
        let (widget, name) = (widget.clone(), name.to_owned());
        glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || save(&widget, &name));
        return;
    };
    let Some(renderer) = widget.native().and_then(|n| n.renderer()) else {
        eprintln!("screenshot {name}: no renderer");
        return;
    };
    let texture = renderer.render_texture(&node, Some(&graphene::Rect::new(0.0, 0.0, w, h)));
    let path = dir.join(format!("{name}.png"));
    match texture.save_to_png(&path) {
        Ok(()) => eprintln!("screenshot: {}", path.display()),
        Err(e) => eprintln!("screenshot {name}: {e}"),
    }
}

/// Runs `steps` one after the other, each after the settle delay.
pub fn sequence(steps: Vec<Box<dyn FnOnce()>>) {
    let mut steps = steps.into_iter();
    fn next(mut steps: std::vec::IntoIter<Box<dyn FnOnce()>>) {
        if let Some(step) = steps.next() {
            glib::timeout_add_local_once(SETTLE, move || {
                step();
                next(steps);
            });
        }
    }
    next(std::mem::take(&mut steps));
}
