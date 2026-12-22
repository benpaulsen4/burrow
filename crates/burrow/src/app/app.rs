//! Application lifecycle (VLT-03, VLT-04): startup, activation, quit, and
//! which window shows when.

use super::launch::launch_done;
use super::preferences::{Preferences, PrefsInit};
use super::vault::{GioEffects, Vault};
use super::welcome::{Welcome, WelcomeMsg, pick_folder};
use super::window::{add_toast, toast_overlay};
use crate::i18n::gettext;
use relm4::adw::prelude::*;
use relm4::gtk::{gio, glib};
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// The app's state: settings and whichever window is up. Reached from
/// anywhere on the main thread through [`with_app`].
pub struct App {
    pub settings: gio::Settings,
    welcome: Option<Controller<Welcome>>,
    /// The open vault; its windows hold the app open.
    vault: Option<Vault>,
    /// Vaults switched away from whose windows haven't all closed yet (a
    /// final save failed and the user kept the window): quit still covers
    /// them.
    retiring: Vec<Vault>,
    /// §12: the Preferences dialog, while it may be open.
    preferences: Option<Controller<Preferences>>,
    /// §12, THEME-03: the editor font rule, following the settings.
    _editor_font: Option<crate::editor::prefs::EditorFont>,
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
            _editor_font: crate::editor::prefs::EditorFont::install(&settings),
            settings,
            welcome: None,
            vault: None,
            retiring: Vec::new(),
            preferences: None,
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
        crate::hooks::after_welcome();
    }

    /// Open `root` as the vault and remember it (VLT-04): its windows
    /// restore, and then the welcome window, or the previous vault's windows,
    /// go. The new window appears first, so the app never has no window (it
    /// would quit).
    ///
    /// Leaving a vault saves every note first and asks about any that can't
    /// be saved (VLT-05, FILE-04), before the new vault opens: on Cancel the
    /// old vault stays as it was. That question is async, so a switch
    /// finishes later, from `switch_vault`. The new vault is scanned before
    /// the question, so a folder that can't be opened never costs the user
    /// an answer.
    pub fn open_vault(&mut self, root: PathBuf) {
        // Already open: reopening would replace its live state with a stale
        // scan and close its windows.
        if self.vault.as_ref().is_some_and(|v| v.root() == root) {
            return;
        }
        // A vault that is still closing (a window stayed open on a failed
        // save) is the same folder: show that window, so its note is settled
        // before the folder opens again, rather than open a second `Vault`
        // on the same files.
        if let Some(v) = self
            .retiring
            .iter()
            .find(|v| v.root() == root && v.has_windows())
        {
            v.present_any();
            return;
        }
        let vault = match Vault::open(root.clone(), self.settings.clone(), Rc::new(GioEffects)) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("burrow: can't open {}: {e}", root.display());
                self.show_missing(root);
                return;
            }
        };
        let Some(old) = self.vault.clone() else {
            self.switch_vault(vault);
            return;
        };
        glib::spawn_future_local(async move {
            // `false` is Cancel, or another confirmation is already open.
            if old.confirm_leave(None).await {
                with_app(|a| a.switch_vault(vault));
            }
        });
    }

    /// The switch itself, once the old vault (if any) has been settled.
    fn switch_vault(&mut self, vault: Vault) {
        crate::settings::remember_vault(&self.settings, &vault.root());
        // Before the windows: they ask whether the index is ready (VLT-07).
        vault.start_indexing();
        vault.restore_windows();
        vault.start_watching();
        crate::hooks::after_vault_open(&vault);
        self.retiring.retain(Vault::has_windows);
        // Its Vault page was the old vault's. Closed first: a window of the
        // old vault can stay (a failed save), and the dialog on it would
        // outlive its component.
        if let Some(ctl) = self.preferences.take() {
            ctl.widget().force_close();
        }
        if let Some(old) = self.vault.replace(vault) {
            old.close_all();
            self.retiring.push(old);
        }
        if let Some(ctl) = self.welcome.take() {
            ctl.widget().destroy();
        }
    }

    /// §12: the Preferences dialog over the active window, for the open
    /// vault. Shown again, not opened twice, while it is open.
    fn show_preferences(&mut self) {
        let Some(vault) = self.vault.clone() else {
            return;
        };
        // One dialog, app-wide. Ctrl+, again (in any window) brings the
        // window it is over forward, rather than moving or stacking it (§20).
        if let Some(ctl) = &self.preferences
            && let Some(root) = ctl.widget().root()
        {
            if let Some(w) = root.downcast_ref::<gtk::Window>() {
                w.present();
            }
            return;
        }
        let ctl = Preferences::builder()
            .launch(PrefsInit {
                settings: self.settings.clone(),
                vault,
            })
            .detach();
        ctl.widget()
            .present(relm4::main_application().active_window().as_ref());
        self.preferences = Some(ctl);
    }

    /// A toast where the user is looking: over Preferences while it is
    /// open, else on the active window.
    fn toast(&self, text: String) {
        if let Some(ctl) = &self.preferences
            && ctl.widget().root().is_some()
        {
            ctl.widget()
                .add_toast(adw::Toast::builder().title(text).use_markup(false).build());
        } else if let Some(toasts) = relm4::main_application()
            .active_window()
            .as_ref()
            .and_then(toast_overlay)
        {
            add_toast(&toasts, text);
        } else {
            eprintln!("burrow: no window to say: {text}");
        }
    }

    /// The open vault's folder, if one is open.
    pub fn vault_root(&self) -> Option<PathBuf> {
        self.vault.as_ref().map(Vault::root)
    }

    /// The welcome window with the "couldn't be found" banner.
    fn show_missing(&mut self, root: PathBuf) {
        match &self.welcome {
            Some(ctl) => {
                ctl.sender().send(WelcomeMsg::Missing(root)).ok();
            }
            None => self.show_welcome(Some(root)),
        }
    }

    /// Every window saves and closes; the application exits with the last
    /// one (so each window's save and `state.json` come first, VLT-04). A
    /// failed save is asked about first (FILE-04): Cancel keeps everything
    /// open.
    pub fn quit(&mut self) {
        self.retiring.retain(Vault::has_windows);
        let vaults: Vec<Vault> = self.vault.iter().chain(&self.retiring).cloned().collect();
        if vaults.is_empty() {
            self.finish_quit();
            return;
        }
        glib::spawn_future_local(async move {
            for vault in &vaults {
                // `false` is Cancel, or another confirmation is already open.
                if !vault.confirm_leave(None).await {
                    return;
                }
            }
            with_app(|a| a.finish_quit());
        });
    }

    fn finish_quit(&mut self) {
        if let Some(ctl) = self.welcome.take() {
            ctl.widget().destroy();
        }
        // The vaults stay in `retiring` until their windows have gone: a
        // window can stay open if a final save fails and the user cancels,
        // and Ctrl+Q must still reach it.
        self.retiring.extend(self.vault.take());
        for vault in &self.retiring {
            vault.close_all();
        }
    }
}

