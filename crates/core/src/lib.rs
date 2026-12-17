//! Core of conky-studio.
//!
//! - [`theme`]: discovery and identification of installed conky themes
//! - [`theme_config`]: reading a theme's settings (without running it)
//! - [`backend`]: graphical environment detection (X11, Wayland layer-shell, XWayland/GNOME)
//! - [`process`]: starting / stopping / tracking conky instances
//! - [`settings`]: persistent settings of each widget
//! - [`convert`]: conversion of 1.9 configs to the Lua syntax
//! - [`import`]: secure theme import (archives, folders, files)
//! - [`manager`]: high-level operations (start / update / stop / restore)
//! - [`autostart`]: restarting the widgets when the session opens
//! - [`glass`]: the blurred wallpaper behind the frosted blocks
//! - [`variables`]: conky variables and system information to insert in texts

// A library does not write to the console and does not panic on `unwrap`:
// errors and warnings go back to the caller.
#![warn(clippy::print_stdout, clippy::print_stderr)]
#![cfg_attr(not(test), warn(clippy::unwrap_used, clippy::expect_used))]

pub mod autostart;
pub mod backend;
pub mod blocks;
pub mod convert;
pub mod editor;
pub mod error;
pub(crate) mod font_metrics;
pub mod geometry;
pub mod glass;
pub mod history;
pub mod i18n;
pub mod import;
pub mod layout;
pub mod manager;
pub mod paths;
pub mod preview;
pub mod process;
pub mod settings;
pub mod style;
pub mod templates;
pub mod text_import;
pub mod theme;
pub mod theme_config;
pub mod variables;

pub use error::{Error, Result};
