//! The vault switcher (VLT-05, board D3): the vault's name in the sidebar
//! header, opening a popover of recent vaults and the vault actions.
//!
//! The rows activate app actions (`app::run` defines them):
//! `app.switch-vault` (the path as a string), `app.open-folder`,
//! `app.new-vault` and `app.show-in-files`.

use super::window::tilde;
use crate::i18n::gettext;
use relm4::gtk;
use relm4::gtk::glib;
use relm4::gtk::prelude::*;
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

fn menu_row(action: &str, target: Option<&str>) -> gtk::Button {
    let b = gtk::Button::builder()
        .action_name(action)
        .css_classes(["flat"])
        .build();
    if let Some(t) = target {
        b.set_action_target_value(Some(&t.to_variant()));
    }
    b
}

/// A plain action row ("Open Folder as Vault…").
fn action_row(label: &str, action: &str, popover: &gtk::Popover) -> gtk::Button {
    let b = menu_row(action, None);
    b.set_child(Some(
        &gtk::Label::builder()
            .label(label)
            .xalign(0.0)
            .css_classes(["vault-action"])
            .build(),
    ));
    let p = popover.clone();
    b.connect_clicked(move |_| p.popdown());
    b
}

/// A vault row: name over path, with a check on the current one.
fn vault_row(path: &Path, current: bool, home: &Path, popover: &gtk::Popover) -> gtk::Button {
    let b = menu_row("app.switch-vault", Some(&path.to_string_lossy()));
    let text = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .hexpand(true)
        .build();
    text.append(
        &gtk::Label::builder()
            .label(vault_name(path))
            .xalign(0.0)
            .css_classes(["heading"])
            .build(),
    );
    text.append(
        &gtk::Label::builder()
            .label(tilde(path, home))
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .css_classes(["caption", "dim-label"])
            .build(),
    );
    let row = gtk::Box::builder().spacing(12).build();
    row.append(&text);
    row.append(
        &gtk::Image::builder()
            .icon_name("object-select-symbolic")
            .valign(gtk::Align::Center)
            .opacity(if current { 1.0 } else { 0.0 })
            .build(),
    );
    b.set_child(Some(&row));
    let p = popover.clone();
    b.connect_clicked(move |_| p.popdown());
    b
}

/// The button that sits where the sidebar header's title would (D3).
pub fn switcher_button(vault_name_: &str, current: &Path, recent: &[PathBuf]) -> gtk::MenuButton {
    let popover = gtk::Popover::builder().css_classes(["menu"]).build();
    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .width_request(300)
        .margin_start(6)
        .margin_end(6)
        .margin_top(6)
        .margin_bottom(6)
        .build();
    body.append(
        &gtk::Label::builder()
            .label(gettext("Vaults"))
            .xalign(0.0)
            .margin_start(12)
            .margin_top(6)
            .margin_bottom(4)
            .css_classes(["caption-heading", "dim-label"])
            .build(),
    );
    let home = glib::home_dir();
    for p in listed(current, recent) {
        body.append(&vault_row(&p, p == current, &home, &popover));
    }
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    body.append(&action_row(
        &gettext("Open Folder as Vault…"),
        "app.open-folder",
        &popover,
    ));
    body.append(&action_row(
        &gettext("New Vault…"),
        "app.new-vault",
        &popover,
    ));
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    body.append(&action_row(
        &gettext("Show in Files"),
        "app.show-in-files",
        &popover,
    ));
    popover.set_child(Some(&body));

    let label = gtk::Box::builder().spacing(6).build();
    label.append(
        &gtk::Label::builder()
            .label(vault_name_)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["heading"])
            .build(),
    );
    label.append(&gtk::Image::from_icon_name("pan-down-symbolic"));
    gtk::MenuButton::builder()
        .child(&label)
        .popover(&popover)
        .tooltip_text(gettext("Switch Vault"))
        .css_classes(["flat"])
        .build()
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
