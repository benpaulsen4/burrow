//! The sidebar's context menus (NAV-02): a note (D1), a folder (D2) and the
//! empty space below the tree, the vault root (D5).
//!
//! They are `gio::Menu`s declared with `menu!` per row, because every item
//! acts on that row: each item's action takes the row's vault-relative path
//! as its string target (empty for the vault root). The actions are the
//! window's, declared once in `NoteWindow::init`; the menu only names them.
//! The accelerator labels are menu-item `accel` attributes: GTK shows them,
//! but they don't bind keys (the keys are the tree's own, NAV-03).

use crate::i18n::gettext;
use relm4::gtk::prelude::*;
use relm4::gtk::{self, gio, glib};
use std::path::Path;

pub use crate::popover_anchor::{MENU_ARROW_INSET, menu_anchor};

/// Pop `menu` up over `parent`, pointing at `at` (a rectangle in `parent`'s
/// coordinates) or, with none, at the whole widget. `closed` runs once the
/// menu has closed and its item has acted, just before it is unparented.
#[expect(
    clippy::disallowed_methods,
    reason = "the one menu popover built from a model; pointed with point_rect just below (spec 6.1)"
)]
pub fn popup_menu(
    parent: &gtk::Widget,
    at: Option<gtk::gdk::Rectangle>,
    menu: &gio::Menu,
    closed: impl Fn(&gtk::PopoverMenu) + Clone + 'static,
) -> gtk::PopoverMenu {
    let popover = gtk::PopoverMenu::from_model(Some(menu));
    // A popover has an arrow by default.
    popover.set_halign(gtk::Align::Start);
    popover.set_parent(parent);
    // With none, the arrow `MENU_ARROW_INSET` in from the widget's start,
    // where the menu always opened (D1, D2), clear of the corner.
    let at = at.unwrap_or_else(|| {
        crate::popover_anchor::menu_anchor(MENU_ARROW_INSET, 0, parent.height())
    });
    crate::popover_anchor::point_rect(&popover, &at);
    popover.connect_closed(move |p| {
        // From an idle, not here: the menu closes before the clicked item's
        // action has run, and an unparented popover no longer finds the
        // window's actions (§6.1 G18).
        let (p, closed) = (p.clone(), closed.clone());
        glib::idle_add_local_once(move || {
            closed(&p);
            if p.parent().is_some() {
                p.unparent();
            }
        });
    });
    popover.popup();
    // The first layout can leave the menu short of its natural height, with
    // the last item cut off (§6.1 G19).
    let p = popover.clone();
    glib::idle_add_local_once(move || {
        if p.parent().is_some() && p.is_visible() {
            p.queue_resize();
            p.present();
        }
    });
    popover
}

relm4::new_action_group!(pub WinGroup, "win");
// The row actions, each taking the item's vault-relative path as its string
// target.
relm4::new_stateful_action!(OpenInNewWindow, WinGroup, "open-in-new-window", String, ());
relm4::new_stateful_action!(CopyLink, WinGroup, "copy-link", String, ());
relm4::new_stateful_action!(RenameItem, WinGroup, "rename-item", String, ());
relm4::new_stateful_action!(MoveTo, WinGroup, "move-to", String, ());
relm4::new_stateful_action!(ShowInFiles, WinGroup, "show-in-files", String, ());
relm4::new_stateful_action!(Trash, WinGroup, "trash", String, ());
relm4::new_stateful_action!(NewNoteIn, WinGroup, "new-note-in", String, ());
relm4::new_stateful_action!(NewFolder, WinGroup, "new-folder", String, ());

/// Show a key at the right of each item that runs one of `accels`' actions
/// (name, key in GTK's accelerator syntax). `menu!` can't set an item's
/// `accel` attribute, so this adds it to the finished menu, to the items of
/// its sections.
pub fn with_accels(menu: gio::Menu, accels: &[(&str, &str)]) -> gio::Menu {
    for s in 0..menu.n_items() {
        let Some(section) = menu
            .item_link(s, "section")
            .and_then(|m| m.downcast::<gio::Menu>().ok())
        else {
            continue;
        };
        for i in 0..section.n_items() {
            let action = section
                .item_attribute_value(i, "action", None)
                .and_then(|v| v.str().map(str::to_owned));
            let Some((_, accel)) = accels.iter().find(|(a, _)| Some(*a) == action.as_deref())
            else {
                continue;
            };
            let item = gio::MenuItem::from_model(&section, i);
            item.set_attribute_value("accel", Some(&accel.to_variant()));
            section.remove(i);
            section.insert_item(i, &item);
        }
    }
    menu
}

