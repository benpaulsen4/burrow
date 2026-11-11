//! The app proper (milestone 3): `burrow` with no arguments runs this. The
//! developer modes keep `DevWindow` (see `main.rs`).

#[allow(clippy::module_inception)] // the brief's layout: app/app.rs holds App
mod app;
pub mod welcome;

#[allow(unused_imports)] // Task 7 names `App`
pub use app::{App, run, with_app};
