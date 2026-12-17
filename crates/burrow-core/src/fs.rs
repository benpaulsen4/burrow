//! Reading and writing notes safely (spec FILE-01, FILE-02).

use crate::title;
use crate::vault::LARGE_NOTE_BYTES;
use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
}

/// The file's line ending, judged by its first line break. Files with no
/// line breaks count as LF (spec FILE-01: new files use LF).
///
/// Only `\n` and `\r\n` are recognised. A lone `\r` and U+2029 are ignored,
/// so a file whose first break is one of those is treated as LF.
///
/// `frontmatter::newline` is the other line-ending detector and does read a
/// lone `\r`: it names the break a CR-only note's properties block is
/// written with. They differ on purpose (this one decides how a note is
/// saved, where a lone `\r` is left alone), and tests pin both.
pub fn detect_line_ending(text: &str) -> LineEnding {
    match text.find('\n') {
        Some(i) if i > 0 && text.as_bytes()[i - 1] == b'\r' => LineEnding::CrLf,
        _ => LineEnding::Lf,
    }
}

impl LineEnding {
    /// The line break itself.
    pub fn newline(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        }
    }
}

/// Make every line break match `ending`. GTK inserts bare `\n` when the user
/// presses Enter, so a CRLF file needs this before saving; an LF file is
/// returned untouched (borrowed) unless it contains CRLF.
pub fn normalize_line_endings(text: &str, ending: LineEnding) -> Cow<'_, str> {
    match ending {
        LineEnding::Lf => {
            if text.contains("\r\n") {
                Cow::Owned(text.replace("\r\n", "\n"))
            } else {
                Cow::Borrowed(text)
            }
        }
        LineEnding::CrLf => {
            let mut out = String::with_capacity(text.len() + text.len() / 32);
            let mut prev = '\0';
            let mut changed = false;
            for c in text.chars() {
                if c == '\n' && prev != '\r' {
                    out.push('\r');
                    changed = true;
                }
                out.push(c);
                prev = c;
            }
            if changed {
                Cow::Owned(out)
            } else {
                Cow::Borrowed(text)
            }
        }
    }
}

/// Why Burrow won't edit a file (spec FILE-01): it opens read-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOnly {
    /// Not valid UTF-8, or it holds a NUL byte.
    NotUtf8,
    /// Over `LARGE_NOTE_BYTES`.
    TooLarge,
}

/// A file `note_text` refused, with the bytes it was given.
#[derive(Debug)]
pub struct Refused {
    pub why: ReadOnly,
    pub bytes: Vec<u8>,
}

/// The text Burrow edits for a note's bytes, or why not (spec FILE-01). This
/// is the one place the rule is written: the editor, the index, search and
/// link rewrites all ask it.
///
/// A file over `LARGE_NOTE_BYTES` is `TooLarge`. Invalid UTF-8 or a NUL byte
/// is `NotUtf8`, and wins if the file is also large.
pub fn note_text(bytes: Vec<u8>) -> Result<String, Refused> {
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => {
            return Err(Refused {
                why: ReadOnly::NotUtf8,
                bytes: e.into_bytes(),
            });
        }
    };
    if text.as_bytes().contains(&0) {
        return Err(Refused {
            why: ReadOnly::NotUtf8,
            bytes: text.into_bytes(),
        });
    }
    if text.len() as u64 > LARGE_NOTE_BYTES {
        return Err(Refused {
            why: ReadOnly::TooLarge,
            bytes: text.into_bytes(),
        });
    }
    Ok(text)
}

/// Read a note as the text Burrow edits: `None` for a file `note_text`
/// refuses. A file over `LARGE_NOTE_BYTES` is not read at all.
pub fn read_note(path: &Path) -> io::Result<Option<String>> {
    if fs::metadata(path)?.len() > LARGE_NOTE_BYTES {
        return Ok(None);
    }
    Ok(note_text(fs::read(path)?).ok())
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A temporary name in `path`'s folder. It deliberately does not contain the
/// original file name: a valid 250-byte title would push it past NAME_MAX.
fn temp_path_for(path: &Path) -> PathBuf {
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".burrow-{}-{n}.tmp", std::process::id()))
}

