//! Vault scan, natural sort and the generated test vault (VLT-01, NAV-01).

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use burrow_core::fixture::write_test_vault;
use burrow_core::vault::{
    Entry, EntryKind, LARGE_NOTE_BYTES, entry_at, is_hidden_name, is_image_path, is_note_path,
    natural_cmp, scan, scan_folder, sort_entries,
};

fn touch(root: &Path, rel: &str, body: &[u8]) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, body).unwrap();
}

fn entry(path: &str, kind: EntryKind) -> Entry {
    Entry {
        path: PathBuf::from(path),
        kind,
        symlink: false,
    }
}

fn note() -> EntryKind {
    EntryKind::Note { large: false }
}

fn paths(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| e.path.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn natural_cmp_orders_digit_runs_numerically() {
    assert_eq!(natural_cmp("note 2", "note 10"), Ordering::Less);
    assert_eq!(natural_cmp("note 10", "note 2"), Ordering::Greater);
    assert_eq!(natural_cmp("a1b2", "a1b10"), Ordering::Less);
    assert_eq!(natural_cmp("x", "x"), Ordering::Equal);
}

#[test]
fn natural_cmp_ignores_case() {
    assert_eq!(natural_cmp("a", "B"), Ordering::Less);
    assert_eq!(natural_cmp("B", "a"), Ordering::Greater);
}

#[test]
fn natural_cmp_folds_accents_so_equal_bases_sort_together() {
    // The accent only breaks a tie between otherwise equal names.
    assert_eq!(natural_cmp("Äpfel", "apfel"), Ordering::Greater);
    assert_eq!(natural_cmp("Äpfel", "apfelz"), Ordering::Less);
    assert_eq!(natural_cmp("Äpfel", "Zebra"), Ordering::Less);
}

#[test]
fn natural_cmp_is_stable_for_names_differing_only_in_case() {
    assert_eq!(natural_cmp("Abc", "abc"), "Abc".cmp("abc"));
    assert_ne!(natural_cmp("Abc", "abc"), Ordering::Equal);
    assert_eq!(
        natural_cmp("abc", "Abc"),
        natural_cmp("Abc", "abc").reverse()
    );
}

#[test]
fn natural_cmp_handles_huge_and_leading_zero_runs() {
    let big = "9".repeat(40);
    let bigger = format!("1{}", "0".repeat(40));
    assert_eq!(natural_cmp(&big, &bigger), Ordering::Less);
    assert_eq!(natural_cmp("a2", "a02"), "a2".cmp("a02"));
    assert_eq!(natural_cmp("a02", "a10"), Ordering::Less);
}

#[test]
fn path_predicates() {
    assert!(is_hidden_name(".burrow".as_ref()));
    assert!(!is_hidden_name("note.md".as_ref()));
    assert!(is_note_path(Path::new("a/b.md")));
    assert!(is_note_path(Path::new("B.MD")));
    assert!(is_note_path(Path::new("B.Md")));
    assert!(!is_note_path(Path::new("b.markdown")));
    assert!(!is_note_path(Path::new("md")));
    assert!(is_image_path(Path::new("p.PNG")));
    for ext in ["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp"] {
        assert!(is_image_path(Path::new(&format!("x.{ext}"))), "{ext}");
    }
    assert!(!is_image_path(Path::new("x.txt")));
}

#[test]
fn sort_entries_puts_folders_first_per_parent() {
    let mut v = vec![
        entry("b.md", note()),
        entry("Z/inner.md", note()),
        entry("a.md", note()),
        entry("Z", EntryKind::Folder),
        entry("A/x.md", note()),
        entry("A", EntryKind::Folder),
        entry("A/sub", EntryKind::Folder),
        entry("A/sub/deep.md", note()),
    ];
    sort_entries(&mut v);
    assert_eq!(
        paths(&v),
        [
            "A",
            "A/sub",
            "A/sub/deep.md",
            "A/x.md",
            "Z",
            "Z/inner.md",
            "a.md",
            "b.md"
        ]
    );
}

#[test]
fn scan_lists_only_notes_images_folders_and_skips_dot_entries() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    touch(r, "a.md", b"x");
    touch(r, "UP.MD", b"x");
    touch(r, "old.markdown", b"x");
    touch(r, "pic.PNG", b"x");
    touch(r, "data.bin", b"x");
    touch(r, ".hidden.md", b"x");
    touch(r, ".obsidian/app.json", b"{}");
    touch(r, ".trash/gone.md", b"x");
    touch(r, ".burrow/index.db", b"x");
    touch(r, "dir/.secret.md", b"x");
    touch(r, "dir/n.md", b"x");
    fs::create_dir(r.join("empty")).unwrap();

    let got = scan(r).unwrap();
    let kinds: Vec<_> = got
        .iter()
        .map(|e| (e.path.to_str().unwrap(), e.kind.clone()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("dir", EntryKind::Folder),
            ("dir/n.md", note()),
            ("empty", EntryKind::Folder),
            ("a.md", note()),
            ("data.bin", EntryKind::Other),
            ("old.markdown", EntryKind::Other),
            ("pic.PNG", EntryKind::Image),
            ("UP.MD", note()),
        ]
    );
    assert!(got.iter().all(|e| !e.symlink));
}

