//! Theme editor: "Settings" (form) and "Code" tabs, with the
//! widget following each change (see `core::editor::Session`).
//!
//! The code buffer is the single source of truth for the config: the
//! form reads it, and each changed setting is rewritten in place there.
//! The "Layout" tab (see `layout_view`) has its own model, saved
//! next to the config and wired into it.

mod build;
mod closing;
mod code;
mod live;
mod settings;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use conky_studio_core::blocks::{self, Block};
use conky_studio_core::config::{self, ConfigValue};
use conky_studio_core::editor::{self, Session};
use conky_studio_core::layout::{self, Layout};
use conky_studio_core::text_import;
use conky_studio_core::theme::Theme;
use conky_studio_core::theme_config;
use conky_studio_core::{i18n, n_, tr, trn};
use gtk::{gdk, glib, pango};
use sourceview5::prelude::*;

use crate::layout_view::LayoutView;
use crate::window::{debounce, spawn};
use code::{Code, code_view};

/// Action of the banner button.
#[derive(Clone, Copy, PartialEq)]
enum BannerAction {
    None,
    GoToLine(usize),
    Restart,
    Copy,
}

/// Callbacks to the main window.
pub struct Callbacks {
    /// Message to show (error…).
    pub toast: Box<dyn Fn(&str)>,
    /// The editor is closed (the theme may have changed).
    pub closed: Box<dyn Fn()>,
    /// An editable copy was created (the theme list must be reloaded).
    pub copied: Box<dyn Fn()>,
}

struct Editor {
    window: adw::ApplicationWindow,
    /// The editor is a page of the main window, above the gallery.
    nav: adw::NavigationView,
    page: adw::NavigationPage,
    /// Name of the theme, next to the back button.
    title: gtk::Label,
    toasts: adw::ToastOverlay,
    banner: adw::Banner,
    banner_action: Cell<BannerAction>,
    buffer: sourceview5::Buffer,
    view: sourceview5::View,
    settings_page: adw::PreferencesPage,
    groups: RefCell<Vec<adw::PreferencesGroup>>,
    stack: adw::ViewStack,
    save: gtk::Button,
    /// Shows the theme on the desktop, following each change.
    preview: gtk::Switch,
    session: RefCell<Option<Session>>,
    read_only: bool,
    /// conky variables and settings offered for autocompletion.
    _dictionary: gtk::TextBuffer,
    live_pending: Rc<RefCell<Option<glib::SourceId>>>,
    callbacks: Rc<Callbacks>,
    closed: Cell<bool>,
    /// Keeps the editor alive while its page is shown.
    keep: RefCell<Option<Rc<Editor>>>,
    /// Handler on the main window: unsaved changes are not lost with it.
    window_handler: RefCell<Option<glib::SignalHandlerId>>,
    layout_view: Rc<LayoutView>,
    catalog: Rc<Vec<Block>>,
    layout_pending: Rc<RefCell<Option<glib::SourceId>>>,
    /// Last warning shown (replaced by the next one).
    warning: RefCell<Option<adw::Toast>>,
}

/// Tag of the editor's page.
const PAGE: &str = "editor";

/// Opens the editor for a theme (in the background: the session reads and
/// copies the theme). `initial`, if given, replaces the file's text.
pub fn open(
    window: &adw::ApplicationWindow,
    nav: &adw::NavigationView,
    theme: Theme,
    initial: Option<String>,
    callbacks: Rc<Callbacks>,
) {
    let (window, nav) = (window.clone(), nav.clone());
    spawn(
        {
            let theme = theme.clone();
            move || Session::open(&theme)
        },
        move |res| match res {
            // Asked twice (double click): one editor is enough.
            Ok(session) if nav.visible_page().is_some_and(|p| p.tag().as_deref() == Some(PAGE)) => {
                spawn(move || session.close(), |_| {});
            }
            Ok(session) => build::build(&window, &nav, session, initial, callbacks),
            Err(e) => (callbacks.toast)(&tr!("Could not open the editor: {}", e)),
        },
    );
}

/// Captures each tab of the editor, then quits (see `screenshot`).
#[cfg(debug_assertions)]
fn screenshots(ed: &Rc<Editor>) {
    use crate::screenshot::{save, sequence};
    let tab = |name: &'static str, file: &'static str| -> Box<dyn FnOnce()> {
        let ed = ed.clone();
        Box::new(move || {
            ed.stack.set_visible_child_name(name);
            if name == "layout" {
                ed.layout_view.select_element(0, 0);
            }
            gtk::prelude::GtkWindowExt::set_focus(&ed.window, None::<&gtk::Widget>);
            let ed = ed.clone();
            glib::timeout_add_local_once(Duration::from_millis(2000), move || save(&ed.window, file));
        })
    };
    let (ed2, window) = (ed.clone(), ed.window.clone());
    sequence(vec![
        tab("layout", "editor-layout"),
        Box::new({
            let ed = ed.clone();
            move || {
                ed.stack.set_visible_child_name("layout");
                ed.layout_view.zoom_at(12.0, (40.0, 30.0));
                let ed = ed.clone();
                glib::timeout_add_local_once(Duration::from_millis(2000), move || save(&ed.window, "editor-zoom"));
            }
        }),
        Box::new({
            let ed = ed.clone();
            move || {
                ed.layout_view.left_button.set_active(false);
                ed.layout_view.right_button.set_active(false);
                let ed = ed.clone();
                glib::timeout_add_local_once(Duration::from_millis(1500), move || {
                    save(&ed.window, "editor-folded");
                    ed.layout_view.left_button.set_active(true);
                    ed.layout_view.right_button.set_active(true);
                });
            }
        }),
        tab("settings", "editor-settings"),
        // Back to the gallery, then close the window (and the application).
        Box::new(move || ed2.request_close(false)),
        Box::new(move || {
            save(&window, "back-to-gallery");
            glib::timeout_add_local_once(Duration::from_millis(1000), move || window.close());
        }),
    ]);
}