/// How many temporary names to try before giving up on collisions.
const TEMP_NAME_ATTEMPTS: usize = 64;

/// Run `attempt` (which must create the path it is given and fail with
/// `AlreadyExists` if something is there) on fresh temporary names beside
/// `path`. A name taken by a leftover from an earlier run with the same PID
/// moves on to the next counter value. Leftovers are never touched: after a
/// crash one can be the only copy of a note.
fn create_at_temp_name<T>(
    path: &Path,
    mut attempt: impl FnMut(&Path) -> io::Result<T>,
) -> io::Result<(PathBuf, T)> {
    let mut last = None;
    for _ in 0..TEMP_NAME_ATTEMPTS {
        let tmp = temp_path_for(path);
        match attempt(&tmp) {
            Ok(v) => return Ok((tmp, v)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.expect("at least one attempt ran"))
}

/// Write `contents` to `path` atomically: a temporary file in the same folder,
/// fsync, then rename over the original. Keeps the original's permissions
/// (the temporary file is created with them, so a 0600 note is never briefly
/// readable by others). On error the original is untouched and the temporary
/// file is removed.
///
/// Caveats:
/// - If `path` is a symlink, the link itself is replaced by a regular file.
///   Notes are written with `write_note`, which resolves symlinks first
///   (FILE-02) and calls this on the target.
/// - Rename-based writes drop the original's owner/group and extended
///   attributes and break hard links. That is the accepted trade-off of
///   atomic writes.
pub fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    write_atomic_bytes(path, contents.as_bytes())
}

/// Write `bytes` to a new temporary file beside `path` (created with the
/// original's permissions) and fsync it. The temporary file is removed again
/// if anything fails.
fn write_temp(path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let original = fs::metadata(path).ok();
    let (tmp, mut f) = create_at_temp_name(path, |tmp| {
        // create_new: never truncate or follow a pre-existing path.
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        if let Some(meta) = &original {
            options.mode(meta.permissions().mode() & 0o7777);
        }
        options.open(tmp)
    })?;
    let result = (|| {
        if let Some(meta) = &original {
            // The creation mode is subject to the umask; restore it exactly.
            f.set_permissions(meta.permissions())?;
        }
        f.write_all(bytes)?;
        f.sync_all()
    })();
    match result {
        Ok(()) => Ok(tmp),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Make a rename in `path`'s folder durable. Directory fsync can fail on
/// some filesystems; that is not worth failing the save over.
fn sync_parent(path: &Path) {
    // A bare relative path has an empty parent; the current folder is ".".
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
}

/// The folders to fsync for `paths`, each once, in order.
fn parents_of<'a>(paths: impl Iterator<Item = &'a Path>) -> std::collections::BTreeSet<PathBuf> {
    paths
        .map(|p| match p.parent() {
            Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
            _ => PathBuf::from("."),
        })
        .collect()
}

/// `sync_parent` for each folder of `paths`, once (a batch of many files in
/// few folders costs a few fsyncs, not one per file).
pub(crate) fn sync_parents<'a>(paths: impl Iterator<Item = &'a Path>) {
    for d in parents_of(paths) {
        if let Ok(f) = File::open(&d) {
            let _ = f.sync_all();
        }
    }
}

fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = write_temp(path, bytes)?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    sync_parent(path);
    Ok(())
}

