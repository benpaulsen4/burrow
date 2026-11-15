//! The vault switcher (VLT-05, board D3): the vault's name in the sidebar
//! header, opening a popover of recent vaults and the vault actions.
//!
//! The rows activate app actions (`app::run` defines them):
//! `app.switch-vault` (the path as a string), `app.open-folder`,
//! `app.new-vault` and `app.show-in-files`.

use super::window::tilde;
use crate::i18n::gettext;
use relm4::gtk::glib;
use relm4::gtk::prelude::*;
use relm4::prelude::*;
use std::path::{Path, PathBuf};

/// A vault's name: its folder's.
fn vault_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// The vaults the popover lists: the recent ones that still exist, in
/// order, each once, and the current one even if it is not among them.
fn listed(current: &Path, recent: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in recent {
        if (p == current || p.is_dir()) && !out.contains(p) {
            out.push(p.clone());
        }
    }
    if !out.iter().any(|o| o == current) {
        out.insert(0, current.to_path_buf());
    }
    out
}

/// A vault row: name over path, with a check on the current one. The rows
/// come from the recent-vaults list, so they are made one by one (each with
/// its own `view!`) and appended to the popover's list.
fn vault_row(path: &Path, current: bool, home: &Path, menu: &gtk::MenuButton) -> gtk::Button {
    relm4::view! {
        row = gtk::Button {
            set_action_name: Some("app.switch-vault"),
            set_action_target_value: Some(&path.to_string_lossy().to_variant()),
            add_css_class: "flat",
            connect_clicked[menu] => move |_| menu.popdown(),

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 12,

                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    set_hexpand: true,

                    gtk::Label {
                        set_label: &vault_name(path),
                        set_xalign: 0.0,
                        add_css_class: "heading",
                    },
                    gtk::Label {
                        set_label: &tilde(path, home),
                        set_xalign: 0.0,
                        set_ellipsize: gtk::pango::EllipsizeMode::Middle,
                        add_css_class: "caption",
                        add_css_class: "dim-label",
                    },
                },
                gtk::Image {
                    set_icon_name: Some("object-select-symbolic"),
                    set_valign: gtk::Align::Center,
                    set_opacity: if current { 1.0 } else { 0.0 },
                },
            },
        }
    }
    row
}

/// A plain action row ("Open Folder as Vault…").
fn action_row(label: &str, action: &str, menu: &gtk::MenuButton) -> gtk::Button {
    relm4::view! {
        row = gtk::Button {
            set_action_name: Some(action),
            add_css_class: "flat",
            connect_clicked[menu] => move |_| menu.popdown(),

            #[wrap(Some)]
            set_child = &gtk::Label {
                set_label: label,
                set_xalign: 0.0,
                add_css_class: "vault-action",
            },
        }
    }
    row
}

/// What the switcher is made from.
pub struct SwitcherInit {
    /// The current vault's name.
    pub name: String,
    pub current: PathBuf,
    pub recent: Vec<PathBuf>,
}

/// The button that sits where the sidebar header's title would (D3). The
/// layout is declared; only the vault rows come from the recent list.
pub struct Switcher;

#[relm4::component(pub)]
impl SimpleComponent for Switcher {
    type Init = SwitcherInit;
    type Input = ();
    type Output = ();

    view! {
        gtk::MenuButton {
            set_tooltip_text: Some(&gettext("Switch Vault")),
            add_css_class: "flat",

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 6,

                gtk::Label {
                    set_label: &init.name,
                    set_ellipsize: gtk::pango::EllipsizeMode::End,
                    add_css_class: "heading",
                },
                gtk::Image::from_icon_name("pan-down-symbolic") {},
            },

            #[wrap(Some)]
            set_popover = &gtk::Popover {
                add_css_class: "menu",

                #[wrap(Some)]
                set_child = &gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    set_spacing: 2,
                    set_width_request: 300,
                    set_margin_start: 6,
                    set_margin_end: 6,
                    set_margin_top: 6,
                    set_margin_bottom: 6,

                    gtk::Label {
                        set_label: &gettext("Vaults"),
                        set_xalign: 0.0,
                        set_margin_start: 12,
                        set_margin_top: 6,
                        set_margin_bottom: 4,
                        add_css_class: "caption-heading",
                        add_css_class: "dim-label",
                    },
                    #[name = "vault_rows"]
                    gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_spacing: 2,
                    },
                    gtk::Separator {},
                    append = &action_row(&gettext("Open Folder as Vault…"), "app.open-folder", &root) {},
                    append = &action_row(&gettext("New Vault…"), "app.new-vault", &root) {},
                    gtk::Separator {},
                    append = &action_row(&gettext("Show in Files"), "app.show-in-files", &root) {},
                },
            },
        }
    }

    fn init(
        init: SwitcherInit,
        root: Self::Root,
        _sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let widgets = view_output!();
        let home = glib::home_dir();
        for p in listed(&init.current, &init.recent) {
            widgets
                .vault_rows
                .append(&vault_row(&p, p == init.current, &home, &root));
        }
        ComponentParts {
            model: Switcher,
            widgets,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_the_folder() {
        assert_eq!(vault_name(Path::new("/home/ben/Documents/Notes")), "Notes");
        assert_eq!(vault_name(Path::new("/")), "/");
    }

    #[test]
    fn the_list_is_recent_vaults_that_exist_plus_the_current_one() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let gone = tmp.path().join("gone");
        let recent = [b.clone(), gone.clone(), a.clone(), b.clone()];
        assert_eq!(listed(&a, &recent), [b.clone(), a.clone()]);
        // Not (yet) in the recent list: still shown.
        let other = tmp.path().join("other");
        assert!(listed(&other, &recent).contains(&other));
    }
}
