use burrow_core::fs::*;
use burrow_core::vault::LARGE_NOTE_BYTES;
use std::borrow::Cow;
use std::os::unix::fs::PermissionsExt;

#[test]
fn detects_line_endings() {
    assert_eq!(detect_line_ending("a\r\nb"), LineEnding::CrLf);
    assert_eq!(detect_line_ending("a\nb"), LineEnding::Lf);
    assert_eq!(detect_line_ending("no breaks"), LineEnding::Lf);
    // A lone CR is no line ending here (`frontmatter` reads it, and its own
    // tests pin that).
    assert_eq!(detect_line_ending("a\rb"), LineEnding::Lf);
    assert_eq!(detect_line_ending("a\rb\r\nc"), LineEnding::CrLf);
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
fn note_text_passes_valid_text_untouched() {
    assert_eq!(note_text(b"hello\r\n".to_vec()).unwrap(), "hello\r\n");
    assert_eq!(note_text(Vec::new()).unwrap(), "");
    // The limit itself is fine.
    let at_limit = vec![b'a'; LARGE_NOTE_BYTES as usize];
    assert_eq!(note_text(at_limit).unwrap().len() as u64, LARGE_NOTE_BYTES);
}

#[test]
fn note_text_refuses_a_large_note() {
    let bytes = vec![b'a'; LARGE_NOTE_BYTES as usize + 1];
    let refused = note_text(bytes.clone()).unwrap_err();
    assert_eq!(refused.why, ReadOnly::TooLarge);
    assert_eq!(refused.bytes, bytes);
}

#[test]
fn note_text_refuses_invalid_utf8() {
    let refused = note_text(vec![b'a', 0xff, b'b']).unwrap_err();
    assert_eq!(refused.why, ReadOnly::NotUtf8);
    assert_eq!(refused.bytes, [b'a', 0xff, b'b']);
}

#[test]
fn note_text_refuses_a_nul_byte_in_valid_utf8() {
    let refused = note_text(b"text\0more".to_vec()).unwrap_err();
    assert_eq!(refused.why, ReadOnly::NotUtf8);
    assert_eq!(refused.bytes, b"text\0more");
}

#[test]
fn note_text_not_utf8_wins_over_too_large() {
    let mut invalid = vec![b'a'; LARGE_NOTE_BYTES as usize + 1];
    invalid[0] = 0xff;
    assert_eq!(note_text(invalid).unwrap_err().why, ReadOnly::NotUtf8);
    let mut nul = vec![b'a'; LARGE_NOTE_BYTES as usize + 1];
    nul[0] = 0;
    assert_eq!(note_text(nul).unwrap_err().why, ReadOnly::NotUtf8);
}

#[test]
fn read_note_gives_the_text_or_none_for_a_refused_file() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    assert_eq!(
        read_note(&write("ok.md", b"# ok")).unwrap().as_deref(),
        Some("# ok")
    );
    assert_eq!(
        read_note(&write("bad.md", &[0xff, 0xfe, 0x00])).unwrap(),
        None
    );
    assert_eq!(read_note(&write("nul.md", b"text\0more")).unwrap(), None);
}

#[test]
fn read_note_checks_the_size_before_reading() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.md");
    // Over the limit and unreadable: only a size check made before reading
    // can answer `None` rather than a permission error.
    let f = std::fs::File::create(&path).unwrap();
    f.set_len(LARGE_NOTE_BYTES + 1).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(&path).is_ok() {
        // Running as root ignores the mode bits, so reading can't be caught.
        burrow_core::fixture::skip_test("file permissions are not enforced for this user");
        return;
    }
    assert_eq!(read_note(&path).unwrap(), None);
    // At the limit, valid text is read.
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let text = "a".repeat(LARGE_NOTE_BYTES as usize);
    std::fs::write(&path, &text).unwrap();
    assert_eq!(read_note(&path).unwrap().as_deref(), Some(text.as_str()));
}

#[test]
fn read_note_reports_a_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let err = read_note(&dir.path().join("gone.md")).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn bom_round_trips_byte_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bom.md");
    let original = "\u{feff}# Title\r\nbody\r\n";
    std::fs::write(&path, original.as_bytes()).unwrap();

    let text = read_note(&path).unwrap().unwrap();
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
fn rename_no_replace_refuses_an_accent_twin_that_is_another_file() {
    // A disk can hold "Café.md" composed and decomposed as two notes. This
    // pins only that a rename onto the other twin is refused and that both
    // files stay intact (not how the names fold, `title::fold`).
    let dir = tempfile::tempdir().unwrap();
    let nfc = dir.path().join("Caf\u{e9}.md");
    let nfd = dir.path().join("Cafe\u{301}.md");
    std::fs::write(&nfd, "mine").unwrap();
    std::fs::write(&nfc, "theirs").unwrap();
    let err = rename_no_replace(&nfd, &nfc).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&nfd).unwrap(), b"mine");
    assert_eq!(std::fs::read(&nfc).unwrap(), b"theirs");
    let err = rename_no_replace(&nfc, &nfd).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
}

#[test]
fn rename_no_replace_allows_a_file_to_become_its_own_spelling_variant() {
    // A case-folding filesystem answers EEXIST for a rename to the file's
    // own variant; a hard link stands in for it here (same inode).
    let dir = tempfile::tempdir().unwrap();
    let nfd = dir.path().join("Cafe\u{301}.md");
    let nfc = dir.path().join("Caf\u{e9}.md");
    std::fs::write(&nfd, "same").unwrap();
    std::fs::hard_link(&nfd, &nfc).unwrap();
    rename_no_replace(&nfd, &nfc).unwrap();
    assert_eq!(std::fs::read(&nfc).unwrap(), b"same");
    let upper = dir.path().join("CAF\u{c9}.md");
    std::fs::hard_link(&nfc, &upper).unwrap();
    rename_no_replace(&nfc, &upper).unwrap();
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
