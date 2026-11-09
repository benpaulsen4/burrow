//! Burrow: a native GNOME notes app for plain Markdown vaults.
//!
//! Milestone 2 runs the live editor on a single file through developer
//! modes (`burrow --dev-open FILE`, see `dev::args`). Milestone 3 brings the
//! vault and sidebar.

mod dev;
mod editor;
mod note_header;

use relm4::prelude::*;

pub const APP_ID: &str = "tech.benpaulsen.Burrow";

fn main() {
    let args = match dev::args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("burrow: {e}\n{}", dev::args::USAGE);
            std::process::exit(2);
        }
    };
    let app = RelmApp::new(APP_ID).with_args(Vec::new());
    relm4::set_global_css(include_str!("style.css"));
    app.run::<dev::window::DevWindow>(args);
}