/// D1: Open in New Window, Copy Link | Rename…, Move To…, Show in Files |
/// Move to Trash.
pub fn note_menu(rel: &Path) -> gio::Menu {
    let target = rel.to_string_lossy().into_owned();
    // Outside `menu!`, so xgettext finds the strings (it doesn't read
    // macro bodies).
    let open_in_new_window = gettext("Open in New Window");
    let copy_link = gettext("Copy Link");
    let rename = gettext("Rename…");
    let move_to = gettext("Move To…");
    let show_in_files = gettext("Show in Files");
    let move_to_trash = gettext("Move to Trash");
    relm4::menu! {
        menu: {
            section! {
                &open_in_new_window => OpenInNewWindow(target.clone()),
                &copy_link => CopyLink(target.clone()),
            },
            section! {
                &rename => RenameItem(target.clone()),
                &move_to => MoveTo(target.clone()),
                &show_in_files => ShowInFiles(target.clone()),
            },
            section! {
                &move_to_trash => Trash(target.clone()),
            }
        }
    }
    with_accels(
        menu,
        &[
            ("win.open-in-new-window", "<Shift>Return"),
            ("win.rename-item", "F2"),
            ("win.trash", "Delete"),
        ],
    )
}

/// D2: New Note, New Folder | Rename…, Move To…, Show in Files | Move to
/// Trash. New Note and New Folder go inside the folder.
pub fn folder_menu(rel: &Path) -> gio::Menu {
    let target = rel.to_string_lossy().into_owned();
    // Outside `menu!`, so xgettext finds the strings (it doesn't read
    // macro bodies).
    let new_note = gettext("New Note");
    let new_folder = gettext("New Folder");
    let rename = gettext("Rename…");
    let move_to = gettext("Move To…");
    let show_in_files = gettext("Show in Files");
    let move_to_trash = gettext("Move to Trash");
    relm4::menu! {
        menu: {
            section! {
                &new_note => NewNoteIn(target.clone()),
                &new_folder => NewFolder(target.clone()),
            },
            section! {
                &rename => RenameItem(target.clone()),
                &move_to => MoveTo(target.clone()),
                &show_in_files => ShowInFiles(target.clone()),
            },
            section! {
                &move_to_trash => Trash(target.clone()),
            }
        }
    }
    with_accels(menu, &[("win.rename-item", "F2"), ("win.trash", "Delete")])
}

/// D5: New Note (Ctrl+N), New Folder | Show in Files, on the vault root.
pub fn root_menu() -> gio::Menu {
    let target = String::new();
    // Outside `menu!`, so xgettext finds the strings (it doesn't read
    // macro bodies).
    let new_note = gettext("New Note");
    let new_folder = gettext("New Folder");
    let show_in_files = gettext("Show in Files");
    relm4::menu! {
        menu: {
            section! {
                &new_note => NewNoteIn(target.clone()),
                &new_folder => NewFolder(target.clone()),
            },
            section! {
                &show_in_files => ShowInFiles(target.clone()),
            }
        }
    }
    with_accels(menu, &[("win.new-note-in", "<Control>n")])
}

/// What the tests pin: every menu item's label, action, target and accel,
/// section by section.
#[cfg(test)]
pub(crate) mod pin {
    use relm4::gtk::gio;
    use relm4::gtk::prelude::*;

    /// (label, action, target, accel).
    pub type Row = (String, String, Option<String>, Option<String>);

    pub fn flat(menu: &gio::Menu) -> Vec<Vec<Row>> {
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
                                .map(|v| v.get::<String>().expect("a string target")),
                            get("accel"),
                        )
                    })
                    .collect()
            })
            .collect()
    }

    /// An item with a string target.
    pub fn row(l: &str, a: &str, t: &str, k: Option<&str>) -> Row {
        (l.into(), a.into(), Some(t.into()), k.map(Into::into))
    }

    /// An item with no target.
    pub fn plain(l: &str, a: &str, k: Option<&str>) -> Row {
        (l.into(), a.into(), None, k.map(Into::into))
    }
}

#[cfg(test)]
mod tests {
    use super::pin::{flat, row};
    use super::*;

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
