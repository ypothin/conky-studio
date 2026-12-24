//! "Keyboard shortcuts" window (Ctrl+? or the main menu): every shortcut of
//! the application, by place.

use adw::prelude::*;
use conky_studio_core::tr;

/// One shortcut: what it does, and its combinations (alternatives).
struct Entry {
    action: String,
    keys: Vec<Vec<String>>,
}

fn entry(action: String, keys: &[&[&str]]) -> Entry {
    Entry {
        action,
        keys: keys
            .iter()
            .map(|combo| combo.iter().map(|k| (*k).to_owned()).collect())
            .collect(),
    }
}

/// The shortcuts, grouped. Key names are translated where a keyboard
/// shows them in the language ("Maj" for Shift in French).
fn groups() -> Vec<(String, Vec<Entry>)> {
    let ctrl = tr!("Ctrl");
    let shift = tr!("Shift");
    let wheel = tr!("wheel");
    let (c, s, w) = (ctrl.as_str(), shift.as_str(), wheel.as_str());
    vec![
        (
            tr!("General"),
            vec![
                entry(tr!("Keyboard shortcuts"), &[&[c, "?"]]),
                entry(tr!("Refresh the list of themes"), &[&[c, "R"], &["F5"]]),
            ],
        ),
        (
            tr!("Editor"),
            vec![
                entry(tr!("Save the theme"), &[&[c, "S"]]),
                entry(tr!("Preview on the desktop, on or off"), &[&[c, "P"]]),
            ],
        ),
        (
            tr!("Layout"),
            vec![
                entry(tr!("Undo"), &[&[c, "Z"]]),
                entry(tr!("Redo"), &[&[c, s, "Z"], &[c, "Y"]]),
                entry(tr!("Copy, cut, paste"), &[&[c, "C"], &[c, "X"], &[c, "V"]]),
                entry(tr!("Duplicate"), &[&[c, "D"]]),
                entry(tr!("Remove"), &[&[&tr!("Del")]]),
                entry(tr!("Move by one pixel"), &[&["←", "→", "↑", "↓"]]),
                entry(tr!("Larger, smaller, keeping proportions"), &[&["+"], &["−"]]),
                entry(tr!("Center guides"), &[&["G"]]),
                entry(tr!("Rename, in the Layers tab"), &[&["F2"]]),
                entry(tr!("Show or fold the elements and layers panel"), &[&["F9"]]),
                entry(tr!("Show or fold the properties panel"), &[&[s, "F9"]]),
            ],
        ),
        (
            tr!("Zoom"),
            vec![
                entry(tr!("Zoom in, zoom out"), &[&[c, "+"], &[c, "−"]]),
                entry(tr!("Zoom around the pointer"), &[&[c, w]]),
                entry(tr!("Fit the frame to the window"), &[&[c, "0"]]),
                entry(tr!("Actual size"), &[&[c, "1"]]),
                entry(
                    tr!("Move the view"),
                    &[&[c, &tr!("drag")], &[w], &[&tr!("middle button")]],
                ),
            ],
        ),
    ]
}

/// Keys of one combination, as keycaps joined by "+".
fn combo(keys: &[String]) -> gtk::Box {
    let line = gtk::Box::builder().spacing(4).valign(gtk::Align::Center).build();
    for (i, key) in keys.iter().enumerate() {
        if i > 0 && keys.len() > 1 && !key.starts_with(['←', '→', '↑', '↓']) {
            line.append(&gtk::Label::builder().label("+").css_classes(["dim-label"]).build());
        }
        line.append(&gtk::Label::builder().label(key).css_classes(["key-cap"]).build());
    }
    line
}

pub(super) fn show(parent: &impl IsA<gtk::Widget>) -> adw::Dialog {
    let page = adw::PreferencesPage::new();
    for (title, entries) in groups() {
        let group = adw::PreferencesGroup::builder().title(title).build();
        for e in entries {
            let row = adw::ActionRow::builder().title(e.action).activatable(false).build();
            let keys = gtk::Box::builder().spacing(8).valign(gtk::Align::Center).build();
            for (i, c) in e.keys.iter().enumerate() {
                if i > 0 {
                    keys.append(
                        &gtk::Label::builder()
                            .label(tr!("or"))
                            .css_classes(["dim-label"])
                            .build(),
                    );
                }
                keys.append(&combo(c));
            }
            row.add_suffix(&keys);
            group.add(&row);
        }
        page.add(&group);
    }
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&page));
    let dialog = adw::Dialog::builder()
        .title(tr!("Keyboard shortcuts"))
        .content_width(640)
        .content_height(640)
        .child(&toolbar)
        .build();
    dialog.present(Some(parent));
    dialog
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_has_keys() {
        for (title, entries) in groups() {
            assert!(!entries.is_empty(), "{title}");
            for e in entries {
                assert!(
                    !e.keys.is_empty() && e.keys.iter().all(|c| !c.is_empty()),
                    "{}",
                    e.action
                );
            }
        }
    }
}
