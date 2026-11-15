//! Reading and writing notes safely (spec FILE-01, FILE-02).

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

#[derive(Debug)]
pub enum ReadError {
    Io(io::Error),
    /// Not valid UTF-8; Burrow never opens (and so never rewrites) such files.
    NotUtf8,
}

impl From<io::Error> for ReadError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Read a note as text. Anything that is not valid UTF-8, or contains a NUL
/// byte, is `NotUtf8` (spec FILE-01: such notes open read-only).
pub fn read_note(path: &Path) -> Result<String, ReadError> {
    let bytes = fs::read(path)?;
    let text = String::from_utf8(bytes).map_err(|_| ReadError::NotUtf8)?;
    if text.contains('\0') {
        return Err(ReadError::NotUtf8);
    }
    Ok(text)
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A temporary name in `path`'s folder. It deliberately does not contain the
/// original file name: a valid 250-byte title would push it past NAME_MAX.
fn temp_path_for(path: &Path) -> PathBuf {
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".burrow-{}-{n}.tmp", std::process::id()))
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
    let tmp = temp_path_for(path);
    let result = (|| {
        let original = fs::metadata(path).ok();
        // create_new: never truncate or follow a pre-existing path.
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        if let Some(meta) = &original {
            options.mode(meta.permissions().mode() & 0o7777);
        }
        let mut f = options.open(&tmp)?;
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

fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = write_temp(path, bytes)?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    sync_parent(path);
    Ok(())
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
/// only changes the case of the name (`from` and `to` equal ignoring case)
/// is a plain `rename` when `to` is missing or is `from` itself (the same
/// inode, on a case-folding filesystem), since `RENAME_NOREPLACE` would
/// refuse it there. On a case-sensitive filesystem `to` can be another
/// note, which is `AlreadyExists`.
///
/// Uses `renameat2(RENAME_NOREPLACE)`, which is atomic. Where the kernel or
/// the filesystem lacks it (`EINVAL`, `ENOSYS`) it falls back to checking
/// `to` first, which leaves a small window.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let case_only = from.parent() == to.parent()
        && from.file_name().map(|n| n.to_string_lossy().to_lowercase())
            == to.file_name().map(|n| n.to_string_lossy().to_lowercase());
    if case_only {
        use std::os::unix::fs::MetadataExt;
        if let Ok(target) = fs::symlink_metadata(to) {
            let source = fs::symlink_metadata(from)?;
            if (target.dev(), target.ino()) != (source.dev(), source.ino()) {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
        }
        return fs::rename(from, to);
    }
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

/// One file's new contents in a batch. `path` is absolute.
#[derive(Clone, Debug)]
pub struct BatchWrite {
    pub path: PathBuf,
    pub contents: String,
}

/// One rename in a batch (a note, image or folder), absolute paths.
#[derive(Clone, Debug)]
pub struct BatchRename {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Debug)]
pub enum BatchError {
    Write { path: PathBuf, error: io::Error },
    Rename { from: PathBuf, error: io::Error },
}

/// What step 2 needs to undo one replaced file: its original bytes, or
/// `None` if it did not exist.
struct Replaced {
    target: PathBuf,
    original: Option<Vec<u8>>,
}

/// Apply a batch of file writes and renames all-or-nothing (NOTE-05):
///
/// 1. Write every file to a temporary file beside it (fsync).
/// 2. Rename each temporary file into place.
/// 3. Perform the renames (`rename_no_replace`).
///
/// If any step fails, the steps already done are undone in reverse, the
/// temporary files are removed, and the error says which file failed.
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
/// keep each file's permissions.
///
/// **Rollback keeps each original in memory.** Step 2 reads the original
/// bytes just before replacing a file, and a rollback writes them back
/// atomically. The alternative, renaming the original aside, leaves the path
/// missing between two renames and strands hidden backups if the process dies.
/// Notes are small text files, so holding them for the length of a batch is
/// cheap. A file that did not exist is removed on rollback.
pub fn apply_batch(writes: &[BatchWrite], renames: &[BatchRename]) -> Result<(), BatchError> {
    // Step 1: temporary files.
    let mut temps: Vec<(PathBuf, PathBuf)> = Vec::new(); // (target, tmp)
    let discard = |temps: &[(PathBuf, PathBuf)]| {
        for (_, tmp) in temps {
            let _ = fs::remove_file(tmp);
        }
    };
    for w in writes {
        let step = (|| {
            let target = match fs::canonicalize(&w.path) {
                Ok(t) => t,
                Err(e) if e.kind() == io::ErrorKind::NotFound => dangling_target(&w.path)?,
                Err(e) => return Err(e),
            };
            let tmp = write_temp(&target, w.contents.as_bytes())?;
            Ok((target, tmp))
        })();
        match step {
            Ok(pair) => temps.push(pair),
            Err(error) => {
                discard(&temps);
                return Err(BatchError::Write {
                    path: w.path.clone(),
                    error,
                });
            }
        }
    }

    // Step 2: rename each temporary file into place.
    let mut replaced: Vec<Replaced> = Vec::new();
    let restore = |replaced: &[Replaced]| {
        for r in replaced.iter().rev() {
            let _ = match &r.original {
                Some(bytes) => write_atomic_bytes(&r.target, bytes),
                None => fs::remove_file(&r.target),
            };
        }
    };
    for (i, (target, tmp)) in temps.iter().enumerate() {
        let step = (|| {
            let original = match fs::read(target) {
                Ok(b) => Some(b),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => return Err(e),
            };
            fs::rename(tmp, target)?;
            Ok(original)
        })();
        match step {
            Ok(original) => {
                sync_parent(target);
                replaced.push(Replaced {
                    target: target.clone(),
                    original,
                });
            }
            Err(error) => {
                restore(&replaced);
                discard(&temps[i..]);
                return Err(BatchError::Write {
                    path: writes[i].path.clone(),
                    error,
                });
            }
        }
    }

    // Step 3: the renames.
    let mut done: Vec<&BatchRename> = Vec::new();
    for r in renames {
        match rename_no_replace(&r.from, &r.to) {
            Ok(()) => done.push(r),
            Err(error) => {
                for d in done.iter().rev() {
                    let _ = rename_no_replace(&d.to, &d.from);
                }
                restore(&replaced);
                return Err(BatchError::Rename {
                    from: r.from.clone(),
                    error,
                });
            }
        }
    }
    Ok(())
}
