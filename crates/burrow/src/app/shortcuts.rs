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
    /// Read by the guard tests.
    #[cfg(test)]
    pub scope: Scope,
}

/// Where a shortcut works. A scoped shortcut says so in its title.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    Anywhere,
    InsideTables,
    OutsideTables,
    SidebarOnly,
}

/// A section's id (stable, not translated) and its rows.
pub struct Section {
    /// Read by the guard tests.
    #[cfg(test)]
    pub id: &'static str,
    pub title: String,
    pub entries: Vec<Entry>,
}

fn titled(title: String, scope: Scope) -> String {
    let place = match scope {
        Scope::Anywhere => return title,
        Scope::InsideTables => gettext("inside tables"),
        Scope::OutsideTables => gettext("outside tables"),
        Scope::SidebarOnly => gettext("sidebar only"),
    };
    format!("{title} ({place})")
}

fn e(title: String, accel: &'static str) -> Entry {
    scoped(title, accel, Scope::Anywhere)
}

fn scoped(title: String, accel: &'static str, scope: Scope) -> Entry {
    Entry {
        title: titled(title, scope),
        accel,
        #[cfg(test)]
        scope,
    }
}

/// Every shortcut of §14, by section.
pub fn sections() -> Vec<Section> {
    let section = |_id: &'static str, title, entries| Section {
        #[cfg(test)]
        id: _id,
        title,
        entries,
    };
    vec![
        section(
            "general",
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
        section(
            "notes",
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
        section(
            "editing",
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
                scoped(gettext("Indent list item"), "Tab", Scope::OutsideTables),
                scoped(
                    gettext("Outdent list item"),
                    "<Shift>Tab",
                    Scope::OutsideTables,
                ),
                e(gettext("Insert menu"), "<Control>slash"),
                e(gettext("Find in note"), "<Control>f"),
                e(gettext("Next find match"), "<Control>g"),
                e(gettext("Previous find match"), "<Control><Shift>g"),
            ],
        ),
        section(
            "tables",
            gettext("Tables"),
            vec![
                scoped(gettext("Next cell"), "Tab", Scope::InsideTables),
                scoped(gettext("Previous cell"), "<Shift>Tab", Scope::InsideTables),
                scoped(gettext("New row"), "Return", Scope::InsideTables),
                scoped(
                    gettext("New column"),
                    "<Control><Shift>Return",
                    Scope::InsideTables,
                ),
                scoped(gettext("Leave table"), "Escape", Scope::InsideTables),
            ],
        ),
        section(
            "sidebar",
            gettext("Sidebar"),
            vec![
                scoped(gettext("Open note"), "Return", Scope::SidebarOnly),
                scoped(
                    gettext("Open in new window"),
                    "<Shift>Return",
                    Scope::SidebarOnly,
                ),
                scoped(gettext("Rename"), "F2", Scope::SidebarOnly),
                scoped(gettext("Move to trash"), "Delete", Scope::SidebarOnly),
            ],
        ),
    ]
}

/// The dialog, over `parent`. If it is shown over `parent` already (Ctrl+?
/// pressed again: window accelerators still reach a window under a
/// dialog), that one stays, alone.
pub fn present(parent: &adw::ApplicationWindow) {
    if shown_over(parent.upcast_ref()) {
        return;
    }
    let dialog = adw::ShortcutsDialog::new();
    for sec in sections() {
        let section = adw::ShortcutsSection::new(Some(&sec.title));
        for entry in sec.entries {
            section.add(adw::ShortcutsItem::new(&entry.title, entry.accel));
        }
        dialog.add(section);
    }
    dialog.present(Some(parent));
}

