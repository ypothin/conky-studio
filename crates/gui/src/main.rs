//! Interface GTK4 / libadwaita de conky-studio.

mod editor;
mod layout_view;
mod preview;
mod window;

use adw::prelude::*;
use gtk::glib;

const APP_ID: &str = "io.github.conky_studio.ConkyStudio";

fn main() -> glib::ExitCode {
    conky_studio_core::i18n::init();
    // L'icône est installée sous ce nom (voir install.sh) ; GNOME associe
    // aussi la fenêtre à l'entrée du menu grâce à l'identifiant d'application.
    glib::set_application_name("conky studio");

    let app = adw::Application::builder().application_id(APP_ID).build();
    // Après l'initialisation de GTK (signal startup).
    app.connect_startup(|_| gtk::Window::set_default_icon_name(APP_ID));
    app.connect_activate(window::build);
    app.run()
}
