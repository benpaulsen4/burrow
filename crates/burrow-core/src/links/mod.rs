//! Link resolution and the link writing rule (spec §8, ED-10, ED-11).
//!
//! Everything here works on vault-relative paths with `/` separators, as
//! `vault::scan` produces them. Nothing touches the disk: a [`Catalog`] is an
//! in-memory list of every file in the vault.
//!
//! Choices the spec leaves open:
//! - **Folding:** names compare after NFC normalisation and Unicode
//!   lowercasing, so `Äpfel`, `äpfel` and an NFD-made `A\u{308}pfel` are one
//!   name. (Obsidian doesn't normalise; macOS-made vaults need it.)
//! - **Partial paths:** `[[b/Note]]` matches `a/b/Note.md`, as in Obsidian: a
//!   target with a folder part matches any file whose path ends with it on a
//!   folder boundary. A match on the whole vault-relative path beats a suffix
//!   match, so the full path always names exactly one file.
//! - **Exact path first:** a whole vault-path match beats the linking
//!   note's folder, so `[[A]]` is the root `A.md` from every folder.
//! - **Relative and anchored:** `[[./A]]` and `[[../x/A]]` resolve against the
//!   note's folder (`None` outside the vault); a leading `/` anchors at the
//!   root. Both resolve, neither is ever written.
//! - **Markdown links** fall back to a wikilink-style lookup (LINK-02).
//! - **Empty target:** `resolve_wiki` returns `None` (a `[[#Heading]]` link
//!   points into the linking note; the caller handles it).

pub mod complete;
pub mod rewrite;
pub mod scan;

use crate::markdown::ImageSource;
use crate::title::fold;
use crate::vault::lexical;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// A wikilink's resolution: the file, and whether an alias found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub path: PathBuf,
    pub via_alias: bool,
}

/// What a Markdown link's URL points at (LINK-02, ED-10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdTarget {
    /// A `.md` file in the vault.
    Note(PathBuf),
    /// Any other file in the vault.
    File(PathBuf),
    /// The would-be path, relative to the linking note's folder. A path that
    /// climbs out of the vault is also `Missing`, with its leading `..`
    /// components kept, so it may point outside the vault: callers must never
    /// join it to the vault root and create it unchecked.
    Missing(PathBuf),
    /// A URL with a scheme (`https:`, `mailto:`, …) or a `//host` URL, as
    /// written.
    Web(String),
}

/// What an image source points at (ED-11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageTarget {
    File(PathBuf),
    /// The source as written.
    Missing(String),
    Remote(String),
}

/// Every file in the vault, indexed for fast name lookup.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    files: BTreeSet<PathBuf>,
    /// Folded file name to the files with that name.
    by_name: HashMap<String, Vec<PathBuf>>,
    aliases: HashMap<PathBuf, Vec<String>>,
    /// Folded alias to the notes that declare it.
    by_alias: HashMap<String, Vec<PathBuf>>,
}

impl Catalog {
    pub fn new(files: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut c = Catalog::default();
        for f in files {
            c.insert(f);
        }
        c
    }

    pub fn insert(&mut self, path: PathBuf) {
        if self.files.contains(&path) {
            return;
        }
        self.by_name
            .entry(fold(&file_name(&path)))
            .or_default()
            .push(path.clone());
        self.files.insert(path);
    }

    /// Removes the file and, if it was a note, its aliases.
    pub fn remove(&mut self, path: &Path) {
        if !self.files.remove(path) {
            return;
        }
        let name = fold(&file_name(path));
        if let Some(v) = self.by_name.get_mut(&name) {
            v.retain(|p| p != path);
            if v.is_empty() {
                self.by_name.remove(&name);
            }
        }
        self.set_aliases(path, Vec::new());
        self.aliases.remove(path);
    }