/// Make a new file at `path` holding what `fill` writes (ED-18): a temporary
/// file beside it, fsync, then a rename that never replaces anything
/// (`ErrorKind::AlreadyExists` if `path` is taken). On any error nothing is
/// left behind, so a full disk never leaves half a file.
pub fn create_new(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let (tmp, mut f) = create_at_temp_name(path, |tmp| {
        OpenOptions::new().write(true).create_new(true).open(tmp)
    })?;
    let result = (|| {
        fill(&mut f)?;
        f.sync_all()?;
        rename_no_replace(&tmp, path)
    })();
    match result {
        Ok(()) => {
            sync_parent(path);
            Ok(())
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// A hash of a file's bytes, used to tell whether it changed (FILE-03,
/// FILE-04). `DefaultHasher` is not stable across Rust releases, so these
/// values are only ever compared within one process; never store them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ContentHash(pub u64);

pub fn content_hash(bytes: &[u8]) -> ContentHash {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    ContentHash(h.finish())
}

/// Write a note. If `path` is a symlink (or a chain of them), the write goes
/// to the final target so the link survives (FILE-02). A path that does not
/// exist yet is written as it is.
pub fn write_note(path: &Path, contents: &str) -> io::Result<()> {
    let target = match fs::canonicalize(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => dangling_target(path)?,
        Err(e) => return Err(e),
    };
    write_atomic(&target, contents)
}

/// FILE-02: where a write to `path` lands when `canonicalize` found nothing:
/// `path` itself, or, if it is a dangling symlink, the missing file at the end
/// of its chain (so the link survives). Relative targets are taken from the
/// link's folder. The chain is capped at 40 links, like the kernel's.
fn dangling_target(path: &Path) -> io::Result<PathBuf> {
    let mut cur = path.to_path_buf();
    for _ in 0..40 {
        match fs::symlink_metadata(&cur) {
            Ok(m) if m.is_symlink() => {
                let link = fs::read_link(&cur)?;
                cur = match cur.parent() {
                    Some(dir) => dir.join(link),
                    None => link,
                };
            }
            _ => return Ok(cur),
        }
    }
    Err(io::Error::other("too many levels of symbolic links"))
}

/// Rename `from` to `to` without ever replacing something already at `to`
/// (NOTE-04). `ErrorKind::AlreadyExists` if `to` is taken. A rename that
/// only changes the case of the name (`from` and `to` equal after
/// `title::fold`) of the same file (the same inode, on a case-folding
/// filesystem) is a plain `rename` after `RENAME_NOREPLACE` has refused it.
/// On a case-sensitive filesystem `to` can be another note, which is
/// `AlreadyExists`.
///
/// Uses `renameat2(RENAME_NOREPLACE)`, which is atomic. Where the kernel or
/// the filesystem lacks it (`EINVAL`, `ENOSYS`) it falls back to checking
/// `to` first, which leaves a small window.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
    let (cf, ct) = (c(from)?, c(to)?);
    // SAFETY: both are valid NUL-terminated paths that outlive the call.
    let rc = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            cf.as_ptr(),
            libc::AT_FDCWD,
            ct.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if rc == 0 {
        return Ok(());
    }
    let err = io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::EEXIST) if same_name_same_file(from, to) => fs::rename(from, to),
        Some(libc::EEXIST) => Err(io::ErrorKind::AlreadyExists.into()),
        Some(libc::EINVAL | libc::ENOSYS) => {
            if fs::symlink_metadata(to).is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(from, to)
        }
        _ => Err(err),
    }
}

/// Whether `to` is `from` under another spelling of its name (case or
/// NFC/NFD) and the same file: a case-folding filesystem answers `EEXIST`
/// for a rename of a file to its own case variant.
fn same_name_same_file(from: &Path, to: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let folded = |p: &Path| p.file_name().map(|n| title::fold(&n.to_string_lossy()));
    if from.parent() != to.parent() || folded(from) != folded(to) {
        return false;
    }
    match (fs::symlink_metadata(from), fs::symlink_metadata(to)) {
        (Ok(f), Ok(t)) => (f.dev(), f.ino()) == (t.dev(), t.ino()),
        _ => false,
    }
}

/// One file's new contents in a batch. `path` is absolute.
#[derive(Clone, Debug)]
pub struct BatchWrite {
    pub path: PathBuf,
    pub contents: String,
    /// The hash of the bytes the new contents were computed from (FILE-02's
    /// conflict check). If the file on disk hashes differently when the batch
    /// replaces it, the batch fails with `BatchError::Conflict`. `None` skips
    /// the check.
    pub expected: Option<ContentHash>,
}

