use burrow_core::fs::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

fn w(path: &Path, contents: &str) -> BatchWrite {
    BatchWrite {
        path: path.to_path_buf(),
        contents: contents.into(),
        expected: None,
    }
}

fn mv(from: &Path, to: &Path) -> BatchRename {
    BatchRename {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// True when directory permissions are not enforced (root).
fn privileged(dir: &Path) -> bool {
    fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).unwrap();
    let probe = dir.join("probe");
    let yes = fs::File::create(&probe).is_ok();
    let _ = fs::remove_file(&probe);
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
    yes
}

#[test]
fn writes_and_renames_succeed_together() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b, c) = (
        dir.path().join("a.md"),
        dir.path().join("b.md"),
        dir.path().join("c.md"),
    );
    fs::write(&a, "old a").unwrap();
    fs::write(&b, "old b").unwrap();
    apply_batch(&[w(&a, "new a"), w(&b, "new b")], &[mv(&b, &c)]).unwrap();
    assert_eq!(fs::read_to_string(&a).unwrap(), "new a");
    assert_eq!(fs::read_to_string(&c).unwrap(), "new b");
    assert!(!b.exists());
    assert_eq!(names(dir.path()), ["a.md", "c.md"], "no temporary files");
}

#[test]
fn empty_batch_is_ok() {
    apply_batch(&[], &[]).unwrap();
}

#[test]
fn a_written_file_that_is_also_renamed_is_addressed_by_its_old_path() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (dir.path().join("Old.md"), dir.path().join("New.md"));
    fs::write(&old, "[[Old]]").unwrap();
    apply_batch(&[w(&old, "[[New]]")], &[mv(&old, &new)]).unwrap();
    assert_eq!(fs::read_to_string(&new).unwrap(), "[[New]]");
    assert!(!old.exists());
}

#[test]
fn a_file_inside_a_renamed_folder_is_addressed_by_its_old_path() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (dir.path().join("old"), dir.path().join("new"));
    fs::create_dir(&old).unwrap();
    fs::write(old.join("n.md"), "before").unwrap();
    apply_batch(&[w(&old.join("n.md"), "after")], &[mv(&old, &new)]).unwrap();
    assert_eq!(fs::read_to_string(new.join("n.md")).unwrap(), "after");
    assert!(!old.exists());
}

#[test]
fn rename_failure_restores_written_files_and_earlier_renames() {
    let dir = tempfile::tempdir().unwrap();
    let p = |n: &str| dir.path().join(n);
    fs::write(p("a.md"), "old a").unwrap();
    fs::write(p("b.md"), "old b").unwrap();
    fs::write(p("taken.md"), "taken").unwrap();
    let err = apply_batch(
        &[w(&p("a.md"), "new a")],
        &[mv(&p("a.md"), &p("a2.md")), mv(&p("b.md"), &p("taken.md"))],
    )
    .unwrap_err();
    match err {
        BatchError::Rename {
            from,
            error,
            unrestored,
        } => {
            assert_eq!(from, p("b.md"));
            assert!(unrestored.is_empty());
            assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        }
        other => panic!("wrong error: {other:?}"),
    }
    assert_eq!(fs::read_to_string(p("a.md")).unwrap(), "old a");
    assert_eq!(fs::read_to_string(p("b.md")).unwrap(), "old b");
    assert_eq!(fs::read_to_string(p("taken.md")).unwrap(), "taken");
    assert_eq!(names(dir.path()), ["a.md", "b.md", "taken.md"]);
}

#[test]
fn rollback_restores_original_bytes_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.md");
    let original = b"\xEF\xBB\xBFline\r\nnext\r\n";
    fs::write(&a, original).unwrap();
    fs::set_permissions(&a, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(dir.path().join("t.md"), "x").unwrap();
    let r = apply_batch(&[w(&a, "changed")], &[mv(&a, &dir.path().join("t.md"))]);
    assert!(r.is_err());
    assert_eq!(fs::read(&a).unwrap(), original);
    assert_eq!(
        fs::metadata(&a).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn write_failure_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    if privileged(dir.path()) {
        burrow_core::fixture::skip_test("directory permissions are not enforced for this user");
        return;
    }
    let ro = dir.path().join("ro");
    fs::create_dir(&ro).unwrap();
    let (a, b) = (dir.path().join("a.md"), ro.join("b.md"));
    fs::write(&a, "old a").unwrap();
    fs::write(&b, "old b").unwrap();
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).unwrap();
    let r = apply_batch(
        &[w(&a, "new a"), w(&b, "new b")],
        &[mv(&a, &dir.path().join("a2.md"))],
    );
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o755)).unwrap();
    match r {
        Err(BatchError::Write { path, .. }) => assert_eq!(path, b),
        other => panic!("wrong result: {other:?}"),
    }
    assert_eq!(fs::read_to_string(&a).unwrap(), "old a");
    assert_eq!(fs::read_to_string(&b).unwrap(), "old b");
    assert_eq!(names(dir.path()), ["a.md", "ro"]);
    assert_eq!(names(&ro), ["b.md"], "no temporary files");
}

