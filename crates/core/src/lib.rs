//! Cœur de conky-studio.
//!
//! - [`theme`] : découverte et identification des thèmes conky installés
//! - [`theme_config`] : lecture (sans exécution) des réglages d'un thème
//! - [`backend`] : détection de l'environnement graphique (X11, Wayland layer-shell, XWayland/GNOME)
//! - [`process`] : lancement / arrêt / suivi des instances conky
//! - [`settings`] : réglages persistants de chaque widget
//! - [`convert`] : conversion des configs 1.9 vers la syntaxe Lua
//! - [`import`] : import sécurisé de thèmes (archives, dossiers, fichiers)
//! - [`manager`] : opérations de haut niveau (start / update / stop / restore)
//! - [`autostart`] : relance des widgets à l'ouverture de session

// Une bibliothèque n'écrit pas sur la console et ne panique pas sur un `unwrap` :
// les erreurs et avertissements remontent à l'appelant.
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

pub use error::{Error, Result};
