use burrow_core::fs::*;
use std::borrow::Cow;
use std::os::unix::fs::PermissionsExt;

#[test]
fn detects_line_endings() {
    assert_eq!(detect_line_ending("a\r\nb"), LineEnding::CrLf);
    assert_eq!(detect_line_ending("a\nb"), LineEnding::Lf);
    assert_eq!(detect_line_ending("no breaks"), LineEnding::Lf);
}

#[test]
fn detects_line_endings_on_empty_text() {
    assert_eq!(detect_line_ending(""), LineEnding::Lf);
    assert!(matches!(
        normalize_line_endings("", LineEnding::Lf),
        Cow::Borrowed(_)
    ));
    assert!(matches!(
        normalize_line_endings("", LineEnding::CrLf),
        Cow::Borrowed(_)
    ));
}

#[test]
fn lone_cr_is_left_alone_in_both_modes() {
    assert!(matches!(
        normalize_line_endings("a\rb", LineEnding::Lf),
        Cow::Borrowed("a\rb")
    ));
    assert!(matches!(
        normalize_line_endings("a\rb", LineEnding::CrLf),
        Cow::Borrowed("a\rb")
    ));
}

#[test]
fn crlf_file_gets_crlf_for_new_lines_only() {
    let typed = "one\r\ntwo\nthree\r\n";
    assert_eq!(
        normalize_line_endings(typed, LineEnding::CrLf),
        "one\r\ntwo\r\nthree\r\n"
    );
}

#[test]
fn unchanged_text_is_borrowed_not_copied() {
    assert!(matches!(
        normalize_line_endings("a\nb\n", LineEnding::Lf),
        Cow::Borrowed(_)
    ));
    assert!(matches!(
        normalize_line_endings("a\r\nb\r\n", LineEnding::CrLf),
        Cow::Borrowed(_)
    ));
}

#[test]
fn atomic_write_replaces_contents_and_keeps_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Note.md");
    std::fs::write(&path, "old").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();

    write_atomic(&path, "new ✓").unwrap();

    assert_eq!(std::fs::read_to_string(&path).unwrap(), "new ✓");
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "temporary file left behind");
}

#[test]
fn atomic_write_creates_new_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("New.md");
    write_atomic(&path, "hello").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
}

#[test]
fn failed_write_to_missing_folder_errors() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("no-such-dir").join("Note.md");
    assert!(write_atomic(&missing, "x").is_err());
}

#[test]
fn failed_write_leaves_original_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Note.md");
    std::fs::write(&path, "original").unwrap();

    // Make the folder read-only so the temporary file cannot be created.
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    let probe = dir.path().join("probe");
    let privileged = std::fs::File::create(&probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    if privileged {
        // Running as root ignores the mode bits, so the failure cannot be forced.
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        burrow_core::fixture::skip_test("directory permissions are not enforced for this user");
        return;
    }

    let result = write_atomic(&path, "replacement");
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();

    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "temporary file left behind");
}

#[test]
fn read_rejects_non_utf8() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.md");
    std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
    assert!(matches!(read_note(&path), Err(ReadError::NotUtf8)));
}

#[test]
fn read_rejects_nul_in_valid_utf8() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nul.md");
    std::fs::write(&path, "text\0more").unwrap();
    assert!(matches!(read_note(&path), Err(ReadError::NotUtf8)));
}

#[test]
fn bom_round_trips_byte_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bom.md");
    let original = "\u{feff}# Title\r\nbody\r\n";
    std::fs::write(&path, original.as_bytes()).unwrap();

    let text = read_note(&path).unwrap();
    assert!(text.starts_with('\u{feff}'));
    write_atomic(&path, &text).unwrap();

    assert_eq!(std::fs::read(&path).unwrap(), original.as_bytes());
}

#[test]
fn atomic_write_survives_a_maximum_length_title() {
    // NOTE-04 allows 250-byte titles; with ".md" that is 253 bytes, and the
    // temporary file name must not grow with it (NAME_MAX is 255).
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(format!("{}.md", "a".repeat(250)));
    write_atomic(&path, "one").unwrap();
    write_atomic(&path, "two").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        1,
        "no temp file left behind"
    );
}

