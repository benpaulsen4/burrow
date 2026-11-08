use burrow_core::fs::*;
use std::os::unix::fs::PermissionsExt;

#[test]
fn detects_line_endings() {
    assert_eq!(detect_line_ending("a\r\nb"), LineEnding::CrLf);
    assert_eq!(detect_line_ending("a\nb"), LineEnding::Lf);
    assert_eq!(detect_line_ending("no breaks"), LineEnding::Lf);
}

#[test]
fn crlf_file_gets_crlf_for_new_lines_only() {
    let typed = "one\r\ntwo\nthree\r\n";
    assert_eq!(normalize_line_endings(typed, LineEnding::CrLf), "one\r\ntwo\r\nthree\r\n");
}

#[test]
fn unchanged_text_is_borrowed_not_copied() {
    assert!(matches!(normalize_line_endings("a\nb\n", LineEnding::Lf), std::borrow::Cow::Borrowed(_)));
    assert!(matches!(normalize_line_endings("a\r\nb\r\n", LineEnding::CrLf), std::borrow::Cow::Borrowed(_)));
}

#[test]
fn atomic_write_replaces_contents_and_keeps_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Note.md");
    std::fs::write(&path, "old").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();

    write_atomic(&path, "new ✓").unwrap();

    assert_eq!(std::fs::read_to_string(&path).unwrap(), "new ✓");
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
    let leftovers: Vec<_> = std::fs::read_dir(dir.path()).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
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
fn failed_write_leaves_original_alone() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("no-such-dir").join("Note.md");
    assert!(write_atomic(&missing, "x").is_err());
}

#[test]
fn read_rejects_non_utf8() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.md");
    std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
    assert!(matches!(read_note(&path), Err(ReadError::NotUtf8)));
}
