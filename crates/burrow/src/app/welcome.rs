//! The welcome window (VLT-03, board F3), with VLT-04's error banner when
//! the last vault has gone.

use super::with_app;
use crate::i18n::{gettext, gettext_f};
use relm4::adw::prelude::*;
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::path::{Path, PathBuf};

pub struct Welcome {
    /// The banner text; the banner shows while this is set.
    error: Option<String>,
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
    fn show_error(&mut self, text: &str) {
        self.error = Some(text.to_string());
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
                on_error(gettext("Couldn’t open the folder chooser."));
                return;
            }
        };
        let Some(path) = file.path() else { return };
        if create && let Err(e) = std::fs::create_dir_all(&path) {
            eprintln!("burrow: can't create {}: {e}", path.display());
            on_error(gettext_f(
                "Couldn’t create the folder at {path}.",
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

#[relm4::component(pub)]
impl SimpleComponent for Welcome {
    /// The vault folder that couldn't be found, if the app launched because
    /// of that.
    type Init = Option<PathBuf>;
    type Input = WelcomeMsg;
    type Output = ();

    view! {
        adw::ApplicationWindow {
            set_default_width: 720,
            set_default_height: 560,
            set_title: Some(&gettext("Burrow")),

            adw::ToolbarView {
                // F3's header carries only the close button.
                add_top_bar = &adw::HeaderBar {
                    set_show_title: false,
                    add_css_class: "flat",
                },
                add_top_bar = &adw::Banner {
                    add_css_class: "error",
                    #[watch]
                    set_title: model.error.as_deref().unwrap_or(""),
                    #[watch]
                    set_revealed: model.error.is_some(),
                },

                // Laid out by hand rather than as an AdwStatusPage: F3 sets
                // the title and the two-line description closer together than
                // the page does.
                #[wrap(Some)]
                set_content = &gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    set_valign: gtk::Align::Center,
                    set_vexpand: true,
                    set_margin_start: 24,
                    set_margin_end: 24,
                    set_margin_bottom: 20,

                    gtk::Image {
                        set_icon_name: Some(crate::APP_ID),
                        set_pixel_size: 128,
                    },
                    gtk::Label {
                        set_label: &gettext("Welcome to Burrow"),
                        add_css_class: "title-1",
                        set_margin_top: 12,
                    },
                    adw::Clamp {
                        set_maximum_size: 430,
                        set_tightening_threshold: 430,
                        #[wrap(Some)]
                        set_child = &gtk::Label {
                            set_label: &gettext(
                                "Plain Markdown notes in a folder you own. Start a new vault, or open an existing one, even from Obsidian.",
                            ),
                            set_wrap: true,
                            set_justify: gtk::Justification::Center,
                            add_css_class: "welcome-description",
                            set_margin_top: 12,
                            set_margin_bottom: 24,
                        },
                    },
                    gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_spacing: 12,
                        set_halign: gtk::Align::Center,
                        set_width_request: 220,

                        gtk::Button {
                            set_label: &gettext("Create a Vault"),
                            add_css_class: "pill",
                            add_css_class: "suggested-action",
                            connect_clicked => WelcomeMsg::Create,
                        },
                        gtk::Button {
                            set_label: &gettext("Open Existing Folder…"),
                            add_css_class: "pill",
                            connect_clicked => WelcomeMsg::OpenExisting,
                        },
                    },
                },
            },
        }
    }

    fn init(
        missing: Option<PathBuf>,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let model = Welcome { error: None };
        let widgets = view_output!();
        if let Some(p) = missing {
            sender.input(WelcomeMsg::Missing(p));
        }
        ComponentParts { model, widgets }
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
                "The vault at {path} couldn’t be found.",
                &[("path", &p.to_string_lossy())],
            )),
        }
    }
}
