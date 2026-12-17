//! Properties of a block.

use super::*;
use conky_studio_core::style::{MAX_BLUR, MAX_SATURATION};

impl LayoutView {
    pub(in crate::layout_view) fn panel_group(self: &Rc<Self>, pi: usize) -> Option<adw::PreferencesGroup> {
        let p = self.layout.borrow().panels.get(pi)?.clone();
        let group = adw::PreferencesGroup::builder()
            .title(tr!("Block"))
            .description(tr!(
                "Drag the square in its bottom-right corner to resize it. A transparent block shows the widget's own background: set the widget opacity to 0 in the main window to see the desktop through it."
            ))
            .build();
        group.set_header_suffix(Some(&self.header_buttons(Sel::Panel(pi), None)));

        let name = adw::EntryRow::builder()
            .title(tr!("Name"))
            .text(p.name.as_str())
            .build();
        let weak = Rc::downgrade(self);
        name.connect_changed(move |e| {
            let text = e.text().to_string();
            if let Some(v) = weak.upgrade() {
                v.edit_panel(pi, |p| p.name = text);
            }
        });
        group.add(&name);

        self.panel_place(&group, pi, &p);
        self.panel_colours(&group, pi, &p);
        self.panel_effect(&group, pi, &p);
        self.panel_actions(&group, pi);
        Some(group)
    }

    /// Position, size, border.
    fn panel_place(self: &Rc<Self>, group: &adw::PreferencesGroup, pi: usize, p: &Panel) {
        let num = |title: String, min: f64, max: f64, value: f64, set: fn(&mut Panel, f64)| {
            let row = Self::spin(&title, min, max, value);
            let weak = Rc::downgrade(self);
            row.connect_value_notify(move |r| {
                let value = r.value();
                if let Some(v) = weak.upgrade() {
                    v.edit_panel(pi, |p| set(p, value));
                    v.constrain(false);
                }
            });
            group.add(&row);
        };
        num(tr!("Position X"), 0.0, 8000.0, f64::from(p.x), |p, v| p.x = v as i32);
        num(tr!("Position Y"), 0.0, 8000.0, f64::from(p.y), |p, v| p.y = v as i32);
        num(tr!("Width"), 40.0, 8000.0, f64::from(p.width), |p, v| {
            p.width = v as u32
        });
        num(tr!("Height"), 30.0, 8000.0, f64::from(p.height), |p, v| {
            p.height = v as u32
        });
        let weak = Rc::downgrade(self);
        group.add(&scale_row(
            tr!("The block and everything in it; keys + and −"),
            move |f| {
                if let Some(v) = weak.upgrade() {
                    v.scale(Sel::Panel(pi), f);
                }
            },
        ));
        for is_width in [true, false] {
            let weak = Rc::downgrade(self);
            let title = if is_width {
                tr!("Width in the frame")
            } else {
                tr!("Height in the frame")
            };
            group.add(&fractions_row(title, None, move |f| {
                let Some(v) = weak.upgrade() else { return };
                let (fw, fh) = {
                    let l = v.layout.borrow();
                    (f64::from(l.width), f64::from(l.height))
                };
                v.edit_panel(pi, |p| {
                    // Fraction of the frame; the block is brought back inside if it overflows.
                    if is_width {
                        p.width = (fw * f).floor().max(40.0) as u32;
                        p.x = p.x.min((fw as i32 - p.width as i32).max(0));
                    } else {
                        p.height = (fh * f).floor().max(30.0) as u32;
                        p.y = p.y.min((fh as i32 - p.height as i32).max(0));
                    }
                });
                v.constrain(true);
                v.rebuild();
            }));
        }
        let weak = Rc::downgrade(self);
        group.add(&center_row(tr!("Center in the frame"), move |h, vert| {
            if let Some(v) = weak.upgrade() {
                v.center(Sel::Panel(pi), h, vert);
            }
        }));
        num(tr!("Border thickness"), 0.0, 20.0, p.border_width, |p, v| {
            p.border_width = v
        });
        num(tr!("Corner radius"), 0.0, 100.0, p.radius, |p, v| p.radius = v);
    }

