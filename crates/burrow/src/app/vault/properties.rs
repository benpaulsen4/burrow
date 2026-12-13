//! The vault's stored property types (PROP-03). The vault watcher skips
//! dot-folders (VLT-01), so a `GFileMonitor` on each place the file can be
//! follows it: both candidates, because `.obsidian/types.json` wins as soon
//! as it appears. GIO watches a file that doesn't exist yet too, and the
//! monitors run on the main loop.

use super::{Inner, Vault};
use crate::app::window::WinMsg;
use burrow_core::frontmatter::PropType;
use burrow_core::frontmatter::types::{TypesError, TypesFile, load, save, types_path};
use relm4::gtk::gio::{self, prelude::*};
use std::path::Path;
use std::rc::Rc;

/// The types file in force: `.obsidian/types.json` when it exists and the
/// vault's "Use Obsidian Property Types" is on (PROP-03, §12). A malformed
/// file reads as empty, and is left alone.
pub(super) fn read_types(root: &Path, use_obsidian: bool) -> TypesFile {
    load(&types_path(root, use_obsidian)).unwrap_or_default()
}

/// Why a type couldn't be stored (PROP-03). `Malformed` means the types
/// file isn't one Burrow understands: it is left exactly as it was.
pub type TypesSaveError = TypesError;

/// `key`'s type stored in the vault's types file. `Ok(None)` when it already
/// was this type, so nothing is written (FILE-03); otherwise the file as
/// saved. Only that entry changes (PROP-03).
fn store_type(
    root: &Path,
    use_obsidian: bool,
    key: &str,
    ty: PropType,
) -> Result<Option<TypesFile>, TypesSaveError> {
    change_types(root, use_obsidian, |file| file.set(key, ty))
}

/// `key`'s entry gone from the vault's types file. `Ok(None)` when it had
/// none, so nothing is written (FILE-03); otherwise the file as saved.
fn clear_type(
    root: &Path,
    use_obsidian: bool,
    key: &str,
) -> Result<Option<TypesFile>, TypesSaveError> {
    change_types(root, use_obsidian, |file| file.remove(key))
}

/// The types file loaded, changed by `change` and written back as it was
/// apart from that change (PROP-03). `change` says whether it changed
/// anything: if not, nothing is written and this is `Ok(None)`.
fn change_types(
    root: &Path,
    use_obsidian: bool,
    change: impl FnOnce(&mut TypesFile) -> bool,
) -> Result<Option<TypesFile>, TypesSaveError> {
    let path = types_path(root, use_obsidian);
    let mut file = load(&path)?;
    if !change(&mut file) {
        return Ok(None);
    }
    save(&path, &file)?;
    Ok(Some(file))
}

impl Vault {
    /// PROP-03: store `ty` as the type of `key` across the vault, and tell
    /// every window. No note changes. A types file that can't be read is
    /// never overwritten.
    pub fn set_property_type(&self, key: &str, ty: PropType) -> Result<(), TypesSaveError> {
        let use_obsidian = self.settings().use_obsidian_property_types;
        let stored = store_type(&self.root(), use_obsidian, key, ty)?;
        self.took_types(stored);
        Ok(())
    }

    /// PROP-03, PROP-04: forget the type stored for `key`, as if it had
    /// never been set, and tell every window. A refused Add property puts
    /// back what was there before it.
    pub fn clear_property_type(&self, key: &str) -> Result<(), TypesSaveError> {
        let use_obsidian = self.settings().use_obsidian_property_types;
        let stored = clear_type(&self.root(), use_obsidian, key)?;
        self.took_types(stored);
        Ok(())
    }

