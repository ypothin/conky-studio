//! Button that opens the list of conky variables and system information
//! (see `conky_studio_core::variables`), to insert one in a text.

use std::rc::Rc;

use adw::prelude::*;
use conky_studio_core::tr;
use conky_studio_core::variables::{self, Category};

thread_local! {
    /// Detected once (network interface, disks, battery…).
    static CATALOG: Rc<Vec<Category>> = Rc::new(variables::catalog());
}

/// "{x}" button: `insert` receives the chosen variable (`${kernel}`…).
/// The list is built when the button is first opened.
pub fn button(insert: impl Fn(&str) + 'static) -> gtk::MenuButton {
    let button = gtk::MenuButton::builder()
        .icon_name("insert-object-symbolic")
        .tooltip_text(tr!(
            "Insert a variable: system, user, date, processor, memory, disks, network…"
        ))
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    let insert = Rc::new(insert);
    button.set_create_popup_func(move |button| {
        if button.popover().is_none() {
            button.set_popover(Some(&popover(insert.clone())));
        }
    });
    button
}

fn popover(insert: Rc<dyn Fn(&str)>) -> gtk::Popover {
    let search = gtk::SearchEntry::builder()
        .placeholder_text(tr!("Search a variable"))
        .build();
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["navigation-sidebar"])
        .build();

    // Rows: a header per category, then its variables (the expression is
    // kept as the row's widget name).
    let mut rows: Vec<(gtk::ListBoxRow, String, usize)> = Vec::new();
    let mut headers: Vec<gtk::ListBoxRow> = Vec::new();
    for category in CATALOG.with(Rc::clone).iter() {
        let title = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        title.append(&gtk::Image::from_icon_name(category.icon));
        title.append(
            &gtk::Label::builder()
                .label(&category.title)
                .css_classes(["heading"])
                .build(),
        );
        let header = gtk::ListBoxRow::builder()
            .child(&title)
            .activatable(false)
            .selectable(false)
            .margin_top(6)
            .build();
        list.append(&header);
        headers.push(header);
        for v in &category.variables {
            let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
            text.append(&gtk::Label::builder().label(&v.label).xalign(0.0).build());
            text.append(
                &gtk::Label::builder()
                    .label(format!("{}  →  {}", v.expr, v.sample))
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::Middle)
                    .max_width_chars(46)
                    .css_classes(["dim-label", "caption", "monospace"])
                    .build(),
            );
            let row = gtk::ListBoxRow::builder().child(&text).name(&v.expr).build();
            list.append(&row);
            let haystack = format!("{} {} {}", category.title, v.label, v.expr).to_lowercase();
            rows.push((row, haystack, headers.len() - 1));
        }
    }

    let popover = gtk::Popover::new();
    let weak = popover.downgrade();
    list.connect_row_activated(move |_, row| {
        let expr = row.widget_name();
        if expr.starts_with("${") {
            insert(&expr);
            if let Some(p) = weak.upgrade() {
                p.popdown();
            }
        }
    });

    // Search: matching variables, and the headers of their categories.
    search.connect_search_changed(move |s| {
        let q = s.text().to_lowercase();
        let mut shown = vec![false; headers.len()];
        for (row, haystack, cat) in &rows {
            let ok = q.split_whitespace().all(|w| haystack.contains(w));
            row.set_visible(ok);
            shown[*cat] |= ok;
        }
        for (header, visible) in headers.iter().zip(shown) {
            header.set_visible(visible);
        }
    });

    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_height(380)
        .min_content_width(360)
        .child(&list)
        .build();
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .build();
    content.append(&search);
    content.append(&scrolled);
    popover.set_child(Some(&content));
    popover.connect_show(move |_| {
        search.grab_focus();
    });
    popover
}
