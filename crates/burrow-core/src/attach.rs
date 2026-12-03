//! Pasted and dropped attachments (spec ED-18, §20 "Decided while planning
//! milestone 7"): where they go, what they are called, the link that points
//! at them, and storing them without ever leaving half a file.

use crate::fs::{create_new, sync_parents};
use crate::links::markdown_url;
use crate::markdown::{ElementKind, Model, Range, Style};
use crate::vault::{is_hidden_name, is_image_path};
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

/// Where a vault keeps its attachments (ED-18).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Rule {
    /// The vault's top folder (Obsidian's `/`).
    VaultRoot,
    /// A vault-relative folder, the same for every note.
    Vault(PathBuf),
    /// The note's own folder (`./`), or a folder in it (`./sub`).
    NoteDir(PathBuf),
}

/// A path made only of plain names that the vault shows: no `..`, no root,
/// no `.`, and no hidden name (`.burrow`, `.trash`, `.obsidian`: the vault
/// never shows what is in them, and deleting `.burrow/` must never lose user
/// content, VLT-02). A setting that isn't one is ignored.
fn plain(p: &str) -> Option<PathBuf> {
    let path = PathBuf::from(p);
    path.components()
        .all(|c| matches!(c, Component::Normal(n) if !is_hidden_name(n)))
        .then_some(path)
}

/// What a folder setting says, or None if it isn't usable.
fn parse_rule(s: &str) -> Option<Rule> {
    let s = s.trim();
    if s.is_empty() || s == "/" {
        return Some(Rule::VaultRoot);
    }
    if s == "." || s == "./" {
        return Some(Rule::NoteDir(PathBuf::new()));
    }
    if let Some(sub) = s.strip_prefix("./") {
        return plain(sub.trim_end_matches('/')).map(Rule::NoteDir);
    }
    plain(s.trim_matches('/')).map(Rule::Vault)
}

/// `.obsidian/app.json`'s `attachmentFolderPath`, if it sets one.
pub fn obsidian_folder_setting(app_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(app_json).ok()?;
    v.get("attachmentFolderPath")?.as_str().map(str::to_string)
}

/// Obsidian's attachment folder setting when `.obsidian/app.json` has a
/// usable one: it is in force, and the vault preference isn't (ED-18).
pub fn obsidian_override(obsidian_app_json: Option<&str>) -> Option<String> {
    let s = obsidian_folder_setting(obsidian_app_json?)?;
    parse_rule(&s).is_some().then_some(s)
}

/// Why a folder can't be the attachment folder (§12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderError {
    /// It isn't the vault's folder or one inside it.
    Outside,
    /// It is, or is inside, a hidden folder (`.burrow`, `.git`, …), which
    /// the vault never shows (VLT-01, VLT-02).
    Hidden,
    /// Its path isn't UTF-8, so the setting can't hold it.
    NotUtf8,
    /// The setting would start or end with white space, which is trimmed
    /// when it is read (`parse_rule`): files would go to another folder.
    OuterSpace,
}

/// The Attachment Folder preference for a folder chosen in the folder
/// chooser (§12): vault-relative with `/` separators, or `/` for the
/// vault's own folder. `vault` and `chosen` are absolute; the caller
/// resolves symlinks first if it wants them followed.
pub fn folder_setting(vault: &Path, chosen: &Path) -> Result<String, FolderError> {
    let rel = chosen
        .strip_prefix(vault)
        .map_err(|_| FolderError::Outside)?;
    let mut parts = Vec::new();
    for c in rel.components() {
        match c {
            Component::Normal(n) if is_hidden_name(n) => return Err(FolderError::Hidden),
            Component::Normal(n) => parts.push(n.to_str().ok_or(FolderError::NotUtf8)?),
            Component::CurDir => {}
            _ => return Err(FolderError::Outside),
        }
    }
    let setting = parts.join("/");
    if setting.trim() != setting {
        return Err(FolderError::OuterSpace);
    }
    Ok(if setting.is_empty() {
        "/".to_string()
    } else {
        setting
    })
}