#[test]
fn atomic_write_keeps_a_private_note_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secret.md");
    std::fs::write(&path, "old").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    write_atomic(&path, "new").unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn newline_strings() {
    assert_eq!(LineEnding::Lf.newline(), "\n");
    assert_eq!(LineEnding::CrLf.newline(), "\r\n");
}

#[test]
fn content_hash_distinguishes_bytes() {
    assert_eq!(content_hash(b"abc"), content_hash(b"abc"));
    assert_ne!(content_hash(b"abc"), content_hash(b"abd"));
}

#[test]
fn write_note_keeps_a_symlink_and_writes_the_target() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.md");
    let mid = dir.path().join("mid.md");
    let link = dir.path().join("link.md");
    std::fs::write(&real, "old").unwrap();
    std::os::unix::fs::symlink(&real, &mid).unwrap();
    std::os::unix::fs::symlink(&mid, &link).unwrap();

    write_note(&link, "new").unwrap();

    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(std::fs::symlink_metadata(&mid).unwrap().is_symlink());
    assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
}

#[test]
fn write_note_writes_through_a_dangling_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("sub").join("gone.md");
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    let mid = dir.path().join("mid.md");
    let link = dir.path().join("link.md");
    // A relative link to a missing file, behind another link.
    std::os::unix::fs::symlink("sub/gone.md", &mid).unwrap();
    std::os::unix::fs::symlink("mid.md", &link).unwrap();

    write_note(&link, "kept").unwrap();

    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(std::fs::symlink_metadata(&mid).unwrap().is_symlink());
    assert_eq!(std::fs::read_to_string(&missing).unwrap(), "kept");
}

#[test]
fn write_note_gives_up_on_a_symlink_loop() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.md"), dir.path().join("b.md"));
    std::os::unix::fs::symlink("b.md", &a).unwrap();
    std::os::unix::fs::symlink("a.md", &b).unwrap();
    assert!(write_note(&a, "x").is_err());
    assert!(std::fs::symlink_metadata(&a).unwrap().is_symlink());
}

#[test]
fn write_note_replaces_a_read_only_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ro.md");
    std::fs::write(&path, "old").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    write_note(&path, "new").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
}

#[test]
fn write_note_creates_a_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fresh.md");
    write_note(&path, "hi").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hi");
}

#[test]
fn rename_no_replace_moves_and_refuses_to_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.md"), dir.path().join("b.md"));
    std::fs::write(&a, "A").unwrap();
    rename_no_replace(&a, &b).unwrap();
    assert!(!a.exists());
    assert_eq!(std::fs::read(&b).unwrap(), b"A");
    // A target that appeared after any earlier check: refused, both intact.
    std::fs::write(&a, "new").unwrap();
    let err = rename_no_replace(&a, &b).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&a).unwrap(), b"new");
    assert_eq!(std::fs::read(&b).unwrap(), b"A");
    // A dangling symlink at the target counts as taken too.
    let l = dir.path().join("l.md");
    std::os::unix::fs::symlink("nowhere", &l).unwrap();
    assert!(rename_no_replace(&a, &l).is_err());
    assert_eq!(std::fs::read(&a).unwrap(), b"new");
}

#[test]
fn rename_no_replace_allows_a_case_only_rename() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("plan.md"), dir.path().join("Plan.md"));
    std::fs::write(&a, "x").unwrap();
    rename_no_replace(&a, &b).unwrap();
    assert_eq!(std::fs::read(&b).unwrap(), b"x");
    assert!(!a.exists());
}

#[test]
fn rename_no_replace_refuses_a_case_variant_that_is_another_file() {
    // On a case-sensitive filesystem `plan.md` and `Plan.md` can be two
    // different notes: a case-only rename must not overwrite the other one.
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("plan.md"), dir.path().join("Plan.md"));
    std::fs::write(&a, "mine").unwrap();
    std::fs::write(&b, "theirs").unwrap();
    let err = rename_no_replace(&a, &b).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&a).unwrap(), b"mine");
    assert_eq!(std::fs::read(&b).unwrap(), b"theirs");
}

