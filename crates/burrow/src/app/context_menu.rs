//! The sidebar's context menus (NAV-02): a note (D1), a folder (D2) and the
//! empty space below the tree, the vault root (D5).
//!
//! They are `gio::Menu`s built per row, because every item acts on that row:
//! each item's action takes the row's vault-relative path as its string
//! target (empty for the vault root). The actions are the window's, declared
//! once in `NoteWindow::init`; the menu only names them. The accelerator
//! labels are menu-item `accel` attributes: GTK shows them, but they don't
//! bind keys (the keys are the tree's own, NAV-03).

use crate::i18n::gettext;
use relm4::gtk::gio;
use relm4::gtk::prelude::*;
use std::path::Path;

/// One item: `label` runs `action` on `target`. `accel` is the key shown at
/// the right, in GTK's accelerator syntax.
fn item(label: &str, action: &str, target: &Path, accel: Option<&str>) -> gio::MenuItem {
    let it = gio::MenuItem::new(Some(label), None);
    it.set_action_and_target_value(
        Some(action),
        Some(&target.to_string_lossy().into_owned().to_variant()),
    );
    if let Some(accel) = accel {
        it.set_attribute_value("accel", Some(&accel.to_variant()));
    }
    it
}

fn section(items: Vec<gio::MenuItem>) -> gio::Menu {
    let s = gio::Menu::new();
    for i in &items {
        s.append_item(i);
    }
    s
}

/// D1: Open in New Window, Copy Link | Rename…, Move To…, Show in Files |
/// Move to Trash.
pub fn note_menu(rel: &Path) -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append_section(
        None,
        &section(vec![
            item(
                &gettext("Open in New Window"),
                "win.open-in-new-window",
                rel,
                Some("<Shift>Return"),
            ),
            item(&gettext("Copy Link"), "win.copy-link", rel, None),
        ]),
    );
    menu.append_section(
        None,
        &section(vec![
            item(&gettext("Rename…"), "win.rename-item", rel, Some("F2")),
            item(&gettext("Move To…"), "win.move-to", rel, None),
            item(&gettext("Show in Files"), "win.show-in-files", rel, None),
        ]),
    );
    menu.append_section(
        None,
        &section(vec![item(
            &gettext("Move to Trash"),
            "win.trash",
            rel,
            Some("Delete"),
        )]),
    );
    menu
}

/// D2: New Note, New Folder | Rename…, Move To…, Show in Files | Move to
/// Trash. New Note and New Folder go inside the folder.
pub fn folder_menu(rel: &Path) -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append_section(
        None,
        &section(vec![
            item(&gettext("New Note"), "win.new-note-in", rel, None),
            item(&gettext("New Folder"), "win.new-folder", rel, None),
        ]),
    );
    menu.append_section(
        None,
        &section(vec![
            item(&gettext("Rename…"), "win.rename-item", rel, Some("F2")),
            item(&gettext("Move To…"), "win.move-to", rel, None),
            item(&gettext("Show in Files"), "win.show-in-files", rel, None),
        ]),
    );
    menu.append_section(
        None,
        &section(vec![item(
            &gettext("Move to Trash"),
            "win.trash",
            rel,
            Some("Delete"),
        )]),
    );
    menu
}

/// D5: New Note (Ctrl+N), New Folder | Show in Files, on the vault root.
pub fn root_menu() -> gio::Menu {
    let root = Path::new("");
    let menu = gio::Menu::new();
    menu.append_section(
        None,
        &section(vec![
            item(
                &gettext("New Note"),
                "win.new-note-in",
                root,
                Some("<Control>n"),
            ),
            item(&gettext("New Folder"), "win.new-folder", root, None),
        ]),
    );
    menu.append_section(
        None,
        &section(vec![item(
            &gettext("Show in Files"),
            "win.show-in-files",
            root,
            None,
        )]),
    );
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    type Row = (String, String, String, Option<String>);

    /// (label, action, target, accel) of every item, section by section.
    fn flat(menu: &gio::Menu) -> Vec<Vec<Row>> {
        (0..menu.n_items())
            .map(|s| {
                let sec = menu.item_link(s, "section").expect("a section");
                (0..sec.n_items())
                    .map(|i| {
                        let get = |name: &str| {
                            sec.item_attribute_value(i, name, None)
                                .and_then(|v| v.str().map(str::to_owned))
                        };
                        (
                            get("label").unwrap(),
                            get("action").unwrap(),
                            sec.item_attribute_value(i, "target", None)
                                .and_then(|v| v.get::<String>())
                                .unwrap(),
                            get("accel"),
                        )
                    })
                    .collect()
            })
            .collect()
    }

    fn row(l: &str, a: &str, t: &str, k: Option<&str>) -> Row {
        (l.into(), a.into(), t.into(), k.map(Into::into))
    }

    #[test]
    fn a_note_menu_is_d1() {
        let m = flat(&note_menu(Path::new("Homelab/NAS.md")));
        let t = "Homelab/NAS.md";
        assert_eq!(
            m,
            vec![
                vec![
                    row(
                        "Open in New Window",
                        "win.open-in-new-window",
                        t,
                        Some("<Shift>Return")
                    ),
                    row("Copy Link", "win.copy-link", t, None),
                ],
                vec![
                    row("Rename…", "win.rename-item", t, Some("F2")),
                    row("Move To…", "win.move-to", t, None),
                    row("Show in Files", "win.show-in-files", t, None),
                ],
                vec![row("Move to Trash", "win.trash", t, Some("Delete"))],
            ]
        );
    }

    #[test]
    fn a_folder_menu_is_d2() {
        let m = flat(&folder_menu(Path::new("Recipes")));
        let t = "Recipes";
        assert_eq!(
            m,
            vec![
                vec![
                    row("New Note", "win.new-note-in", t, None),
                    row("New Folder", "win.new-folder", t, None),
                ],
                vec![
                    row("Rename…", "win.rename-item", t, Some("F2")),
                    row("Move To…", "win.move-to", t, None),
                    row("Show in Files", "win.show-in-files", t, None),
                ],
                vec![row("Move to Trash", "win.trash", t, Some("Delete"))],
            ]
        );
    }

    #[test]
    fn the_empty_space_menu_is_d5() {
        let m = flat(&root_menu());
        assert_eq!(
            m,
            vec![
                vec![
                    row("New Note", "win.new-note-in", "", Some("<Control>n")),
                    row("New Folder", "win.new-folder", "", None),
                ],
                vec![row("Show in Files", "win.show-in-files", "", None)],
            ]
        );
    }
}