/// One rename in a batch (a note, image or folder), absolute paths.
#[derive(Clone, Debug)]
pub struct BatchRename {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Why a batch failed. `unrestored` lists the paths the rollback could not
/// put back (empty when everything was undone), so the caller can say that
/// the disk is in a mixed state. For a file whose restore failed, its
/// original is still on disk in a hidden `.burrow-…tmp` backup beside it.
#[derive(Debug)]
pub enum BatchError {
    Write {
        path: PathBuf,
        error: io::Error,
        unrestored: Vec<PathBuf>,
    },
    Rename {
        from: PathBuf,
        error: io::Error,
        unrestored: Vec<PathBuf>,
    },
    /// The file changed on disk since `BatchWrite::expected` was taken.
    Conflict {
        path: PathBuf,
        unrestored: Vec<PathBuf>,
    },
}

/// A write that has its temporary file ready.
struct Staged {
    /// The path the caller gave (for errors).
    path: PathBuf,
    /// Where the write lands (symlinks resolved).
    target: PathBuf,
    tmp: PathBuf,
    expected: Option<ContentHash>,
}

/// A file replaced in step 2. `backup` is the original, kept on disk beside
/// it, or `None` if the file did not exist.
struct Replaced {
    target: PathBuf,
    backup: Option<PathBuf>,
}

/// Keep `original` (the bytes of `target`) under a hidden name beside it.
/// A hard link is instant and shares the inode, so the original's bytes and
/// permissions are untouched whatever happens to the disk later. Where hard
/// links fail (some filesystems), copy the bytes and fsync.
fn backup_of(target: &Path, original: &[u8]) -> io::Result<PathBuf> {
    match create_at_temp_name(target, |bak| fs::hard_link(target, bak)) {
        Ok((bak, ())) => Ok(bak),
        Err(_) => write_temp(target, original),
    }
}

/// Undo step 2, in reverse: rename each backup over its target (a rename
/// needs no data blocks, and the path is never missing), or remove a file
/// the batch created. Returns the targets that could not be restored; their
/// backups stay on disk.
fn rollback_writes(replaced: &[Replaced]) -> Vec<PathBuf> {
    let mut unrestored = Vec::new();
    for r in replaced.iter().rev() {
        let ok = match &r.backup {
            Some(bak) => fs::rename(bak, &r.target).is_ok(),
            None => fs::remove_file(&r.target).is_ok(),
        };
        if !ok {
            unrestored.push(r.target.clone());
        }
    }
    sync_parents(replaced.iter().map(|r| r.target.as_path()));
    unrestored
}

/// Apply a batch of file writes and renames all-or-nothing (NOTE-05):
///
/// 1. Write every file to a temporary file beside it (fsync).
/// 2. Rename each temporary file into place.
/// 3. Perform the renames (`rename_no_replace`).
///
/// If any step fails, the steps already done are undone in reverse, the
/// temporary files are removed, and the error says which file failed and
/// which paths could not be restored.
///
/// **Ordering convention:** every `BatchWrite::path` is where the file is
/// *before* the renames, and the writes happen first. So a file that is also
/// renamed is written at its old path, and a file inside a renamed folder is
/// written at its old path inside that folder. Callers compute both lists
/// against the vault as it is now. Renames run in the order given and each
/// `from` is taken as it is at that point, so a caller that renames a folder
/// and something inside it lists the inner rename first.
///
/// Writes go to a symlink's final target (as `write_note` does, FILE-02) and
/// keep each file's permissions. A write whose contents already equal the
/// file's bytes is skipped, so an unchanged file is never touched (FILE-03).
/// `BatchWrite::expected` guards against the file having changed since the
/// caller read it (FILE-02).
///
/// **Rollback keeps each original on disk.** Before step 2 replaces a file,
/// it hard-links the original to a hidden backup name in the same folder
/// (or, where links fail, copies and fsyncs it). Rollback renames the backup
/// over the file: the path is never missing and no data blocks are needed, so
/// a full disk cannot lose the original. Holding the bytes in memory would
/// lose them if the restoring write failed. Backups are deleted once the
/// whole batch succeeds. A file that did not exist is removed on rollback.
pub fn apply_batch(writes: &[BatchWrite], renames: &[BatchRename]) -> Result<(), BatchError> {
    // Step 1: temporary files.
    let mut staged: Vec<Staged> = Vec::new();
    let discard = |staged: &[Staged]| {
        for s in staged {
            let _ = fs::remove_file(&s.tmp);
        }
    };
    for w in writes {
        let step = (|| {
            let target = match fs::canonicalize(&w.path) {
                Ok(t) => t,
                Err(e) if e.kind() == io::ErrorKind::NotFound => dangling_target(&w.path)?,
                Err(e) => return Err(e),
            };
            // FILE-03: never rewrite a file with the bytes it already has.
            if fs::read(&target).is_ok_and(|b| b == w.contents.as_bytes()) {
                return Ok(None);
            }
            let tmp = write_temp(&target, w.contents.as_bytes())?;
            Ok(Some(Staged {
                path: w.path.clone(),
                target,
                tmp,
                expected: w.expected,
            }))
        })();
        match step {
            Ok(Some(s)) => staged.push(s),
            Ok(None) => {}
            Err(error) => {
                discard(&staged);
                return Err(BatchError::Write {
                    path: w.path.clone(),
                    error,
                    unrestored: Vec::new(),
                });
            }
        }
    }

    // Step 2: keep each original, then rename each temporary file into place.
    let mut replaced: Vec<Replaced> = Vec::new();
    for (i, s) in staged.iter().enumerate() {
        let step = (|| {
            let original = match fs::read(&s.target) {
                Ok(b) => Some(b),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => return Err(Step2::Io(e)),
            };
            if let Some(expected) = s.expected
                && original.as_deref().map(content_hash) != Some(expected)
            {
                return Err(Step2::Conflict);
            }
            let backup = match &original {
                Some(bytes) => Some(backup_of(&s.target, bytes).map_err(Step2::Io)?),
                None => None,
            };
            if let Err(e) = fs::rename(&s.tmp, &s.target) {
                if let Some(b) = &backup {
                    let _ = fs::remove_file(b);
                }
                return Err(Step2::Io(e));
            }
            Ok(Replaced {
                target: s.target.clone(),
                backup,
            })
        })();
        match step {
            Ok(r) => replaced.push(r),
            Err(failure) => {
                let unrestored = rollback_writes(&replaced);
                discard(&staged[i..]);
                return Err(match failure {
                    Step2::Io(error) => BatchError::Write {
                        path: s.path.clone(),
                        error,
                        unrestored,
                    },
                    Step2::Conflict => BatchError::Conflict {
                        path: s.path.clone(),
                        unrestored,
                    },
                });
            }
        }
    }

    // One fsync per folder, not per file.
    sync_parents(replaced.iter().map(|r| r.target.as_path()));

    // Step 3: the renames.
    let mut done: Vec<&BatchRename> = Vec::new();
    // Each done rename as resolved paths, so the backups (named beside the
    // resolved targets in step 2) can be followed into a renamed folder.
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for r in renames {
        let resolved = (resolve_parent(&r.from), resolve_parent(&r.to));
        match rename_no_replace(&r.from, &r.to) {
            Ok(()) => {
                done.push(r);
                moved.push(resolved);
            }
            Err(error) => {
                let mut unrestored = Vec::new();
                // Renames that couldn't be undone, in the order they ran: a
                // written file (and its backup) inside one is still there.
                let mut stuck: Vec<(PathBuf, PathBuf)> = Vec::new();
                for (d, m) in done.iter().zip(&moved).rev() {
                    if rename_no_replace(&d.to, &d.from).is_err() {
                        unrestored.push(d.from.clone());
                        stuck.insert(0, m.clone());
                    }
                }
                sync_parents(done.iter().flat_map(|d| [d.from.as_path(), d.to.as_path()]));
                let replaced: Vec<Replaced> = replaced
                    .iter()
                    .map(|r| Replaced {
                        target: follow_renames(&r.target, &stuck),
                        backup: r.backup.as_deref().map(|b| follow_renames(b, &stuck)),
                    })
                    .collect();
                unrestored.extend(rollback_writes(&replaced));
                return Err(BatchError::Rename {
                    from: r.from.clone(),
                    error,
                    unrestored,
                });
            }
        }
    }

    sync_parents(done.iter().flat_map(|d| [d.from.as_path(), d.to.as_path()]));

    // Success: the originals are no longer needed. A backup inside a folder
    // the batch renamed moved with it, so follow it through each rename.
    for r in &replaced {
        if let Some(b) = &r.backup {
            let _ = fs::remove_file(follow_renames(b, &moved));
        }
    }
    Ok(())
}

/// `path` with its parent folder resolved (symlinks, `..`), keeping the last
/// component as is: a rename moves a symlink itself, not what it points to.
/// Falls back to `path` when the parent can't be resolved.
fn resolve_parent(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => {
            let parent = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            fs::canonicalize(parent).map_or_else(|_| path.to_path_buf(), |p| p.join(name))
        }
        _ => path.to_path_buf(),
    }
}

