//! The welcome window (VLT-03, board F3), with VLT-04's error banner when
//! the last vault has gone.

use super::with_app;
use crate::i18n::{gettext, gettext_f};
use relm4::adw::prelude::*;
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::path::{Path, PathBuf};

pub struct Welcome {
    banner: adw::Banner,
}

#[derive(Debug)]
pub enum WelcomeMsg {
    /// "Create a Vault": choose where, make the folder, open it.
    Create,
    /// "Open Existing Folder…": choose a folder, open it.
    OpenExisting,
    /// A folder was chosen: open it as the vault (this window goes).
    Chosen(PathBuf),
    /// A vault folder can't be found: say so in the banner.
    Missing(PathBuf),
    /// Something else went wrong: show this text in the banner.
    Error(String),
}

impl Welcome {
    fn show_error(&self, text: &str) {
        self.banner.set_title(text);
        self.banner.set_revealed(true);
    }
}

/// Where the "Create a Vault" chooser starts: `~/Documents`, else home.
fn documents_dir() -> PathBuf {
    gtk::glib::user_special_dir(gtk::glib::UserDirectory::Documents)
        .filter(|d| d.is_dir())
        .unwrap_or_else(gtk::glib::home_dir)
}

/// Ask for a folder and hand it to `on_chosen`. A dismissed dialog stays
/// silent; any other failure goes to `on_error` with the text to show.
///
/// `create` is the "Create a Vault" flavour: a save dialog that starts in
/// `~/Documents` suggesting a new `Notes` folder (a folder chooser can't offer
/// one, and would let Create turn `~/Documents` itself into the vault). The
/// chosen name is made as a folder. The vault switcher (VLT-05) uses it too.
pub fn pick_folder(
    create: bool,
    on_chosen: impl FnOnce(PathBuf) + 'static,
    on_error: impl FnOnce(String) + 'static,
) {
    let dialog = gtk::FileDialog::builder().modal(true).build();
    if create {
        dialog.set_title(&gettext("Create a Vault"));
        dialog.set_accept_label(Some(&gettext("Create")));
        dialog.set_initial_folder(Some(&gtk::gio::File::for_path(documents_dir())));
        dialog.set_initial_name(Some(&gettext("Notes")));
    } else {
        dialog.set_title(&gettext("Open Existing Folder…"));
    }
    let window = relm4::main_application().active_window();
    let done = move |r: Result<gtk::gio::File, gtk::glib::Error>| {
        let file = match r {
            Ok(f) => f,
            Err(e) if e.matches(gtk::DialogError::Dismissed) => return,
            Err(e) => {
                eprintln!("burrow: folder chooser failed: {e}");
                on_error(gettext("Couldn't open the folder chooser."));
                return;
            }
        };
        let Some(path) = file.path() else { return };
        if create && let Err(e) = std::fs::create_dir_all(&path) {
            eprintln!("burrow: can't create {}: {e}", path.display());
            on_error(gettext_f(
                "Couldn't create the folder at {path}.",
                &[("path", &path.to_string_lossy())],
            ));
            return;
        }
        on_chosen(path);
    };
    if create {
        dialog.save(window.as_ref(), None::<&gtk::gio::Cancellable>, done);
    } else {
        dialog.select_folder(window.as_ref(), None::<&gtk::gio::Cancellable>, done);
    }
}

/// Ask for a folder, then send `Chosen`; failures show in the banner.
fn choose_folder(sender: &ComponentSender<Welcome>, create: bool) {
    let (s, e) = (sender.clone(), sender.clone());
    pick_folder(
        create,
        move |p| s.input(WelcomeMsg::Chosen(p)),
        move |text| e.input(WelcomeMsg::Error(text)),
    );
}

impl SimpleComponent for Welcome {
    /// The vault folder that couldn't be found, if the app launched because
    /// of that.
    type Init = Option<PathBuf>;
    type Input = WelcomeMsg;
    type Output = ();
    type Root = adw::ApplicationWindow;
    type Widgets = ();

    fn init_root() -> Self::Root {
        adw::ApplicationWindow::builder()
            .default_width(720)
            .default_height(560)
            .title(gettext("Burrow"))
            .build()
    }

    fn init(
        missing: Option<PathBuf>,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let create = gtk::Button::builder()
            .label(gettext("Create a Vault"))
            .css_classes(["pill", "suggested-action"])
            .build();
        let open = gtk::Button::builder()
            .label(gettext("Open Existing Folder…"))
            .css_classes(["pill"])
            .build();
        let s = sender.clone();
        create.connect_clicked(move |_| s.input(WelcomeMsg::Create));
        let s = sender.clone();
        open.connect_clicked(move |_| s.input(WelcomeMsg::OpenExisting));
        let buttons = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .halign(gtk::Align::Center)
            .width_request(220)
            .build();
        buttons.append(&create);
        buttons.append(&open);
        // Laid out by hand rather than as an AdwStatusPage: F3 sets the title
        // and the two-line description closer together than the page does.
        let icon = gtk::Image::builder()
            .icon_name(crate::APP_ID)
            .pixel_size(128)
            .build();
        let title = gtk::Label::builder()
            .label(gettext("Welcome to Burrow"))
            .css_classes(["title-1"])
            .margin_top(12)
            .build();
        let description = gtk::Label::builder()
            .label(gettext(
                "Plain Markdown notes in a folder you own. Start a new vault, or open an existing one, even from Obsidian.",
            ))
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["welcome-description"])
            .margin_top(12)
            .margin_bottom(24)
            .build();
        let description = adw::Clamp::builder()
            .maximum_size(430)
            .tightening_threshold(430)
            .child(&description)
            .build();
        let page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .valign(gtk::Align::Center)
            .vexpand(true)
            .margin_start(24)
            .margin_end(24)
            .margin_bottom(20)
            .build();
        page.append(&icon);
        page.append(&title);
        page.append(&description);
        page.append(&buttons);
        let banner = adw::Banner::builder().css_classes(["error"]).build();
        let model = Welcome {
            banner: banner.clone(),
        };
        if let Some(p) = missing {
            sender.input(WelcomeMsg::Missing(p));
        }
        let tv = adw::ToolbarView::new();
        // F3's header carries only the close button.
        tv.add_top_bar(
            &adw::HeaderBar::builder()
                .show_title(false)
                .css_classes(["flat"])
                .build(),
        );
        tv.add_top_bar(&banner);
        tv.set_content(Some(&page));
        root.set_content(Some(&tv));
        ComponentParts { model, widgets: () }
    }

    fn update(&mut self, msg: WelcomeMsg, sender: ComponentSender<Self>) {
        match msg {
            WelcomeMsg::Create => choose_folder(&sender, true),
            WelcomeMsg::OpenExisting => choose_folder(&sender, false),
            WelcomeMsg::Chosen(p) => {
                if !Path::new(&p).is_dir() {
                    sender.input(WelcomeMsg::Missing(p));
                    return;
                }
                // From an idle: open_vault destroys this window, and that
                // mustn't happen inside this component's own update.
                gtk::glib::idle_add_local_once(move || with_app(|a| a.open_vault(p)));
            }
            WelcomeMsg::Error(text) => self.show_error(&text),
            WelcomeMsg::Missing(p) => self.show_error(&gettext_f(
                "The vault at {path} couldn't be found.",
                &[("path", &p.to_string_lossy())],
            )),
        }
    }
}
