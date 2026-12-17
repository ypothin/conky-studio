//! Properties of the widget frame.

use super::*;

impl LayoutView {
    pub(in crate::layout_view) fn frame_group(self: &Rc<Self>) -> adw::PreferencesGroup {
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