#[test]
fn writes_keep_permissions_and_follow_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.md");
    let link = dir.path().join("link.md");
    fs::write(&real, "old").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    apply_batch(&[w(&link, "new")], &[]).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&real).unwrap(), "new");
    assert_eq!(
        fs::metadata(&real).unwrap().permissions().mode() & 0o777,
        0o640
    );
}

#[test]
fn a_write_to_a_missing_file_creates_it_and_rollback_removes_it() {
    let dir = tempfile::tempdir().unwrap();
    let new: PathBuf = dir.path().join("new.md");
    apply_batch(&[w(&new, "hello")], &[]).unwrap();
    assert_eq!(fs::read_to_string(&new).unwrap(), "hello");

    let other = dir.path().join("other.md");
    let missing = dir.path().join("missing.md");
    fs::write(&other, "x").unwrap();
    let fresh = dir.path().join("fresh.md");
    let r = apply_batch(&[w(&fresh, "y")], &[mv(&missing, &other)]);
    assert!(r.is_err());
    assert!(!fresh.exists());
    assert_eq!(
        names(dir.path()),
        ["new.md", "other.md"],
        "no temp or backup files"
    );
}

#[test]
fn step2_failure_restores_earlier_replacements() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.md"), dir.path().join("b.md"));
    fs::write(&a, "old a").unwrap();
    fs::write(&b, "old b").unwrap();
    fs::set_permissions(&b, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&b).is_ok() {
        burrow_core::fixture::skip_test("file permissions are not enforced for this user");
        return;
    }
    let r = apply_batch(&[w(&a, "new a"), w(&b, "new b")], &[]);
    fs::set_permissions(&b, fs::Permissions::from_mode(0o644)).unwrap();
    match r {
        Err(BatchError::Write {
            path, unrestored, ..
        }) => {
            assert_eq!(path, b);
            assert!(unrestored.is_empty());
        }
        other => panic!("wrong result: {other:?}"),
    }
    assert_eq!(fs::read_to_string(&a).unwrap(), "old a");
    assert_eq!(fs::read_to_string(&b).unwrap(), "old b");
    assert_eq!(
        names(dir.path()),
        ["a.md", "b.md"],
        "no temp or backup files"
    );
}

#[test]
fn rollback_after_a_folder_rename_with_a_written_file_inside() {
    let dir = tempfile::tempdir().unwrap();
    let p = |n: &str| dir.path().join(n);
    fs::create_dir(p("old")).unwrap();
    fs::write(p("old/n.md"), "before").unwrap();
    fs::write(p("x.md"), "x").unwrap();
    fs::write(p("taken.md"), "taken").unwrap();
    let r = apply_batch(
        &[w(&p("old/n.md"), "after")],
        &[mv(&p("old"), &p("new")), mv(&p("x.md"), &p("taken.md"))],
    );
    assert!(matches!(r, Err(BatchError::Rename { .. })));
    assert!(!p("new").exists());
    assert_eq!(fs::read_to_string(p("old/n.md")).unwrap(), "before");
    assert_eq!(names(&p("old")), ["n.md"]);
    assert_eq!(names(dir.path()), ["old", "taken.md", "x.md"]);
}

#[test]
fn a_file_changed_since_the_edits_were_computed_is_a_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.md"), dir.path().join("b.md"));
    fs::write(&a, "a").unwrap();
    fs::write(&b, "b as read").unwrap();
    let mut wb = w(&b, "b new");
    wb.expected = Some(content_hash(b"b as read"));
    fs::write(&b, "b edited elsewhere").unwrap();
    let r = apply_batch(&[w(&a, "a new"), wb], &[]);
    match r {
        Err(BatchError::Conflict { path, unrestored }) => {
            assert_eq!(path, b);
            assert!(unrestored.is_empty());
        }
        other => panic!("wrong result: {other:?}"),
    }
    assert_eq!(fs::read_to_string(&a).unwrap(), "a");
    assert_eq!(fs::read_to_string(&b).unwrap(), "b edited elsewhere");
    assert_eq!(names(dir.path()), ["a.md", "b.md"]);
}

