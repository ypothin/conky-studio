//! Styles of an element: bars, graphs, gauges, colours by level.

use super::*;

impl LayoutView {
    /// Styles of the element: only those that apply to it.
    pub(in crate::layout_view) fn style_group(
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
}
