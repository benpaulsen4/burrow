//! A vault's stored property types (PROP-03): Obsidian's
//! `{"types": {"due": "date", …}}`, in `.obsidian/types.json` or
//! `.burrow/types.json`.
//!
//! The file is kept as parsed JSON, so other top-level members, entries with
//! type names Burrow doesn't know and the order of entries all survive a load
//! and save.

use super::PropType;
use serde_json::{Map, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// One vault's stored property types: Obsidian's `{"types": {"due": "date", …}}`.
#[derive(Clone, Debug, PartialEq)]
pub struct TypesFile {
    root: Map<String, Value>,
    /// Whether the text it was parsed from ended with a newline. A new file
    /// has none, as Obsidian writes it.
    trailing_newline: bool,
}

impl Default for TypesFile {
    fn default() -> Self {
        TypesFile {
            root: Map::new(),
            trailing_newline: false,
        }
    }
}

/// A key's entry in the types file exactly as it was, whatever its type
/// name, or that it had none: what [`TypesFile::put_back`] restores.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeEntry(Option<Value>);

#[derive(Debug)]
pub enum TypesError {
    Io(io::Error),
    Malformed,
}

impl From<io::Error> for TypesError {
    fn from(e: io::Error) -> Self {
        TypesError::Io(e)
    }
}

impl TypesFile {
    /// Fails with `Malformed` unless it's a JSON object whose `types` member,
    /// if there, is an object.
    pub fn parse(json: &str) -> Result<TypesFile, TypesError> {
        let Ok(Value::Object(root)) = serde_json::from_str::<Value>(json) else {
            return Err(TypesError::Malformed);
        };
        if root.get("types").is_some_and(|t| !t.is_object()) {
            return Err(TypesError::Malformed);
        }
        Ok(TypesFile {
            root,
            trailing_newline: json.ends_with('\n'),
        })
    }

    /// A key's stored type. An unknown type name reads as none.
    pub fn get(&self, key: &str) -> Option<PropType> {
        self.root
            .get("types")?
            .as_object()?
            .get(key)?
            .as_str()
            .and_then(PropType::from_name)
    }

    /// Store a type. `false` when it already was this type (nothing to write).
    pub fn set(&mut self, key: &str, ty: PropType) -> bool {
        if self.get(key) == Some(ty) {
            return false;
        }
        let types = self
            .root
            .entry("types")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(map) = types {
            // `insert` keeps an existing key's place and appends a new one.
            map.insert(key.to_string(), Value::String(ty.as_str().to_string()));
        }
        true
    }

    /// Forget a key's stored type, whatever its name. `false` when there
    /// was none (nothing to write). The other entries keep their order.
    pub fn remove(&mut self, key: &str) -> bool {
        let Some(Value::Object(map)) = self.root.get_mut("types") else {
            return false;
        };
        map.shift_remove(key).is_some()
    }

    /// A key's entry as it is now, to put back later.
    pub fn entry(&self, key: &str) -> TypeEntry {
        TypeEntry(
            self.root
                .get("types")
                .and_then(Value::as_object)
                .and_then(|map| map.get(key))
                .cloned(),
        )
    }

    /// Put a key's entry back as [`entry`](Self::entry) found it: the same
    /// value in the same place, or none. `false` when it already was.
    pub fn put_back(&mut self, key: &str, entry: TypeEntry) -> bool {
        if self.entry(key) == entry {
            return false;
        }
        let Some(value) = entry.0 else {
            return self.remove(key);
        };
        let types = self
            .root
            .entry("types")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(map) = types {
            map.insert(key.to_string(), value);
        }
        true
    }

    /// The file's text.
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(&self.root)
            .expect("a JSON object with string keys serialises");
        if self.trailing_newline {
            text.push('\n');
        }
        text
    }
}

/// PROP-03: `.obsidian/types.json` when `use_obsidian` is on and that file
/// exists; otherwise `.burrow/types.json`.
pub fn types_path(vault_root: &Path, use_obsidian: bool) -> PathBuf {
    let obsidian = vault_root.join(".obsidian").join("types.json");
    if use_obsidian && obsidian.is_file() {
        obsidian
    } else {
        vault_root.join(".burrow").join("types.json")
    }
}