/// Where `path` is after `moved` (resolved `(from, to)` pairs, in the order
/// they ran).
fn follow_renames(path: &Path, moved: &[(PathBuf, PathBuf)]) -> PathBuf {
    let mut path = path.to_path_buf();
    for (from, to) in moved {
        if let Some(moved) = crate::vault::reprefix(&path, from, to) {
            path = moved;
        }
    }
    path
}

enum Step2 {
    Io(io::Error),
    Conflict,
}

#[cfg(test)]
mod follow_tests {
    use super::*;

    fn moved(pairs: &[(&str, &str)]) -> Vec<(PathBuf, PathBuf)> {
        pairs
            .iter()
            .map(|(a, b)| (PathBuf::from(a), PathBuf::from(b)))
            .collect()
    }

    #[test]
    fn a_path_follows_each_rename_in_the_order_they_ran() {
        let m = moved(&[("a", "b"), ("b", "c")]);
        assert_eq!(follow_renames(Path::new("a/n.md"), &m), Path::new("c/n.md"));
        assert_eq!(follow_renames(Path::new("a"), &m), Path::new("c"));
        let reversed = moved(&[("b", "c"), ("a", "b")]);
        assert_eq!(follow_renames(Path::new("a"), &reversed), Path::new("b"));
    }

    #[test]
    fn a_path_no_rename_covers_stays_and_a_sibling_prefix_is_not_under() {
        let m = moved(&[("f1", "g1")]);
        assert_eq!(follow_renames(Path::new("x.md"), &m), Path::new("x.md"));
        assert_eq!(
            follow_renames(Path::new("f10/a.md"), &m),
            Path::new("f10/a.md")
        );
    }