    /// Replaces a note's aliases. Blank aliases are dropped. Ignored when the
    /// note isn't in the catalog, so set aliases after inserting.
    pub fn set_aliases(&mut self, note: &Path, aliases: Vec<String>) {
        if let Some(old) = self.aliases.remove(note) {
            for a in old {
                let key = fold(&a);
                if let Some(v) = self.by_alias.get_mut(&key) {
                    v.retain(|p| p != note);
                    if v.is_empty() {
                        self.by_alias.remove(&key);
                    }
                }
            }
        }
        if !self.files.contains(note) {
            return;
        }
        let aliases: Vec<String> = aliases
            .into_iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect();
        for a in &aliases {
            let v = self.by_alias.entry(fold(a)).or_default();
            if !v.iter().any(|p| p == note) {
                v.push(note.to_path_buf());
            }
        }
        if !aliases.is_empty() {
            self.aliases.insert(note.to_path_buf(), aliases);
        }
    }

    /// Every file, in path order.
    pub fn files(&self) -> impl Iterator<Item = &Path> {
        self.files.iter().map(PathBuf::as_path)
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.files.contains(path)
    }

    /// The `.md` files, in path order.
    pub fn notes(&self) -> impl Iterator<Item = &Path> {
        self.files
            .iter()
            .map(PathBuf::as_path)
            .filter(|p| is_note(p))
    }

    /// LINK-01. `target` is a wikilink's target with any `#heading` and
    /// `|alias` already removed.
    pub fn resolve_wiki(&self, from: &Path, target: &str) -> Option<Resolved> {
        if let Some(path) = self.resolve_file(from, target) {
            return Some(Resolved {
                path,
                via_alias: false,
            });
        }
        let t = target.trim();
        if t.starts_with('/') || is_relative(t) {
            return None;
        }
        let notes = self.by_alias.get(&fold(t))?;
        pick(from, notes.iter().map(|p| (p, false))).map(|path| Resolved {
            path: path.clone(),
            via_alias: true,
        })
    }

    /// LINK-01 without aliases: files only, in the order exact vault path,
    /// the linking note's folder, shortest path, alphabetical. A target with
    /// no extension means `.md` (tried first, then the name as written).
    fn resolve_file(&self, from: &Path, target: &str) -> Option<PathBuf> {
        let target = target.trim();
        if is_relative(target) {
            // `./A`, `../x/A`: against the note's folder, never outside.
            let rel = normalize(from.parent().unwrap_or(Path::new("")), target)?;
            let rel = rel.to_string_lossy();
            return if rel.to_lowercase().ends_with(".md") {
                self.lookup_path(Path::new(&*rel))
            } else {
                self.lookup_path(Path::new(&format!("{rel}.md")))
                    .or_else(|| self.lookup_path(Path::new(&*rel)))
            };
        }
        // A leading `/` anchors the target at the vault root: the whole path
        // or nothing.
        let anchored = target.starts_with('/');
        let t = fold(target.trim_start_matches('/'));
        if t.is_empty() {
            return None;
        }
        let has_dir = t.contains('/');
        let with_md = format!("{t}.md");
        let forms: &[&str] = if t.ends_with(".md") {
            &[&t]
        } else {
            &[&with_md, &t]
        };
        for form in forms {
            let name = form.rsplit('/').next().unwrap_or(form);
            let Some(cands) = self.by_name.get(name) else {
                continue;
            };
            let found = if has_dir || anchored {
                let suffix = format!("/{form}");
                pick(
                    from,
                    cands.iter().filter_map(|p| {
                        let fp = fold(&p.to_string_lossy());
                        if fp == *form {
                            Some((p, true))
                        } else if !anchored && fp.ends_with(&suffix) {
                            Some((p, false))
                        } else {
                            None
                        }
                    }),
                )
            } else {
                // A bare name is an exact match for a file in the root.
                pick(from, cands.iter().map(|p| (p, p.components().count() == 1)))
            };
            if let Some(path) = found {
                return Some(path.clone());
            }
        }
        None
    }

