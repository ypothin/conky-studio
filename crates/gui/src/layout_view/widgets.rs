//! Petites lignes de réglage réutilisées par le panneau des propriétés.

use super::*;

/// Ligne avec un curseur d'opacité de 0 à 100 % (`set` reçoit 0 à 1).
pub(super) fn opacity_row(title: String, alpha: f64, set: impl Fn(f64) + 'static) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale.set_value((alpha * 100.0).round());
    scale.set_draw_value(true);
    scale.set_value_pos(gtk::PositionType::Left);
    scale.set_format_value_func(|_, v| format!("{v:.0} %"));
    scale.set_width_request(170);
    scale.set_valign(gtk::Align::Center);
    scale.connect_value_changed(move |s| set(s.value() / 100.0));
    row.add_suffix(&scale);
    row
}

/// Ligne avec des boutons de fraction (1/4 … full), comme `w-1/2` de Tailwind.
pub(super) fn fractions_row(title: String, subtitle: Option<String>, pick: impl Fn(f64) + 'static) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    if let Some(sub) = subtitle {
        row.set_subtitle(&sub);
    }
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .valign(gtk::Align::Center)
        .css_classes(["linked"])
        .build();
    let pick = Rc::new(pick);
    for (label, fraction) in layout::FRACTIONS {
        let label = if *label == "full" {
            tr!("full")
        } else {
            (*label).to_owned()
        };
        let button = gtk::Button::builder().label(label).css_classes(["caption"]).build();
        let pick = pick.clone();
        let f = *fraction;
        button.connect_clicked(move |_| pick(f));
        buttons.append(&button);
    }
    row.add_suffix(&buttons);
    row
}

pub(super) fn rgba_hex(c: &gdk::RGBA) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        byte(c.red()),
        byte(c.green()),
        byte(c.blue()),
        byte(c.alpha())
    )
}

pub(super) fn hex_rgba(s: &str) -> gdk::RGBA {
    let [r, g, b, a] = layout::parse_rgba(s);
    gdk::RGBA::new(r as f32, g as f32, b as f32, a as f32)
}
