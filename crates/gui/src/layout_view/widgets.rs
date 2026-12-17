//! Small setting rows reused by the properties panel.

use super::actions::SCALE_STEP;
use super::*;

/// Row with an opacity slider from 0 to 100 % (`set` receives 0 to 1).
pub(super) fn opacity_row(title: String, alpha: f64, set: impl Fn(f64) + 'static) -> adw::ActionRow {
    slider_row(title, 100.0, "%", (alpha * 100.0).round(), move |v| set(v / 100.0))
}

/// Row with a slider, from 0 to `max`.
pub(super) fn slider_row(
    title: String,
    max: f64,
    unit: &'static str,
    value: f64,
    set: impl Fn(f64) + 'static,
) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, max, 1.0);
    scale.set_value(value);
    scale.set_draw_value(true);
    scale.set_value_pos(gtk::PositionType::Left);
    scale.set_format_value_func(move |_, v| format!("{v:.0} {unit}"));
    scale.set_width_request(170);
    scale.set_valign(gtk::Align::Center);
    scale.connect_value_changed(move |s| set(s.value()));
    row.add_suffix(&scale);
    row
}

/// Row with fraction buttons (1/4 … full), like Tailwind's `w-1/2`.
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

/// "Center" row: horizontally, vertically or both (`pick` receives
/// whether to center on each axis).
pub(super) fn center_row(title: String, pick: impl Fn(bool, bool) + 'static) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .valign(gtk::Align::Center)
        .css_classes(["linked"])
        .build();
    let pick = Rc::new(pick);
    for (label, h, v) in [
        (tr!("Horizontally"), true, false),
        (tr!("Vertically"), false, true),
        (tr!("Both"), true, true),
    ] {
        let button = gtk::Button::builder().label(label).css_classes(["caption"]).build();
        let pick = pick.clone();
        button.connect_clicked(move |_| pick(h, v));
        buttons.append(&button);
    }
    row.add_suffix(&buttons);
    row
}

/// "Size" row: buttons that shrink or enlarge, keeping the proportions
/// (`step` receives the factor).
pub(super) fn scale_row(subtitle: String, step: impl Fn(f64) + 'static) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(tr!("Size, keeping proportions"))
        .subtitle(subtitle)
        .build();
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .valign(gtk::Align::Center)
        .css_classes(["linked"])
        .build();
    let step = Rc::new(step);
    for (icon, tooltip, factor) in [
        ("zoom-out-symbolic", tr!("Smaller (−)"), 1.0 / SCALE_STEP),
        ("zoom-in-symbolic", tr!("Larger (+)"), SCALE_STEP),
    ] {
        let button = gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).build();
        let step = step.clone();
        button.connect_clicked(move |_| step(factor));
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