    #[test]
    fn the_renamed_item_itself_gets_no_trailing_slash() {
        let m = moved(&[("a.md", "Z/b.md")]);
        let got = follow_renames(Path::new("a.md"), &m);
        assert_eq!(got.to_str(), Some("Z/b.md"));
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    #[test]
    fn each_folder_is_synced_once_per_batch() {
        let paths = [
            PathBuf::from("/v/a/1.md"),
            PathBuf::from("/v/a/2.md"),
            PathBuf::from("/v/b/3.md"),
            PathBuf::from("rel.md"),
        ];
        let dirs = parents_of(paths.iter().map(PathBuf::as_path));
        let dirs: Vec<&str> = dirs.iter().map(|d| d.to_str().unwrap()).collect();
        assert_eq!(dirs, ["/v/a", "/v/b", "."]);
    }
}

#[cfg(test)]
mod collision_tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    /// Plant a leftover `.burrow-{pid}-{n}.tmp` holding "stale" for each `n`
    /// that `keep` accepts, among the `span` counter values from the
    /// counter's current value on. The counter is process-wide and other
    /// tests advance it, so the range starts where it is now; a test that
    /// plants well ahead of what its neighbours take always meets a leftover.
    /// `span` stays under the 64 names one call tries.
    fn plant_ahead(dir: &Path, span: u64, keep: impl Fn(u64) -> bool) -> (u64, Vec<String>) {
        let start = TMP_COUNTER.load(Ordering::Relaxed);
        let names = (0..span)
            .filter(|i| keep(*i))
            .map(|i| {
                let name = format!(".burrow-{}-{}.tmp", std::process::id(), start + i);
                fs::write(dir.join(&name), "stale").unwrap();
                name
            })
            .collect();
        (start, names)
    }

