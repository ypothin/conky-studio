//! "Settings" tab: the usual settings of conky as a form, rewritten in the code.

use super::*;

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

impl Editor {
    /// Rewrites a setting in the code (`None`: back to conky's default).
    pub(super) fn set_value(self: &Rc<Self>, key: &str, lua: Option<String>) {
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

    pub(super) fn rebuild_settings(self: &Rc<Self>) {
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
