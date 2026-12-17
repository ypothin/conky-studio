//! Free layout in the widget window: **blocks** (frames with a
//! background, border and rounded corners) placed in the widget, each containing
//! **elements** (CPU, memory…) placed inside the block.
//!
//! The layout is saved next to the config (`<config>.layout.toml`)
//! and drawn by a generated script (`<config>.layout.lua`, loaded with
//! `lua_load` and called by `lua_draw_hook_post`). The geometry of the elements
//! is computed here, only once: the editor preview and the script
//! therefore place everything at the same spots.

mod edit;
mod files;
mod frosts;
mod geometry;
mod history;
mod lua;
mod model;

pub use edit::{Clip, Drag, Guide, Scaled, Sel};
pub use files::{HOOK, attach, load, lua_file_name, save, toml_file, window_margin};
pub use frosts::{frosts, frosts_of};
pub use geometry::*;
pub use history::History;
pub use lua::render_lua;
pub use model::*;

#[cfg(test)]
mod tests;
