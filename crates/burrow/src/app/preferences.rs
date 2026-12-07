//! The Preferences dialog (spec §12, boards F1, F2): an `AdwPreferencesDialog`
//! with an Editor page (app-wide, GSettings) and a Vault page (this vault's
//! `.burrow/settings.json`). Every change applies at once to every open
//! window (§20, "Decided while planning milestone 8").
//!
//! - **Editor:** the rows are bound to their GSettings keys. Editors follow
//!   Line Width themselves (`LiveEditor::follow_preferences`), the font
//!   through one CSS rule (`editor::prefs::EditorFont`) and Spell Check
//!   through libspelling's adapter (`editor::spell`). Show Markdown Syntax
//!   is what new windows start with; open windows keep their own (Ctrl+M).
//! - **Vault:** each change goes through `Vault::set_settings`, which writes
//!   the file atomically. A new attachment folder goes to the shared tree,
//!   and a change to the property types is sent to the vault's windows
//!   (`PropertyTypesChanged`). Nothing else is sent: new notes and
//!   attachments read the settings when they are made.

use super::vault::Vault;
use crate::editor::prefs;
use crate::i18n::gettext;
use burrow_core::attach::{self, FolderError};
use burrow_core::vault::state::{NewNotesIn, VaultSettings};
use relm4::adw::prelude::*;
use relm4::gtk::{gio, glib, pango};
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::path::{Path, PathBuf};

pub struct Preferences {
    /// The app's settings (GSettings).
    settings: gio::Settings,
    vault: Vault,
    /// The vault's settings as saved.
    stored: VaultSettings,
    /// ED-18: Obsidian's attachment folder, when `.obsidian/app.json` sets
    /// a usable one: it is in force, so the row shows it and can't change it.
    obsidian_folder: Option<String>,
    /// Keeps Use System Font's subtitle current with the system font; the
    /// GTK settings outlive the dialog, so it is disconnected on drop.
    font_name_handler: Option<(gtk::Settings, glib::SignalHandlerId)>,
}

impl Drop for Preferences {
    fn drop(&mut self) {
        if let Some((s, h)) = self.font_name_handler.take() {
            s.disconnect(h);
        }
    }
}

pub struct PrefsInit {
    /// The app's settings (GSettings).
    pub settings: gio::Settings,
    pub vault: Vault,
}

#[derive(Debug)]
pub enum PrefsMsg {
    /// Editor Font was activated: ask for a font.
    ChooseFont,
    /// A font was chosen (also the fidelity checks').
    FontChosen(pango::FontDescription),
    /// Create New Notes In: the list's position.
    NewNotesIn(u32),
    /// Attachment Folder was activated: ask for a folder.
    ChooseAttachmentFolder,
    /// A folder was chosen for attachments (also the fidelity checks').
    AttachmentFolderChosen(PathBuf),
    UseObsidianTypes(bool),
}

/// Create New Notes In's choices, in the list's order.
const NEW_NOTES_IN: [NewNotesIn; 2] = [NewNotesIn::CurrentFolder, NewNotesIn::VaultRoot];

/// A path for showing: the home folder as `~` (board F2).
fn display_path(path: &Path) -> String {
    let home = glib::home_dir();
    match path.strip_prefix(&home) {
        Ok(rel) if rel.as_os_str().is_empty() => "~".into(),
        Ok(rel) => format!("~/{}", rel.display()),
        Err(_) => path.display().to_string(),
    }
}

