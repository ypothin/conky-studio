//! The window of a running widget, found in its log.

use crate::geometry::{self, Image, Rect, window_id_from_log};
use crate::theme::Theme;
use crate::{instances, runtime};

/// Current window of a theme's widget, from its log.
pub fn widget_window(theme: &Theme) -> Option<u32> {
    let log = std::fs::read_to_string(runtime::log_path(theme)).ok()?;
    window_id_from_log(&log)
}

/// Captures the content of a running theme's widget.
pub fn capture_widget(theme: &Theme) -> Option<Image> {
    if !instances::is_running(theme) {
        return None;
    }
    geometry::capture(widget_window(theme)?)
}

/// Current position and size of a theme's widget, if it is running.
pub fn widget_rect(theme: &Theme) -> Option<Rect> {
    if !instances::is_running(theme) {
        return None;
    }
    let log = std::fs::read_to_string(runtime::log_path(theme)).ok()?;
    geometry::window_rect(window_id_from_log(&log)?)
}
