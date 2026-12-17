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

const APP_ID: &str = "io.github.conky_studio.ConkyStudio";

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
    app.connect_activate(window::build);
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