/// The rule in force: Obsidian's setting when `.obsidian/app.json` has a
/// usable one, else the vault preference, else the default `attachments`.
fn rule(setting: &str, obsidian_app_json: Option<&str>) -> Rule {
    obsidian_app_json
        .and_then(obsidian_folder_setting)
        .and_then(|s| parse_rule(&s))
        .or_else(|| parse_rule(setting))
        .unwrap_or_else(|| Rule::Vault(PathBuf::from("attachments")))
}

/// The folder an attachment for `note` goes in (ED-18). `vault` is the
/// vault's folder; `note` is the note's path, absolute or vault-relative;
/// `setting` is the vault preference (`attachment-folder`); and
/// `obsidian_app_json` is the text of `.obsidian/app.json`, if there is one.
/// The folder may not exist yet: storing creates it.
pub fn folder_for(
    vault: &Path,
    note: &Path,
    setting: &str,
    obsidian_app_json: Option<&str>,
) -> PathBuf {
    match rule(setting, obsidian_app_json) {
        Rule::VaultRoot => vault.to_path_buf(),
        Rule::Vault(p) => vault.join(p),
        Rule::NoteDir(sub) => {
            let note = vault.join(note);
            note.parent().unwrap_or(vault).join(sub)
        }
    }
}

/// The vault-relative folder every note's attachments go in, when there is
/// one (not the vault's top folder, not a note's own folder): the folder the
/// sidebar leaves out while it holds no notes (§20, milestone 3).
pub fn shared_folder(setting: &str, obsidian_app_json: Option<&str>) -> Option<PathBuf> {
    match rule(setting, obsidian_app_json) {
        Rule::Vault(p) => Some(p),
        _ => None,
    }
}

/// The name pasted image data is saved under: `Pasted image
/// YYYYMMDDHHMMSS.png`, from a local-time stamp in that form.
pub fn pasted_image_name(stamp: &str) -> String {
    format!("Pasted image {stamp}.png")
}

/// `name` with Obsidian's clash suffix: `n` 0 is the name itself, then
/// `Pasted image 20261128093000 1.png`, `… 2.png`, and so on.
pub fn numbered(name: &str, n: u32) -> String {
    if n == 0 {
        return name.to_string();
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} {n}.{ext}"),
        _ => format!("{name} {n}"),
    }
}

/// Characters Windows (and so a synced copy of the vault) can't store.
fn hostile(c: char) -> bool {
    c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
}

/// Windows' reserved device names, which no file there can have as its stem.
const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// The name a file copied in from outside the vault gets: its own, with
/// what Windows can't store made safe. `\ / : * ? " < > |` and control
/// characters become `-`; leading dots go (a dot-file is hidden from the
/// vault); trailing dots and spaces go; a reserved stem (`CON`, `nul`, …)
/// gets `_`. Never empty.
pub fn safe_file_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if hostile(c) { '-' } else { c })
        .collect();
    s = s
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' '])
        .to_string();
    if s.is_empty() {
        return "file".into();
    }
    let stem_len = s.find('.').unwrap_or(s.len());
    if RESERVED
        .iter()
        .any(|r| r.eq_ignore_ascii_case(&s[..stem_len]))
    {
        s.insert(stem_len, '_');
    }
    s
}

/// `p` with `.` and `..` worked out, without touching the disk.
fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// Where `file` is inside `vault` (both absolute), as `vault` joined with
/// its vault-relative path; None if it is outside. A path that reaches the
/// vault through a symlink, or a vault opened through one, counts as inside.
pub fn in_vault(vault: &Path, file: &Path) -> Option<PathBuf> {
    let (v, f) = (lexical(vault), lexical(file));
    if let Ok(rel) = f.strip_prefix(&v) {
        return Some(v.join(rel));
    }
    let (cv, cf) = (fs::canonicalize(vault).ok()?, fs::canonicalize(file).ok()?);
    cf.strip_prefix(&cv).ok().map(|rel| v.join(rel))
}

/// The Markdown that links `note` to `target` (both absolute, or both
/// vault-relative): `![](<…>)` for an image, by extension, `[name](<…>)`
/// for any other file (§20). The path is relative to the note and
/// URL-encoded as LINK-06 encodes it (`markdown_url`): `../attachments/
/// Pasted%20image%20….png`. Burrow never writes `![[…]]`.
pub fn link_text(note: &Path, target: &Path) -> String {
    let (note, target) = (lexical(note), lexical(target));
    let url = markdown_url(&note, &target);
    if is_image_path(&target) {
        return format!("![](<{url}>)");
    }
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut text = String::with_capacity(name.len());
    for c in name.chars() {
        // `|` too, or the link splits a table cell.
        if matches!(c, '[' | ']' | '\\' | '|') {
            text.push('\\');
        }
        text.push(c);
    }
    format!("[{text}](<{url}>)")
}

