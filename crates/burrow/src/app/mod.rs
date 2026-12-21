//! The app proper: `burrow` with no arguments runs this. The
//! developer modes keep `DevWindow` (see `main.rs`).

#[allow(clippy::module_inception)] // app/app.rs holds `App`
mod app;
pub(crate) mod click;
pub mod context_menu;
pub mod dialogs;
pub mod folder_popover;
pub mod follow;
pub mod launch;
pub mod list_page;
pub mod move_dialog;
pub mod paths;
pub mod preferences;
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

pub use app::{run, with_app};
