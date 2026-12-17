use burrow_core::doc::*;
use burrow_core::fs::*;
use std::path::PathBuf;

fn open_text(text: &str) -> (tempfile::TempDir, PathBuf, Opened) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("N.md");
    std::fs::write(&path, text).unwrap();
    let o = open_note(&path).unwrap();
    (dir, path, o)
}

fn doc_for(text: &str) -> (NoteDoc, Opened) {
    let (_d, path, o) = open_text(text);
    (NoteDoc::new(path, &o), o)
}

#[test]
fn opens_a_plain_note() {
    let (_d, _p, o) = open_text("hello\r\nthere\r\n");
    assert_eq!(o.text, "hello\r\nthere\r\n");
    assert_eq!(o.read_only, None);
    assert_eq!(o.ending, LineEnding::CrLf);
    assert_eq!(o.hash, content_hash(b"hello\r\nthere\r\n"));
}

#[test]
fn missing_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    assert!(open_note(&dir.path().join("nope.md")).is_err());
}

#[test]
fn invalid_utf8_opens_read_only_lossy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b.md");
    let bytes = [b'a', 0xff, b'b'];
    std::fs::write(&path, bytes).unwrap();
    let o = open_note(&path).unwrap();
    assert_eq!(o.read_only, Some(ReadOnly::NotUtf8));
    assert_eq!(o.text, "a\u{fffd}b");
    assert_eq!(o.hash, content_hash(&bytes));
}

#[test]
fn nul_byte_opens_read_only() {
    let (_d, _p, o) = open_text("a\0b");
    assert_eq!(o.read_only, Some(ReadOnly::NotUtf8));
    // Shown as U+FFFD: GTK can't take a NUL, and the note is never saved.
    assert_eq!(o.text, "a\u{FFFD}b");
}

#[test]
fn large_valid_note_opens_read_only_with_text() {
    let big = "a".repeat(LARGE_NOTE_BYTES as usize + 1);
    let (_d, _p, o) = open_text(&big);
    assert_eq!(o.read_only, Some(ReadOnly::TooLarge));
    assert_eq!(o.text.len(), big.len());
}

#[test]
fn note_at_the_limit_is_editable() {
    let big = "a".repeat(LARGE_NOTE_BYTES as usize);
    let (_d, _p, o) = open_text(&big);
    assert_eq!(o.read_only, None);
}

#[test]
fn large_invalid_utf8_is_not_utf8() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b.md");
    let mut bytes = vec![b'a'; LARGE_NOTE_BYTES as usize + 1];
    bytes[0] = 0xff;
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(open_note(&path).unwrap().read_only, Some(ReadOnly::NotUtf8));
}

#[test]
fn large_nul_note_is_not_utf8() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b.md");
    let mut bytes = vec![b'a'; LARGE_NOTE_BYTES as usize + 1];
    bytes[0] = 0;
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(open_note(&path).unwrap().read_only, Some(ReadOnly::NotUtf8));
}

#[test]
fn unchanged_text_is_clean_even_if_disk_differs() {
    let (doc, o) = doc_for("one\ntwo\n");
    let other = Some(content_hash(b"other"));
    assert_eq!(doc.prepare_save(&o.text, Some(o.hash)), SaveStep::Clean);
    assert_eq!(doc.prepare_save(&o.text, other), SaveStep::Clean);
    assert_eq!(doc.prepare_save(&o.text, None), SaveStep::Clean);
}

#[test]
fn changed_text_with_matching_disk_writes() {
    let (mut doc, o) = doc_for("one\n");
    doc.edited();
    let step = doc.prepare_save("one\ntwo\n", Some(o.hash));
    assert_eq!(
        step,
        SaveStep::Write {
            text: "one\ntwo\n".into(),
            hash: content_hash(b"one\ntwo\n")
        }
    );
}

#[test]
fn changed_text_with_different_disk_conflicts() {
    let (doc, _o) = doc_for("one\n");
    let step = doc.prepare_save("two\n", Some(content_hash(b"elsewhere")));
    assert_eq!(step, SaveStep::Conflict);
}

#[test]
fn changed_text_with_missing_file_is_deleted() {
    let (doc, _o) = doc_for("one\n");
    assert_eq!(doc.prepare_save("two\n", None), SaveStep::Deleted);
}

#[test]
fn read_only_never_saves() {
    let (_d, _p, o) = open_text("a\0b");
    let mut doc = NoteDoc::new(_p.clone(), &o);
    doc.edited();
    assert!(!doc.is_dirty());
    assert_eq!(doc.prepare_save("x", Some(o.hash)), SaveStep::ReadOnly);
    assert_eq!(doc.prepare_forced_save("x"), SaveStep::ReadOnly);
    assert_eq!(doc.read_only(), Some(ReadOnly::NotUtf8));
}

#[test]
fn crlf_is_restored_on_save() {
    let (mut doc, o) = doc_for("one\r\ntwo\r\n");
    doc.edited();
    let step = doc.prepare_save("one\ntwo\nthree\n", Some(o.hash));
    let want = "one\r\ntwo\r\nthree\r\n";
    assert_eq!(
        step,
        SaveStep::Write {
            text: want.into(),
            hash: content_hash(want.as_bytes())
        }
    );
}

#[test]
fn crlf_note_with_lf_buffer_is_still_clean() {
    let (doc, o) = doc_for("one\r\ntwo\r\n");
    assert_eq!(
        doc.prepare_save("one\ntwo\n", Some(o.hash)),
        SaveStep::Clean
    );
}