/// A path as the file system names it, symlinks resolved, so a vault opened
/// through a symlink still contains the folders chosen in it.
fn resolved(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

impl Preferences {
    fn new_notes_index(&self) -> u32 {
        NEW_NOTES_IN
            .iter()
            .position(|n| *n == self.stored.new_notes_in)
            .unwrap_or(0) as u32
    }

    /// The attachment folder in force, as the row shows it.
    fn attachment_label(&self) -> String {
        let folder = self
            .obsidian_folder
            .clone()
            .unwrap_or_else(|| self.stored.attachment_folder.clone());
        // An empty setting is the vault's own folder (ED-18), Obsidian's `/`.
        if folder.trim().is_empty() {
            "/".into()
        } else {
            folder
        }
    }

    fn attachment_subtitle(&self) -> String {
        if self.obsidian_folder.is_some() {
            gettext("Set in Obsidian’s settings")
        } else {
            gettext("Pasted and dropped files are saved here")
        }
    }

    /// Save `new` as the vault's settings. If that fails the dialog goes
    /// back to what is saved, and says so.
    fn apply(&mut self, new: VaultSettings, root: &adw::PreferencesDialog) {
        match self.vault.set_settings(new.clone()) {
            Ok(()) => self.stored = new,
            Err(e) => {
                eprintln!("burrow: can't save the vault settings: {e}");
                root.add_toast(adw::Toast::new(&gettext(
                    "Couldn’t save the vault settings",
                )));
            }
        }
    }

    /// The font chooser for Editor Font, on the font in use. Family, face
    /// and size are chosen; the size is the body's (§20).
    fn choose_font(&self, root: &adw::PreferencesDialog, sender: &ComponentSender<Self>) {
        let dialog = gtk::FontDialog::builder()
            .title(gettext("Editor Font"))
            .modal(true)
            .build();
        let window = root.root().and_downcast::<gtk::Window>();
        let current = prefs::current_font(&self.settings);
        let s = sender.clone();
        dialog.choose_font(
            window.as_ref(),
            Some(&current),
            None::<&gio::Cancellable>,
            move |r| match r {
                Ok(desc) => {
                    s.input_sender().send(PrefsMsg::FontChosen(desc)).ok();
                }
                Err(e) if e.matches(gtk::DialogError::Dismissed) => {}
                Err(e) => eprintln!("burrow: font chooser failed: {e}"),
            },
        );
    }

    /// The folder chooser for Attachment Folder, starting in the folder in
    /// force (or the vault's, if it isn't there yet).
    fn choose_folder(&self, root: &adw::PreferencesDialog, sender: &ComponentSender<Self>) {
        let vault_root = self.vault.root();
        let current = attach::folder_for(
            &vault_root,
            &vault_root.join("note.md"),
            &self.stored.attachment_folder,
            None,
        );
        let start = if current.is_dir() {
            current
        } else {
            vault_root
        };
        let dialog = gtk::FileDialog::builder()
            .title(gettext("Attachment Folder"))
            .modal(true)
            .initial_folder(&gio::File::for_path(start))
            .build();
        let window = root.root().and_downcast::<gtk::Window>();
        let s = sender.clone();
        dialog.select_folder(
            window.as_ref(),
            None::<&gio::Cancellable>,
            move |r| match r {
                Ok(file) => {
                    if let Some(path) = file.path() {
                        s.input_sender()
                            .send(PrefsMsg::AttachmentFolderChosen(path))
                            .ok();
                    }
                }
                Err(e) if e.matches(gtk::DialogError::Dismissed) => {}
                Err(e) => eprintln!("burrow: folder chooser failed: {e}"),
            },
        );
    }
}

#[relm4::component(pub)]
impl Component for Preferences {
    type Init = PrefsInit;
    type Input = PrefsMsg;
    type Output = ();
    type CommandOutput = ();

    view! {
        adw::PreferencesDialog {
            set_search_enabled: false,
            // Board F1's size; both pages keep it.
            set_content_width: 660,
            set_content_height: 700,

            add = &adw::PreferencesPage {
                set_title: &gettext("Editor"),
                set_icon_name: Some("format-justify-left-symbolic"),

                add = &adw::PreferencesGroup {
                    set_title: &gettext("Font"),

                    #[name = "use_system_font"]
                    add = &adw::SwitchRow {
                        set_title: &gettext("Use System Font"),
                        set_subtitle: &prefs::system_font().to_string(),
                    },
                    // Drawn as F1: the font in use and a chevron. The row
                    // opens GTK's font chooser.
                    #[name = "font_row"]
                    add = &adw::ActionRow {
                        set_title: &gettext("Editor Font"),
                        set_activatable: true,
                        connect_activated => PrefsMsg::ChooseFont,

                        #[name = "font_label"]
                        add_suffix = &gtk::Label {
                            set_ellipsize: pango::EllipsizeMode::End,
                            add_css_class: "dim-label",
                        },
                        add_suffix = &gtk::Image {
                            set_icon_name: Some("go-next-symbolic"),
                        },
                    },
                },
                add = &adw::PreferencesGroup {
                    set_title: &gettext("Layout"),

                    #[name = "line_width"]
                    add = &adw::ComboRow {
                        set_title: &gettext("Line Width"),
                        set_subtitle: &gettext("How wide the text column can grow"),
                        set_model: Some(&line_widths),
                    },
                },
                add = &adw::PreferencesGroup {
                    set_title: &gettext("Writing"),

                    #[name = "spell_check"]
                    add = &adw::SwitchRow {
                        set_title: &gettext("Spell Check"),
                    },
                    #[name = "show_syntax"]
                    add = &adw::SwitchRow {
                        set_title: &gettext("Show Markdown Syntax"),
                        set_subtitle: &gettext("Always show formatting marks such as ** and [[ ]]"),
                    },
                },
            },

            add = &adw::PreferencesPage {
                set_title: &gettext("Vault"),
                set_icon_name: Some("folder-symbolic"),

                add = &adw::PreferencesGroup {
                    set_title: &gettext("Location"),

                    // Read-only: another folder is Open Folder as Vault… (§20).
                    #[name = "location"]
                    add = &adw::ActionRow {
                        set_title: &display_path(&model.vault.root()),
                        set_use_markup: false,
                        set_subtitle: &gettext("The folder this vault lives in"),

                        add_suffix = &gtk::Button {
                            set_label: &gettext("Show in Files"),
                            set_valign: gtk::Align::Center,
                            set_action_name: Some("app.show-in-files"),
                        },
                    },
                },
                add = &adw::PreferencesGroup {
                    set_title: &gettext("New Notes"),

                    #[name = "new_notes"]
                    add = &adw::ComboRow {
                        set_title: &gettext("Create New Notes In"),
                        set_model: Some(&gtk::StringList::new(&[
                            &gettext("Current Folder"),
                            &gettext("Vault Root"),
                        ])),
                        #[watch]
                        #[block_signal(new_notes_changed)]
                        set_selected: model.new_notes_index(),
                        connect_selected_notify[sender] => move |row| {
                            sender.input_sender().send(PrefsMsg::NewNotesIn(row.selected())).ok();
                        } @new_notes_changed,
                    },
                },
                add = &adw::PreferencesGroup {
                    set_title: &gettext("Attachments"),

                    #[name = "attachment_folder"]
                    add = &adw::ActionRow {
                        set_title: &gettext("Attachment Folder"),
                        set_activatable: true,
                        #[watch]
                        set_subtitle: &model.attachment_subtitle(),
                        #[watch]
                        set_sensitive: model.obsidian_folder.is_none(),
                        connect_activated => PrefsMsg::ChooseAttachmentFolder,

                        #[name = "attachment_label"]
                        add_suffix = &gtk::Label {
                            add_css_class: "monospace",
                            set_ellipsize: pango::EllipsizeMode::Start,
                            #[watch]
                            set_label: &model.attachment_label(),
                        },
                        add_suffix = &gtk::Image {
                            set_icon_name: Some("go-next-symbolic"),
                        },
                    },
                },
                add = &adw::PreferencesGroup {
                    set_title: &gettext("Compatibility"),

                    #[name = "obsidian_types"]
                    add = &adw::SwitchRow {
                        set_title: &gettext("Use Obsidian Property Types"),
                        set_subtitle: &gettext("Read and save property types in .obsidian/types.json"),
                        #[watch]
                        #[block_signal(obsidian_toggled)]
                        set_active: model.stored.use_obsidian_property_types,
                        connect_active_notify[sender] => move |row| {
                            sender.input_sender().send(PrefsMsg::UseObsidianTypes(row.is_active())).ok();
                        } @obsidian_toggled,
                    },
                },
            },
        }
    }

    fn init(
        init: PrefsInit,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let root_dir = init.vault.root();
        let app_json = std::fs::read_to_string(root_dir.join(".obsidian").join("app.json")).ok();
        let model = Preferences {
            settings: init.settings.clone(),
            stored: init.vault.settings(),
            vault: init.vault,
            obsidian_folder: attach::obsidian_override(app_json.as_deref()),
            font_name_handler: None,
        };
        let line_widths = gtk::StringList::new(&[]);
        for w in prefs::LINE_WIDTHS {
            line_widths.append(&prefs::line_width_label(w));
        }
        let mut model = model;
        let widgets = view_output!();
        bind_editor_settings(&init.settings, &widgets);
        if let Some(gs) = gtk::Settings::default() {
            let row = widgets.use_system_font.downgrade();
            let h = gs.connect_gtk_font_name_notify(move |_| {
                if let Some(row) = row.upgrade() {
                    row.set_subtitle(&prefs::system_font().to_string());
                }
            });
            model.font_name_handler = Some((gs, h));
        }
        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: PrefsMsg, sender: ComponentSender<Self>, root: &Self::Root) {
        match msg {
            PrefsMsg::NewNotesIn(i) => {
                let Some(n) = NEW_NOTES_IN.get(i as usize) else {
                    return;
                };
                let new = VaultSettings {
                    new_notes_in: *n,
                    ..self.stored.clone()
                };
                self.apply(new, root);
            }
            PrefsMsg::ChooseFont => self.choose_font(root, &sender),
            PrefsMsg::FontChosen(desc) => {
                let text = desc.to_string();
                if self.settings.string("editor-font") != text {
                    self.settings.set_string("editor-font", &text).ok();
                }
            }
            PrefsMsg::ChooseAttachmentFolder => self.choose_folder(root, &sender),
            PrefsMsg::AttachmentFolderChosen(path) => {
                let vault_root = resolved(&self.vault.root());
                match attach::folder_setting(&vault_root, &resolved(&path)) {
                    Ok(folder) => {
                        let new = VaultSettings {
                            attachment_folder: folder,
                            ..self.stored.clone()
                        };
                        self.apply(new, root);
                    }
                    Err(e) => {
                        let text = match e {
                            FolderError::Outside => {
                                gettext("The attachment folder must be in the vault")
                            }
                            FolderError::Hidden => {
                                gettext("The attachment folder can’t be a hidden folder")
                            }
                            FolderError::NotUtf8 => {
                                gettext("This folder’s name can’t be saved as a setting")
                            }
                            FolderError::OuterSpace => gettext(
                                "The attachment folder’s name can’t start or end with a space",
                            ),
                        };
                        root.add_toast(adw::Toast::new(&text));
                    }
                }
            }
            PrefsMsg::UseObsidianTypes(on) => {
                let new = VaultSettings {
                    use_obsidian_property_types: on,
                    ..self.stored.clone()
                };
                self.apply(new, root);
            }
        }
    }
}

/// The Editor page's rows, bound to their GSettings keys both ways.
fn bind_editor_settings(settings: &gio::Settings, w: &PreferencesWidgets) {
    use gio::SettingsBindFlags as F;
    settings
        .bind("use-system-font", &w.use_system_font, "active")
        .build();
    // Insensitive while Use System Font is on (board F1).
    settings
        .bind("use-system-font", &w.font_row, "sensitive")
        .flags(F::GET | F::INVERT_BOOLEAN)
        .build();
    settings
        .bind("spell-check", &w.spell_check, "active")
        .build();
    settings
        .bind("show-markdown-syntax", &w.show_syntax, "active")
        .build();
    settings
        .bind("line-width", &w.line_width, "selected")
        .mapping(|v, _| {
            let nick = v.str()?;
            let w = prefs::line_width(nick);
            let i = prefs::LINE_WIDTHS.iter().position(|x| *x == w)? as u32;
            Some(i.to_value())
        })
        .set_mapping(|v, _| {
            let i = v.get::<u32>().ok()?;
            let w = prefs::LINE_WIDTHS.get(i as usize)?;
            Some(prefs::line_width_nick(*w).to_variant())
        })
        .build();
    // The font row shows the chosen font, or the system's at 12 pt while
    // none is chosen.
    settings
        .bind("editor-font", &w.font_label, "label")
        .flags(F::GET)
        .mapping(|v, _| {
            let font = v.str().unwrap_or("");
            Some(prefs::font_label(font).to_value())
        })
        .build();
}