#[test]
fn scan_marks_large_notes_only_above_the_limit() {
    let t = tempfile::tempdir().unwrap();
    let f = fs::File::create(t.path().join("exact.md")).unwrap();
    f.set_len(LARGE_NOTE_BYTES).unwrap();
    let f = fs::File::create(t.path().join("over.md")).unwrap();
    f.set_len(LARGE_NOTE_BYTES + 1).unwrap();
    let got = scan(t.path()).unwrap();
    assert_eq!(got[0], entry("exact.md", EntryKind::Note { large: false }));
    assert_eq!(got[1], entry("over.md", EntryKind::Note { large: true }));
}

#[cfg(unix)]
#[test]
fn scan_handles_symlinks() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    touch(r, "real/inner.md", b"x");
    touch(r, "target.md", &[b'x'; 20]);
    symlink(r.join("real"), r.join("linkdir")).unwrap();
    symlink(r.join("target.md"), r.join("linknote.md")).unwrap();
    symlink(r.join("missing.md"), r.join("broken.md")).unwrap();

    let got = scan(r).unwrap();
    assert_eq!(
        paths(&got),
        [
            "real",
            "real/inner.md",
            "broken.md",
            "linkdir",
            "linknote.md",
            "target.md"
        ]
    );
    let by = |p: &str| got.iter().find(|e| e.path == Path::new(p)).unwrap().clone();
    assert_eq!(
        by("linkdir"),
        Entry {
            path: "linkdir".into(),
            kind: EntryKind::Other,
            symlink: true
        }
    );
    assert_eq!(
        by("linknote.md"),
        Entry {
            path: "linknote.md".into(),
            kind: note(),
            symlink: true
        }
    );
    assert_eq!(by("broken.md").kind, EntryKind::Other);
    assert!(by("broken.md").symlink);
    assert!(!by("target.md").symlink);
}

#[cfg(unix)]
#[test]
fn symlinked_note_size_comes_from_its_target() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let big = fs::File::create(r.join("big.md")).unwrap();
    big.set_len(LARGE_NOTE_BYTES + 1).unwrap();
    symlink("big.md", r.join("link.md")).unwrap();
    let got = scan(r).unwrap();
    let l = got.iter().find(|e| e.path == Path::new("link.md")).unwrap();
    assert_eq!(l.kind, EntryKind::Note { large: true });
    assert!(l.symlink);
}

#[cfg(unix)]
#[test]
fn unreadable_subfolder_is_skipped_but_unreadable_root_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    touch(r, "open/a.md", b"x");
    touch(r, "locked/b.md", b"x");
    fs::set_permissions(r.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    // Root can read anything, so the folder cannot be made unreadable.
    let can_read = fs::read_dir(r.join("locked")).is_ok();
    let got = scan(r).unwrap();
    fs::set_permissions(r.join("locked"), fs::Permissions::from_mode(0o755)).unwrap();
    if can_read {
        burrow_core::fixture::skip_test("directory permissions are not enforced for this user");
        return;
    }
    assert_eq!(paths(&got), ["locked", "open", "open/a.md"]);
    assert!(scan(&r.join("nope")).is_err());
}

