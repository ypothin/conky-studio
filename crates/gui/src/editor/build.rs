//! Construction of the editor: its tabs, its header bar, its shortcuts.

use super::*;

/// Layout of a theme without one: empty, at the size of its window.
fn empty_layout(src: &str) -> Layout {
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
}

pub(super) fn build(
    window: &adw::ApplicationWindow,
    nav: &adw::NavigationView,
    session: Session,
    initial: Option<String>,
    callbacks: Rc<Callbacks>,
) {
    let theme = session.theme.clone();
    let read_only = !editor::is_writable(&theme);

    let text = initial.as_deref().unwrap_or(&session.saved);
    let Code {
        buffer,
        view,
        dictionary,
    } = code_view(text);
    let scrolled = gtk::ScrolledWindow::builder().child(&view).vexpand(true).build();

    // Settings.
    let settings_page = adw::PreferencesPage::new();

    // Layout: notifies the editor, created right after.
    let catalog = Rc::new(blocks::catalog());
    let initial_layout = session.saved_layout.clone().unwrap_or_else(|| empty_layout(text));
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
    // Widgets "on the desktop" sit under the windows: one click shows them.
    let show_desktop = gtk::Button::builder()
        .icon_name("user-desktop-symbolic")
        .tooltip_text(tr!("Minimize the window to see the preview on the desktop"))
        .valign(gtk::Align::Center)
        .build();
    preview
        .bind_property("active", &show_desktop, "sensitive")
        .sync_create()
        .build();
    let win = window.clone();
    show_desktop.connect_clicked(move |_| win.minimize());
    preview_box.append(&show_desktop);
    let header = adw::HeaderBar::builder().title_widget(&switcher).build();
    let back = gtk::Button::builder()
        .icon_name("go-previous-symbolic")
        .tooltip_text(tr!("Back"))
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
    history.append(&layout_view.left_button);
    let undo_redo = gtk::Box::builder().css_classes(["linked"]).build();
    undo_redo.append(&layout_view.undo_button);
    undo_redo.append(&layout_view.redo_button);
    history.append(&undo_redo);
    history.append(&layout_view.guides_button);
    history.append(&layout_view.right_button);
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

    connect(&ed, &back, &toolbar);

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

/// Connects the widgets to the editor.
fn connect(ed: &Rc<Editor>, back: &gtk::Button, toolbar: &adw::ToolbarView) {
    // Code changes: live widget, title, form.
    let weak = Rc::downgrade(ed);
    ed.buffer.connect_changed(move |_| {
        let Some(ed) = weak.upgrade() else { return };
        ed.update_title();
        ed.schedule_live();
    });
    // The form is reloaded when coming back to its tab.
    let weak = Rc::downgrade(ed);
    ed.stack.connect_visible_child_name_notify(move |stack| {
        if stack.visible_child_name().as_deref() == Some("settings")
            && let Some(ed) = weak.upgrade()
        {
            ed.rebuild_settings();
        }
    });

    let weak = Rc::downgrade(ed);
    ed.banner.connect_button_clicked(move |_| {
        if let Some(ed) = weak.upgrade() {
            ed.on_banner_button();
        }
    });

    let weak = Rc::downgrade(ed);
    ed.preview.connect_active_notify(move |switch| {
        if let Some(ed) = weak.upgrade() {
            ed.set_preview(switch.is_active());
        }
    });

    let weak = Rc::downgrade(ed);
    ed.save.connect_clicked(move |_| {
        if let Some(ed) = weak.upgrade() {
            ed.save();
        }
    });
    let weak = Rc::downgrade(ed);
    back.connect_clicked(move |_| {
        if let Some(ed) = weak.upgrade() {
            ed.request_close(false);
        }
    });
    let shortcuts = gtk::ShortcutController::new();
    shortcuts.set_scope(gtk::ShortcutScope::Managed);
    let shortcut = |trigger: &str, run: fn(&Rc<Editor>)| {
        let weak = Rc::downgrade(ed);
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
}
