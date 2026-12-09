//! Interface GTK4 / libadwaita de conky-studio.

mod window;

use adw::prelude::*;
use gtk::glib;

const APP_ID: &str = "io.github.conky_studio.ConkyStudio";

fn main() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(window::build);
    app.run()
}
