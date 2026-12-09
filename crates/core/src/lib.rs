//! Cœur de conky-studio.
//!
//! - [`theme`] : découverte et identification des thèmes conky installés
//! - [`backend`] : détection de l'environnement graphique (X11, Wayland layer-shell, XWayland/GNOME)
//! - [`process`] : lancement / arrêt / suivi des instances conky
//! - [`settings`] : réglages persistants de chaque widget

pub mod backend;
pub mod error;
pub mod process;
pub mod settings;
pub mod theme;

pub use error::{Error, Result};