/// A Keyboard Shortcuts dialog is presented over `w` (a dialog is in its
/// window's widget tree, under another dialog or not).
fn shown_over(w: &gtk::Widget) -> bool {
    let mut child = w.first_child();
    while let Some(c) = child {
        if c.is::<adw::ShortcutsDialog>() || shown_over(&c) {
            return true;
        }
        child = c.next_sibling();
    }
    false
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
        sections()
            .into_iter()
            .flat_map(|s| s.entries.into_iter().map(|e| e.accel))
            .collect()
    }

    /// The scope a §14 row or a dialog row has: tables, sidebar, or neither.
    /// A key bound twice (Tab, F2, Enter) is checked once per scope.
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
    enum Kind {
        Tables,
        Sidebar,
        Other,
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

    /// Every (scope, key) in §14's table is in the dialog under the same
    /// scope: removing the Tables "Tab" row fails even though Editing has Tab.
    #[test]
    fn every_spec_key_is_listed_in_its_scope() {
        let spec =
            include_str!("../../../../docs/superpowers/specs/2026-11-08-burrow-v1-design.md");
        let table = spec
            .split("## 14. Keyboard shortcuts")
            .nth(1)
            .unwrap()
            .split("\n\n- ")
            .next()
            .unwrap();
        let listed: BTreeSet<(Kind, String)> = sections()
            .into_iter()
            .flat_map(|s| {
                s.entries.into_iter().map(move |e| {
                    let kind = match (s.id, e.scope) {
                        ("tables", Scope::InsideTables) => Kind::Tables,
                        ("sidebar", Scope::SidebarOnly) => Kind::Sidebar,
                        _ => Kind::Other,
                    };
                    (kind, display(e.accel))
                })
            })
            .collect();
        let mut seen = 0;
        for line in table.lines().filter(|l| l.starts_with("| ")).skip(2) {
            let cols: Vec<&str> = line.split('|').collect();
            let kind = if cols[3].contains("inside tables") {
                Kind::Tables
            } else if cols[3].contains("Sidebar tree") {
                Kind::Sidebar
            } else {
                Kind::Other
            };
            for key in cols[1].split(" / ").map(str::trim) {
                seen += 1;
                assert!(
                    listed.contains(&(kind, key.to_string())),
                    "§14 key {key} ({kind:?}) is not in the dialog under that scope"
                );
            }
        }
        assert!(seen > 30, "the §14 table was not parsed ({seen} keys)");
    }

    /// Scope comes from the row data, not from translated text.
    #[test]
    fn scoped_rows_say_where_they_work() {
        for s in sections() {
            for e in &s.entries {
                let expected = match s.id {
                    "tables" => Scope::InsideTables,
                    "sidebar" => Scope::SidebarOnly,
                    _ if e.accel == "Tab" || e.accel == "<Shift>Tab" => Scope::OutsideTables,
                    _ => Scope::Anywhere,
                };
                assert_eq!(e.scope, expected, "{} in {}", e.title, s.id);
                if e.scope != Scope::Anywhere {
                    assert!(e.title.contains('('), "{} names no place", e.title);
                }
            }
        }
    }

    /// Accelerators are set in one place (`ACCELS`), and the dialog lists
    /// that table. A second `set_accels_for_action`, or a shortcut controller
    /// in a file not named here, fails: add its keys to `sections()` and the
    /// allowlist.
    #[test]
    fn accelerators_are_set_only_from_the_listed_table() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        walk(&src, &mut files);
        let allowed_controllers = [("app/window/actions.rs", 3), ("dev/window.rs", 1)];
        let (mut accels, mut other) = (0, Vec::new());
        for f in files {
            let rel = f
                .strip_prefix(&src)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if rel == "app/shortcuts.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap();
            accels += text.matches("set_accels_for_action").count();
            let n = text.matches("ShortcutController::new").count();
            let ok = allowed_controllers
                .iter()
                .find(|(p, _)| *p == rel)
                .map_or(0, |(_, c)| *c);
            if n != ok {
                other.push(format!("{rel}: {n} shortcut controllers, {ok} allowed"));
            }
        }
        assert_eq!(
            accels, 1,
            "set_accels_for_action must be called once, from ACCELS"
        );
        assert!(other.is_empty(), "{other:?}");
    }
}
