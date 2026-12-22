//! The developer modes (`burrow --dev-open FILE`, `--bench`, `--nav`,
//! `--fidelity`, `--bindings`), behind the `dev` feature (spec §17): the
//! headless fidelity and benchmark harness and its test tools.

pub mod a11y;
pub mod args;
pub mod attach;
pub mod bench;
pub mod bindings;
pub mod callout;
pub mod code;
pub mod fidelity;
pub mod harness;
pub mod insert_menu;
pub mod layout;
pub mod leak_probe;
pub mod nav;
pub mod pickers;
pub mod popovers;
pub mod prefs;
pub mod spell;
pub mod tables;
pub mod window;
pub mod writing;