/// VLT-05: the vault switcher's actions. `open_vault` opens the new vault's
/// windows and then closes the old vault's (each saves first), so the switch
/// is "close everything, open the new vault's restored windows" (ruling).
/// It runs from an idle: it closes the window that asked.
fn switch_to(path: PathBuf) {
    glib::idle_add_local_once(move || with_app(|a| a.open_vault(path)));
}

fn vault_actions(app: &adw::Application) {
    let switch = gio::SimpleAction::new("switch-vault", Some(glib::VariantTy::STRING));
    switch.connect_activate(|_, target| {
        if let Some(p) = target.and_then(|t| t.get::<String>()) {
            switch_to(PathBuf::from(p));
        }
    });
    app.add_action(&switch);
    for (name, create) in [("open-folder", false), ("new-vault", true)] {
        let act = gio::SimpleAction::new(name, None);
        act.connect_activate(move |_, _| pick_folder(create, switch_to, |text| alert(&text)));
        app.add_action(&act);
    }
    let files = gio::SimpleAction::new("show-in-files", None);
    files.connect_activate(|_, _| {
        if let Some(root) = with_app(|a| a.vault_root()) {
            // NAV-02: a failure says so, as the window's Show in Files does.
            let done = launch_done("show the vault in Files".into(), || {
                with_app(|a| a.toast(gettext("Couldn’t open Files")));
            });
            gtk::FileLauncher::new(Some(&gio::File::for_path(root))).launch(
                relm4::main_application().active_window().as_ref(),
                gio::Cancellable::NONE,
                done,
            );
        }
    });
    app.add_action(&files);
}

