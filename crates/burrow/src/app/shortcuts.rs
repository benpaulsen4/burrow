//! The Keyboard Shortcuts dialog (spec §14, board D4): an `AdwShortcutsDialog`
//! in the sections General, Notes, Editing, Tables and Sidebar.
//!
//! The dialog is built from `sections()`, a plain table, rather than
//! declared with `view!`: the guard tests read the same table, and the items
//! are data (one per key), not static layout. A shortcut that works in one
//! place only says so in its title.

use crate::i18n::gettext;
use relm4::adw;
use relm4::adw::prelude::*;
use relm4::gtk;

/// One row: its title and its accelerator in GTK's own syntax
/// (`<Control><Shift>n`), which `AdwShortcutsItem` draws as key caps.
pub struct Entry {
    pub title: String,
    pub accel: &'static str,
}

fn e(title: String, accel: &'static str) -> Entry {
    Entry { title, accel }
}

/// Every shortcut of §14, by section.
pub fn sections() -> Vec<(String, Vec<Entry>)> {
    vec![
        (
            gettext("General"),
            vec![
                e(gettext("New window"), "<Control><Shift>n"),
                e(gettext("Quick switcher"), "<Control>o"),
                e(gettext("Search vault"), "<Control><Shift>f"),
                e(gettext("Preferences"), "<Control>comma"),
                e(gettext("Keyboard shortcuts"), "<Control>question"),
                e(gettext("Close window"), "<Control>w"),
                e(gettext("Quit"), "<Control>q"),
            ],
        ),
        (
            gettext("Notes"),
            vec![
                e(gettext("New note"), "<Control>n"),
                e(gettext("Rename note"), "F2"),
                e(gettext("Show backlinks"), "<Control><Shift>b"),
                e(gettext("Show Markdown syntax"), "<Control>m"),
                e(gettext("Toggle sidebar"), "F9"),
                e(gettext("Back"), "<Alt>Left"),
                e(gettext("Forward"), "<Alt>Right"),
            ],
        ),
        (
            gettext("Editing"),
            vec![
                e(gettext("Bold"), "<Control>b"),
                e(gettext("Italic"), "<Control>i"),
                e(gettext("Inline code"), "<Control>e"),
                e(gettext("Link"), "<Control>k"),
                e(gettext("Strikethrough"), "<Control><Shift>x"),
                e(gettext("Highlight"), "<Control><Shift>h"),
                e(gettext("Toggle task"), "<Control>Return"),
                e(gettext("Follow link or tag at the cursor"), "<Alt>Return"),
                e(
                    gettext("Follow link or tag in a new window"),
                    "<Control><Alt>Return",
                ),
                e(gettext("Indent list item (outside tables)"), "Tab"),
                e(gettext("Outdent list item (outside tables)"), "<Shift>Tab"),
                e(gettext("Insert menu"), "<Control>slash"),
                e(gettext("Find in note"), "<Control>f"),
            ],
        ),
        (
            gettext("Tables"),
            vec![
                e(gettext("Next cell (inside tables)"), "Tab"),
                e(gettext("Previous cell (inside tables)"), "<Shift>Tab"),
                e(gettext("New row (inside tables)"), "Return"),
                e(
                    gettext("New column (inside tables)"),
                    "<Control><Shift>Return",
                ),
                e(gettext("Leave table (inside tables)"), "Escape"),
            ],
        ),
        (
            gettext("Sidebar"),
            vec![
                e(gettext("Open note (sidebar only)"), "Return"),
                e(
                    gettext("Open in new window (sidebar only)"),
                    "<Shift>Return",
                ),
                e(gettext("Rename (sidebar only)"), "F2"),
                e(gettext("Move to trash (sidebar only)"), "Delete"),
            ],
        ),
    ]
}

/// The dialog, over `parent`.
pub fn present(parent: &impl gtk::prelude::IsA<gtk::Widget>) {
    let dialog = adw::ShortcutsDialog::new();
    for (title, entries) in sections() {
        let section = adw::ShortcutsSection::new(Some(&title));
        for entry in entries {
            section.add(adw::ShortcutsItem::new(&entry.title, entry.accel));
        }
        dialog.add(section);
    }
    dialog.present(Some(parent));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// An accelerator as §14 writes it: `<Control><Shift>n` is `Ctrl+Shift+N`.
    fn display(accel: &str) -> String {
        let mut parts = Vec::new();
        let mut rest = accel;
        while let Some(r) = rest.strip_prefix('<') {
            let (m, r) = r.split_once('>').unwrap();
            parts.push(match m {
                "Control" => "Ctrl".to_string(),
                m => m.to_string(),
            });
            rest = r;
        }
        parts.push(match rest {
            "slash" => "/".into(),
            "comma" => ",".into(),
            "question" => "?".into(),
            "Return" => "Enter".into(),
            "Escape" => "Esc".into(),
            k if k.len() == 1 => k.to_uppercase(),
            k => k.to_string(),
        });
        parts.join("+")
    }

    fn dialog_accels() -> BTreeSet<&'static str> {
        // `sections()` is rebuilt each call; the accelerators are 'static.
        sections()
            .into_iter()
            .flat_map(|(_, v)| v.into_iter().map(|e| e.accel))
            .collect()
    }

    #[test]
    fn display_matches_spec_spelling() {
        assert_eq!(display("<Control><Shift>n"), "Ctrl+Shift+N");
        assert_eq!(display("<Control>question"), "Ctrl+?");
        assert_eq!(display("<Control><Alt>Return"), "Ctrl+Alt+Enter");
        assert_eq!(display("<Alt>Left"), "Alt+Left");
    }

    /// An accelerator the app sets, but the dialog doesn't list, fails.
    #[test]
    fn every_app_accelerator_is_listed() {
        let listed = dialog_accels();
        for (action, accels) in crate::app::app::ACCELS {
            for a in *accels {
                assert!(
                    listed.contains(a),
                    "{action}: accelerator {a} is not in the Keyboard Shortcuts dialog"
                );
            }
        }
    }

    /// Every key in §14's table (editor keys, sidebar keys, the window-level
    /// ones the app doesn't set as accelerators) is in the dialog.
    #[test]
    fn every_spec_key_is_listed() {
        let spec =
            include_str!("../../../../docs/superpowers/specs/2026-11-08-burrow-v1-design.md");
        let table = spec
            .split("## 14. Keyboard shortcuts")
            .nth(1)
            .unwrap()
            .split("\n\n- ")
            .next()
            .unwrap();
        let listed: BTreeSet<String> = dialog_accels().into_iter().map(display).collect();
        let mut seen = 0;
        for line in table.lines().filter(|l| l.starts_with("| ")).skip(2) {
            let keys = line.split('|').nth(1).unwrap();
            for key in keys.split(" / ").map(str::trim) {
                seen += 1;
                assert!(listed.contains(key), "§14 key {key} is not in the dialog");
            }
        }
        assert!(seen > 30, "the §14 table was not parsed ({seen} keys)");
    }

    #[test]
    fn every_title_names_its_place_when_scoped() {
        for (section, entries) in sections() {
            for entry in entries {
                match section.as_str() {
                    "Tables" => assert!(entry.title.ends_with("(inside tables)")),
                    "Sidebar" => assert!(entry.title.ends_with("(sidebar only)")),
                    _ => {}
                }
            }
        }
    }
}
