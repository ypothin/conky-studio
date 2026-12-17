//! Where a widget goes on the screen, and how it is drawn there.

use super::*;

impl Ui {
    /// Position, gaps and background opacity rows. A value left unchanged
    /// stays the theme's (shown as a subtitle).
    pub(super) fn add_placement_rows(
        self: &Rc<Self>,
        row: &adw::PreferencesGroup,
        theme: &Theme,
        w: &WidgetSettings,
        cfg: &ThemeConfig,
        ignored: bool,
    ) {
        // Position.
        let theme_alignment = cfg
            .alignment
            .map_or_else(|| tr!("default"), |a| a.label().to_lowercase());
        let mut names = vec![tr!("Like the theme ({})", theme_alignment)];
        names.extend(Alignment::ALL.iter().map(|a| a.label()));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let selected = w
            .alignment
            .and_then(|a| Alignment::ALL.iter().position(|x| *x == a))
            .map_or(0, |i| i as u32 + 1);
        let align_row = adw::ComboRow::builder()
            .title(tr!("Position"))
            .model(&gtk::StringList::new(&names))
            .selected(selected)
            .sensitive(!ignored)
            .build();
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        align_row.connect_selected_notify(move |combo| {
            let alignment = combo
                .selected()
                .checked_sub(1)
                .and_then(|i| Alignment::ALL.get(i as usize).copied());
            apply(&weak, &t, move |w| w.alignment = alignment);
        });
        row.add(&align_row);

        // Gaps (in pixels from the chosen edge).
        let gap_row = |title: &str, current: Option<i32>, theme_value: Option<i32>| {
            let spin = adw::SpinRow::with_range(-2000.0, 8000.0, 1.0);
            spin.set_title(title);
            spin.set_subtitle(&tr!("Theme: {} px", theme_value.unwrap_or(0)));
            spin.set_value(f64::from(current.or(theme_value).unwrap_or(0)));
            spin.set_sensitive(!ignored);
            spin
        };
        let gap_x = gap_row(&tr!("Horizontal offset"), w.gap_x, cfg.gap_x);
        let gap_y = gap_row(&tr!("Vertical offset"), w.gap_y, cfg.gap_y);
        for (spin, horizontal) in [(&gap_x, true), (&gap_y, false)] {
            let (weak, t) = (Rc::downgrade(self), theme.clone());
            let pending = Rc::new(RefCell::new(None));
            spin.connect_value_notify(move |spin| {
                let value = spin.value().round() as i32;
                let (weak, t) = (weak.clone(), t.clone());
                debounce(&pending, DEBOUNCE, move || {
                    apply(&weak, &t, move |w| {
                        if horizontal {
                            w.gap_x = Some(value);
                        } else {
                            w.gap_y = Some(value);
                        }
                    });
                });
            });
            row.add(spin);
        }

        // Placement with the mouse (X11 / XWayland).
        if !ignored && self.backend.supports_layer() {
            let combo = align_row.clone();
            let theme_alignment = cfg.alignment;
            let (gx, gy) = (gap_x.clone(), gap_y.clone());
            let (sx, sy) = (gap_x.clone(), gap_y.clone());
            row.add(&crate::preview::row(
                theme,
                move || {
                    combo
                        .selected()
                        .checked_sub(1)
                        .and_then(|i| Alignment::ALL.get(i as usize).copied())
                        .or(theme_alignment)
                        .unwrap_or(Alignment::TopLeft)
                },
                move || (gx.value().round() as i32, gy.value().round() as i32),
                move |(x, y)| {
                    sx.set_value(f64::from(x));
                    sy.set_value(f64::from(y));
                },
            ));
        }

        // Background opacity (the text stays opaque).
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 5.0);
        scale.set_value(f64::from(w.opacity.unwrap_or_else(|| cfg.opacity())));
        scale.set_digits(0);
        scale.set_draw_value(true);
        scale.set_value_pos(gtk::PositionType::Left);
        scale.set_width_request(220);
        scale.set_valign(gtk::Align::Center);
        scale.set_sensitive(!ignored);
        let opacity_row = adw::ActionRow::builder()
            .title(tr!("Background opacity"))
            .subtitle(tr!("In %, theme: {} %", cfg.opacity()))
            .build();
        opacity_row.add_suffix(&scale);
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        let pending = Rc::new(RefCell::new(None));
        scale.connect_value_changed(move |scale| {
            let value = scale.value().round().clamp(0.0, 100.0) as u8;
            let (weak, t) = (weak.clone(), t.clone());
            debounce(&pending, DEBOUNCE, move || {
                apply(&weak, &t, move |w| w.opacity = Some(value))
            });
        });
        row.add(&opacity_row);

        // Back to the theme's values.
        let reset = gtk::Button::builder()
            .label(tr!("Reset"))
            .valign(gtk::Align::Center)
            .sensitive(!ignored)
            .build();
        let reset_row = adw::ActionRow::builder()
            .title(tr!("Theme position and transparency"))
            .subtitle(tr!("Forget the settings above"))
            .build();
        reset_row.add_suffix(&reset);
        let (weak, t) = (Rc::downgrade(self), theme.clone());
        reset.connect_clicked(move |_| {
            let (weak, t) = (weak.clone(), t.clone());
            spawn(
                {
                    let t = t.clone();
                    move || manager::update(&t, WidgetSettings::reset_placement)
                },
                move |res| {
                    let Some(ui) = weak.upgrade() else { return };
                    if let Err(e) = res {
                        ui.toast(&tr!("Error: {}", e));
                    }
                    // Rebuild the list to show the theme's values.
                    ui.reload_themes();
                    ui.expand(&t);
                },
            );
        });
        row.add(&reset_row);
    }
}
