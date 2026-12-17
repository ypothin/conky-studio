//! Properties of an element: position, text, and the options of its kind.

use super::*;

impl LayoutView {
    pub(in crate::layout_view) fn element_group(self: &Rc<Self>, pi: usize, ei: usize) -> Vec<adw::PreferencesGroup> {
        self.element_groups(pi, ei).unwrap_or_default()
    }

    fn element_groups(self: &Rc<Self>, pi: usize, ei: usize) -> Option<Vec<adw::PreferencesGroup>> {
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

        self.element_place(&group, (pi, ei), &p);
        self.element_text(&group, (pi, ei), &p);
        self.element_options(&group, (pi, ei), &p, &block);
        let mut groups = vec![group];
        groups.extend(self.style_group(pi, ei, &p, &block));
        Some(groups)
    }

    /// Position and size.
    fn element_place(self: &Rc<Self>, group: &adw::PreferencesGroup, (pi, ei): (usize, usize), p: &Placed) {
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
    }

    /// Font, colours, alignment.
    fn element_text(self: &Rc<Self>, group: &adw::PreferencesGroup, (pi, ei): (usize, usize), p: &Placed) {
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
    }

    /// Options of its kind, as the catalog describes them.
    fn element_options(
        self: &Rc<Self>,
        group: &adw::PreferencesGroup,
        (pi, ei): (usize, usize),
        p: &Placed,
        block: &Block,
    ) {
        let values = p.values(block);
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
    }
}