#[test]
fn a_matching_expected_hash_writes() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.md");
    fs::write(&a, "as read").unwrap();
    let mut wa = w(&a, "new");
    wa.expected = Some(content_hash(b"as read"));
    apply_batch(&[wa], &[]).unwrap();
    assert_eq!(fs::read_to_string(&a).unwrap(), "new");
}

#[test]
fn a_write_equal_to_the_disk_contents_is_skipped() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.md");
    fs::write(&a, "same").unwrap();
    let ino = fs::metadata(&a).unwrap().ino();
    apply_batch(&[w(&a, "same")], &[]).unwrap();
    assert_eq!(
        fs::metadata(&a).unwrap().ino(),
        ino,
        "file was not replaced"
    );
    assert_eq!(names(dir.path()), ["a.md"]);
}

/// Every file under `dir`, recursively, relative to it.
fn tree(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                out.push(p.strip_prefix(root).unwrap().to_string_lossy().into_owned());
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, dir, &mut v);
    v.sort();
    v
}

#[test]
fn a_folder_rename_leaves_no_backup_of_a_file_written_inside_it() {
    let dir = tempfile::tempdir().unwrap();
    let p = |n: &str| dir.path().join(n);
    fs::create_dir_all(p("Projects")).unwrap();
    fs::create_dir_all(p("Archive")).unwrap();
    fs::write(p("Projects/Plan.md"), "[x](../a.md)").unwrap();
    apply_batch(
        &[w(&p("Projects/Plan.md"), "[x](../../a.md)")],
        &[mv(&p("Projects"), &p("Archive/Projects"))],
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(p("Archive/Projects/Plan.md")).unwrap(),
        "[x](../../a.md)"
    );
    assert_eq!(tree(dir.path()), ["Archive/Projects/Plan.md"]);
}

#[test]
fn chained_renames_leave_no_backup() {
    let dir = tempfile::tempdir().unwrap();
    let p = |n: &str| dir.path().join(n);
    fs::create_dir_all(p("F/Sub")).unwrap();
    fs::write(p("F/Sub/n.md"), "before").unwrap();
    apply_batch(
        &[w(&p("F/Sub/n.md"), "after")],
        &[mv(&p("F/Sub"), &p("F/Sub2")), mv(&p("F"), &p("G"))],
    )
    .unwrap();
    assert_eq!(fs::read_to_string(p("G/Sub2/n.md")).unwrap(), "after");
    assert_eq!(tree(dir.path()), ["G/Sub2/n.md"]);
}

#[test]
fn a_folder_rename_through_a_symlinked_root_leaves_no_backup() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real");
    fs::create_dir_all(real.join("F")).unwrap();
    fs::write(real.join("F/n.md"), "before").unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    apply_batch(
        &[w(&link.join("F/n.md"), "after")],
        &[mv(&link.join("F"), &link.join("G"))],
    )
    .unwrap();
    assert_eq!(fs::read_to_string(real.join("G/n.md")).unwrap(), "after");
    assert_eq!(tree(&real), ["G/n.md"]);
}

#[test]
fn a_failed_folder_rename_restores_the_file_inside_it_and_leaves_no_backup() {
    let dir = tempfile::tempdir().unwrap();
    let p = |n: &str| dir.path().join(n);
    fs::create_dir_all(p("F")).unwrap();
    fs::write(p("F/n.md"), "before").unwrap();
    fs::write(p("taken.md"), "taken").unwrap();
    fs::write(p("b.md"), "b").unwrap();
    let r = apply_batch(
        &[w(&p("F/n.md"), "after")],
        &[mv(&p("F"), &p("G")), mv(&p("b.md"), &p("taken.md"))],
    );
    assert!(matches!(r, Err(BatchError::Rename { ref unrestored, .. }) if unrestored.is_empty()));
    assert_eq!(fs::read_to_string(p("F/n.md")).unwrap(), "before");
    assert_eq!(tree(dir.path()), ["F/n.md", "b.md", "taken.md"]);
}
