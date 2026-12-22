//! Burrow: a native GNOME notes app for plain Markdown vaults.
//!
//! `burrow` runs the app. The developer modes (`burrow --dev-open FILE`,
//! `--fidelity`, ... see `dev::args`) run the single-file `DevWindow`, and
//! exist only in builds with the `dev` feature.

mod app;
#[cfg(feature = "dev")]
mod dev;
mod editor;
mod entry;
mod hooks;
mod i18n;
mod note_header;
mod popover_anchor;
mod properties;
mod settings;
mod ui;

#[cfg(feature = "dev")]
use relm4::prelude::*;

pub const APP_ID: &str = "tech.benpaulsen.Burrow";

/// Burrow's own icons (`data/icons`), while they sit in the source tree:
/// a build run from the checkout (the app and the developer modes alike).
/// An installed build finds them in the hicolor theme (`make install` puts
/// them there), and the source path isn't there.
pub fn add_source_icons(display: &relm4::gtk::gdk::Display) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/icons");
    if std::path::Path::new(dir).is_dir() {
        relm4::gtk::IconTheme::for_display(display).add_search_path(dir);
    }
}

fn main() -> relm4::gtk::glib::ExitCode {
    i18n::init();
    match route(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Route::App => app::run(),
        #[cfg(feature = "dev")]
        Route::Dev => run_dev(),
    }
}

/// Where a command line goes.
enum Route {
    /// The app: GApplication reads the arguments (`--help`, `--version`).
    App,
    /// A developer mode (`dev` builds only).
    #[cfg(feature = "dev")]
    Dev,
}

/// `args` excludes argv[0]. Only a recognised developer mode flag, first,
/// starts the harness; everything else is GApplication's.
fn route(args: &[String]) -> Route {
    #[cfg(feature = "dev")]
    if args.first().is_some_and(|a| dev::args::is_mode_flag(a)) {
        return Route::Dev;
    }
    let _ = args;
    Route::App
}

/// The developer modes: `burrow --dev-open FILE`, `--fidelity`, ...
#[cfg(feature = "dev")]
fn run_dev() -> relm4::gtk::glib::ExitCode {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn r(args: &[&str]) -> Route {
        route(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn only_dev_flags_route_to_the_harness() {
        assert!(matches!(r(&[]), Route::App));
        assert!(matches!(r(&["--help"]), Route::App));
        assert!(matches!(r(&["--version"]), Route::App));
        #[cfg(feature = "dev")]
        assert!(matches!(r(&["--fidelity", "x.md"]), Route::Dev));
    }

    /// Every test that needs GTK runs from this one, since GTK can be
    /// initialised on one thread only; and only where there is a display
    /// (the Xvfb container, `tools/xvfb/`).
    #[test]
    fn widgets_with_a_display() {
        if relm4::adw::init().is_err() {
            burrow_core::fixture::skip_test("GTK needs a display");
            return;
        }
        app::sidebar::tests::with_display();
        properties::tests::with_display();
    }
}
