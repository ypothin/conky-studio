//! Properties panel: widget frame, selected block or element,
//! styles and looks, adding blocks and elements.

use super::*;
use conky_studio_core::looks;

impl LayoutView {
    pub(super) fn convert_group(convert: Rc<dyn Fn()>) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::builder()
            .title(tr!("Theme content"))
            .description(tr!(
                "This theme draws its content with conky text. Convert it into elements you can move and edit here: texts, bars, graphs and images. Its variables and scripts keep working; the original config is kept as a .bak copy."
            ))
            .build();
        let button = gtk::Button::builder()
            .label(tr!("Convert into elements"))
            .valign(gtk::Align::Center)
            .css_classes(["suggested-action"])
            .build();
        button.connect_clicked(move |_| convert());
        let row = adw::ActionRow::builder()
            .title(tr!("Make the theme editable"))
            .subtitle(tr!("Positions are estimated: check them, then save"))
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("view-grid-symbolic"));
        row.add_suffix(&button);
        group.add(&row);
        group
    }

    pub(super) fn spin(title: &str, min: f64, max: f64, value: f64) -> adw::SpinRow {
        let row = adw::SpinRow::with_range(min, max, 1.0);
        row.set_title(title);
        row.set_value(value);
        row
    }

    /// "Copy", "Paste" and "Remove" buttons in a group header.
    pub(super) fn header_buttons(self: &Rc<Self>, sel: Sel, extra: Option<gtk::Button>) -> gtk::Box {
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        if let Some(b) = extra {
            buttons.append(&b);
        }
        let copy = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text(tr!("Copy (Ctrl+C); Ctrl+D duplicates"))
            .css_classes(["flat"])
            .build();
        let paste = gtk::Button::builder()
            .icon_name("edit-paste-symbolic")
            .tooltip_text(tr!("Paste (Ctrl+V): an element goes below the selected one"))
            .css_classes(["flat"])
            .sensitive(Self::can_paste())
            .build();
        let del = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text(tr!("Remove (Delete)"))
            .css_classes(["flat"])
            .build();
        let weak = Rc::downgrade(self);
        let p = paste.clone();
        copy.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.copy(sel);
                p.set_sensitive(true);
            }
        });
        let weak = Rc::downgrade(self);
        paste.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.paste();
            }
        });
        let weak = Rc::downgrade(self);
        del.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.remove(sel);
            }
        });
        buttons.append(&copy);
        buttons.append(&paste);
        buttons.append(&del);
        buttons
    }

    pub(super) fn colour_row(title: String, current: &str, set: impl Fn(String) + 'static) -> adw::ActionRow {
        let row = adw::ActionRow::builder().title(title).build();
        let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(true).build()));
        button.set_rgba(&hex_rgba(current));
        button.set_valign(gtk::Align::Center);
        button.connect_rgba_notify(move |b| set(rgba_hex(&b.rgba())));
        row.add_suffix(&button);
        row
    }

    pub(super) fn panel_group(self: &Rc<Self>, pi: usize) -> Option<adw::PreferencesGroup> {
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
            slider(tr!("Blur"), style::MAX_BLUR, "px", p.blur, |p, v| p.blur = v);
            slider(tr!("Saturation"), style::MAX_SATURATION, "%", p.saturation, |p, v| {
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
        Some(group)
    }

    pub(super) fn element_group(self: &Rc<Self>, pi: usize, ei: usize) -> Vec<adw::PreferencesGroup> {
        self.element_groups(pi, ei).unwrap_or_default()
    }

    pub(super) fn element_groups(self: &Rc<Self>, pi: usize, ei: usize) -> Option<Vec<adw::PreferencesGroup>> {
        let (panel_name, p) = {
            let l = self.layout.borrow();
            let panel = l.panels.get(pi)?;
            (panel.name.clone(), panel.elements.get(ei)?.clone())
        };
        let block = self.block(&p.kind)?.clone();
        let group = adw::PreferencesGroup::builder()
            .title(block.title.as_str())
            .description(tr!("In “{}”; positions are relative to the block.", panel_name))
            .build();
        let parent = gtk::Button::builder()
            .icon_name("go-up-symbolic")
            .tooltip_text(tr!("Select its block"))
            .css_classes(["flat"])
            .build();
        let weak = Rc::downgrade(self);
        parent.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.select(Some(Sel::Panel(pi)));
            }
        });
        group.set_header_suffix(Some(&self.header_buttons(Sel::Element(pi, ei), Some(parent))));

        let num = |title: String, min: f64, max: f64, value: f64, set: fn(&mut Placed, f64)| {
            let row = Self::spin(&title, min, max, value);
            let weak = Rc::downgrade(self);
            row.connect_value_notify(move |r| {
                let value = r.value();
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |p| set(p, value));
                }
            });
            group.add(&row);
        };
        num(tr!("Position X"), 0.0, 8000.0, f64::from(p.x), |p, v| p.x = v as i32);
        num(tr!("Position Y"), 0.0, 8000.0, f64::from(p.y), |p, v| p.y = v as i32);
        num(tr!("Width"), 40.0, 8000.0, f64::from(p.width), |p, v| {
            p.width = v as u32
        });
        let weak = Rc::downgrade(self);
        group.add(&center_row(tr!("Center in the block"), move |h, vert| {
            if let Some(v) = weak.upgrade() {
                v.center(Sel::Element(pi, ei), h, vert);
            }
        }));
        let weak = Rc::downgrade(self);
        group.add(&fractions_row(
            tr!("Width in the block"),
            Some(tr!("Inside its 10 px margins")),
            move |f| {
                let Some(v) = weak.upgrade() else { return };
                let Some(pw) = v
                    .layout
                    .borrow()
                    .panels
                    .get(pi)
                    .map(|p| i32::try_from(p.width).unwrap_or(0))
                else {
                    return;
                };
                let inner = f64::from((pw - 20).max(40));
                v.edit_element(pi, ei, |e| {
                    e.width = (inner * f).floor().max(40.0) as u32;
                    let right = (pw - 10 - e.width as i32).max(0);
                    e.x = e.x.clamp(10.min(right), right.max(10.min(right)));
                });
                v.rebuild();
            },
        ));
        let weak = Rc::downgrade(self);
        group.add(&scale_row(
            tr!("Text, bars and gauges together; keys + and −, or drag the corner handle"),
            move |f| {
                if let Some(v) = weak.upgrade() {
                    v.scale(Sel::Element(pi, ei), f);
                }
            },
        ));
        num(tr!("Text size (pixels)"), 6.0, 200.0, p.size, |p, v| p.size = v);

        let font_row = adw::ActionRow::builder().title(tr!("Font")).build();
        let dialog = gtk::FontDialogButton::new(Some(gtk::FontDialog::new()));
        dialog.set_level(gtk::FontLevel::Family);
        dialog.set_valign(gtk::Align::Center);
        dialog.set_font_desc(&pango::FontDescription::from_string(&p.font));
        let weak = Rc::downgrade(self);
        dialog.connect_font_desc_notify(move |b| {
            let Some(family) = b.font_desc().and_then(|d| d.family()) else {
                return;
            };
            if let Some(v) = weak.upgrade() {
                v.edit_element(pi, ei, |p| p.font = family.to_string());
            }
        });
        font_row.add_suffix(&dialog);
        group.add(&font_row);

        let colour = |title: String, current: &str, set: fn(&mut Placed, String)| {
            let weak = Rc::downgrade(self);
            group.add(&Self::colour_row(title, current, move |c| {
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |p| set(p, c));
                }
            }));
        };
        colour(tr!("Value color"), &p.colour, |p, c| p.colour = c);
        colour(tr!("Label color"), &p.label_colour, |p, c| p.label_colour = c);
        colour(tr!("Bars and lines color"), &p.accent, |p, c| p.accent = c);

        let align = adw::SwitchRow::builder()
            .title(tr!("Values aligned right"))
            .active(p.align_right)
            .build();
        let weak = Rc::downgrade(self);
        align.connect_active_notify(move |s| {
            let on = s.is_active();
            if let Some(v) = weak.upgrade() {
                v.edit_element(pi, ei, |p| p.align_right = on);
            }
        });
        group.add(&align);

        let values = p.values(&block);
        for option in &block.options {
            let id = option.id;
            let current = values.get(id).cloned().unwrap_or_else(|| option.default.clone());
            let weak = Rc::downgrade(self);
            let set = move |value: OptValue| {
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |p| p.set_value(id, value));
                }
            };
            match (&option.kind, current) {
                (OptKind::Choice(choices), OptValue::Choice(cur)) => {
                    let labels: Vec<&str> = choices.iter().map(|(_, l)| l.as_str()).collect();
                    let combo = adw::ComboRow::builder()
                        .title(option.label.as_str())
                        .model(&gtk::StringList::new(&labels))
                        .selected(choices.iter().position(|(v, _)| *v == cur).unwrap_or(0) as u32)
                        .build();
                    let choices = choices.clone();
                    combo.connect_selected_notify(move |c| {
                        if let Some((v, _)) = choices.get(c.selected() as usize) {
                            set(OptValue::Choice(v.clone()));
                        }
                    });
                    group.add(&combo);
                }
                (OptKind::Bool, OptValue::Bool(cur)) => {
                    let row = adw::SwitchRow::builder()
                        .title(option.label.as_str())
                        .active(cur)
                        .build();
                    row.connect_active_notify(move |s| set(OptValue::Bool(s.is_active())));
                    group.add(&row);
                }
                (OptKind::Text, OptValue::Text(cur)) => {
                    let row = adw::EntryRow::builder()
                        .title(option.label.as_str())
                        .text(cur.as_str())
                        .build();
                    row.connect_changed(move |e| set(OptValue::Text(e.text().to_string())));
                    // Variables inserted where the cursor is.
                    let entry = row.downgrade();
                    row.add_suffix(&crate::variables::button(move |expr| {
                        if let Some(row) = entry.upgrade() {
                            let mut pos = row.position();
                            row.insert_text(expr, &mut pos);
                            row.set_position(pos);
                        }
                    }));
                    group.add(&row);
                }
                (OptKind::Number { min, max }, OptValue::Number(cur)) => {
                    let row = Self::spin(&option.label, *min as f64, *max as f64, cur as f64);
                    row.connect_value_notify(move |s| set(OptValue::Number(s.value().round() as i64)));
                    group.add(&row);
                }
                _ => {}
            }
        }
        let mut groups = vec![group];
        groups.extend(self.style_group(pi, ei, &p, &block));
        Some(groups)
    }

    /// Rebuilds the panel a little later (not during the signal of a
    /// control it is about to destroy).
    pub(super) fn rebuild_soon(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        crate::window::debounce(&self.rebuild_pending, std::time::Duration::from_millis(60), move || {
            if let Some(v) = weak.upgrade() {
                v.rebuild();
            }
        });
    }

    /// Drop-down list of looks with an apply button.
    pub(super) fn look_row(
        title: String,
        subtitle: String,
        button: String,
        apply: impl Fn(&looks::Look) + 'static,
    ) -> adw::ActionRow {
        let looks = looks::looks();
        let names: Vec<&str> = looks.iter().map(|l| l.name.as_str()).collect();
        let dropdown = gtk::DropDown::from_strings(&names);
        dropdown.set_valign(gtk::Align::Center);
        let go = gtk::Button::builder().label(button).valign(gtk::Align::Center).build();
        let row = adw::ActionRow::builder().title(title).subtitle(subtitle).build();
        row.add_suffix(&dropdown);
        row.add_suffix(&go);
        go.connect_clicked(move |_| {
            if let Some(look) = looks.get(dropdown.selected() as usize) {
                apply(look);
            }
        });
        row
    }

    /// Styles of the element: only those that apply to it.
    pub(super) fn style_group(
        self: &Rc<Self>,
        pi: usize,
        ei: usize,
        p: &Placed,
        block: &Block,
    ) -> Option<adw::PreferencesGroup> {
        let items = block.items(&p.values(block));
        let has_bar = items.iter().any(|i| matches!(i, blocks::Item::Bar { .. }));
        let has_graph = items.iter().any(|i| matches!(i, blocks::Item::Graph { .. }));
        let has_ring = items.iter().any(|i| matches!(i, blocks::Item::Ring(_)));
        let has_dial = items
            .iter()
            .any(|i| matches!(i, blocks::Item::Dial(_) | blocks::Item::Calendar(_)));
        let group = adw::PreferencesGroup::builder().title(tr!("Style")).build();

        let weak = Rc::downgrade(self);
        group.add(&Self::look_row(
            tr!("Look"),
            tr!("Colors and styles in one click"),
            tr!("Apply"),
            move |look| {
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| look.apply_to_element(e));
                    v.rebuild_soon();
                }
            },
        ));
        if !(has_bar || has_graph || has_ring || has_dial) {
            return Some(group);
        }

        let st = p.style.clone();
        let weak = Rc::downgrade(self);
        group.add(&Self::colour_row(
            tr!("Second color (gradients)"),
            &st.accent2,
            move |c| {
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| e.style.accent2 = c);
                }
            },
        ));

        // List of styles: (labels, selection, apply).
        let combo = |title: String, labels: Vec<String>, selected: usize, set: SetIndex| {
            let strings: Vec<&str> = labels.iter().map(String::as_str).collect();
            let row = adw::ComboRow::builder()
                .title(title)
                .model(&gtk::StringList::new(&strings))
                .selected(selected as u32)
                .build();
            let weak = Rc::downgrade(self);
            row.connect_selected_notify(move |r| {
                let i = r.selected() as usize;
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| set(e, i));
                    v.rebuild_soon();
                }
            });
            group.add(&row);
        };
        let spin = |title: String, min: f64, max: f64, value: f64, set: fn(&mut Placed, f64)| {
            let row = Self::spin(&title, min, max, value);
            let weak = Rc::downgrade(self);
            row.connect_value_notify(move |r| {
                let value = r.value();
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| set(e, value));
                }
            });
            group.add(&row);
        };

        if has_bar {
            combo(
                tr!("Bars"),
                BarStyle::ALL.iter().map(|b| b.label()).collect(),
                BarStyle::ALL.iter().position(|b| *b == st.bar).unwrap_or(0),
                Box::new(|e, i| e.style.bar = BarStyle::ALL[i.min(BarStyle::ALL.len() - 1)]),
            );
            spin(tr!("Bar height (0: automatic)"), 0.0, 60.0, st.bar_height, |e, v| {
                e.style.bar_height = v
            });
        }
        if has_graph {
            combo(
                tr!("Graphs"),
                GraphStyle::ALL.iter().map(|g| g.label()).collect(),
                GraphStyle::ALL.iter().position(|g| *g == st.graph).unwrap_or(0),
                Box::new(|e, i| e.style.graph = GraphStyle::ALL[i.min(GraphStyle::ALL.len() - 1)]),
            );
            spin(
                tr!("Graph height (0: automatic)"),
                0.0,
                400.0,
                st.graph_height,
                |e, v| e.style.graph_height = v,
            );
        }
        if has_ring {
            combo(
                tr!("Gauge"),
                RingStyle::ALL.iter().map(|r| r.label()).collect(),
                RingStyle::ALL.iter().position(|r| *r == st.ring).unwrap_or(0),
                Box::new(|e, i| e.style.ring = RingStyle::ALL[i.min(RingStyle::ALL.len() - 1)]),
            );
        }
        if (has_bar && st.bar == BarStyle::Segments) || (has_ring && st.ring == RingStyle::Segments) {
            spin(tr!("Number of segments"), 2.0, 100.0, f64::from(st.segments), |e, v| {
                e.style.segments = v as u32
            });
        }

        let switch = |title: String, subtitle: String, active: bool, set: fn(&mut Placed, bool), rebuild: bool| {
            let row = adw::SwitchRow::builder()
                .title(title)
                .subtitle(subtitle)
                .active(active)
                .build();
            let weak = Rc::downgrade(self);
            row.connect_active_notify(move |r| {
                let on = r.is_active();
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| set(e, on));
                    if rebuild {
                        v.rebuild_soon();
                    }
                }
            });
            group.add(&row);
        };
        switch(
            tr!("Glow"),
            tr!("A soft halo around bars, graphs and gauges"),
            st.glow,
            |e, on| e.style.glow = on,
            false,
        );
        if has_bar || has_ring || has_dial {
            switch(
                tr!("Glossy highlight"),
                tr!("A light reflection on bars and gauges"),
                st.gloss,
                |e, on| e.style.gloss = on,
                false,
            );
        }
        if !(has_bar || has_graph || has_ring) {
            return Some(group);
        }
        switch(
            tr!("Color by level"),
            tr!("Warning, then alert color above the thresholds"),
            st.levels,
            |e, on| e.style.levels = on,
            true,
        );
        if st.levels {
            spin(tr!("Warning above (%)"), 0.0, 100.0, st.warn_at, |e, v| {
                e.style.warn_at = v
            });
            let weak = Rc::downgrade(self);
            group.add(&Self::colour_row(tr!("Warning color"), &st.warn, move |c| {
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| e.style.warn = c);
                }
            }));
            spin(tr!("Alert above (%)"), 0.0, 100.0, st.crit_at, |e, v| {
                e.style.crit_at = v
            });
            let weak = Rc::downgrade(self);
            group.add(&Self::colour_row(tr!("Alert color"), &st.crit, move |c| {
                if let Some(v) = weak.upgrade() {
                    v.edit_element(pi, ei, |e| e.style.crit = c);
                }
            }));
        }
        Some(group)
    }

    pub(super) fn frame_group(self: &Rc<Self>) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::builder()
            .title(tr!("Widget frame"))
            .description(tr!(
                "Drag blocks and elements with the mouse. Arrow keys move the selection by one pixel, Delete removes it."
            ))
            .build();
        let (w, h) = {
            let l = self.layout.borrow();
            (l.width, l.height)
        };
        for (title, value, is_width) in [(tr!("Width"), w, true), (tr!("Height"), h, false)] {
            let row = Self::spin(&title, 50.0, 8000.0, f64::from(value));
            let weak = Rc::downgrade(self);
            row.connect_value_notify(move |r| {
                let Some(v) = weak.upgrade() else { return };
                {
                    let mut l = v.layout.borrow_mut();
                    if is_width {
                        l.width = r.value() as u32;
                    } else {
                        l.height = r.value() as u32;
                    }
                }
                v.constrain(false);
                v.changed();
            });
            group.add(&row);
        }
        if let Some((sw, sh, margin)) = (self.screen)() {
            for is_width in [true, false] {
                let (title, size) = if is_width {
                    (tr!("Screen width"), sw)
                } else {
                    (tr!("Screen height"), sh)
                };
                let weak = Rc::downgrade(self);
                group.add(&fractions_row(title, Some(tr!("{} px usable", size)), move |f| {
                    let Some(v) = weak.upgrade() else { return };
                    {
                        let mut l = v.layout.borrow_mut();
                        let value = layout::frame_size(size, f, margin);
                        if is_width {
                            l.width = value;
                        } else {
                            l.height = value;
                        }
                    }
                    v.constrain(true);
                    v.changed();
                    v.rebuild();
                }));
            }
            let full = gtk::Button::builder()
                .label(tr!("Full screen"))
                .valign(gtk::Align::Center)
                .build();
            let row = adw::ActionRow::builder()
                .title(tr!("Whole screen"))
                .subtitle(tr!("Fills the usable area of the screen (below the top bar) and places the widget in its top-left corner"))
                .build();
            row.add_suffix(&full);
            let weak = Rc::downgrade(self);
            full.connect_clicked(move |_| {
                let Some(v) = weak.upgrade() else { return };
                {
                    let mut l = v.layout.borrow_mut();
                    l.width = layout::frame_size(sw, 1.0, margin);
                    l.height = layout::frame_size(sh, 1.0, margin);
                }
                v.constrain(true);
                v.changed();
                (v.place_top_left)();
                v.rebuild();
            });
            group.add(&row);
        }
        let weak = Rc::downgrade(self);
        group.add(&Self::look_row(
            tr!("Look of the whole layout"),
            tr!("Blocks and all their elements"),
            tr!("Apply"),
            move |look| {
                let Some(v) = weak.upgrade() else { return };
                for p in &mut v.layout.borrow_mut().panels {
                    look.apply_to_panel(p);
                    for e in &mut p.elements {
                        look.apply_to_element(e);
                    }
                }
                v.changed();
                v.rebuild_soon();
            },
        ));
        let fit = gtk::Button::builder()
            .label(tr!("Fit"))
            .valign(gtk::Align::Center)
            .build();
        let row = adw::ActionRow::builder()
            .title(tr!("Fit the frame to the blocks"))
            .build();
        row.add_suffix(&fit);
        let weak = Rc::downgrade(self);
        fit.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.fit_frame();
            }
        });
        group.add(&row);
        group
    }
}