    /// The types file this vault just saved, if it saved one.
    fn took_types(&self, stored: Option<TypesFile>) {
        if let Some(file) = stored {
            // The watcher would find this too, but a window shouldn't wait.
            // Replaced before the message, so the reload that follows the
            // write finds nothing new and doesn't send it again.
            if replace_types(&mut self.0.borrow_mut(), file) {
                self.send_all(|| WinMsg::PropertyTypesChanged);
            }
        }
    }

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
    pub(super) fn reload_types(&self) {
        let types = read_types(&self.root(), self.settings().use_obsidian_property_types);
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
        assert_eq!(read_types(dir.path(), true), TypesFile::default());
    }

    #[test]
    fn a_malformed_file_reads_as_empty_and_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".burrow")).unwrap();
        let path = dir.path().join(".burrow/types.json");
        fs::write(&path, "{not json").unwrap();
        assert_eq!(read_types(dir.path(), true), TypesFile::default());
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
        assert_eq!(
            read_types(dir.path(), true).get("due"),
            Some(PropType::Text)
        );
        fs::create_dir(dir.path().join(".obsidian")).unwrap();
        fs::write(
            dir.path().join(".obsidian/types.json"),
            r#"{"types": {"due": "date"}}"#,
        )
        .unwrap();
        assert_eq!(
            read_types(dir.path(), true).get("due"),
            Some(PropType::Date)
        );
    }

    fn put(root: &Path, rel: &str, text: &str) -> std::path::PathBuf {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn a_new_type_creates_the_burrow_file() {
        let dir = tempfile::tempdir().unwrap();
        let stored = store_type(dir.path(), true, "due", PropType::Date).unwrap();
        assert_eq!(stored.unwrap().get("due"), Some(PropType::Date));
        assert_eq!(
            fs::read_to_string(dir.path().join(".burrow/types.json")).unwrap(),
            "{\n  \"types\": {\n    \"due\": \"date\"\n  }\n}"
        );
        assert!(!dir.path().join(".obsidian").exists());
    }

    #[test]
    fn the_same_type_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let src = "{\"types\":{\"due\":\"date\"}}";
        let path = put(dir.path(), ".burrow/types.json", src);
        assert!(
            store_type(dir.path(), true, "due", PropType::Date)
                .unwrap()
                .is_none()
        );
        assert_eq!(fs::read_to_string(path).unwrap(), src);
    }

    #[test]
    fn only_the_one_entry_changes_in_obsidians_file() {
        let dir = tempfile::tempdir().unwrap();
        let src = "{\n  \"other\": {\n    \"a\": 1\n  },\n  \"types\": {\n    \"odd\": \"rating\",\n    \"due\": \"text\"\n  },\n  \"z\": [\n    true\n  ]\n}\n";
        let path = put(dir.path(), ".obsidian/types.json", src);
        put(dir.path(), ".burrow/types.json", "{}");
        store_type(dir.path(), true, "due", PropType::Date).unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            src.replace("\"text\"", "\"date\"")
        );
        assert_eq!(
            fs::read_to_string(dir.path().join(".burrow/types.json")).unwrap(),
            "{}"
        );
    }

    #[test]
    fn clearing_forgets_only_the_one_entry() {
        let dir = tempfile::tempdir().unwrap();
        let src = "{\n  \"types\": {\n    \"due\": \"date\",\n    \"n\": \"number\"\n  }\n}\n";
        let path = put(dir.path(), ".burrow/types.json", src);
        let stored = clear_type(dir.path(), true, "due").unwrap();
        assert_eq!(stored.unwrap().get("due"), None);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "{\n  \"types\": {\n    \"n\": \"number\"\n  }\n}\n"
        );
        // Nothing stored for it: nothing written.
        assert!(clear_type(dir.path(), true, "due").unwrap().is_none());
    }

    #[test]
    fn a_malformed_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = put(dir.path(), ".burrow/types.json", "{not json");
        let got = store_type(dir.path(), true, "due", PropType::Date);
        assert!(matches!(got, Err(TypesError::Malformed)));
        assert_eq!(fs::read_to_string(path).unwrap(), "{not json");
    }
}