    /// LINK-02 and ED-10: a Markdown link's URL, as written.
    ///
    /// A `#fragment` or `?query` is dropped. A URL that is only a fragment
    /// points at `from`. A leading `/` means the vault root. The path is
    /// tried relative to the note (exact, then folded), and if nothing is
    /// there it resolves like a wikilink without aliases (vault path, then
    /// name, with the LINK-01 tie-break). Neither step reaches outside the
    /// vault.
    pub fn resolve_markdown(&self, from: &Path, url: &str) -> MdTarget {
        let url = url.trim();
        if has_scheme(url) || url.starts_with("//") {
            return MdTarget::Web(url.to_string());
        }
        let end = url.find(['#', '?']).unwrap_or(url.len());
        let path = percent_decode(&url[..end]);
        if path.is_empty() {
            return MdTarget::Note(from.to_path_buf());
        }
        let base = if path.starts_with('/') {
            Path::new("")
        } else {
            from.parent().unwrap_or(Path::new(""))
        };
        match normalize(base, &path) {
            Some(p) => match self
                .lookup_path(&p)
                .or_else(|| self.resolve_file(from, &path))
            {
                Some(found) if is_note(&found) => MdTarget::Note(found),
                Some(found) => MdTarget::File(found),
                None => MdTarget::Missing(p),
            },
            None => MdTarget::Missing(outside_path(base, &path)),
        }
    }

    /// ED-11: an image source.
    pub fn resolve_image(&self, from: &Path, source: &ImageSource) -> ImageTarget {
        match source {
            ImageSource::Remote(u) => ImageTarget::Remote(u.clone()),
            // Note embeds (`![[Note]]`) aren't rendered in v1, so a note is
            // `Missing`, never a file to decode as an image.
            ImageSource::Embed(name) => match self.resolve_wiki(from, name) {
                Some(r) if !is_note(&r.path) => ImageTarget::File(r.path),
                _ => ImageTarget::Missing(name.clone()),
            },
            ImageSource::Path(p) => {
                let lower = p.trim().to_ascii_lowercase();
                if lower.starts_with("http://") || lower.starts_with("https://") {
                    return ImageTarget::Remote(p.clone());
                }
                if has_scheme(p.trim()) {
                    return ImageTarget::Missing(p.clone());
                }
                let decoded = percent_decode(p.trim());
                let root = Path::new("");
                let note_dir = from.parent().unwrap_or(root);
                let bases: &[&Path] = if decoded.starts_with('/') {
                    &[root]
                } else {
                    &[note_dir, root]
                };
                for base in bases {
                    if let Some(found) = normalize(base, &decoded)
                        .and_then(|rel| self.lookup_path(&rel))
                        .filter(|found| !is_note(found))
                    {
                        return ImageTarget::File(found);
                    }
                }
                ImageTarget::Missing(p.clone())
            }
        }
    }

    /// LINK-06: the target text for a wikilink to `target` from `from`,
    /// without brackets, heading or alias.
    ///
    /// The bare name (no `.md` on a note, except where the stem itself ends
    /// in `.md`) if it resolves to `target`, otherwise the shortest trailing
    /// path that does. The full vault-relative path is the last try and
    /// normally always works; it is never written with a leading `/`.
    ///
    /// Two cases can't be written, and return the full path regardless: files
    /// whose folded paths are equal (the alphabetical one wins), and a
    /// non-note whose name plus `.md` is a note (`Note` beside `Note.md`),
    /// because a name without an extension means the note.
    pub fn wiki_text(&self, from: &Path, target: &Path) -> String {
        let parts: Vec<String> = target
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let note = is_note(target);
        let mut text = String::new();
        for k in 1..=parts.len() {
            let mut tail = parts[parts.len() - k..].to_vec();
            if note && let Some(last) = tail.last_mut() {
                let stem = &last[..last.len() - ".md".len()];
                // `a.md.md` would read as the file `a.md`: keep its extension.
                if !stem.to_lowercase().ends_with(".md") {
                    last.truncate(stem.len());
                }
            }
            text = tail.join("/");
            if self
                .resolve_wiki(from, &text)
                .is_some_and(|r| r.path == target)
            {
                break;
            }
        }
        text
    }

