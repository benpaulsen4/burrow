use burrow_core::vault::state::*;
use std::path::{Path, PathBuf};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[test]
fn settings_defaults() {
    let d = tempfile::tempdir().unwrap();
    let s = load_settings(d.path());
    assert_eq!(s.new_notes_in, NewNotesIn::CurrentFolder);
    assert_eq!(s.attachment_folder, "attachments");
    assert!(s.use_obsidian_property_types);
}

#[test]
fn settings_round_trip_and_kebab_keys() {
    let d = tempfile::tempdir().unwrap();
    let s = VaultSettings {
        new_notes_in: NewNotesIn::VaultRoot,
        attachment_folder: "files".into(),
        use_obsidian_property_types: false,
    };
    save_settings(d.path(), &s).unwrap();
    assert_eq!(load_settings(d.path()), s);
    let raw = std::fs::read_to_string(burrow_dir(d.path()).join("settings.json")).unwrap();
    assert!(raw.contains("\"new-notes-in\": \"vault-root\""), "{raw}");
}

#[test]
fn settings_ignore_unknown_and_fill_missing() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(burrow_dir(d.path())).unwrap();
    std::fs::write(
        burrow_dir(d.path()).join("settings.json"),
        r#"{"attachment-folder": "pics", "future-thing": 3}"#,
    )
    .unwrap();
    let s = load_settings(d.path());
    assert_eq!(s.attachment_folder, "pics");
    assert_eq!(s.new_notes_in, NewNotesIn::CurrentFolder);
}

#[test]
fn state_round_trip() {
    let d = tempfile::tempdir().unwrap();
    let mut s = VaultState::default();
    s.auto_titled.insert(p("a/b.md"));
    s.expanded.insert(p("a"));
    s.recent = vec![p("a/b.md"), p("c.md")];
    s.windows.push(WindowState {
        note: Some(p("a/b.md")),
        width: 800,
        height: 600,
        sidebar_shown: false,
    });
    save_state(d.path(), &s).unwrap();
    assert_eq!(load_state(d.path()), s);
    let raw = std::fs::read_to_string(burrow_dir(d.path()).join("state.json")).unwrap();
    assert!(
        raw.contains("a/b.md") && raw.contains("auto-titled"),
        "{raw}"
    );
}

#[test]
fn a_window_entry_missing_fields_keeps_the_rest_of_the_state() {
    let s: VaultState =
        serde_json::from_str(r#"{"recent":["r.md"],"windows":[{"note":"a.md"}]}"#).unwrap();
    assert_eq!(s.windows[0].note, Some(p("a.md")));
    assert_eq!(s.recent, vec![p("r.md")]);
}

#[test]
fn missing_state_is_default() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(load_state(d.path()), VaultState::default());
}

#[test]
fn invalid_state_loads_default_and_is_left_alone() {
    let d = tempfile::tempdir().unwrap();
    let dir = burrow_dir(d.path());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("state.json"), "{ not json").unwrap();
    assert_eq!(load_state(d.path()), VaultState::default());
    assert_eq!(
        std::fs::read_to_string(dir.join("state.json")).unwrap(),
        "{ not json"
    );
    std::fs::write(dir.join("settings.json"), "[1,2]").unwrap();
    assert_eq!(load_settings(d.path()), VaultSettings::default());
    assert_eq!(
        std::fs::read_to_string(dir.join("settings.json")).unwrap(),
        "[1,2]"
    );
}

#[test]
fn absolute_paths_are_skipped_on_load() {
    let d = tempfile::tempdir().unwrap();
    let dir = burrow_dir(d.path());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("state.json"),
        r#"{"recent": ["/etc/passwd", "ok.md", "../x.md"],
            "expanded": ["/tmp", "d"],
            "auto-titled": ["/a.md", "b.md"],
            "windows": [{"note": "/abs.md"}, {"note": "n.md"}]}"#,
    )
    .unwrap();
    let s = load_state(d.path());
    assert_eq!(s.recent, vec![p("ok.md")]);
    assert_eq!(s.expanded.into_iter().collect::<Vec<_>>(), vec![p("d")]);
    assert_eq!(
        s.auto_titled.into_iter().collect::<Vec<_>>(),
        vec![p("b.md")]
    );
    assert_eq!(s.windows.len(), 2);
    assert_eq!(s.windows[0].note, None);
    assert_eq!(s.windows[1].note, Some(p("n.md")));
}