#[test]
fn scan_folder_lists_one_folder_recursively_with_vault_relative_paths() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    touch(r, "top.md", b"x");
    touch(r, "A/one.md", b"x");
    touch(r, "A/B/two.md", b"x");
    touch(r, "A/.hid.md", b"x");
    touch(r, "C/three.md", b"x");
    let got = scan_folder(r, Path::new("A")).unwrap();
    assert_eq!(paths(&got), ["A/B", "A/B/two.md", "A/one.md"]);
    assert!(scan_folder(r, Path::new("gone")).is_err());
    assert_eq!(scan_folder(r, Path::new("")).unwrap(), scan(r).unwrap());
}

#[test]
fn generated_test_vault_scans_to_the_expected_entries() {
    let t = tempfile::tempdir().unwrap();
    write_test_vault(t.path()).unwrap();
    let got = scan(t.path()).unwrap();
    let list: Vec<String> = got
        .iter()
        .map(|e| {
            let k = match &e.kind {
                EntryKind::Folder => "folder",
                EntryKind::Note { large: false } => "note",
                EntryKind::Note { large: true } => "large",
                EntryKind::Image => "image",
                EntryKind::Other => "other",
            };
            format!(
                "{k}{} {}",
                if e.symlink { "@" } else { "" },
                e.path.display()
            )
        })
        .collect();
    assert_eq!(
        list,
        [
            "folder attachments",
            "image attachments/pic.png",
            "folder Empty folder",
            "folder Projects",
            "folder Projects/Homelab",
            "note Projects/Homelab/Network.md",
            "note Projects/Plan.md",
            "folder Recipes",
            "note Recipes/Pancakes.md",
            "note apple.md",
            "note Banana.md",
            "note BOM.md",
            "note CRLF.md",
            "large Huge.md",
            "note Long note.md",
            "note No trailing newline.md",
            "note Not UTF-8.md",
            "note Note 1.md",
            "note Note 2.md",
            "note Note 10.md",
            "note@ Plan link.md",
            "note R1 reference.md",
            "other@ Recipes link",
            "note Unicode — ✓ café.md",
        ]
    );
    let png = fs::read(t.path().join("attachments/pic.png")).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        fs::read(t.path().join("Not UTF-8.md")).unwrap(),
        [0xFF, 0xFE]
    );
    assert!(
        fs::read(t.path().join("BOM.md"))
            .unwrap()
            .starts_with(b"\xEF\xBB\xBF")
    );
    assert!(
        fs::read_to_string(t.path().join("CRLF.md"))
            .unwrap()
            .contains("\r\n")
    );
    assert!(
        !fs::read_to_string(t.path().join("No trailing newline.md"))
            .unwrap()
            .ends_with('\n')
    );
    assert_eq!(
        fs::metadata(t.path().join("Huge.md")).unwrap().len(),
        LARGE_NOTE_BYTES + 1
    );
    assert!(t.path().join(".obsidian/app.json").exists());
}

#[test]
fn entry_at_classifies_one_path() {
    let t = tempfile::tempdir().unwrap();
    touch(t.path(), "Sub/a.md", b"x");
    touch(t.path(), "pic.PNG", b"x");
    touch(t.path(), ".hidden/b.md", b"x");
    let at = |p: &str| entry_at(t.path(), Path::new(p));
    assert_eq!(at("Sub/a.md"), Some(entry("Sub/a.md", note())));
    assert_eq!(at("Sub"), Some(entry("Sub", EntryKind::Folder)));
    assert_eq!(at("pic.PNG"), Some(entry("pic.PNG", EntryKind::Image)));
    // Gone, hidden, or the root itself: nothing.
    assert_eq!(at("nope.md"), None);
    assert_eq!(at(".hidden/b.md"), None);
    assert_eq!(at(""), None);
    // The same answer the scan gives.
    let scanned = scan(t.path()).unwrap();
    for e in &scanned {
        assert_eq!(at(e.path.to_str().unwrap()).as_ref(), Some(e));
    }
}
