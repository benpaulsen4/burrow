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
        f.write_all(contents.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        // A bare relative path has an empty parent; the current folder is ".".
        let dir = match path.parent() {
            Some(d) if !d.as_os_str().is_empty() => d,
            _ => Path::new("."),
        };
        // Make the rename durable. Directory fsync can fail on some
        // filesystems; that is not worth failing the save over.
        if let Ok(d) = File::open(dir) {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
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