/// Whether `line` is a list item (`- `, `* `, `+ `, `1. `, `1) `, any
/// indent), whose continuation lines may be indented.
fn is_list_item(line: &str) -> bool {
    let t = line.trim_start();
    let rest = match t.strip_prefix(['-', '*', '+']) {
        Some(r) => r,
        None => {
            let digits = t.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 || digits > 9 {
                return false;
            }
            match t[digits..].strip_prefix(['.', ')']) {
                Some(r) => r,
                None => return false,
            }
        }
    };
    rest.is_empty() || rest.starts_with([' ', '\t'])
}

/// Where on `line` (its text, without the line break) the links go for a
/// paste or drop at byte `col`, and the text to insert there. `prev` is the
/// line before, if any; `nl` is the note's line ending (FILE-01). Several
/// links go one per line.
///
/// - `inline` (no image among them: `[name](<…>)` links are inline
///   Markdown, §20): at `col`, like typed text.
/// - Otherwise on lines of their own, so an image renders (ED-11): on a
///   blank line, in place, from column 0 unless `prev` is a list item (4
///   spaces of indent would make the link a code block); at the start of a
///   line with text, before it; else on a new line after it, as the insert
///   menu does (ED-13).
pub fn insertion(
    prev: Option<&str>,
    line: &str,
    col: usize,
    links: &[String],
    nl: &str,
    inline: bool,
) -> (usize, String) {
    let block = links.join(nl);
    let col = col.min(line.len());
    if inline {
        (col, block)
    } else if line.trim().is_empty() {
        if prev.is_some_and(is_list_item) {
            (col, block)
        } else {
            (0, block)
        }
    } else if col == 0 {
        (0, format!("{block}{nl}"))
    } else {
        (line.len(), format!("{nl}{block}"))
    }
}

/// Where links pasted or dropped at `line` can't go (§20, final review
/// I1): inside a table, where an image would be a row that never renders,
/// or a code block, where any link is plain code. The last line of that
/// block, to place them after it as the insert menu places a block
/// (`edit::place_block`); `None` where they go in as usual. `inline` links
/// (no image among them) stay in a table cell.
pub fn block_end(m: &Model, line: i32, inline: bool) -> Option<i32> {
    let holds = |r: &Range| r.start.line <= line && line <= r.end.line;
    let blocks = m
        .elements
        .iter()
        .filter(|e| {
            holds(&e.range) && (e.kind.is_code_block() || (!inline && e.kind == ElementKind::Table))
        })
        .map(|e| e.range.end.line);
    // An indented code block has no element, only its lines' style.
    let indented = m
        .styles
        .iter()
        .filter(|(s, r)| *s == Style::CodeBlock && holds(r))
        .map(|(_, r)| r.end.line);
    blocks.chain(indented).max()
}

/// What an attachment is made from.
#[derive(Clone, Debug)]
pub enum Source {
    /// A file outside the vault, copied (never moved).
    Copy(PathBuf),
    /// Pasted image data, already encoded.
    Bytes(Vec<u8>),
}

/// One attachment to store: its source, and the folder and name it goes
/// under (the name gets a clash suffix if it is taken).
#[derive(Clone, Debug)]
pub struct Job {
    pub source: Source,
    pub dir: PathBuf,
    pub name: String,
}

/// What `store_all` made, so it can be taken back.
#[derive(Debug, Default)]
pub struct Stored {
    /// The files, in job order.
    pub files: Vec<PathBuf>,
    /// The folders it had to create, outermost first.
    folders: Vec<PathBuf>,
}

impl Stored {
    /// Remove what was stored: the files, then the folders made for them,
    /// if they are still empty.
    pub fn discard(&self) {
        for f in &self.files {
            let _ = fs::remove_file(f);
        }
        for d in self.folders.iter().rev() {
            let _ = fs::remove_dir(d);
        }
    }
}

