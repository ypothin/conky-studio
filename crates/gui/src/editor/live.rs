//! The widget that follows each change: preview on the desktop, errors of conky.

use super::*;

/// Wait after the last keystroke before sending the text to the widget.
const LIVE_DELAY: Duration = Duration::from_millis(500);
/// Wait after a block move before updating the widget.
const LAYOUT_DELAY: Duration = Duration::from_millis(250);
/// Time given to conky to reload before reading its log.
const LOG_DELAY: Duration = Duration::from_millis(1500);

impl Editor {
    /// The layout changed: widget updated after a short pause.
    pub(super) fn layout_changed(self: &Rc<Self>) {
        self.update_title();
        let weak = Rc::downgrade(self);
        debounce(&self.layout_pending, LAYOUT_DELAY, move || {
            if let Some(ed) = weak.upgrade() {
                ed.apply_layout();
            }
        });
    }

    /// Wires the layout into the config (if needed) and sends it to the widget.
    pub(super) fn apply_layout(self: &Rc<Self>) {
        let Some(script) = self.session.borrow().as_ref().map(|s| s.layout_script().to_owned()) else {
            return;
        };
        let mut config_changed = false;
        if !self.layout_view.layout.borrow().is_empty() {
            let text = self.text();
            let attached = layout::attach(&text, &mut self.layout_view.layout.borrow_mut(), &script);
            match attached {
                Ok(new) if new != text => {
                    self.buffer.begin_user_action();
                    self.buffer.set_text(&new);
                    self.buffer.end_user_action();
                    config_changed = true;
                }
                Ok(_) => {}
                Err(e) => self.toast(&e.to_string()),
            }
        }
        let result = self
            .session
            .borrow()
            .as_ref()
            .map(|s| s.update_layout(&self.layout_view.layout.borrow(), &self.catalog));
        if let Some(Err(e)) = result {
            self.toast(&tr!("Error: {}", e));
        }
        if config_changed {
            self.push_live();
        }
        self.update_title();
    }

    /// Sends the text to the widget after a pause in typing.
    pub(super) fn schedule_live(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        debounce(&self.live_pending, LIVE_DELAY, move || {
            if let Some(ed) = weak.upgrade() {
                ed.push_live();
            }
        });
    }

    pub(super) fn push_live(self: &Rc<Self>) {
        let text = self.text();
        let result = match self.session.borrow().as_ref() {
            Some(session) => session.update(&text),
            None => return,
        };
        match result {
            Err(e) if e.line > 0 => self.show_banner(
                &tr!("Syntax error, line {}: {}", e.line, e.message),
                Some(tr!("Go to the line")),
                BannerAction::GoToLine(e.line),
            ),
            Err(e) => self.show_banner(&e.message, None, BannerAction::None),
            Ok(()) => {
                self.hide_banner();
                // What conky says about it, once reloaded.
                let weak = Rc::downgrade(self);
                glib::timeout_add_local_once(LOG_DELAY, move || {
                    if let Some(ed) = weak.upgrade() {
                        ed.check_widget();
                    }
                });
            }
        }
    }

    /// Starts or stops the preview on the desktop (in the background:
    /// stopping the theme's own widget can take a moment).
    pub(super) fn set_preview(self: &Rc<Self>, on: bool) {
        let Some(mut session) = self.session.borrow_mut().take() else {
            return;
        };
        self.preview.set_sensitive(false);
        let weak = Rc::downgrade(self);
        spawn(
            move || {
                let result = if on {
                    session.start_preview()
                } else {
                    session.stop_preview()
                };
                (session, result)
            },
            move |(session, result)| {
                let ed = weak.upgrade().filter(|ed| !ed.closed.get());
                let Some(ed) = ed else {
                    // Editor closed meanwhile: close the session all the same.
                    spawn(move || session.close(), |_| {});
                    return;
                };
                *ed.session.borrow_mut() = Some(session);
                ed.preview.set_sensitive(true);
                match result {
                    Err(e) => {
                        ed.toast(&tr!("Error: {}", e));
                        if on {
                            ed.preview.set_active(false);
                        }
                    }
                    Ok(()) if on => {
                        // Changes made meanwhile reach the working copy.
                        ed.push_live();
                        ed.apply_layout();
                    }
                    Ok(()) => ed.hide_banner(),
                }
            },
        );
    }

    pub(super) fn check_widget(&self) {
        if !self.preview.is_active() {
            return;
        }
        let (running, problems) = match self.session.borrow().as_ref() {
            Some(s) => (s.is_running(), s.log_problems()),
            None => return,
        };
        if !running {
            let reason = problems.last().cloned().unwrap_or_default();
            self.show_banner(
                &tr!("The widget stopped: {}", reason),
                Some(tr!("Restart")),
                BannerAction::Restart,
            );
        } else if let Some(problem) = problems.last() {
            self.show_banner(&tr!("conky: {}", problem), None, BannerAction::None);
        }
    }
}