    /// Background, gradient, shadow, border colour.
    fn panel_colours(self: &Rc<Self>, group: &adw::PreferencesGroup, pi: usize, p: &Panel) {
        // Colour and opacity kept apart: the chosen colour keeps the set opacity.
        let colour_and_opacity =
            |title: String, opacity_title: String, current: &str, field: fn(&mut Panel) -> &mut String| {
                let weak = Rc::downgrade(self);
                let row = adw::ActionRow::builder().title(title).build();
                let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).build()));
                let mut opaque = hex_rgba(current);
                opaque.set_alpha(1.0);
                button.set_rgba(&opaque);
                button.set_valign(gtk::Align::Center);
                button.connect_rgba_notify(move |b| {
                    let rgb = b.rgba();
                    if let Some(v) = weak.upgrade() {
                        v.edit_panel(pi, |p| {
                            let colour = field(p);
                            let alpha = layout::parse_rgba(colour)[3] as f32;
                            let mut c = rgb;
                            c.set_alpha(alpha);
                            *colour = rgba_hex(&c);
                        });
                    }
                });
                row.add_suffix(&button);
                group.add(&row);

                let weak = Rc::downgrade(self);
                let alpha = layout::parse_rgba(current)[3];
                group.add(&opacity_row(opacity_title, alpha, move |a| {
                    if let Some(v) = weak.upgrade() {
                        v.edit_panel(pi, |p| {
                            let colour = field(p);
                            let mut c = hex_rgba(colour);
                            c.set_alpha(a as f32);
                            *colour = rgba_hex(&c);
                        });
                    }
                }));
            };
        // Over the blurred wallpaper, the background is its tint.
        let names = if p.effect == Effect::Frosted {
            (tr!("Tint"), tr!("Tint opacity"))
        } else {
            (tr!("Background"), tr!("Background opacity"))
        };
        colour_and_opacity(names.0, names.1, &p.background, |p| &mut p.background);
        // Gradient: a second colour at the bottom, same opacity as the first.
        let gradient = adw::SwitchRow::builder()
            .title(tr!("Gradient background"))
            .subtitle(tr!("From the background color at the top to a second color"))
            .active(!p.background2.is_empty())
            .build();
        let weak = Rc::downgrade(self);
        gradient.connect_active_notify(move |row| {
            let on = row.is_active();
            if let Some(v) = weak.upgrade() {
                v.edit_panel(pi, |p| {
                    p.background2 = if on {
                        // Start from a darker shade of the background.
                        let mut c = hex_rgba(&p.background);
                        c = gtk::gdk::RGBA::new(c.red() * 0.55, c.green() * 0.55, c.blue() * 0.55, c.alpha());
                        rgba_hex(&c)
                    } else {
                        String::new()
                    };
                });
                v.rebuild_soon();
            }
        });
        group.add(&gradient);
        if !p.background2.is_empty() {
            let weak = Rc::downgrade(self);
            group.add(&Self::colour_row(tr!("Second color"), &p.background2, move |c| {
                if let Some(v) = weak.upgrade() {
                    v.edit_panel(pi, |p| p.background2 = c);
                }
            }));
        }
        let shadow = adw::SwitchRow::builder()
            .title(tr!("Shadow"))
            .subtitle(tr!("A soft shadow around the block"))
            .active(p.shadow)
            .build();
        let weak = Rc::downgrade(self);
        shadow.connect_active_notify(move |row| {
            let on = row.is_active();
            if let Some(v) = weak.upgrade() {
                v.edit_panel(pi, |p| p.shadow = on);
            }
        });
        group.add(&shadow);
        colour_and_opacity(tr!("Border"), tr!("Border opacity"), &p.border, |p| &mut p.border);
    }

    /// Material effect and its settings.
    fn panel_effect(self: &Rc<Self>, group: &adw::PreferencesGroup, pi: usize, p: &Panel) {
        // Material effect (drawn over the background: a few gradients).
        let labels: Vec<String> = Effect::ALL.iter().map(|e| e.label()).collect();
        let strings: Vec<&str> = labels.iter().map(String::as_str).collect();
        let effect = adw::ComboRow::builder()
            .title(tr!("Effect"))
            .subtitle(tr!(
                "Glossy highlight, glass edge, glowing border, or the blurred wallpaper behind the block"
            ))
            .model(&gtk::StringList::new(&strings))
            .selected(Effect::ALL.iter().position(|e| *e == p.effect).unwrap_or(0) as u32)
            .build();
        let weak = Rc::downgrade(self);
        effect.connect_selected_notify(move |row| {
            let chosen = Effect::ALL[(row.selected() as usize).min(Effect::ALL.len() - 1)];
            if let Some(v) = weak.upgrade() {
                v.edit_panel(pi, |p| {
                    p.effect = chosen;
                    // An opaque background would hide the glass.
                    if chosen == Effect::Frosted {
                        for colour in [&mut p.background, &mut p.background2] {
                            if layout::parse_rgba(colour)[3] > 0.5 && !colour.is_empty() {
                                let mut c = hex_rgba(colour);
                                c.set_alpha(0.4);
                                *colour = rgba_hex(&c);
                            }
                        }
                    }
                });
                v.rebuild_soon();
            }
        });
        group.add(&effect);
        if p.effect == Effect::Frosted {
            if self.backdrop.is_missing() {
                let row = adw::ActionRow::builder()
                    .title(tr!("Wallpaper not found"))
                    .subtitle(tr!(
                        "The block is simply transparent. Only the wallpaper of GNOME can be read for now."
                    ))
                    .build();
                row.add_prefix(&gtk::Image::from_icon_name("dialog-information-symbolic"));
                group.add(&row);
            }
            let slider = |title: String, max: u32, unit, value: u32, set: fn(&mut Panel, u32)| {
                let weak = Rc::downgrade(self);
                group.add(&slider_row(
                    title,
                    f64::from(max),
                    unit,
                    f64::from(value),
                    move |value| {
                        if let Some(v) = weak.upgrade() {
                            v.edit_panel(pi, |p| set(p, value as u32));
                        }
                    },
                ));
            };
            slider(tr!("Blur"), MAX_BLUR, "px", p.blur, |p, v| p.blur = v);
            slider(tr!("Saturation"), MAX_SATURATION, "%", p.saturation, |p, v| {
                p.saturation = v
            });
        }
        if p.effect != Effect::None {
            let weak = Rc::downgrade(self);
            let title = if p.effect == Effect::Frosted {
                tr!("Light on the edge")
            } else {
                tr!("Effect strength")
            };
            group.add(&opacity_row(title, p.effect_strength, move |s| {
                if let Some(v) = weak.upgrade() {
                    v.edit_panel(pi, |p| p.effect_strength = s);
                }
            }));
        }
    }

    /// Looks, and the size fitted to the elements.
    fn panel_actions(self: &Rc<Self>, group: &adw::PreferencesGroup, pi: usize) {
        let weak = Rc::downgrade(self);
        group.add(&Self::look_row(
            tr!("Look of the block"),
            tr!("The block and all its elements"),
            tr!("Apply"),
            move |look| {
                let Some(v) = weak.upgrade() else { return };
                v.edit_panel(pi, |p| {
                    look.apply_to_panel(p);
                    for e in &mut p.elements {
                        look.apply_to_element(e);
                    }
                });
                v.rebuild_soon();
            },
        ));
        let fit = gtk::Button::builder()
            .label(tr!("Fit"))
            .valign(gtk::Align::Center)
            .build();
        let row = adw::ActionRow::builder()
            .title(tr!("Fit the block to its elements"))
            .build();
        row.add_suffix(&fit);
        let weak = Rc::downgrade(self);
        fit.connect_clicked(move |_| {
            let Some(v) = weak.upgrade() else { return };
            let catalog = v.catalog.clone();
            v.edit_panel(pi, |p| p.fit(&catalog));
            v.rebuild();
        });
        group.add(&row);
    }
}
