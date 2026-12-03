//! The app proper (milestone 3): `burrow` with no arguments runs this. The
//! developer modes keep `DevWindow` (see `main.rs`).

#[allow(clippy::module_inception)] // the brief's layout: app/app.rs holds App
mod app;
pub mod context_menu;
pub mod dialogs;
pub mod folder_popover;
pub mod follow;
pub mod move_dialog;
pub mod preferences;
pub mod probe;
pub mod quick_switcher;
pub mod search_service;
pub mod search_view;
pub mod shortcuts;
pub mod sidebar;
pub mod suggest;
pub mod switcher;
pub mod tag_view;
pub mod vault;
pub mod vault_index;
pub mod welcome;
pub mod window;

#[allow(unused_imports)] // later tasks name `App`
pub use app::{App, run, with_app};
