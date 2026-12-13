//! App-wide settings in GSettings (VLT-04, spec §12).
//!
//! The schema is compiled at build time into OUT_DIR (`build.rs`), so dev
//! builds need nothing installed. An installed build finds the system copy.

use relm4::gtk::gio;
use relm4::gtk::gio::prelude::*;
use std::path::{Path, PathBuf};

pub const SCHEMA_ID: &str = "tech.benpaulsen.Burrow";

/// Most recent vaults kept (VLT-05).
const RECENT_MAX: usize = 10;

fn schema() -> Option<gio::SettingsSchema> {
    let default = gio::SettingsSchemaSource::default();
    // Prefer the dev copy: it matches this binary's code.
    let dev_dir = Path::new(env!("OUT_DIR")).join("schemas");
    let dev = dev_dir
        .join("gschemas.compiled")
        .exists()
        .then(|| gio::SettingsSchemaSource::from_directory(&dev_dir, default.as_ref(), false).ok())
        .flatten();
    dev.or(default)?.lookup(SCHEMA_ID, true)
}

/// The app's settings, on the default backend (dconf on a desktop). Panics
/// if no schema is found: that's a broken build or install.
pub fn settings() -> gio::Settings {
    let schema = schema().unwrap_or_else(|| panic!("GSettings schema {SCHEMA_ID} not found"));
    gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None)
}

/// Settings in memory, for tests and the developer modes: nothing reaches
/// the user's dconf.
#[cfg(feature = "dev")]
pub fn in_memory() -> gio::Settings {
    let schema = schema().expect("schema");
    gio::Settings::new_full(&schema, Some(&gio::memory_settings_backend_new()), None)
}

/// The vault open when Burrow last quit; `None` on first run (VLT-04).
pub fn last_vault(s: &gio::Settings) -> Option<PathBuf> {
    let v = s.string("last-vault");
    (!v.is_empty()).then(|| PathBuf::from(v.as_str()))
}

/// Vaults, most recently opened first.
pub fn recent_vaults(s: &gio::Settings) -> Vec<PathBuf> {
    s.strv("recent-vaults")
        .iter()
        .map(|g| PathBuf::from(g.as_str()))
        .collect()
}

/// Make `root` the last vault and put it first in recent-vaults (VLT-05):
/// de-duplicated, at most ten.
pub fn remember_vault(s: &gio::Settings, root: &Path) {
    let root = root.to_string_lossy();
    let mut recent: Vec<String> = s
        .strv("recent-vaults")
        .iter()
        .map(|g| g.to_string())
        .filter(|v| *v != root)
        .collect();
    recent.insert(0, root.to_string());
    recent.truncate(RECENT_MAX);
    let recent: Vec<&str> = recent.iter().map(String::as_str).collect();
    s.set_strv("recent-vaults", recent.as_slice()).ok();
    s.set_string("last-vault", &root).ok();
}

/// The spell check language chosen from the editor's menu; `None` means
/// the system language (ED-22, §20).
pub fn spell_language(s: &gio::Settings) -> Option<String> {
    let v = s.string("spell-language");
    (!v.is_empty()).then(|| v.to_string())
}

/// Remember `code` as the spell check language, app-wide (ED-22).
pub fn remember_spell_language(s: &gio::Settings, code: &str) {
    if s.string("spell-language") != code {
        s.set_string("spell-language", code).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let s = in_memory();
        assert_eq!(last_vault(&s), None);
        assert!(recent_vaults(&s).is_empty());
        assert!(s.boolean("use-system-font"));
        assert_eq!(s.string("editor-font"), "");
        assert!(s.boolean("spell-check"));
        assert_eq!(spell_language(&s), None);
        assert!(!s.boolean("show-markdown-syntax"));
        assert_eq!(s.string("line-width"), "medium");
        // A value the enum doesn't have is refused, not stored.
        assert!(s.set_string("line-width", "huge").is_err());
        s.set_string("line-width", "wide").unwrap();
        assert_eq!(s.enum_("line-width"), 2);
    }

    #[test]
    fn remember_moves_to_front_and_dedupes() {
        let s = in_memory();
        for p in ["/a", "/b", "/a"] {
            remember_vault(&s, Path::new(p));
        }
        assert_eq!(
            recent_vaults(&s),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        assert_eq!(last_vault(&s), Some(PathBuf::from("/a")));
    }

    #[test]
    fn recent_is_capped_at_ten() {
        let s = in_memory();
        for i in 0..12 {
            remember_vault(&s, Path::new(&format!("/v{i}")));
        }
        let r = recent_vaults(&s);
        assert_eq!(r.len(), 10);
        assert_eq!(r[0], PathBuf::from("/v11"));
        assert_eq!(r[9], PathBuf::from("/v2"));
    }

    #[test]
    fn spell_language_is_remembered() {
        let s = in_memory();
        remember_spell_language(&s, "de_DE");
        assert_eq!(spell_language(&s).as_deref(), Some("de_DE"));
        remember_spell_language(&s, "");
        assert_eq!(spell_language(&s), None);
    }

    #[test]
    fn two_in_memory_settings_dont_share() {
        let (a, b) = (in_memory(), in_memory());
        remember_vault(&a, Path::new("/x"));
        assert_eq!(last_vault(&b), None);
    }
}
