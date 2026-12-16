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
    app.connect_startup(|_| gtk::Window::set_default_icon_name(APP_ID));
    app.connect_activate(window::build);
    app.run()
}