#[test]
fn bom_is_kept() {
    let (mut doc, o) = doc_for("\u{feff}# T\r\nbody\r\n");
    assert!(o.text.starts_with('\u{feff}'));
    assert_eq!(doc.prepare_save(&o.text, Some(o.hash)), SaveStep::Clean);
    doc.edited();
    match doc.prepare_save("\u{feff}# T\nbody!\n", Some(o.hash)) {
        SaveStep::Write { text, .. } => assert_eq!(text, "\u{feff}# T\r\nbody!\r\n"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn write_round_trip_through_disk() {
    let (_d, path, o) = open_text("\u{feff}a\r\nb\r\n");
    let mut doc = NoteDoc::new(path.clone(), &o);
    doc.edited();
    let SaveStep::Write { text, hash } = doc.prepare_save("\u{feff}a\nb\nc\n", Some(o.hash)) else {
        panic!()
    };
    write_note(&path, &text).unwrap();
    doc.wrote(hash);
    assert!(!doc.is_dirty());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        "\u{feff}a\r\nb\r\nc\r\n".as_bytes()
    );
    let again = open_note(&path).unwrap();
    assert_eq!(again.hash, hash);
}

#[test]
fn forced_save_skips_checks() {
    let (doc, _o) = doc_for("one\n");
    let elsewhere = Some(content_hash(b"elsewhere"));
    let want = SaveStep::Write {
        text: "two\n".into(),
        hash: content_hash(b"two\n"),
    };
    assert_eq!(doc.prepare_save("two\n", elsewhere), SaveStep::Conflict);
    assert_eq!(doc.prepare_forced_save("two\n"), want);
    assert_eq!(doc.prepare_save("two\n", None), SaveStep::Deleted);
    assert_eq!(doc.prepare_forced_save("two\n"), want);
}

#[test]
fn write_failure_keeps_dirty_and_flags() {
    let (mut doc, o) = doc_for("one\n");
    doc.edited();
    doc.write_failed();
    assert!(doc.is_dirty() && doc.save_failed());
    let SaveStep::Write { hash, .. } = doc.prepare_save("two\n", Some(o.hash)) else {
        panic!()
    };
    doc.wrote(hash);
    assert!(!doc.is_dirty() && !doc.save_failed());
}

#[test]
fn write_failure_without_edits_still_counts_as_dirty() {
    let (mut doc, _o) = doc_for("one\n");
    doc.write_failed();
    assert!(doc.is_dirty());
}

#[test]
fn mark_clean_clears_dirty_and_failed() {
    let (mut doc, _o) = doc_for("one\n");
    doc.edited();
    doc.write_failed();
    doc.mark_clean();
    assert!(!doc.is_dirty());
    assert!(!doc.save_failed());
}

#[test]
fn on_disk_decisions() {
    let (mut doc, o) = doc_for("one\n");
    let other = Some(content_hash(b"other"));
    assert_eq!(doc.on_disk(Some(o.hash)), DiskStep::Ignore);
    assert_eq!(doc.on_disk(other), DiskStep::Reload);
    assert_eq!(doc.on_disk(None), DiskStep::Deleted);
    doc.edited();
    assert_eq!(doc.on_disk(Some(o.hash)), DiskStep::Ignore);
    assert_eq!(doc.on_disk(other), DiskStep::Conflict);
    assert_eq!(doc.on_disk(None), DiskStep::Deleted);
}

#[test]
fn own_write_is_ignored_afterwards() {
    let (mut doc, o) = doc_for("one\n");
    doc.edited();
    let SaveStep::Write { hash, .. } = doc.prepare_save("two\n", Some(o.hash)) else {
        panic!()
    };
    doc.wrote(hash);
    assert_eq!(doc.on_disk(Some(hash)), DiskStep::Ignore);
}

#[test]
fn reloaded_adopts_new_state() {
    let (mut doc, _o) = doc_for("one\n");
    doc.edited();
    doc.write_failed();
    let (_d2, _p2, fresh) = open_text("new\r\ntext\r\n");
    doc.reloaded(&fresh);
    assert!(!doc.is_dirty() && !doc.save_failed());
    assert_eq!(doc.ending(), LineEnding::CrLf);
    assert_eq!(doc.on_disk(Some(fresh.hash)), DiskStep::Ignore);
}

#[test]
fn set_path_follows_a_rename() {
    let (mut doc, _o) = doc_for("x");
    doc.set_path(PathBuf::from("/v/Other.md"));
    assert_eq!(doc.path(), std::path::Path::new("/v/Other.md"));
}

#[test]
fn unedited_mixed_line_endings_are_clean() {
    // FILE-03: an unedited file is never "changed", even if normalising
    // its line endings would change its bytes.
    let (doc, o) = doc_for("a\r\nb\nc\n");
    assert_eq!(doc.prepare_save(&o.text, Some(o.hash)), SaveStep::Clean);
}

#[test]
fn edited_mixed_line_endings_are_normalised() {
    let (mut doc, o) = doc_for("a\r\nb\nc\n");
    doc.edited();
    let want = "a\r\nb\r\nc\r\nd\r\n";
    assert_eq!(
        doc.prepare_save("a\r\nb\nc\nd\n", Some(o.hash)),
        SaveStep::Write {
            text: want.into(),
            hash: content_hash(want.as_bytes())
        }
    );
}
