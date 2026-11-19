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
mod properties;
mod settings;

use relm4::prelude::*;

pub const APP_ID: &str = "tech.benpaulsen.Burrow";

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
