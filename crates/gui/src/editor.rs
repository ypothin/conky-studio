//! Theme editor: "Settings" (form) and "Code" tabs, with the
//! widget following each change (see `core::editor::Session`).
//!
//! The code buffer is the single source of truth for the config: the
//! form reads it, and each changed setting is rewritten in place there.
//! The "Layout" tab (see `layout_view`) has its own model, saved
//! next to the config and wired into it.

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

/// Wait after the last keystroke before sending the text to the widget.
const LIVE_DELAY: Duration = Duration::from_millis(500);
/// Wait after a block move before updating the widget.
const LAYOUT_DELAY: Duration = Duration::from_millis(250);
/// Time given to conky to reload before reading its log.
const LOG_DELAY: Duration = Duration::from_millis(1500);

/// Highlighting definition and words for autocompletion.
const LANG: &str = include_str!("../../../data/conky.lang");
const WORDS: &str = include_str!("../../../data/conky-words.txt");

#[derive(Clone, Copy)]
enum Kind {
    /// Switch; conky's default value.
    Bool(bool),
    /// Number: min, max, step, decimals, default.
    Num(f64, f64, f64, u32, f64),
    /// Colour; default.
    Colour(&'static str),
    Font,
}

struct Spec {
    key: &'static str,
    title: &'static str,
    kind: Kind,
}

const fn spec(key: &'static str, title: &'static str, kind: Kind) -> Spec {
    Spec { key, title, kind }
}

/// Settings offered in the form, by group.
const GROUPS: &[(&str, &[Spec])] = &[
    (
        n_!("General"),
        &[
            spec(
                "update_interval",
                n_!("Refresh interval (seconds)"),
                Kind::Num(0.1, 3600.0, 0.5, 1, 3.0),
            ),
            spec("double_buffer", n_!("Double buffering (no flicker)"), Kind::Bool(false)),
            spec("uppercase", n_!("Text in uppercase"), Kind::Bool(false)),
            spec("short_units", n_!("Short units (G instead of GiB)"), Kind::Bool(false)),
        ],
    ),
    (
        n_!("Size and margins"),
        &[
            spec(
                "minimum_width",
                n_!("Minimum width"),
                Kind::Num(0.0, 8000.0, 1.0, 0, 0.0),
            ),
            spec(
                "minimum_height",
                n_!("Minimum height"),
                Kind::Num(0.0, 8000.0, 1.0, 0, 0.0),
            ),
            spec(
                "maximum_width",
                n_!("Maximum width (0: no limit)"),
                Kind::Num(0.0, 8000.0, 1.0, 0, 0.0),
            ),
            spec(
                "border_inner_margin",
                n_!("Inner margin"),
                Kind::Num(0.0, 500.0, 1.0, 0, 3.0),
            ),
            spec(
                "border_outer_margin",
                n_!("Outer margin"),
                Kind::Num(0.0, 500.0, 1.0, 0, 1.0),
            ),
            spec("border_width", n_!("Border width"), Kind::Num(0.0, 100.0, 1.0, 0, 1.0)),
        ],
    ),
    (
        n_!("Borders and effects"),
        &[
            spec("draw_borders", n_!("Draw a border"), Kind::Bool(false)),
            spec("draw_shades", n_!("Text shadow"), Kind::Bool(true)),
            spec("draw_outline", n_!("Text outline"), Kind::Bool(false)),
            spec("draw_graph_borders", n_!("Graph borders"), Kind::Bool(true)),
        ],
    ),
    (
        n_!("Fonts"),
        &[
            spec("font", n_!("Main font"), Kind::Font),
            spec("font0", n_!("Font 0"), Kind::Font),
            spec("font1", n_!("Font 1"), Kind::Font),
            spec("font2", n_!("Font 2"), Kind::Font),
            spec("font3", n_!("Font 3"), Kind::Font),
        ],
    ),
    (
        n_!("Colors"),
        &[
            spec("default_color", n_!("Text color"), Kind::Colour("#ffffff")),
            spec("default_shade_color", n_!("Shadow color"), Kind::Colour("#000000")),
            spec("default_outline_color", n_!("Outline color"), Kind::Colour("#000000")),
            spec("color0", n_!("Color 0"), Kind::Colour("#ffffff")),
            spec("color1", n_!("Color 1"), Kind::Colour("#ffffff")),
            spec("color2", n_!("Color 2"), Kind::Colour("#ffffff")),
            spec("color3", n_!("Color 3"), Kind::Colour("#ffffff")),
            spec("color4", n_!("Color 4"), Kind::Colour("#ffffff")),
            spec("color5", n_!("Color 5"), Kind::Colour("#ffffff")),
            spec("color6", n_!("Color 6"), Kind::Colour("#ffffff")),
            spec("color7", n_!("Color 7"), Kind::Colour("#ffffff")),
            spec("color8", n_!("Color 8"), Kind::Colour("#ffffff")),
            spec("color9", n_!("Color 9"), Kind::Colour("#ffffff")),
        ],
    ),
];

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

/// Sets up GtkSourceView (the "conky" definition) only once.
fn language() -> Option<sourceview5::Language> {
    thread_local! {
        static READY: Cell<bool> = const { Cell::new(false) };
    }
    let manager = sourceview5::LanguageManager::default();
    if !READY.get() {
        READY.set(true);
        let dir: PathBuf = glib::user_cache_dir().join("conky-studio/sourceview");
        if std::fs::create_dir_all(&dir).is_ok() && std::fs::write(dir.join("conky.lang"), LANG).is_ok() {
            manager.append_search_path(&dir.to_string_lossy());
        }
    }
    manager.language("conky").or_else(|| manager.language("lua"))
}

fn apply_scheme(buffer: &sourceview5::Buffer) {
    let dark = adw::StyleManager::default().is_dark();
    let manager = sourceview5::StyleSchemeManager::default();
    let scheme = manager
        .scheme(if dark { "Adwaita-dark" } else { "Adwaita" })
        .or_else(|| manager.scheme(if dark { "classic-dark" } else { "classic" }));
    buffer.set_style_scheme(scheme.as_ref());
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
            Ok(session) => build(&window, &nav, session, initial, callbacks),
            Err(e) => (callbacks.toast)(&tr!("Could not open the editor: {}", e)),
        },
    );
}