/// A missing file is an empty `TypesFile`.
pub fn load(path: &Path) -> Result<TypesFile, TypesError> {
    match fs::read(path) {
        Ok(bytes) => {
            let text = String::from_utf8(bytes).map_err(|_| TypesError::Malformed)?;
            TypesFile::parse(&text)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(TypesFile::default()),
        Err(e) => Err(TypesError::Io(e)),
    }
}

/// Writes atomically through `crate::fs` (FILE-02), creating `.burrow/` if
/// needed. Doesn't write when the bytes wouldn't change (FILE-03).
pub fn save(path: &Path, types: &TypesFile) -> Result<(), TypesError> {
    let text = types.to_json();
    if fs::read(path).is_ok_and(|old| old == text.as_bytes()) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    crate::fs::write_note(path, &text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rejects_what_is_not_a_types_file() {
        for bad in [
            "",
            "[]",
            "3",
            "\"x\"",
            "{",
            "{\"types\": []}",
            "{\"types\": 3}",
        ] {
            assert!(
                matches!(TypesFile::parse(bad), Err(TypesError::Malformed)),
                "{bad}"
            );
        }
        assert!(TypesFile::parse("{}").is_ok());
        assert!(TypesFile::parse("{\"types\": {}}").is_ok());
    }

    #[test]
    fn get_reads_known_types_and_ignores_unknown_ones() {
        let t = TypesFile::parse(
            r#"{"types": {"due": "date", "n": "number", "odd": "rating", "bad": 3}}"#,
        )
        .unwrap();
        assert_eq!(t.get("due"), Some(PropType::Date));
        assert_eq!(t.get("n"), Some(PropType::Number));
        assert_eq!(t.get("odd"), None);
        assert_eq!(t.get("bad"), None);
        assert_eq!(t.get("missing"), None);
        assert_eq!(TypesFile::default().get("due"), None);
    }

    #[test]
    fn set_reports_whether_anything_changed() {
        let mut t = TypesFile::default();
        assert!(t.set("due", PropType::Date));
        assert!(!t.set("due", PropType::Date));
        assert!(t.set("due", PropType::DateTime));
        assert_eq!(t.get("due"), Some(PropType::DateTime));
    }

    #[test]
    fn remove_reports_whether_anything_changed_and_keeps_the_rest() {
        let src = "{\n  \"types\": {\n    \"a\": \"text\",\n    \"b\": \"date\",\n    \"c\": \"number\"\n  }\n}\n";
        let mut t = TypesFile::parse(src).unwrap();
        assert!(t.remove("a"));
        assert!(!t.remove("a"));
        assert!(!t.remove("missing"));
        assert_eq!(t.get("a"), None);
        assert_eq!(
            t.to_json(),
            "{\n  \"types\": {\n    \"b\": \"date\",\n    \"c\": \"number\"\n  }\n}\n"
        );
        assert!(!TypesFile::default().remove("a"));
    }

    #[test]
    fn an_entry_put_back_is_exactly_what_was_there() {
        let src = "{\n  \"types\": {\n    \"odd\": \"rating\",\n    \"bad\": 3,\n    \"due\": \"date\"\n  }\n}\n";
        let mut t = TypesFile::parse(src).unwrap();
        for key in ["odd", "bad", "due", "new"] {
            let before = t.entry(key);
            t.set(key, PropType::Number);
            assert!(t.put_back(key, before), "{key}");
            assert_eq!(t.to_json(), src, "{key}");
        }
        // Already as it was: nothing to write.
        assert!(!t.put_back("odd", t.entry("odd")));
        assert!(!t.put_back("new", t.entry("new")));
    }

    #[test]
    fn set_replaces_an_unknown_type_name() {
        let mut t = TypesFile::parse(r#"{"types": {"odd": "rating"}}"#).unwrap();
        assert!(t.set("odd", PropType::Text));
        assert_eq!(t.get("odd"), Some(PropType::Text));
    }

    #[test]
    fn nothing_is_lost_and_order_is_kept() {
        let src = "{\n  \"other\": {\n    \"a\": 1\n  },\n  \"types\": {\n    \"b\": \"rating\",\n    \"a\": \"text\"\n  },\n  \"z\": [\n    true\n  ]\n}\n";
        let mut t = TypesFile::parse(src).unwrap();
        assert_eq!(t.to_json(), src);
        assert!(t.set("a", PropType::Number));
        assert!(t.set("c", PropType::Tags));
        assert_eq!(
            t.to_json(),
            "{\n  \"other\": {\n    \"a\": 1\n  },\n  \"types\": {\n    \"b\": \"rating\",\n    \"a\": \"number\",\n    \"c\": \"tags\"\n  },\n  \"z\": [\n    true\n  ]\n}\n"
        );
    }

    #[test]
    fn trailing_newline_state_is_kept() {
        let mut t = TypesFile::default();
        t.set("a", PropType::Text);
        assert_eq!(
            t.to_json(),
            "{\n  \"types\": {\n    \"a\": \"text\"\n  }\n}"
        );
        let t = TypesFile::parse("{}\n").unwrap();
        assert_eq!(t.to_json(), "{}\n");
    }

    #[test]
    fn path_prefers_an_existing_obsidian_file_when_on() {
        let dir = tempfile::tempdir().unwrap();
        let burrow = dir.path().join(".burrow").join("types.json");
        assert_eq!(types_path(dir.path(), true), burrow);
        fs::create_dir(dir.path().join(".obsidian")).unwrap();
        assert_eq!(types_path(dir.path(), true), burrow);
        let obsidian = dir.path().join(".obsidian").join("types.json");
        fs::write(&obsidian, "{}").unwrap();
        assert_eq!(types_path(dir.path(), true), obsidian);
        assert_eq!(types_path(dir.path(), false), burrow);
    }

    #[test]
    fn a_missing_file_loads_empty() {
        let dir = tempfile::tempdir().unwrap();
        let t = load(&dir.path().join("types.json")).unwrap();
        assert_eq!(t, TypesFile::default());
    }

    #[test]
    fn a_malformed_file_is_malformed_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("types.json");
        fs::write(&path, "{\"types\": [").unwrap();
        assert!(matches!(load(&path), Err(TypesError::Malformed)));
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"types\": [");
    }

    #[test]
    fn save_creates_the_folder_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".burrow").join("types.json");
        let mut t = load(&path).unwrap();
        t.set("due", PropType::Date);
        save(&path, &t).unwrap();
        assert_eq!(load(&path).unwrap(), t);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "{\n  \"types\": {\n    \"due\": \"date\"\n  }\n}"
        );
    }

    #[test]
    fn save_does_not_write_unchanged_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("types.json");
        fs::write(&path, "{\n  \"types\": {}\n}\n").unwrap();
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        let t = load(&path).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        save(&path, &t).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn save_writes_through_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.json");
        let link = dir.path().join("types.json");
        fs::write(&real, "{}").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut t = load(&link).unwrap();
        t.set("a", PropType::Checkbox);
        save(&link, &t).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(fs::read_to_string(&real).unwrap().contains("checkbox"));
    }
}
