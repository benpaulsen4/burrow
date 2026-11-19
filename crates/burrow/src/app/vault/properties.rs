//! The vault's stored property types (PROP-03). The vault watcher skips
//! dot-folders (VLT-01), so a `GFileMonitor` on each place the file can be
//! follows it: both candidates, because `.obsidian/types.json` wins as soon
//! as it appears. GIO watches a file that doesn't exist yet too, and the
//! monitors run on the main loop.

use super::{Inner, Vault};
use crate::app::window::WinMsg;
use burrow_core::frontmatter::PropType;
use burrow_core::frontmatter::types::{TypesFile, load, types_path};
use relm4::gtk::gio::{self, prelude::*};
use std::path::Path;
use std::rc::Rc;

/// §20: "Use Obsidian Property Types" counts as on until Preferences exists.
const USE_OBSIDIAN: bool = true;

/// A malformed file reads as empty, and is left alone.
pub(super) fn read_types(root: &Path) -> TypesFile {
    load(&types_path(root, USE_OBSIDIAN)).unwrap_or_default()
}

impl Vault {
    /// PROP-03: the type stored for this key.
    pub fn property_type(&self, key: &str) -> Option<PropType> {
        self.0.borrow().types.get(key)
    }

    /// Follow the types file while the vault is open.
    pub(super) fn watch_types(&self) {
        let root = self.root();
        let mut monitors = Vec::new();
        for dir in [".obsidian", ".burrow"] {
            let file = gio::File::for_path(root.join(dir).join("types.json"));
            let monitor =
                match file.monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
                    Ok(m) => m,
                    Err(e) => {
                        eprintln!("burrow: can't watch {dir}/types.json: {e}");
                        continue;
                    }
                };
            let weak = Rc::downgrade(&self.0);
            monitor.connect_changed(move |_, _, _, event| {
                if matches!(
                    event,
                    gio::FileMonitorEvent::AttributeChanged | gio::FileMonitorEvent::PreUnmount
                ) {
                    return;
                }
                if let Some(inner) = weak.upgrade() {
                    Vault(inner).reload_types();
                }
            });
            monitors.push(monitor);
        }
        self.0.borrow_mut().type_monitors = monitors;
    }

    /// Windows hear about it only when a type really changed.
    fn reload_types(&self) {
        let types = read_types(&self.root());
        if !replace_types(&mut self.0.borrow_mut(), types) {
            return;
        }
        self.send_all(|| WinMsg::PropertyTypesChanged);
    }
}

fn replace_types(inner: &mut Inner, types: TypesFile) -> bool {
    if inner.types == types {
        return false;
    }
    inner.types = types;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_missing_file_reads_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_types(dir.path()), TypesFile::default());
    }

    #[test]
    fn a_malformed_file_reads_as_empty_and_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".burrow")).unwrap();
        let path = dir.path().join(".burrow/types.json");
        fs::write(&path, "{not json").unwrap();
        assert_eq!(read_types(dir.path()), TypesFile::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{not json");
    }

    #[test]
    fn obsidian_types_win_when_they_exist() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".burrow")).unwrap();
        fs::write(
            dir.path().join(".burrow/types.json"),
            r#"{"types": {"due": "text"}}"#,
        )
        .unwrap();
        assert_eq!(read_types(dir.path()).get("due"), Some(PropType::Text));
        fs::create_dir(dir.path().join(".obsidian")).unwrap();
        fs::write(
            dir.path().join(".obsidian/types.json"),
            r#"{"types": {"due": "date"}}"#,
        )
        .unwrap();
        assert_eq!(read_types(dir.path()).get("due"), Some(PropType::Date));
    }
}
