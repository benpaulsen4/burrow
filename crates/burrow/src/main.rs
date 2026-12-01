//! Burrow: a native GNOME notes app for plain Markdown vaults.
//!
//! `burrow` with no arguments runs the app (milestone 3). The developer
//! modes (`burrow --dev-open FILE`, `--fidelity`, ... see `dev::args`) run the
//! single-file `DevWindow`.

mod app;
mod dev;
mod editor;
mod i18n;
mod note_header;
mod popover_anchor;
mod properties;
mod settings;

use relm4::prelude::*;

pub const APP_ID: &str = "tech.benpaulsen.Burrow";

/// Burrow's own icons (`data/icons`), while they sit in the source tree:
/// a build run from the checkout (the app and the developer modes alike).
/// An installed build finds them in the hicolor theme, and the source path
/// isn't there (milestone 9's Flatpak installs them).
pub fn add_source_icons(display: &relm4::gtk::gdk::Display) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/icons");
    if std::path::Path::new(dir).is_dir() {
        relm4::gtk::IconTheme::for_display(display).add_search_path(dir);
    }
}

fn main() -> relm4::gtk::glib::ExitCode {
    i18n::init();
    if std::env::args().len() == 1 {
        return app::run();
    }
    let args = match dev::args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("burrow: {e}\n{}", dev::args::USAGE);
            std::process::exit(2);
        }
    };
    let app = RelmApp::new(APP_ID).with_args(Vec::new());
    // A dev run must never hand itself to a running Burrow over D-Bus (it
    // would just activate that one and exit).
    app.allow_multiple_instances(true);
    relm4::set_global_css(include_str!("style.css"));
    app.run::<dev::window::DevWindow>(args);
    relm4::gtk::glib::ExitCode::SUCCESS
}