/// How many clash suffixes to try before giving up.
const MAX_SUFFIX: u32 = 10_000;

/// Create `dir` and its missing parents; returns the ones it made,
/// outermost first.
fn make_folders(dir: &Path, made: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut missing: Vec<&Path> = dir.ancestors().take_while(|a| !a.exists()).collect();
    missing.reverse();
    for d in missing {
        match fs::create_dir(d) {
            Ok(()) => made.push(d.to_path_buf()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && d.is_dir() => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Store one job into `stored`.
fn store_one(job: &Job, stored: &mut Stored) -> io::Result<()> {
    // An unreadable source, or one that isn't a regular file (a folder, a
    // FIFO that would block, `/dev/zero` that would fill the disk), fails
    // before any folder is made. Checked before opening (opening a FIFO
    // blocks) and again on what was opened.
    let not_a_file = || io::Error::new(io::ErrorKind::InvalidInput, "not a regular file");
    let src = match &job.source {
        Source::Copy(p) => {
            if !fs::metadata(p)?.is_file() {
                return Err(not_a_file());
            }
            let f = File::open(p)?;
            if !f.metadata()?.is_file() {
                return Err(not_a_file());
            }
            Some(f)
        }
        Source::Bytes(_) => None,
    };
    make_folders(&job.dir, &mut stored.folders)?;
    let mut src = src;
    for n in 0..MAX_SUFFIX {
        let path = job.dir.join(numbered(&job.name, n));
        // A name seen taken is skipped without copying; the rename below
        // still refuses one taken in the meantime.
        if fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        let result = create_new(&path, |f| match (&job.source, src.as_mut()) {
            (Source::Bytes(b), _) => io::Write::write_all(f, b),
            (Source::Copy(_), Some(s)) => io::copy(s, f).map(|_| ()),
            (Source::Copy(_), None) => Err(io::Error::other("no source")),
        });
        match result {
            Ok(()) => {
                stored.files.push(path);
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                // Taken in the meantime: the copy read the source to its
                // end before the rename refused, so start it again.
                if let Some(s) = src.as_mut() {
                    io::Seek::rewind(s)?;
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Store every job, all or nothing (ED-18): if one fails, what the others
/// stored is removed again and the error says which job it was. Blocking:
/// run it off the main thread.
pub fn store_all(jobs: &[Job]) -> Result<Stored, (usize, io::Error)> {
    let mut stored = Stored::default();
    for (i, job) in jobs.iter().enumerate() {
        if let Err(e) = store_one(job, &mut stored) {
            stored.discard();
            return Err((i, e));
        }
    }
    // The folders it made are durable in their parents too.
    sync_parents(stored.folders.iter().map(PathBuf::as_path));
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: &str = "/v";

    fn folder(note: &str, setting: &str, json: Option<&str>) -> PathBuf {
        folder_for(Path::new(V), Path::new(note), setting, json)
    }

    #[test]
    fn the_default_is_the_vault_attachments_folder() {
        assert_eq!(
            folder("/v/Projects/Plan.md", "attachments", None),
            PathBuf::from("/v/attachments")
        );
        // A vault-relative note works the same.
        assert_eq!(
            folder("Projects/Plan.md", "attachments/", None),
            PathBuf::from("/v/attachments")
        );
        assert_eq!(
            folder("a.md", "media/img", None),
            PathBuf::from("/v/media/img")
        );
    }

    #[test]
    fn dot_slash_is_the_notes_own_folder() {
        assert_eq!(
            folder("/v/Projects/Plan.md", "./", None),
            PathBuf::from("/v/Projects")
        );
        assert_eq!(
            folder("/v/Projects/Plan.md", "./assets", None),
            PathBuf::from("/v/Projects/assets")
        );
        assert_eq!(
            folder("/v/Top.md", "./assets/", None),
            PathBuf::from("/v/assets")
        );
    }

    #[test]
    fn obsidians_setting_wins_when_it_has_one() {
        let json = r#"{"attachmentFolderPath": "Files", "alwaysUpdateLinks": true}"#;
        assert_eq!(
            folder("/v/A/n.md", "attachments", Some(json)),
            PathBuf::from("/v/Files")
        );
        let json = r#"{"attachmentFolderPath": "./"}"#;
        assert_eq!(
            folder("/v/A/n.md", "attachments", Some(json)),
            PathBuf::from("/v/A")
        );
        // "/" is Obsidian's "vault folder".
        let json = r#"{"attachmentFolderPath": "/"}"#;
        assert_eq!(
            folder("/v/A/n.md", "attachments", Some(json)),
            PathBuf::from("/v")
        );
        // No key, invalid JSON, or a non-string: the vault preference.
        for json in [r#"{}"#, "{not json", r#"{"attachmentFolderPath": 3}"#] {
            assert_eq!(
                folder("/v/A/n.md", "attachments", Some(json)),
                PathBuf::from("/v/attachments"),
                "{json}"
            );
        }
    }

    #[test]
    fn a_hidden_folder_setting_is_ignored() {
        for hidden in [".burrow/att", ".trash", "media/.obsidian", "./.hidden"] {
            assert_eq!(
                folder("/v/A/n.md", hidden, None),
                PathBuf::from("/v/attachments"),
                "{hidden}"
            );
        }
        let json = r#"{"attachmentFolderPath": ".obsidian/x"}"#;
        assert_eq!(
            folder("/v/A/n.md", "img", Some(json)),
            PathBuf::from("/v/img")
        );
    }

    #[test]
    fn a_setting_that_leaves_the_vault_is_ignored() {
        let json = r#"{"attachmentFolderPath": "../outside"}"#;
        assert_eq!(
            folder("/v/A/n.md", "img", Some(json)),
            PathBuf::from("/v/img")
        );
        assert_eq!(
            folder("/v/A/n.md", "./../up", None),
            PathBuf::from("/v/attachments")
        );
        assert_eq!(
            folder("/v/A/n.md", "a/../../b", None),
            PathBuf::from("/v/attachments")
        );
    }

    #[test]
    fn a_chosen_folder_becomes_a_vault_relative_setting() {
        let setting = |p: &str| folder_setting(Path::new(V), Path::new(p));
        assert_eq!(setting("/v/attachments").as_deref(), Ok("attachments"));
        assert_eq!(setting("/v/Media/Files").as_deref(), Ok("Media/Files"));
        assert_eq!(setting("/v/Media/Files/").as_deref(), Ok("Media/Files"));
        // The vault's own folder is Obsidian's `/`.
        assert_eq!(setting("/v").as_deref(), Ok("/"));
        // Whatever is chosen, attachments then go there.
        for p in ["/v/attachments", "/v/Media/Files", "/v"] {
            let s = setting(p).unwrap();
            assert_eq!(folder("/v/A/n.md", &s, None), PathBuf::from(p), "{p}");
        }
    }

    #[test]
    fn a_chosen_folder_outside_the_vault_or_hidden_is_refused() {
        let setting = |p: &str| folder_setting(Path::new(V), Path::new(p));
        assert_eq!(setting("/elsewhere"), Err(FolderError::Outside));
        assert_eq!(setting("/vault2/img"), Err(FolderError::Outside));
        assert_eq!(setting("/v/../w"), Err(FolderError::Outside));
        assert_eq!(setting("/v/.burrow"), Err(FolderError::Hidden));
        assert_eq!(setting("/v/a/.git/x"), Err(FolderError::Hidden));
    }

    #[test]
    fn a_chosen_folder_whose_setting_would_be_trimmed_is_refused() {
        let setting = |p: &str| folder_setting(Path::new(V), Path::new(p));
        // The setting is read trimmed, so these would put files elsewhere.
        assert_eq!(setting("/v/ img"), Err(FolderError::OuterSpace));
        assert_eq!(setting("/v/img "), Err(FolderError::OuterSpace));
        assert_eq!(setting("/v/ a/b"), Err(FolderError::OuterSpace));
        assert_eq!(setting("/v/a/b\t"), Err(FolderError::OuterSpace));
        // Spaces inside the setting are kept, and files go where chosen.
        for p in ["/v/My Files", "/v/a/ b", "/v/a /b"] {
            let s = setting(p).unwrap();
            assert_eq!(folder("/v/A/n.md", &s, None), PathBuf::from(p), "{p}");
        }
    }

    #[test]
    fn obsidian_overrides_only_with_a_usable_setting() {
        assert_eq!(obsidian_override(None), None);
        assert_eq!(obsidian_override(Some("{}")), None);
        assert_eq!(obsidian_override(Some("{not json")), None);
        let json = r#"{"attachmentFolderPath": "../outside"}"#;
        assert_eq!(obsidian_override(Some(json)), None);
        let json = r#"{"attachmentFolderPath": "Media/Files"}"#;
        assert_eq!(
            obsidian_override(Some(json)).as_deref(),
            Some("Media/Files")
        );
        let json = r#"{"attachmentFolderPath": "./"}"#;
        assert_eq!(obsidian_override(Some(json)).as_deref(), Some("./"));
    }

    #[test]
    fn only_a_fixed_vault_folder_is_shared() {
        assert_eq!(
            shared_folder("attachments", None),
            Some(PathBuf::from("attachments"))
        );
        assert_eq!(shared_folder("./", None), None);
        assert_eq!(shared_folder("/", None), None);
        let json = r#"{"attachmentFolderPath": "./img"}"#;
        assert_eq!(shared_folder("attachments", Some(json)), None);
        let json = r#"{"attachmentFolderPath": "Media/Files"}"#;
        assert_eq!(
            shared_folder("attachments", Some(json)),
            Some(PathBuf::from("Media/Files"))
        );
    }

    #[test]
    fn pasted_names_and_obsidians_clash_suffix() {
        let name = pasted_image_name("20261128093000");
        assert_eq!(name, "Pasted image 20261128093000.png");
        assert_eq!(numbered(&name, 0), name);
        assert_eq!(numbered(&name, 1), "Pasted image 20261128093000 1.png");
        assert_eq!(numbered("report.tar.gz", 2), "report.tar 2.gz");
        assert_eq!(numbered("README", 1), "README 1");
        assert_eq!(numbered(".hidden", 1), ".hidden 1");
    }

    #[test]
    fn windows_hostile_names_are_made_safe() {
        assert_eq!(safe_file_name("a:b*c?.png"), "a-b-c-.png");
        assert_eq!(safe_file_name("q\"<x>|y\\z.pdf"), "q--x--y-z.pdf");
        assert_eq!(safe_file_name("tab\there.txt"), "tab-here.txt");
        assert_eq!(safe_file_name("trailing. . "), "trailing");
        assert_eq!(safe_file_name(".env"), "env");
        assert_eq!(safe_file_name("..."), "file");
        assert_eq!(safe_file_name("con.png"), "con_.png");
        assert_eq!(safe_file_name("NUL"), "NUL_");
        assert_eq!(safe_file_name("console.png"), "console.png");
        // Spaces, #, %, ( and non-ASCII are fine in a name.
        assert_eq!(
            safe_file_name("My café #2 (100%).png"),
            "My café #2 (100%).png"
        );
    }

    #[test]
    fn image_links_are_relative_to_the_note_and_encoded() {
        let link = |note: &str, target: &str| link_text(Path::new(note), Path::new(target));
        assert_eq!(
            link(
                "/v/Projects/Plan.md",
                "/v/attachments/Pasted image 20261128093000.png"
            ),
            "![](<../attachments/Pasted%20image%2020261128093000.png>)"
        );
        assert_eq!(
            link("/v/n.md", "/v/attachments/a.PNG"),
            "![](<attachments/a.PNG>)"
        );
        assert_eq!(link("/v/A/B/n.md", "/v/A/B/x.jpg"), "![](<x.jpg>)");
        assert_eq!(link("/v/A/B/n.md", "/v/C/x.webp"), "![](<../../C/x.webp>)");
        // `#`, `%` and `(` are encoded; non-ASCII stays readable (LINK-06).
        assert_eq!(
            link("/v/n.md", "/v/img/café #2 (100%).png"),
            "![](<img/café%20%232%20%28100%25%29.png>)"
        );
        // A path given with `..` is worked out first.
        assert_eq!(link("/v/A/../A/n.md", "/v/A/sub/../x.png"), "![](<x.png>)");
    }

    #[test]
    fn other_files_are_named_links() {
        let link = |note: &str, target: &str| link_text(Path::new(note), Path::new(target));
        assert_eq!(
            link("/v/A/n.md", "/v/attachments/Q3 report.pdf"),
            "[Q3 report.pdf](<../attachments/Q3%20report.pdf>)"
        );
        assert_eq!(
            link("/v/n.md", "/v/files/[draft] notes.txt"),
            r"[\[draft\] notes.txt](<files/%5Bdraft%5D%20notes.txt>)"
        );
        assert_eq!(
            link("/v/n.md", "/v/Other note.md"),
            "[Other note.md](<Other%20note.md>)"
        );
        // A `|` would split a table cell (final review M6).
        assert_eq!(link("/v/n.md", "/v/a|b.pdf"), r"[a\|b.pdf](<a%7Cb.pdf>)");
    }

    #[test]
    fn images_go_on_lines_of_their_own() {
        let links = vec!["![](<a.png>)".to_string(), "![](<b.png>)".to_string()];
        let one = &links[..1];
        let at = |line, col, links: &[String]| insertion(None, line, col, links, "\n", false);
        assert_eq!(at("", 0, one), (0, "![](<a.png>)".into()));
        assert_eq!(
            insertion(None, "", 0, &links, "\r\n", false),
            (0, "![](<a.png>)\r\n![](<b.png>)".into())
        );
        assert_eq!(at("text", 0, one), (0, "![](<a.png>)\n".into()));
        assert_eq!(at("text", 2, one), (4, "\n![](<a.png>)".into()));
        assert_eq!(at("text", 4, one), (4, "\n![](<a.png>)".into()));
    }

    #[test]
    fn links_in_a_table_or_code_block_go_after_it() {
        use crate::markdown::parse;
        let after = |text: &str, line, inline| block_end(&parse(text), line, inline);
        let table = "a\n\n| a | b |\n|---|---|\n| c | d |\n\nb\n";
        // An image: after the table's last row, from any row.
        for line in 2..=4 {
            assert_eq!(after(table, line, false), Some(4), "{line}");
        }
        // A file link is inline: it stays in the cell.
        assert_eq!(after(table, 4, true), None);
        // A fenced code block: after the closing fence, from any line of
        // it; a link inside code would be plain code, so a file link too.
        let fenced = "a\n```rust\nlet x = 1;\n```\nb\n";
        for line in 1..=3 {
            assert_eq!(after(fenced, line, false), Some(3), "{line}");
            assert_eq!(after(fenced, line, true), Some(3), "{line}");
        }
        // An indented code block: after its last line.
        let indented = "a\n\n    one\n    two\n\nb\n";
        assert_eq!(after(indented, 2, false), Some(3));
        assert_eq!(after(indented, 3, true), Some(3));
        // Anywhere else: where it is.
        assert_eq!(after(table, 0, false), None);
        assert_eq!(after(table, 5, false), None);
        assert_eq!(after(fenced, 4, false), None);
        assert_eq!(after("- a\n- b\n", 1, false), None);
    }

    #[test]
    fn a_blank_line_is_filled_from_column_0_unless_in_a_list() {
        let one = ["![](<a.png>)".to_string()];
        // Four spaces or a tab of indent would make the link a code block.
        assert_eq!(
            insertion(Some("Text."), "    ", 4, &one, "\n", false),
            (0, "![](<a.png>)".into())
        );
        assert_eq!(
            insertion(None, "\t", 1, &one, "\n", false),
            (0, "![](<a.png>)".into())
        );
        // Under a list item the indent keeps it in the item.
        for prev in [
            "- item",
            "  * item",
            "+ x",
            "1. one",
            "12) twelve",
            "- [ ] task",
            "-",
        ] {
            assert_eq!(
                insertion(Some(prev), "    ", 4, &one, "\n", false),
                (4, "![](<a.png>)".into()),
                "{prev}"
            );
        }
        for prev in ["-item", "1.5 litres", "**bold**", ""] {
            assert_eq!(
                insertion(Some(prev), "  ", 2, &one, "\n", false),
                (0, "![](<a.png>)".into()),
                "{prev}"
            );
        }
    }

    #[test]
    fn other_files_go_in_at_the_point_like_typed_text() {
        let links = vec![
            "[a.pdf](<a.pdf>)".to_string(),
            "[b.txt](<b.txt>)".to_string(),
        ];
        assert_eq!(
            insertion(None, "See the quote.", 8, &links[..1], "\n", true),
            (8, "[a.pdf](<a.pdf>)".into())
        );
        assert_eq!(
            insertion(None, "ab", 9, &links, "\r\n", true),
            (2, "[a.pdf](<a.pdf>)\r\n[b.txt](<b.txt>)".into())
        );
    }

    #[test]
    fn inside_the_vault_lexically_or_through_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        fs::create_dir_all(vault.join("img")).unwrap();
        fs::write(vault.join("img/a.png"), b"x").unwrap();
        assert_eq!(
            in_vault(&vault, &vault.join("img/../img/a.png")),
            Some(vault.join("img/a.png"))
        );
        let outside = dir.path().join("out.png");
        fs::write(&outside, b"x").unwrap();
        assert_eq!(in_vault(&vault, &outside), None);
        // The same vault, reached through a link to it.
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&vault, &link).unwrap();
        assert_eq!(
            in_vault(&vault, &link.join("img/a.png")),
            Some(vault.join("img/a.png"))
        );
        assert_eq!(
            in_vault(&link, &vault.join("img/a.png")),
            Some(link.join("img/a.png"))
        );
    }

    #[test]
    fn storing_creates_the_folder_and_never_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let att = dir.path().join("vault/attachments");
        let src = dir.path().join("Photo.jpg");
        fs::write(&src, b"jpeg bytes").unwrap();
        let jobs = vec![
            Job {
                source: Source::Bytes(b"png".to_vec()),
                dir: att.clone(),
                name: "Pasted image 1.png".into(),
            },
            Job {
                source: Source::Bytes(b"png 2".to_vec()),
                dir: att.clone(),
                name: "Pasted image 1.png".into(),
            },
            Job {
                source: Source::Copy(src.clone()),
                dir: att.clone(),
                name: "Photo.jpg".into(),
            },
        ];
        let stored = store_all(&jobs).unwrap();
        assert_eq!(
            stored.files,
            vec![
                att.join("Pasted image 1.png"),
                att.join("Pasted image 1 1.png"),
                att.join("Photo.jpg"),
            ]
        );
        assert_eq!(
            fs::read(att.join("Pasted image 1 1.png")).unwrap(),
            b"png 2"
        );
        assert_eq!(fs::read(att.join("Photo.jpg")).unwrap(), b"jpeg bytes");
        // Copied, never moved.
        assert!(src.exists());
        // Again: the copy gets a suffix and the first is untouched.
        let again = store_all(&jobs[2..]).unwrap();
        assert_eq!(again.files, vec![att.join("Photo 1.jpg")]);
        assert_eq!(fs::read(att.join("Photo 1.jpg")).unwrap(), b"jpeg bytes");
    }

    #[test]
    fn a_failure_takes_back_everything() {
        let dir = tempfile::tempdir().unwrap();
        let att = dir.path().join("vault/new/attachments");
        let jobs = vec![
            Job {
                source: Source::Bytes(b"png".to_vec()),
                dir: att.clone(),
                name: "a.png".into(),
            },
            Job {
                source: Source::Copy(dir.path().join("missing.pdf")),
                dir: att.clone(),
                name: "missing.pdf".into(),
            },
        ];
        let (i, e) = store_all(&jobs).unwrap_err();
        assert_eq!(i, 1);
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        // The first file and the folders made for it are gone again.
        assert!(!dir.path().join("vault").exists());
    }

    #[test]
    fn a_folder_cannot_be_copied() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("folder");
        fs::create_dir(&src).unwrap();
        let att = dir.path().join("attachments");
        let jobs = vec![Job {
            source: Source::Copy(src),
            dir: att.clone(),
            name: "folder".into(),
        }];
        let (_, e) = store_all(&jobs).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
        assert!(!att.exists());
    }

    #[test]
    fn a_fifo_or_device_is_refused_without_reading() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("pipe");
        let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        // SAFETY: a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let att = dir.path().join("attachments");
        for src in [fifo, PathBuf::from("/dev/zero")] {
            let jobs = vec![Job {
                source: Source::Copy(src.clone()),
                dir: att.clone(),
                name: "x".into(),
            }];
            // Returns at once: a FIFO is never opened, /dev/zero never read.
            let (_, e) = store_all(&jobs).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{src:?}");
            assert!(!att.exists());
        }
    }
}