/// An error with nowhere else to show: a small dialog over the active window.
fn alert(text: &str) {
    let dialog = adw::AlertDialog::builder().heading(text).build();
    dialog.add_response("close", &gettext("Close"));
    dialog.present(relm4::main_application().active_window().as_ref());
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

/// The accelerators the application sets (spec §14). The Keyboard Shortcuts
/// dialog lists each one; a unit test fails if one is missing there.
pub(super) const ACCELS: &[(&str, &[&str])] = &[
    ("app.quit", &["<Control>q"]),
    ("win.new-window", &["<Control><Shift>n"]),
    ("win.new-note", &["<Control>n"]),
    ("win.quick-switcher", &["<Control>o"]),
    ("win.search", &["<Control><Shift>f"]),
    // Ctrl+G and Ctrl+Shift+G are a window shortcut (ED-21).
    ("win.find", &["<Control>f"]),
    ("win.show-syntax", &["<Control>m"]),
    ("win.backlinks", &["<Control><Shift>b"]),
    ("win.toggle-sidebar", &["F9"]),
    ("window.close", &["<Control>w"]),
    ("win.shortcuts", &["<Control>question"]),
    ("app.preferences", &["<Control>comma"]),
];

/// Run the app. GApplication reads the command line: `--help`, `--version`.
pub fn run() -> gtk::glib::ExitCode {
    let app = relm4::main_adw_application();
    app.set_application_id(Some(crate::APP_ID));
    app.connect_startup(|app| {
        relm4::set_global_css(include_str!("../style.css"));
        // Run from the checkout: the icons sit in the source tree until
        // they are installed.
        if let Some(display) = gtk::gdk::Display::default() {
            crate::add_source_icons(&display);
        }
        APP.with(|a| *a.borrow_mut() = Some(App::new(crate::settings::settings())));
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(|_, _| with_app(|a| a.quit()));
        app.add_action(&quit);
        let about = gio::SimpleAction::new("about", None);
        about.connect_activate(|_, _| show_about());
        app.add_action(&about);
        let preferences = gio::SimpleAction::new("preferences", None);
        preferences.connect_activate(|_, _| with_app(|a| a.show_preferences()));
        app.add_action(&preferences);
        vault_actions(app);
        // Window actions (spec §14); each window defines them.
        for (action, accels) in ACCELS {
            app.set_accels_for_action(action, accels);
        }
    });
    // activate: the first launch, and every later `burrow` while this one
    // runs (GApplication forwards it over D-Bus; there is one instance).
    app.connect_activate(|app| {
        // The first window, not the active one: none may be active yet.
        if let Some(w) = app.windows().first() {
            w.present();
        } else {
            with_app(|a| a.start());
        }
    });
    app.set_version(env!("CARGO_PKG_VERSION"));
    // The whole command line: the app has no options of its own, so
    // GApplication answers `--help` and `--version` and rejects the rest.
    let args: Vec<String> = std::env::args().collect();
    app.run_with_args(&args)
}