fn build(
    window: &adw::ApplicationWindow,
    nav: &adw::NavigationView,
    session: Session,
    initial: Option<String>,
    callbacks: Rc<Callbacks>,
) {
    let theme = session.theme.clone();
    let read_only = !editor::is_writable(&theme);

    // Code.
    let buffer = sourceview5::Buffer::new(None);
    buffer.set_language(language().as_ref());
    buffer.set_highlight_syntax(true);
    apply_scheme(&buffer);
    let b = buffer.clone();
    adw::StyleManager::default().connect_dark_notify(move |_| apply_scheme(&b));
    buffer.begin_irreversible_action();
    buffer.set_text(initial.as_deref().unwrap_or(&session.saved));
    buffer.end_irreversible_action();

    let view = sourceview5::View::with_buffer(&buffer);
    view.set_monospace(true);
    view.set_show_line_numbers(true);
    view.set_highlight_current_line(true);
    view.set_auto_indent(true);
    view.set_tab_width(4);
    view.set_insert_spaces_instead_of_tabs(true);
    view.set_top_margin(6);
    view.set_bottom_margin(6);
    view.set_left_margin(6);
    // Autocompletion: words from the text and conky variables / settings.
    let words = sourceview5::CompletionWords::new(Some(&tr!("conky")));
    words.set_minimum_word_size(2);
    let dictionary = gtk::TextBuffer::new(None);
    dictionary.set_text(&WORDS.split_whitespace().collect::<Vec<_>>().join("\n"));
    words.register(&dictionary);
    words.register(&buffer);
    view.completion().add_provider(&words);

    let scrolled = gtk::ScrolledWindow::builder().child(&view).vexpand(true).build();

    // Settings.
    let settings_page = adw::PreferencesPage::new();

    // Layout: notifies the editor, created right after.
    let catalog = Rc::new(blocks::catalog());
    let initial_layout = session.saved_layout.clone().unwrap_or_else(|| {
        let src = initial.as_deref().unwrap_or(&session.saved);
        let size = |key: &str, default: u32| {
            config::config_value(src, key)
                .and_then(|v| v.as_num())
                .filter(|v| *v >= 50.0)
                .map_or(default, |v| v as u32)
        };
        let mut layout = Layout::default();
        layout.width = size("minimum_width", 300);
        layout.height = size("minimum_height", 400);
        layout
    });
    let editor_cell: Rc<RefCell<std::rc::Weak<Editor>>> = Rc::default();
    let cell = editor_cell.clone();
    let screen_cell = editor_cell.clone();
    let warn_cell = editor_cell.clone();
    let place_cell = editor_cell.clone();
    let layout_view = LayoutView::new(
        initial_layout,
        catalog.clone(),
        move || {
            if let Some(ed) = cell.borrow().upgrade() {
                ed.layout_changed();
            }
        },
        move || {
            let ed = screen_cell.borrow().upgrade()?;
            let (_, usable) = ed.session.borrow().as_ref()?.screen()?;
            Some((usable.w, usable.h, layout::window_margin(&ed.text())))
        },
        move |message| {
            if let Some(ed) = warn_cell.borrow().upgrade() {
                ed.warn(message);
            }
        },
        move || {
            if let Some(ed) = place_cell.borrow().upgrade() {
                ed.place_top_left();
            }
        },
    );

    let stack = adw::ViewStack::new();
    stack.add_titled_with_icon(
        &layout_view.widget,
        Some("layout"),
        &tr!("Layout"),
        "view-grid-symbolic",
    );
    stack.add_titled_with_icon(
        &settings_page,
        Some("settings"),
        &tr!("Settings"),
        "preferences-system-symbolic",
    );
    stack.add_titled_with_icon(&scrolled, Some("code"), &tr!("Code"), "text-x-generic-symbolic");

    let switcher = adw::ViewSwitcher::builder()
        .stack(&stack)
        .policy(adw::ViewSwitcherPolicy::Wide)
        .build();
    let save = gtk::Button::builder()
        .label(tr!("Save"))
        .css_classes(["suggested-action"])
        .sensitive(false)
        .tooltip_text(tr!("Save the theme (Ctrl+S)"))
        .build();
    // On / off switch: the state of the preview is visible at a glance.
    let preview = gtk::Switch::builder().valign(gtk::Align::Center).build();
    let preview_box = gtk::Box::builder()
        .spacing(8)
        .margin_end(6)
        .tooltip_text(tr!(
            "Show the theme on the desktop with conky; it follows each change (Ctrl+P)"
        ))
        .build();
    let preview_label = gtk::Label::new(Some(&tr!("Preview")));
    preview_label.set_mnemonic_widget(Some(&preview));
    preview_box.append(&preview_label);
    preview_box.append(&preview);
    let header = adw::HeaderBar::builder().title_widget(&switcher).build();
    let back = gtk::Button::builder()
        .icon_name("go-previous-symbolic")
        .tooltip_text(tr!("Back to the themes"))
        .build();
    let title = gtk::Label::builder()
        .css_classes(["heading"])
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(18)
        .margin_end(6)
        .build();
    header.pack_start(&back);
    header.pack_start(&title);
    header.pack_end(&save);
    header.pack_end(&preview_box);
    // Layout undo / redo, shown on its tab.
    let history = gtk::Box::builder().spacing(6).build();
    let undo_redo = gtk::Box::builder().css_classes(["linked"]).build();
    undo_redo.append(&layout_view.undo_button);
    undo_redo.append(&layout_view.redo_button);
    history.append(&undo_redo);
    history.append(&layout_view.guides_button);
    header.pack_start(&history);
    // Variables for the code, shown on its tab.
    let b = buffer.clone();
    let insert_variable = crate::variables::button(move |expr| b.insert_at_cursor(expr));
    insert_variable.set_visible(false);
    header.pack_start(&insert_variable);
    stack.connect_visible_child_name_notify(move |stack| {
        let tab = stack.visible_child_name();
        history.set_visible(tab.as_deref() == Some("layout"));
        insert_variable.set_visible(tab.as_deref() == Some("code"));
    });

    let banner = adw::Banner::new("");
    let toasts = adw::ToastOverlay::new();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&banner);
    content.append(&stack);
    toasts.set_child(Some(&content));
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&toasts));

    // Leaving goes through `request_close`, which asks about unsaved changes:
    // no automatic back button, gesture or Escape.
    let page = adw::NavigationPage::builder()
        .child(&toolbar)
        .title(theme.name.as_str())
        .tag(PAGE)
        .can_pop(false)
        .build();

    let ed = Rc::new(Editor {
        window: window.clone(),
        nav: nav.clone(),
        page: page.clone(),
        title,
        toasts,
        banner: banner.clone(),
        banner_action: Cell::new(BannerAction::None),
        buffer: buffer.clone(),
        view,
        settings_page,
        groups: RefCell::new(Vec::new()),
        stack: stack.clone(),
        save: save.clone(),
        preview: preview.clone(),
        session: RefCell::new(Some(session)),
        read_only,
        _dictionary: dictionary,
        live_pending: Rc::new(RefCell::new(None)),
        callbacks,
        closed: Cell::new(false),
        keep: RefCell::new(None),
        window_handler: RefCell::new(None),
        layout_view,
        catalog,
        layout_pending: Rc::new(RefCell::new(None)),
        warning: RefCell::new(None),
    });
    *editor_cell.borrow_mut() = Rc::downgrade(&ed);
    let weak = Rc::downgrade(&ed);
    ed.layout_view.set_origin(move |size| {
        weak.upgrade()
            .and_then(|ed| Some(ed.session.borrow().as_ref()?.window_origin(size, &ed.text())))
            .unwrap_or_default()
    });
    ed.layout_view.refresh();
    ed.update_title();
    ed.rebuild_settings();
    if read_only {
        ed.show_read_only();
    }
    if initial.is_some() {
        // Text taken over from another session: to apply and save.
        ed.schedule_live();
    }
    // A theme drawn by its own Lua script has nothing to show in the layout.
    let source = ed.text();
    if ed.layout_view.layout.borrow().is_empty()
        && !text_import::has_text(&source)
        && ["lua_draw_hook_pre", "lua_draw_hook_post"]
            .iter()
            .any(|key| config::config_value(&source, key).is_some())
    {
        stack.set_visible_child_name("settings");
    }
    // Theme without a layout whose content is conky text: conversion
    // offered in the Layout tab.
    if ed.layout_view.layout.borrow().is_empty() && text_import::has_text(&ed.text()) {
        let weak = Rc::downgrade(&ed);
        ed.layout_view.set_convert(Some(Rc::new(move || {
            if let Some(ed) = weak.upgrade() {
                ed.convert_text();
            }
        })));
    }

    // Code changes: live widget, title, form.
    let weak = Rc::downgrade(&ed);
    buffer.connect_changed(move |_| {
        let Some(ed) = weak.upgrade() else { return };
        ed.update_title();
        ed.schedule_live();
    });
    // The form is reloaded when coming back to its tab.
    let weak = Rc::downgrade(&ed);
    stack.connect_visible_child_name_notify(move |stack| {
        if stack.visible_child_name().as_deref() == Some("settings")
            && let Some(ed) = weak.upgrade()
        {
            ed.rebuild_settings();
        }
    });

    let weak = Rc::downgrade(&ed);
    banner.connect_button_clicked(move |_| {
        if let Some(ed) = weak.upgrade() {
            ed.on_banner_button();
        }
    });

    let weak = Rc::downgrade(&ed);
    preview.connect_active_notify(move |switch| {
        if let Some(ed) = weak.upgrade() {
            ed.set_preview(switch.is_active());
        }
    });

    let weak = Rc::downgrade(&ed);
    save.connect_clicked(move |_| {
        if let Some(ed) = weak.upgrade() {
            ed.save();
        }
    });
    let weak = Rc::downgrade(&ed);
    back.connect_clicked(move |_| {
        if let Some(ed) = weak.upgrade() {
            ed.request_close(false);
        }
    });
    let shortcuts = gtk::ShortcutController::new();
    shortcuts.set_scope(gtk::ShortcutScope::Managed);
    let shortcut = |trigger: &str, run: fn(&Rc<Editor>)| {
        let weak = Rc::downgrade(&ed);
        shortcuts.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string(trigger),
            Some(gtk::CallbackAction::new(move |_, _| {
                if let Some(ed) = weak.upgrade() {
                    run(&ed);
                }
                glib::Propagation::Stop
            })),
        ));
    };
    shortcut("<Control>s", |ed| ed.save());
    shortcut("<Control>p", |ed| {
        if ed.preview.is_sensitive() {
            ed.preview.set_active(!ed.preview.is_active());
        }
    });
    toolbar.add_controller(shortcuts);

    // Closing the window: ask for confirmation if there are unsaved changes.
    let weak = Rc::downgrade(&ed);
    let handler = window.connect_close_request(move |_| match weak.upgrade() {
        Some(ed) if !ed.closed.get() => {
            // Later: GTK ignores a second close during this one.
            glib::idle_add_local_once(move || ed.request_close(true));
            glib::Propagation::Stop
        }
        _ => glib::Propagation::Proceed,
    });
    *ed.window_handler.borrow_mut() = Some(handler);
    *ed.keep.borrow_mut() = Some(ed.clone());

    nav.push(&page);

    #[cfg(debug_assertions)]
    if crate::screenshot::folder().is_some() {
        screenshots(&ed);
    }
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
    /// The layout changed: widget updated after a short pause.
    fn layout_changed(self: &Rc<Self>) {
        self.update_title();
        let weak = Rc::downgrade(self);
        debounce(&self.layout_pending, LAYOUT_DELAY, move || {
            if let Some(ed) = weak.upgrade() {
                ed.apply_layout();
            }
        });
    }

    /// Wires the layout into the config (if needed) and sends it to the widget.
    fn apply_layout(self: &Rc<Self>) {
        let Some(script) = self.session.borrow().as_ref().map(|s| s.layout_script().to_owned()) else {
            return;
        };
        let mut config_changed = false;
        if !self.layout_view.layout.borrow().is_empty() {
            let text = self.text();
            let attached = layout::attach(&text, &mut self.layout_view.layout.borrow_mut(), &script);
            match attached {
                Ok(new) if new != text => {
                    self.buffer.begin_user_action();
                    self.buffer.set_text(&new);
                    self.buffer.end_user_action();
                    config_changed = true;
                }
                Ok(_) => {}
                Err(e) => self.toast(&e.to_string()),
            }
        }
        let result = self
            .session
            .borrow()
            .as_ref()
            .map(|s| s.update_layout(&self.layout_view.layout.borrow(), &self.catalog));
        if let Some(Err(e)) = result {
            self.toast(&tr!("Error: {}", e));
        }
        if config_changed {
            self.push_live();
        }
        self.update_title();
    }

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

    /// Sends the text to the widget after a pause in typing.
    fn schedule_live(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        debounce(&self.live_pending, LIVE_DELAY, move || {
            if let Some(ed) = weak.upgrade() {
                ed.push_live();
            }
        });
    }

    fn push_live(self: &Rc<Self>) {
        let text = self.text();
        let result = match self.session.borrow().as_ref() {
            Some(session) => session.update(&text),
            None => return,
        };
        match result {
            Err(e) if e.line > 0 => self.show_banner(
                &tr!("Syntax error, line {}: {}", e.line, e.message),
                Some(tr!("Go to the line")),
                BannerAction::GoToLine(e.line),
            ),
            Err(e) => self.show_banner(&e.message, None, BannerAction::None),
            Ok(()) => {
                self.hide_banner();
                // What conky says about it, once reloaded.
                let weak = Rc::downgrade(self);
                glib::timeout_add_local_once(LOG_DELAY, move || {
                    if let Some(ed) = weak.upgrade() {
                        ed.check_widget();
                    }
                });
            }
        }
    }

    /// Starts or stops the preview on the desktop (in the background:
    /// stopping the theme's own widget can take a moment).
    fn set_preview(self: &Rc<Self>, on: bool) {
        let Some(mut session) = self.session.borrow_mut().take() else {
            return;
        };
        self.preview.set_sensitive(false);
        let weak = Rc::downgrade(self);
        spawn(
            move || {
                let result = if on {
                    session.start_preview()
                } else {
                    session.stop_preview()
                };
                (session, result)
            },
            move |(session, result)| {
                let ed = weak.upgrade().filter(|ed| !ed.closed.get());
                let Some(ed) = ed else {
                    // Editor closed meanwhile: close the session all the same.
                    spawn(move || session.close(), |_| {});
                    return;
                };
                *ed.session.borrow_mut() = Some(session);
                ed.preview.set_sensitive(true);
                match result {
                    Err(e) => {
                        ed.toast(&tr!("Error: {}", e));
                        if on {
                            ed.preview.set_active(false);
                        }
                    }
                    Ok(()) if on => {
                        // Changes made meanwhile reach the working copy.
                        ed.push_live();
                        ed.apply_layout();
                    }
                    Ok(()) => ed.hide_banner(),
                }
            },
        );
    }

    fn check_widget(&self) {
        if !self.preview.is_active() {
            return;
        }
        let (running, problems) = match self.session.borrow().as_ref() {
            Some(s) => (s.is_running(), s.log_problems()),
            None => return,
        };
        if !running {
            let reason = problems.last().cloned().unwrap_or_default();
            self.show_banner(
                &tr!("The widget stopped: {}", reason),
                Some(tr!("Restart")),
                BannerAction::Restart,
            );
        } else if let Some(problem) = problems.last() {
            self.show_banner(&tr!("conky: {}", problem), None, BannerAction::None);
        }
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

    fn save(&self) {
        if self.read_only || !self.is_modified() {
            return;
        }
        let text = self.text();
        let layout = self.layout_view.layout.borrow().clone();
        let result = match self.session.borrow_mut().as_mut() {
            Some(session) => {
                let with_layout = !layout.is_empty() || session.saved_layout.is_some();
                session.save(&text, with_layout.then_some(&layout), &self.catalog)
            }
            None => return,
        };
        match result {
            Ok(None) => self.toast(&tr!("Theme saved")),
            Ok(Some(e)) => self.toast(&tr!("Theme saved, but the previous version was not kept: {}", e)),
            Err(e) => self.toast(&tr!("Not saved: {}", e)),
        }
        self.update_title();
    }

    /// Goes back to the gallery, or closes the window with `quit`; asks first
    /// if there are unsaved changes.
    fn request_close(self: &Rc<Self>, quit: bool) {
        if self.is_modified() && !self.read_only {
            self.confirm_close(quit);
        } else {
            self.close(quit);
        }
    }

    fn close(&self, quit: bool) {
        if self.closed.replace(true) {
            return;
        }
        self.finish();
        self.window.set_title(Some("conky studio"));
        if quit {
            self.window.close();
        } else {
            self.nav.pop();
        }
        if let Some(handler) = self.window_handler.take() {
            self.window.disconnect(handler);
        }
        self.keep.take();
    }

    fn confirm_close(self: &Rc<Self>, quit: bool) {
        let dialog = adw::AlertDialog::new(
            Some(&tr!("Save the changes?")),
            Some(&tr!("Unsaved changes will be lost.")),
        );
        dialog.add_response("cancel", &tr!("Cancel"));
        dialog.add_response("discard", &tr!("Discard"));
        dialog.add_response("save", &tr!("Save"));
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            let Some(ed) = weak.upgrade() else { return };
            match response {
                "save" => {
                    ed.save();
                    if ed.is_modified() {
                        return; // failed: stay open
                    }
                }
                "discard" => {}
                _ => return,
            }
            ed.close(quit);
        });
        dialog.present(Some(&self.window));
    }

    /// Closes the session (stops the working copy, restarts the widget).
    fn finish(&self) {
        let Some(session) = self.session.borrow_mut().take() else {
            return;
        };
        let callbacks = self.callbacks.clone();
        // The application waits for the preview to stop before quitting.
        let hold = gtk::gio::Application::default().map(|app| app.hold());
        spawn(
            move || session.close(),
            move |res| {
                drop(hold);
                if let Err(e) = res {
                    (callbacks.toast)(&tr!("Error: {}", e));
                }
                (callbacks.closed)();
            },
        );
    }

    /// Editable copy of the theme, then the editor reopened on the copy with the
    /// current text.
    fn make_copy(self: &Rc<Self>) {
        let Some(theme) = self.theme() else { return };
        let text = self.text();
        let weak = Rc::downgrade(self);
        spawn(
            move || editor::editable_copy(&theme),
            move |res| {
                let Some(ed) = weak.upgrade() else { return };
                match res {
                    Ok(copy) => {
                        let callbacks = ed.callbacks.clone();
                        (callbacks.copied)();
                        ed.close(false);
                        open(&ed.window, &ed.nav, copy, Some(text), callbacks);
                    }
                    Err(e) => ed.toast(&tr!("Copy failed: {}", e)),
                }
            },
        );
    }

    /// Rewrites a setting in the code (`None`: back to conky's default).
    fn set_value(self: &Rc<Self>, key: &str, lua: Option<String>) {
        match config::set_config(&self.text(), key, lua.as_deref()) {
            Ok(new) => {
                // A single undo step (Ctrl+Z) per change.
                self.buffer.begin_user_action();
                self.buffer.set_text(&new);
                self.buffer.end_user_action();
            }
            Err(e) => self.toast(&e.to_string()),
        }
    }

    fn rebuild_settings(self: &Rc<Self>) {
        for group in self.groups.borrow_mut().drain(..) {
            self.settings_page.remove(&group);
        }
        let Some(entries) = config::config_entries(&self.text()) else {
            let group = adw::PreferencesGroup::builder()
                .title(tr!("Settings unavailable"))
                .description(tr!(
                    "No conky.config table found, or the code has a syntax error: fix it in the Code tab."
                ))
                .build();
            self.settings_page.add(&group);
            self.groups.borrow_mut().push(group);
            return;
        };
        let value = |key: &str| entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        for (title, specs) in GROUPS {
            let group = adw::PreferencesGroup::builder().title(i18n::gettext(title)).build();
            for spec in specs.iter() {
                // Numbered fonts: only those the theme uses.
                if matches!(spec.kind, Kind::Font) && spec.key != "font" && value(spec.key).is_none() {
                    continue;
                }
                group.add(&self.setting_row(spec, value(spec.key)));
            }
            self.settings_page.add(&group);
            self.groups.borrow_mut().push(group);
        }
    }

    fn setting_row(self: &Rc<Self>, spec: &Spec, value: Option<ConfigValue>) -> gtk::Widget {
        let title = i18n::gettext(spec.title);
        let present = value.is_some();
        let subtitle = if present {
            tr!("Set by the theme")
        } else {
            tr!("conky default")
        };
        let key = spec.key;

        // Computed value: shown, not editable here.
        if let Some(ConfigValue::Other(expr)) = &value {
            return adw::ActionRow::builder()
                .title(title)
                .subtitle(tr!("Computed value: {}", expr))
                .subtitle_selectable(true)
                .use_markup(false)
                .build()
                .upcast();
        }

        let reset = gtk::Button::builder()
            .icon_name("edit-undo-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .tooltip_text(tr!("Back to the conky default"))
            .visible(present)
            .build();
        let weak = Rc::downgrade(self);
        reset.connect_clicked(move |_| {
            if let Some(ed) = weak.upgrade() {
                ed.set_value(key, None);
                ed.rebuild_settings();
            }
        });

        let row: gtk::Widget = match spec.kind {
            Kind::Bool(default) => {
                let row = adw::SwitchRow::builder()
                    .title(title)
                    .subtitle(subtitle)
                    .active(value.as_ref().and_then(ConfigValue::as_bool).unwrap_or(default))
                    .build();
                let (weak, reset_btn) = (Rc::downgrade(self), reset.clone());
                row.connect_active_notify(move |row| {
                    if let Some(ed) = weak.upgrade() {
                        ed.set_value(key, Some(row.is_active().to_string()));
                        reset_btn.set_visible(true);
                    }
                });
                row.add_suffix(&reset);
                row.upcast()
            }
            Kind::Num(min, max, step, digits, default) => {
                let row = adw::SpinRow::with_range(min, max, step);
                row.set_title(&title);
                row.set_subtitle(&subtitle);
                row.set_digits(digits);
                row.set_value(value.as_ref().and_then(ConfigValue::as_num).unwrap_or(default));
                let (weak, reset_btn) = (Rc::downgrade(self), reset.clone());
                let pending = Rc::new(RefCell::new(None));
                row.connect_value_notify(move |row| {
                    let v = row.value();
                    let text = if digits == 0 {
                        format!("{}", v.round() as i64)
                    } else {
                        let s = format!("{v:.*}", digits as usize);
                        s.trim_end_matches('0').trim_end_matches('.').to_owned()
                    };
                    let (weak, reset_btn) = (weak.clone(), reset_btn.clone());
                    debounce(&pending, Duration::from_millis(300), move || {
                        if let Some(ed) = weak.upgrade() {
                            ed.set_value(key, Some(text));
                            reset_btn.set_visible(true);
                        }
                    });
                });
                row.add_suffix(&reset);
                row.upcast()
            }
            Kind::Colour(default) => {
                let row = adw::ActionRow::builder().title(title).subtitle(subtitle).build();
                let rgb = value
                    .as_ref()
                    .and_then(ConfigValue::as_str)
                    .and_then(theme_config::parse_colour)
                    .or_else(|| theme_config::parse_colour(default))
                    .map(|(_, rgb)| rgb)
                    .unwrap_or([255, 255, 255]);
                let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).build()));
                button.set_rgba(&gdk::RGBA::new(
                    f32::from(rgb[0]) / 255.0,
                    f32::from(rgb[1]) / 255.0,
                    f32::from(rgb[2]) / 255.0,
                    1.0,
                ));
                button.set_valign(gtk::Align::Center);
                let (weak, reset_btn) = (Rc::downgrade(self), reset.clone());
                button.connect_rgba_notify(move |button| {
                    let c = button.rgba();
                    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                    let hex = format!("#{:02x}{:02x}{:02x}", byte(c.red()), byte(c.green()), byte(c.blue()));
                    if let Some(ed) = weak.upgrade() {
                        ed.set_value(key, Some(config::lua_string(&hex)));
                        reset_btn.set_visible(true);
                    }
                });
                row.add_suffix(&button);
                row.add_suffix(&reset);
                row.upcast()
            }
            Kind::Font => {
                let row = adw::ActionRow::builder().title(title).subtitle(subtitle).build();
                let current = value
                    .as_ref()
                    .and_then(ConfigValue::as_str)
                    .unwrap_or("DejaVu Sans Mono:size=10")
                    .to_owned();
                let (family, size, bold, italic) = config::parse_font(&current);
                let mut desc = pango::FontDescription::new();
                desc.set_family(&family);
                desc.set_size((size.unwrap_or(10.0) * f64::from(pango::SCALE)) as i32);
                if bold {
                    desc.set_weight(pango::Weight::Bold);
                }
                if italic {
                    desc.set_style(pango::Style::Italic);
                }
                let button = gtk::FontDialogButton::new(Some(gtk::FontDialog::new()));
                button.set_font_desc(&desc);
                button.set_valign(gtk::Align::Center);
                let (weak, reset_btn) = (Rc::downgrade(self), reset.clone());
                button.connect_font_desc_notify(move |button| {
                    let Some(desc) = button.font_desc() else { return };
                    let family = desc.family().map(|f| f.to_string()).unwrap_or_default();
                    let size = f64::from(desc.size()) / f64::from(pango::SCALE);
                    let font = config::format_font(
                        &family,
                        (size > 0.0).then_some(size),
                        desc.weight() >= pango::Weight::Bold,
                        matches!(desc.style(), pango::Style::Italic | pango::Style::Oblique),
                    );
                    if let Some(ed) = weak.upgrade() {
                        ed.set_value(key, Some(config::lua_string(&font)));
                        reset_btn.set_visible(true);
                    }
                });
                row.add_suffix(&button);
                row.add_suffix(&reset);
                row.upcast()
            }
        };
        row
    }
}