    /// An exact catalog path, else the one with the same folded path.
    fn lookup_path(&self, rel: &Path) -> Option<PathBuf> {
        if self.files.contains(rel) {
            return Some(rel.to_path_buf());
        }
        let want = fold(&rel.to_string_lossy());
        let name = want.rsplit('/').next()?;
        self.by_name
            .get(name)?
            .iter()
            .filter(|p| fold(&p.to_string_lossy()) == want)
            .min_by_key(|p| p.to_string_lossy().into_owned())
            .cloned()
    }
}

/// LINK-06: a relative, URL-encoded Markdown link path from `from` to
/// `target`. Spaces become `%20`; so do the other characters that would end
/// or confuse a Markdown link destination (`%()<>[]#?\"` and controls), and
/// `|`, which would split a table cell.
/// Other non-ASCII text stays readable.
pub fn markdown_url(from: &Path, target: &Path) -> String {
    let from_dir: Vec<_> = from
        .parent()
        .unwrap_or(Path::new(""))
        .components()
        .collect();
    let to: Vec<_> = target.components().collect();
    let common = from_dir
        .iter()
        .zip(&to)
        .take_while(|(a, b)| a == b)
        .count()
        // The file name is never a shared folder.
        .min(to.len().saturating_sub(1));
    let mut segs: Vec<String> = vec!["..".into(); from_dir.len() - common];
    segs.extend(
        to[common..]
            .iter()
            .map(|c| percent_encode(&c.as_os_str().to_string_lossy())),
    );
    segs.join("/")
}

/// LINK-01 headings: the index of the heading `wanted` names, from a note's
/// headings (their text, in document order). Case-insensitive, NFC, with
/// runs of whitespace collapsed; the first match wins.
pub fn find_heading(headings: &[String], wanted: &str) -> Option<usize> {
    let want = fold_heading(wanted);
    headings.iter().position(|h| fold_heading(h) == want)
}

fn fold_heading(s: &str) -> String {
    fold(&s.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn is_note(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

/// Picks LINK-01's winner. Each candidate says whether it matched the whole
/// vault-relative path, which beats everything. Then: the linking note's
/// folder, the shortest path, the alphabetically first.
fn pick<'a>(from: &Path, cands: impl Iterator<Item = (&'a PathBuf, bool)>) -> Option<&'a PathBuf> {
    let from_dir = from.parent();
    cands
        .min_by_key(|(p, exact)| {
            (
                !*exact,
                p.parent() != from_dir,
                p.components().count(),
                p.to_string_lossy().into_owned(),
            )
        })
        .map(|(p, _)| p)
}

/// `./A` or `../x/A`: a path against the linking note's folder.
fn is_relative(t: &str) -> bool {
    t.starts_with("./") || t.starts_with("../")
}

