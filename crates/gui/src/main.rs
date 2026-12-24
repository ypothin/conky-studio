//! GTK4 / libadwaita interface of conky-studio.

mod editor;
mod layout_view;
mod preview;
#[cfg(debug_assertions)]
mod screenshot;
mod variables;
mod window;

use adw::prelude::*;
use gtk::glib;

pub(crate) const APP_ID: &str = "io.github.conky_studio.ConkyStudio";

fn main() -> glib::ExitCode {
    conky_studio_core::i18n::init();
    // The icon is installed under this name (see install.sh); GNOME also
    // links the window to the menu entry through the application identifier.
    glib::set_application_name("conky studio");

    let app = adw::Application::builder().application_id(APP_ID).build();
    // After GTK is initialised (startup signal).
    app.connect_startup(|_| {
        gtk::Window::set_default_icon_name(APP_ID);
        load_css();
    });
    // One window: launching the application again brings it back.
    app.connect_activate(
        |app| match app.active_window().or_else(|| app.windows().into_iter().next()) {
            Some(window) => window.present(),
            None => window::build(app),
        },
    );
    app.run()
}

/// Style of the gallery and of the layers. Widgets are mostly made for a dark wallpaper, so
/// their previews sit on a dark, slightly coloured background.
const CSS: &str = "
.theme-preview {
  background: linear-gradient(160deg, #2b3150, #151722);
}
.theme-preview image {
  color: alpha(white, 0.35);
}
.splash {
  background: radial-gradient(circle at 50% 40%, #2f3a63 0%, #1a1f33 55%, #0f121c 100%);
  color: white;
}
.splash-logo {
  animation: splash-float 2.6s ease-in-out infinite;
  -gtk-icon-shadow: 0 6px 18px alpha(#38bdf8, 0.35);
}
@keyframes splash-float {
  0% { transform: translateY(0); }
  50% { transform: translateY(-5px); }
  100% { transform: translateY(0); }
}
.splash-title {
  font-size: 30pt;
  font-weight: 800;
  letter-spacing: 1px;
  margin-top: 6px;
  animation: splash-in 700ms ease-out;
}
.splash-tagline {
  color: alpha(white, 0.62);
  animation: splash-in 900ms ease-out;
}
@keyframes splash-in {
  from { opacity: 0; transform: translateY(10px); }
  to { opacity: 1; transform: none; }
}
.splash-status {
  color: alpha(white, 0.5);
  font-size: 9pt;
  font-variant-numeric: tabular-nums;
}
.splash progressbar trough {
  min-height: 6px;
  border-radius: 99px;
  background: alpha(white, 0.10);
}
.splash progressbar progress {
  min-height: 6px;
  border-radius: 99px;
  background-image: linear-gradient(90deg, #5eead4, #38bdf8, #9fd8f5);
  box-shadow: 0 0 12px alpha(#38bdf8, 0.55);
}
.key-cap {
  font-size: 0.85em;
  font-weight: bold;
  min-width: 14px;
  padding: 2px 7px;
  border-radius: 6px;
  background: alpha(currentColor, 0.08);
  box-shadow: inset 0 -2px alpha(currentColor, 0.15);
}
.zoom-bar .drag-handle {
  padding: 0 4px;
  opacity: 0.6;
}
.layer-row {
  min-height: 34px;
  padding: 0 4px;
}
.layer-button {
  min-width: 24px;
  min-height: 24px;
  padding: 0;
}
";

fn load_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(CSS);
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}
