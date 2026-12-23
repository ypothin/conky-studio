//! Core of conky-studio.
//!
//! The modules, from the bottom up. None depends, even indirectly, on one that
//! uses it (checked by `tests/modules.rs`).
//!
//! - Basics: [`i18n`], [`error`], `files` (safe writing), [`config`] (text of a
//!   conky config), [`geometry`] (screens and X windows), [`machine`] (what the
//!   computer offers)
//! - Themes: [`theme`] (discovery), [`runtime`] (temporary files), [`backend`]
//!   (X11, layer-shell, XWayland/GNOME), [`theme_config`] (reading the settings of a
//!   theme without running it), [`placement`] (position, screens), [`settings`], [`paths`], [`convert`] (from 1.9)
//! - Layouts: [`variables`], [`blocks`] (catalog of elements), [`style`], [`layout`],
//!   [`looks`], [`text_import`] (from a `conky.text`), [`templates`]
//! - Widgets: [`instances`] (running conkys), [`window`] (their windows), [`glass`]
//!   (blurred wallpaper), [`process`] (starting conky), [`autostart`]
//! - Operations: [`import`], [`history`], [`preview`], [`editor`] (a theme being
//!   edited), [`manager`] (start, update, stop, restore)

// A library does not write to the console and does not panic on `unwrap`:
// errors and warnings go back to the caller.
#![warn(clippy::print_stdout, clippy::print_stderr)]
#![cfg_attr(not(test), warn(clippy::unwrap_used, clippy::expect_used))]

pub mod autostart;
pub mod backend;
pub mod blocks;
pub mod config;
pub mod convert;
pub mod editor;
pub mod error;
pub(crate) mod files;
pub(crate) mod font_metrics;
pub mod geometry;
pub mod glass;
pub mod history;
pub mod i18n;
pub mod import;
pub mod instances;
pub mod layout;
pub mod looks;
pub mod machine;
pub mod manager;
pub mod paths;
pub mod placement;
pub mod preview;
pub mod process;
pub mod runtime;
pub mod settings;
pub mod style;
pub mod templates;
pub mod text_import;
pub mod theme;
pub mod theme_config;
pub mod variables;
pub mod window;

pub use error::{Error, Result};