#[test]
fn save_creates_burrow_dir() {
    let d = tempfile::tempdir().unwrap();
    save_state(d.path(), &VaultState::default()).unwrap();
    assert!(burrow_dir(d.path()).join("state.json").is_file());
}

#[test]
fn touch_recent_moves_dedupes_and_caps() {
    let mut s = VaultState::default();
    s.touch_recent(Path::new("a.md"));
    s.touch_recent(Path::new("b.md"));
    s.touch_recent(Path::new("a.md"));
    assert_eq!(s.recent, vec![p("a.md"), p("b.md")]);
    for i in 0..RECENT_CAP + 10 {
        s.touch_recent(Path::new(&format!("n{i}.md")));
    }
    assert_eq!(s.recent.len(), RECENT_CAP);
    assert_eq!(s.recent[0], p(&format!("n{}.md", RECENT_CAP + 9)));
}

#[test]
fn most_recent_except_skips_open() {
    let mut s = VaultState::default();
    s.touch_recent(Path::new("a.md"));
    s.touch_recent(Path::new("b.md"));
    s.touch_recent(Path::new("c.md"));
    let open = |q: &Path| q == Path::new("c.md") || q == Path::new("b.md");
    assert_eq!(s.most_recent_except(&open), Some(Path::new("a.md")));
    assert_eq!(s.most_recent_except(&|_| true), None);
}

fn sample() -> VaultState {
    let mut s = VaultState::default();
    for x in ["Projects/a.md", "Projects2/b.md", "Projects.md", "Projects"] {
        s.auto_titled.insert(p(x));
        s.recent.push(p(x));
    }
    s.expanded.insert(p("Projects"));
    s.expanded.insert(p("Projects/sub"));
    s.expanded.insert(p("Projects2"));
    s.windows.push(WindowState {
        note: Some(p("Projects/a.md")),
        ..serde_json::from_str("{}").unwrap()
    });
    s
}

#[test]
fn rename_path_is_component_wise() {
    let mut s = sample();
    s.rename_path(Path::new("Projects"), Path::new("Work"));
    assert_eq!(
        s.recent,
        vec![
            p("Work/a.md"),
            p("Projects2/b.md"),
            p("Projects.md"),
            p("Work")
        ]
    );
    assert!(s.auto_titled.contains(&p("Work/a.md")));
    assert!(s.auto_titled.contains(&p("Projects2/b.md")));
    assert!(!s.auto_titled.contains(&p("Projects/a.md")));
    assert!(s.expanded.contains(&p("Work")) && s.expanded.contains(&p("Work/sub")));
    assert!(s.expanded.contains(&p("Projects2")));
    assert_eq!(s.windows[0].note, Some(p("Work/a.md")));
}

#[test]
fn rename_single_note() {
    let mut s = sample();
    s.rename_path(Path::new("Projects.md"), Path::new("P.md"));
    assert!(s.recent.contains(&p("P.md")));
    assert!(s.recent.contains(&p("Projects/a.md")));
}

#[test]
fn remove_path_is_component_wise() {
    let mut s = sample();
    s.remove_path(Path::new("Projects"));
    assert_eq!(s.recent, vec![p("Projects2/b.md"), p("Projects.md")]);
    assert_eq!(s.auto_titled.len(), 2);
    assert_eq!(
        s.expanded.into_iter().collect::<Vec<_>>(),
        vec![p("Projects2")]
    );
    assert_eq!(s.windows.len(), 1);
    assert_eq!(s.windows[0].note, None);
}

#[test]
fn rename_path_dedupes_recent_keeping_first() {
    let mut s = VaultState {
        recent: vec![p("a.md"), p("b.md"), p("c.md")],
        ..Default::default()
    };
    s.rename_path(Path::new("c.md"), Path::new("a.md"));
    assert_eq!(s.recent, vec![p("a.md"), p("b.md")]);
}

#[test]
fn load_state_dedupes_and_caps_recent() {
    let d = tempfile::tempdir().unwrap();
    let mut s = VaultState {
        recent: vec![p("a.md"), p("b.md"), p("a.md")],
        ..Default::default()
    };
    for i in 0..RECENT_CAP + 5 {
        s.recent.push(p(&format!("n{i}.md")));
    }
    save_state(d.path(), &s).unwrap();
    let loaded = load_state(d.path());
    assert_eq!(&loaded.recent[..3], &[p("a.md"), p("b.md"), p("n0.md")]);
    assert_eq!(loaded.recent.len(), RECENT_CAP);
}