impl Editor {
    /// Converts the theme's text into layout elements (saved
    /// with the theme; the original config is first copied to .bak).
    fn convert_text(self: &Rc<Self>) {
        let Some(theme) = self.session.borrow().as_ref().map(|s| s.theme.clone()) else {
            return;
        };
        let converted = match text_import::convert(&self.text(), theme.dir(), &self.catalog) {
            Ok(c) => c,
            Err(e) => return self.toast(&tr!("Error: {}", e)),
        };
        if !self.read_only
            && let Err(e) = text_import::backup(&theme.path)
        {
            return self.toast(&tr!("Error: {}", e));
        }
        self.buffer.begin_user_action();
        self.buffer.set_text(&converted.source);
        self.buffer.end_user_action();
        *self.layout_view.layout.borrow_mut() = converted.layout;
        // The conversion also changes the code: it does not go into the
        // layout history (closing without saving cancels it).
        self.layout_view.reset_history();
        self.layout_view.set_convert(None);
        self.layout_view.refresh();
        self.layout_changed();
        let mut message = trn!(
            "{} element created. Check the positions, then save.",
            "{} elements created. Check the positions, then save.",
            converted.elements,
            converted.elements
        );
        if converted.kept > 0 {
            message.push(' ');
            message.push_str(&trn!(
                "{} image that is not a PNG stays in the code.",
                "{} images that are not PNG stay in the code.",
                converted.kept,
                converted.kept
            ));
        }
        self.toast(&message);
    }

    /// Widget placed in the top-left corner of the usable area (full screen).
    fn place_top_left(&self) {
        let margin = layout::window_margin(&self.text());
        let result = self.session.borrow_mut().as_mut().map(|s| s.place_top_left(margin));
        match result {
            Some(Err(e)) => self.toast(&tr!("Error: {}", e)),
            Some(Ok(())) => self.toast(&tr!("Widget placed in the top-left corner (saved with the theme)")),
            None => {}
        }
        self.update_title();
    }

    /// Does the layout differ from the saved one?
    fn layout_modified(&self) -> bool {
        let layout = self.layout_view.layout.borrow();
        match self.session.borrow().as_ref().and_then(|s| s.saved_layout.as_ref()) {
            Some(saved) => *layout != *saved,
            None => !layout.is_empty(),
        }
    }

    fn text(&self) -> String {
        let (start, end) = self.buffer.bounds();
        self.buffer.text(&start, &end, true).to_string()
    }

    fn saved_text(&self) -> String {
        self.session
            .borrow()
            .as_ref()
            .map(|s| s.saved.clone())
            .unwrap_or_default()
    }

    fn is_modified(&self) -> bool {
        self.text() != self.saved_text()
            || self.layout_modified()
            || self.session.borrow().as_ref().is_some_and(|s| s.placement_changed())
    }

    fn theme(&self) -> Option<Theme> {
        self.session.borrow().as_ref().map(|s| s.theme.clone())
    }

    fn update_title(&self) {
        let Some(theme) = self.theme() else { return };
        let modified = self.is_modified();
        let mark = if modified { "• " } else { "" };
        let title = tr!("Editing “{}”", theme.name);
        self.window.set_title(Some(&format!("{mark}{title}")));
        self.page.set_title(&title);
        self.title.set_label(&format!("{mark}{}", theme.name));
        self.title.set_tooltip_text(Some(&title));
        self.save.set_sensitive(modified && !self.read_only);
    }

    fn toast(&self, message: &str) {
        self.toasts.add_toast(adw::Toast::new(message));
    }

    /// Warning: replaces the previous one instead of piling up.
    fn warn(&self, message: &str) {
        if let Some(old) = self.warning.borrow_mut().take() {
            old.dismiss();
        }
        let toast = adw::Toast::builder().title(message).timeout(6).build();
        self.toasts.add_toast(toast.clone());
        *self.warning.borrow_mut() = Some(toast);
    }

    fn show_banner(&self, title: &str, button: Option<String>, action: BannerAction) {
        self.banner.set_title(title);
        self.banner.set_button_label(button.as_deref());
        self.banner_action.set(action);
        self.banner.set_revealed(true);
    }

    fn hide_banner(&self) {
        if self.read_only {
            self.show_read_only();
        } else {
            self.banner.set_revealed(false);
            self.banner_action.set(BannerAction::None);
        }
    }

    fn show_read_only(&self) {
        self.show_banner(
            &tr!("This theme is read-only: changes show live but cannot be saved."),
            Some(tr!("Create an editable copy")),
            BannerAction::Copy,
        );
    }

    fn on_banner_button(self: &Rc<Self>) {
        match self.banner_action.get() {
            BannerAction::None => {}
            BannerAction::GoToLine(line) => self.go_to_line(line),
            BannerAction::Restart => {
                let result = self.session.borrow().as_ref().map(|s| s.restart());
                match result {
                    Some(Err(e)) => self.toast(&tr!("Error: {}", e)),
                    _ => self.hide_banner(),
                }
            }
            BannerAction::Copy => self.make_copy(),
        }
    }

    fn go_to_line(&self, line: usize) {
        if let Some(iter) = self.buffer.iter_at_line(line.saturating_sub(1) as i32) {
            self.buffer.place_cursor(&iter);
            let mut iter = iter;
            self.view.scroll_to_iter(&mut iter, 0.1, true, 0.0, 0.3);
        }
        self.stack.set_visible_child_name("code");
        self.view.grab_focus();
    }
}