/// `scheme:` with a scheme of two or more characters (so `C:` isn't one).
fn has_scheme(s: &str) -> bool {
    let Some(i) = s.find(':') else { return false };
    let scheme = &s[..i];
    scheme.len() >= 2
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

/// `base` joined with `rel` (a leading `/` is ignored), with `.` and `..`
/// resolved. `None` if it climbs out of the vault.
fn normalize(base: &Path, rel: &str) -> Option<PathBuf> {
    let path = outside_path(base, rel);
    (!path.starts_with("..")).then_some(path)
}

/// `base` joined with `rel` (a leading `/` is ignored), `.` and `..`
/// resolved and any leading `..` kept: the path of a link that climbs out of
/// the vault, for `Missing`.
fn outside_path(base: &Path, rel: &str) -> PathBuf {
    lexical(&base.join(rel.trim_start_matches('/')))
}

/// Decode the valid `%XX` escapes of a link or image path. A path that is
/// not UTF-8 once decoded (`%FF.png`) is returned as written, so a file
/// literally named that still matches.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push(h * 16 + l);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_control()
            || matches!(
                c,
                ' ' | '%' | '(' | ')' | '<' | '>' | '[' | ']' | '#' | '?' | '\\' | '"' | '|'
            )
        {
            let mut buf = [0u8; 4];
            for byte in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod percent_tests {
    use super::percent_decode;

    #[test]
    fn valid_escapes_decode_and_invalid_ones_stay_as_written() {
        assert_eq!(
            percent_decode("Pasted%20image%201.png"),
            "Pasted image 1.png"
        );
        assert_eq!(percent_decode("caf%C3%A9.png"), "café.png");
        assert_eq!(percent_decode("100%.png"), "100%.png");
        assert_eq!(percent_decode("a%zzb"), "a%zzb");
        assert_eq!(percent_decode("%+A"), "%+A");
        assert_eq!(percent_decode("x%+Ay"), "x%+Ay");
        // Not UTF-8 once decoded: the whole input, as written.
        assert_eq!(percent_decode("%FF.png"), "%FF.png");
        assert_eq!(percent_decode("a%20%E9b"), "a%20%E9b");
    }
}

#[cfg(test)]
mod path_tests {
    use super::{normalize, outside_path};
    use std::path::Path;

    fn n(base: &str, rel: &str) -> Option<String> {
        normalize(Path::new(base), rel).map(|p| p.to_string_lossy().into_owned())
    }

    fn out(base: &str, rel: &str) -> String {
        outside_path(Path::new(base), rel)
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn normalize_joins_and_resolves_dots() {
        assert_eq!(n("a/b", "c.md").as_deref(), Some("a/b/c.md"));
        assert_eq!(n("a/b", "./c.md").as_deref(), Some("a/b/c.md"));
        assert_eq!(n("a/b", "../c.md").as_deref(), Some("a/c.md"));
        assert_eq!(n("a/b", "x//y/./z").as_deref(), Some("a/b/x/y/z"));
        assert_eq!(n("a/b", "c/").as_deref(), Some("a/b/c"));
        assert_eq!(n("", "c.md").as_deref(), Some("c.md"));
        assert_eq!(n("a", "").as_deref(), Some("a"));
    }

    #[test]
    fn normalize_ignores_a_leading_slash() {
        assert_eq!(n("a/b", "/c.md").as_deref(), Some("a/b/c.md"));
        assert_eq!(n("", "/c.md").as_deref(), Some("c.md"));
        assert_eq!(n("a", "//c.md").as_deref(), Some("a/c.md"));
        assert_eq!(n("a", "/../c.md").as_deref(), Some("c.md"));
        assert_eq!(n("a", "/../../c.md"), None);
    }

    #[test]
    fn normalize_is_none_exactly_when_the_link_climbs_out_of_the_vault() {
        assert_eq!(n("a", "../b.md").as_deref(), Some("b.md"));
        assert_eq!(n("a", "../../b.md"), None);
        assert_eq!(n("", "../b.md"), None);
        assert_eq!(n("", ".."), None);
        assert_eq!(n("a", ".."), Some(String::new()));
        assert_eq!(n("a/b", "../../.."), None);
        assert_eq!(n("a", "x/../../../b.md"), None);
        assert_eq!(n("a", "x/../../b.md").as_deref(), Some("b.md"));
    }

    #[test]
    fn normalize_keeps_a_base_folder_that_is_not_utf8() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let base = Path::new(OsStr::from_bytes(b"d\xFFir"));
        let kept = normalize(base, "x.md").unwrap();
        assert_eq!(kept.as_os_str().as_bytes(), b"d\xFFir/x.md");
    }

    #[test]
    fn outside_path_keeps_every_leading_parent() {
        assert_eq!(out("a", "../../b.md"), "../b.md");
        assert_eq!(out("", "../b.md"), "../b.md");
        assert_eq!(out("a/b", "../../../c/d.md"), "../c/d.md");
        assert_eq!(out("a", "../../.."), "../..");
        assert_eq!(out("a/b", "../../../x/.."), "..");
        assert_eq!(out("a/b", "../../../x/../.."), "../..");
        assert_eq!(out("a", "x/../../../b.md"), "../b.md");
        assert_eq!(out("a", "/../../b.md"), "../b.md");
        assert_eq!(out("a", "../../b/./c//d.md"), "../b/c/d.md");
    }
}