    /// The counter has moved at least `passed` names since `start`: the call
    /// really did step over leftovers, rather than just being likely to.
    fn assert_counter_passed(start: u64, passed: u64) {
        let moved = TMP_COUNTER.load(Ordering::Relaxed) - start;
        assert!(
            moved >= passed,
            "the counter moved {moved}, so fewer than {passed} names were tried"
        );
    }

    /// A save steps past a leftover; it never overwrites or removes one,
    /// since it can't know whose it is.
    fn assert_all_stale(dir: &Path, leftovers: &[String]) {
        for name in leftovers {
            let left = fs::read_to_string(dir.join(name));
            assert_eq!(left.ok().as_deref(), Some("stale"), "{name}");
        }
    }

    #[test]
    fn a_leftover_temp_file_doesnt_block_the_next_save() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("Note.md");
        fs::write(&note, "old").unwrap();
        let (start, leftovers) = plant_ahead(dir.path(), 32, |_| true);
        for i in 0..8 {
            write_atomic(&note, &format!("new {i}")).unwrap();
        }
        // All 32 planted names come first, then one free name per save.
        assert_counter_passed(start, 32 + 8);
        assert_eq!(fs::read_to_string(&note).unwrap(), "new 7");
        assert_all_stale(dir.path(), &leftovers);
    }

    #[test]
    fn a_leftover_temp_file_doesnt_block_a_new_note() {
        let dir = tempfile::tempdir().unwrap();
        let (start, leftovers) = plant_ahead(dir.path(), 32, |_| true);
        let note = dir.path().join("New.md");
        create_new(&note, |f| f.write_all(b"fresh")).unwrap();
        assert_counter_passed(start, 32 + 1);
        assert_eq!(fs::read_to_string(&note).unwrap(), "fresh");
        assert_all_stale(dir.path(), &leftovers);
    }

    #[test]
    fn a_leftover_temp_file_doesnt_push_a_backup_off_its_hard_link() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("Note.md");
        fs::write(&note, "old").unwrap();
        let inode = fs::metadata(&note).unwrap().ino();
        // A batch takes a temporary name for the new bytes, then one for the
        // backup. A free slot every 8 names, each followed by leftovers, puts
        // a collision right in front of the backup's name.
        let (start, leftovers) = plant_ahead(dir.path(), 48, |i| i % 8 != 0);
        let r = apply_batch(
            &[BatchWrite {
                path: note.clone(),
                contents: "new".into(),
                expected: None,
            }],
            &[BatchRename {
                from: dir.path().join("missing.md"),
                to: dir.path().join("elsewhere.md"),
            }],
        );
        // Two names are taken; free slots are 8 apart, so the second sits at
        // least 8 past the start, with 7 leftovers stepped over.
        assert_counter_passed(start, 8 + 1);
        // The rename fails, so the batch rolls back: the backup is renamed
        // over the note. A hard-linked backup is the original inode; the copy
        // that follows a failed link is a new one.
        assert!(
            matches!(r, Err(BatchError::Rename { ref unrestored, .. }) if unrestored.is_empty())
        );
        assert_eq!(fs::read_to_string(&note).unwrap(), "old");
        assert_eq!(fs::metadata(&note).unwrap().ino(), inode);
        assert_all_stale(dir.path(), &leftovers);
        let extra = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n != "Note.md" && !leftovers.contains(n))
            .collect::<Vec<_>>();
        assert!(
            extra.is_empty(),
            "the batch cleaned up after itself: {extra:?}"
        );
    }
}