#[test]
fn create_new_writes_a_new_file_and_never_replaces_one() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("Pasted image 1.png");
    create_new(&p, |f| f.write_all(b"one")).unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), b"one");
    let err = create_new(&p, |f| f.write_all(b"two")).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&p).unwrap(), b"one");
    // Only the file: no temporary file is left beside it.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn create_new_leaves_nothing_when_filling_fails() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.bin");
    let err = create_new(&p, |_| Err(std::io::Error::other("disk full"))).unwrap_err();
    assert_eq!(err.to_string(), "disk full");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn a_leftover_temp_file_doesnt_block_the_next_save() {
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join("Note.md");
    std::fs::write(&note, "old").unwrap();
    // Leftovers a crash in an earlier run with this PID could have left.
    // The counter is process-wide and other tests advance it, so cover
    // every value this test binary can reach. Stay under the 64 names a save
    // tries, so the first save always gets past them.
    for n in 0..60 {
        let name = format!(".burrow-{}-{n}.tmp", std::process::id());
        std::fs::write(dir.path().join(name), "stale").unwrap();
    }
    for i in 0..8 {
        write_atomic(&note, &format!("new {i}")).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "new 7");
    // A save steps past a leftover; it never overwrites or removes one,
    // since it can't know whose it is.
    for n in 0..60 {
        let name = format!(".burrow-{}-{n}.tmp", std::process::id());
        let left = std::fs::read_to_string(dir.path().join(&name));
        assert_eq!(left.ok().as_deref(), Some("stale"), "{name}");
    }
}

/// Plant a leftover `.burrow-{pid}-{n}.tmp` holding "stale" for each `n`.
/// The counter is process-wide and other tests advance it, so these tests
/// plant a range ahead instead of reading it.
fn plant_leftovers(dir: &std::path::Path, ns: impl Iterator<Item = u32>) -> Vec<String> {
    ns.map(|n| {
        let name = format!(".burrow-{}-{n}.tmp", std::process::id());
        std::fs::write(dir.join(&name), "stale").unwrap();
        name
    })
    .collect()
}

fn assert_all_stale(dir: &std::path::Path, leftovers: &[String]) {
    for name in leftovers {
        let left = std::fs::read_to_string(dir.join(name));
        assert_eq!(left.ok().as_deref(), Some("stale"), "{name}");
    }
}

#[test]
fn a_leftover_temp_file_doesnt_block_a_new_note() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    // Under the 64 names one call tries, so the first call gets past them.
    let leftovers = plant_leftovers(dir.path(), 0..60);
    for i in 0..4 {
        let note = dir.path().join(format!("New {i}.md"));
        create_new(&note, |f| f.write_all(b"fresh")).unwrap();
        assert_eq!(std::fs::read_to_string(&note).unwrap(), "fresh");
    }
    assert_all_stale(dir.path(), &leftovers);
}

#[test]
fn a_leftover_temp_file_doesnt_push_a_backup_off_its_hard_link() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join("Note.md");
    std::fs::write(&note, "old").unwrap();
    let inode = std::fs::metadata(&note).unwrap().ino();
    // A batch takes a temporary name for the new bytes, then one for the
    // backup. Free slots every 31 names, each followed by a run of leftovers,
    // put a collision right in front of the backup whatever the counter is.
    let leftovers = plant_leftovers(dir.path(), (0..400).filter(|n| n % 31 != 0));
    let missing = dir.path().join("missing.md");
    let to = dir.path().join("elsewhere.md");
    // The rename fails, so the batch rolls back: it renames the backup over
    // the note. A hard-linked backup is the original inode; the copy that
    // follows a failed link is a new one.
    let r = apply_batch(
        &[BatchWrite {
            path: note.clone(),
            contents: "new".into(),
            expected: None,
        }],
        &[BatchRename { from: missing, to }],
    );
    assert!(matches!(r, Err(BatchError::Rename { ref unrestored, .. }) if unrestored.is_empty()));
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "old");
    assert_eq!(std::fs::metadata(&note).unwrap().ino(), inode);
    assert_all_stale(dir.path(), &leftovers);
    let mut left: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n != "Note.md" && !leftovers.contains(n))
        .collect();
    left.sort();
    assert!(
        left.is_empty(),
        "the batch cleaned up after itself: {left:?}"
    );
}
