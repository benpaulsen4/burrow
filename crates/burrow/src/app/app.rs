//! Application lifecycle (VLT-03, VLT-04): startup, activation, quit, and
//! which window shows when.

use super::welcome::Welcome;
use crate::i18n::{gettext, gettext_f};
use relm4::adw::prelude::*;
use relm4::gtk::gio;
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

/// The app's state: settings and whichever window is up. Reached from
/// anywhere on the main thread through [`with_app`].
pub struct App {
    pub settings: gio::Settings,
    welcome: Option<Controller<Welcome>>,
    /// The open vault's folder. Task 7 replaces this and `placeholder` with
    /// the vault service and its note windows.
    vault_root: Option<PathBuf>,
    placeholder: Option<adw::ApplicationWindow>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Run `f` on the app state. Don't nest calls (a `BorrowMutError`): widget
/// callbacks are fine, since they run from the main loop.
///
/// Panics before `startup` has installed the state.
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| {
        f(a.borrow_mut()
            .as_mut()
            .expect("App not installed (before startup)"))
    })
}

impl App {
    fn new(settings: gio::Settings) -> Self {
        App {
            settings,
            welcome: None,
            vault_root: None,
            placeholder: None,
        }
    }

    /// VLT-03/04: open the last vault, or the welcome window (with an error
    /// banner when the last vault's folder is gone).
    pub fn start(&mut self) {
        match crate::settings::last_vault(&self.settings) {
            Some(root) if root.is_dir() => self.open_vault(root),
            Some(root) => self.show_welcome(Some(root)),
            None => self.show_welcome(None),
        }
    }

    fn show_welcome(&mut self, missing: Option<PathBuf>) {
        let ctl = Welcome::builder().launch(missing).detach();
        let window = ctl.widget().clone();
        relm4::main_application().add_window(&window);
        self.welcome = Some(ctl);
        window.present();
    }

    /// Open `root` as the vault and remember it. The new window appears
    /// before the welcome window goes, so the app never has no window (it
    /// would quit).
    ///
    /// Until Task 7 the "vault window" is a placeholder.
    pub fn open_vault(&mut self, root: PathBuf) {
        crate::settings::remember_vault(&self.settings, &root);
        let window = placeholder_window(&root);
        relm4::main_application().add_window(&window);
        window.present();
        self.vault_root = Some(root);
        if let Some(old) = self.placeholder.replace(window) {
            old.destroy();
        }
        if let Some(ctl) = self.welcome.take() {
            ctl.widget().destroy();
        }
    }

    /// Close every window; the application exits with the last one.
    pub fn quit(&mut self) {
        if let Some(ctl) = self.welcome.take() {
            ctl.widget().destroy();
        }
        if let Some(w) = self.placeholder.take() {
            w.destroy();
        }
        self.vault_root = None;
        relm4::main_application().quit();
    }
}

/// Stand-in for the note window until Task 7: names the vault.
fn placeholder_window(root: &Path) -> adw::ApplicationWindow {
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let page = adw::StatusPage::builder()
        .icon_name("folder-documents-symbolic")
        .title(gettext_f("Vault “{name}”", &[("name", &name)]))
        .description(root.to_string_lossy())
        .build();
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::new());
    tv.set_content(Some(&page));
    adw::ApplicationWindow::builder()
        .default_width(900)
        .default_height(640)
        .title(gettext("Burrow"))
        .content(&tv)
        .build()
}

/// The About dialog (spec §15), over the active window.
fn show_about() {
    let dialog = adw::AboutDialog::builder()
        .application_name(gettext("Burrow"))
        .application_icon(crate::APP_ID)
        .developer_name("Ben Paulsen")
        .developers(["Ben Paulsen"])
        .version(env!("CARGO_PKG_VERSION"))
        .license_type(gtk::License::Gpl30)
        .comments(gettext(
            "A native GNOME notes app for plain Markdown vaults",
        ))
        .build();
    dialog.present(relm4::main_application().active_window().as_ref());
}

/// Run the app (`burrow` with no arguments).
pub fn run() -> gtk::glib::ExitCode {
    let app = relm4::main_adw_application();
    app.set_application_id(Some(crate::APP_ID));
    app.connect_startup(|app| {
        relm4::set_global_css(include_str!("../style.css"));
        // Dev builds: the icon sits in the source tree until it is installed.
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::IconTheme::for_display(&display)
                .add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/icons"));
        }
        APP.with(|a| *a.borrow_mut() = Some(App::new(crate::settings::settings())));
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(|_, _| with_app(|a| a.quit()));
        app.add_action(&quit);
        let about = gio::SimpleAction::new("about", None);
        about.connect_activate(|_, _| show_about());
        app.add_action(&about);
        app.set_accels_for_action("app.quit", &["<Control>q"]);
    });
    // activate: the first launch, and every later `burrow` while this one
    // runs (GApplication forwards it over D-Bus; there is one instance).
    app.connect_activate(|app| {
        if let Some(w) = app.active_window() {
            w.present();
        } else {
            with_app(|a| a.start());
        }
    });
    // Only argv[0]: GApplication must not parse Burrow's own options.
    let argv0: Vec<String> = std::env::args().take(1).collect();
    app.run_with_args(&argv0)
}
