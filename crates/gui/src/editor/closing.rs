//! Saving, leaving and copying the theme being edited.

use super::*;

impl Editor {
    pub(super) fn save(&self) {
        if self.read_only || !self.is_modified() {
            return;
        }
        let text = self.text();
        let layout = self.layout_view.layout.borrow().clone();
        let result = match self.session.borrow_mut().as_mut() {
            Some(session) => {
                let with_layout = !layout.is_empty() || session.saved_layout.is_some();
                session.save(&text, with_layout.then_some(&layout), &self.catalog)
            }
            None => return,
        };
        match result {
            Ok(None) => self.toast(&tr!("Theme saved")),
            Ok(Some(e)) => self.toast(&tr!("Theme saved, but the previous version was not kept: {}", e)),
            Err(e) => self.toast(&tr!("Not saved: {}", e)),
        }
        self.update_title();
    }

    /// Goes back to the gallery, or closes the window with `quit`; asks first
    /// if there are unsaved changes.
    pub(super) fn request_close(self: &Rc<Self>, quit: bool) {
        if self.is_modified() && !self.read_only {
            self.confirm_close(quit);
        } else {
            self.close(quit);
        }
    }

    pub(super) fn close(&self, quit: bool) {
        if self.closed.replace(true) {
            return;
        }
        self.finish();
        self.window.set_title(Some("conky studio"));
        if quit {
            self.window.close();
        } else {
            self.nav.pop();
        }
        if let Some(handler) = self.window_handler.take() {
            self.window.disconnect(handler);
        }
        self.keep.take();
    }

    pub(super) fn confirm_close(self: &Rc<Self>, quit: bool) {
        let dialog = adw::AlertDialog::new(
            Some(&tr!("Save the changes?")),
            Some(&tr!("Unsaved changes will be lost.")),
        );
        dialog.add_response("cancel", &tr!("Cancel"));
        dialog.add_response("discard", &tr!("Discard"));
        dialog.add_response("save", &tr!("Save"));
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            let Some(ed) = weak.upgrade() else { return };
            match response {
                "save" => {
                    ed.save();
                    if ed.is_modified() {
                        return; // failed: stay open
                    }
                }
                "discard" => {}
                _ => return,
            }
            ed.close(quit);
        });
        dialog.present(Some(&self.window));
    }

    /// Closes the session (stops the working copy, restarts the widget).
    pub(super) fn finish(&self) {
        let Some(session) = self.session.borrow_mut().take() else {
            return;
        };
        let callbacks = self.callbacks.clone();
        // The application waits for the preview to stop before quitting.
        let hold = gtk::gio::Application::default().map(|app| app.hold());
        spawn(
            move || session.close(),
            move |res| {
                drop(hold);
                if let Err(e) = res {
                    (callbacks.toast)(&tr!("Error: {}", e));
                }
                (callbacks.closed)();
            },
        );
    }

    /// Editable copy of the theme, then the editor reopened on the copy with the
    /// current text.
    pub(super) fn make_copy(self: &Rc<Self>) {
        let Some(theme) = self.theme() else { return };
        let text = self.text();
        let weak = Rc::downgrade(self);
        spawn(
            move || editor::editable_copy(&theme),
            move |res| {
                let Some(ed) = weak.upgrade() else { return };
                match res {
                    Ok(copy) => {
                        let callbacks = ed.callbacks.clone();
                        (callbacks.copied)();
                        ed.close(false);
                        open(&ed.window, &ed.nav, copy, Some(text), callbacks);
                    }
                    Err(e) => ed.toast(&tr!("Copy failed: {}", e)),
                }
            },
        );
    }
}
