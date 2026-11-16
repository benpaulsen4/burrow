//! Rewriting links when notes, images or folders move (NOTE-05, NOTE-06).
//!
//! Pure text work: [`rewrite`] reads one note and returns the [`Edit`]s that
//! keep its links pointing at what they pointed at. Nothing here touches the
//! disk; the caller applies the edits and writes the files. What counts as a
//! link is [`scan`](super::scan)'s answer.
//!
//! Choices the spec leaves open:
//! - **One rule.** For every link: `old` is what it resolves to in the old
//!   catalog from the note's old path; `want` is `old` after the moves. If
//!   the same text, read from the note's new path in the new catalog, doesn't
//!   reach `want`, the link is rewritten. That covers links to moved items,
//!   links inside moved notes (NOTE-06) and links a move would capture, such
//!   as `[[Other]]` when another `Other` lands in a better place (Ben,
//!   2026-11-15). A link that is still right is never touched, so relative
//!   (`./`, `../`), anchored (`/`), `.md`-suffixed and alias links keep their
//!   form, and a folder renamed together with its notes changes nothing.
//! - **Edit spans.** A wikilink edit covers the whole `[[…]]` (with its `!`);
//!   a Markdown link or definition edit covers `](destination "title")` or
//!   `]: destination`, so a link inside another link's text never overlaps
//!   it. Both are long enough for [`revert`] to find again.
//! - **What is written.** Wikilinks: [`Catalog::wiki_text`] (never `./`,
//!   `../` or a leading `/`, and no `.md`). Markdown links: [`markdown_url`],
//!   with the `.md` dropped if the link had none and it still resolves, `<…>`
//!   kept, spaces raw inside `<…>` unless the link used `%XX` escapes. The
//!   `#fragment` or `?query` stays.
//! - **Front matter.** A link in a quoted YAML string is rewritten, but never
//!   to text containing `"`, `'` or `\`, which could break the string.
//! - **Left alone:** links that don't resolve (before), URLs with a scheme,
//!   self links (`[[#H]]`, `(#h)`), Markdown destinations with backslash
//!   escapes, and a new wikilink target that would contain `#`, `|` or
//!   brackets (it can't be written). Edits that change nothing are dropped
//!   (FILE-03).

use super::scan::{LinkSpan, SpanKind, excluded, front_matter_range, scan};
use super::{Catalog, ImageTarget, MdTarget, markdown_url};
use crate::markdown::{self, ImageSource};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// What moved: files (notes, images, other) and/or folders, vault-relative,
/// from to to. A folder entry covers everything beneath it.
#[derive(Clone, Debug, Default)]
pub struct Moves {
    pairs: Vec<(PathBuf, PathBuf)>,
}

impl Moves {
    pub fn new(pairs: Vec<(PathBuf, PathBuf)>) -> Self {
        Self { pairs }
    }

    /// Where `path` (a file) ends up, if it moves. The most specific entry
    /// wins, so a file listed on its own beats its folder's move.
    pub fn map(&self, path: &Path) -> Option<PathBuf> {
        self.pairs
            .iter()
            .filter(|(from, _)| path.starts_with(from))
            .max_by_key(|(from, _)| from.components().count())
            .map(|(from, to)| match path.strip_prefix(from) {
                Ok(rest) if !rest.as_os_str().is_empty() => to.join(rest),
                _ => to.clone(),
            })
    }

    /// The (from, to) pairs, as given.
    pub fn pairs(&self) -> &[(PathBuf, PathBuf)] {
        &self.pairs
    }

    pub fn inverse(&self) -> Moves {
        Moves::new(
            self.pairs
                .iter()
                .map(|(a, b)| (b.clone(), a.clone()))
                .collect(),
        )
    }

    /// The names the moves make newly reachable: the folded name of every
    /// moved file in `after` (its stem for a note, the whole file name for
    /// anything else). A move can capture a link written with one of these
    /// names, so the caller also visits the notes that link by them
    /// (Ben, 2026-11-15).
    pub fn new_names(&self, after: &Catalog) -> Vec<String> {
        let inverse = self.inverse();
        let mut names: Vec<String> = after
            .files()
            .filter(|f| inverse.map(f).is_some())
            .filter_map(|f| {
                let name = f.file_name()?.to_string_lossy();
                let is_note = f.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"));
                let name = if is_note {
                    &name[..name.len() - 3]
                } else {
                    &name
                };
                Some(super::fold(name))
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

/// One replaced span in a note's text, as byte offsets into the text it was
/// computed from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub old: String,
    pub new: String,
}

/// NOTE-05 and NOTE-06 for one note. `path` is the note's location *before*
/// the moves, `text` its current contents. `before` is the catalog before
/// the moves, and `after` the catalog after. Returns the edits, in order and
/// non-overlapping, or none.
pub fn rewrite(
    text: &str,
    path: &Path,
    moves: &Moves,
    before: &Catalog,
    after: &Catalog,
) -> Vec<Edit> {
    if !(text.contains("[[") || text.contains("](") || text.contains("]:")) {
        return Vec::new();
    }
    let model = markdown::parse(text);
    let spans = scan(text, &excluded(text, &model));
    if spans.is_empty() {
        return Vec::new();
    }
    let new_from = moves.map(path).unwrap_or_else(|| path.to_path_buf());
    let cx = Cx {
        path,
        new_from: &new_from,
        moves,
        before,
        after,
    };
    let front_matter = front_matter_range(text, &model);
    let mut edits: Vec<Edit> = spans
        .iter()
        .filter_map(|s| {
            let e = edit_for(text, s, &cx)?;
            // A YAML string must stay one.
            let in_yaml = front_matter
                .as_ref()
                .is_some_and(|f| f.contains(&s.range.start));
            (!in_yaml || !e.new.contains(['"', '\'', '\\'])).then_some(e)
        })
        .collect();
    edits.retain(|e| e.old != e.new);
    edits.sort_by_key(|e| e.range.start);
    edits
}

/// The text with `edits` (from [`rewrite`], or [`revert`]) applied.
pub fn apply(text: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for e in edits {
        out.push_str(&text[at..e.range.start]);
        out.push_str(&e.new);
        at = e.range.end;
    }
    out.push_str(&text[at..]);
    out
}

/// For Undo: re-locate each edit's `new` text in `current` (the file as it is
/// now; earlier edits may have shifted it) and put `old` back. `None` when
/// any rewritten link no longer matches. The caller skips that file and
/// says so.
///
/// Only a *link* counts as a match: the text must be the tail of a link
/// `scan` finds in `current`, never the same characters in a code span, a
/// code block, a comment or plain text. Each edit is looked for nearest to
/// where the shift so far predicts it, and never before the previous one, so
/// repeated identical links pair up in order.
pub fn revert(current: &str, edits: &[Edit]) -> Option<Vec<Edit>> {
    if edits.is_empty() {
        return Some(Vec::new());
    }
    let model = markdown::parse(current);
    let tails: Vec<Range<usize>> = scan(current, &excluded(current, &model))
        .into_iter()
        .map(|s| s.tail)
        .collect();
    let mut out = Vec::with_capacity(edits.len());
    let mut floor = 0;
    // Where the previous edit's end is now, minus where it was.
    let mut shift: isize = 0;
    for e in edits {
        let expected = (e.range.start as isize + shift).max(0) as usize;
        let at = locate(current, &tails, &e.new, expected, floor)?;
        out.push(Edit {
            range: at..at + e.new.len(),
            old: e.new.clone(),
            new: e.old.clone(),
        });
        floor = at + e.new.len();
        shift = floor as isize - e.range.end as isize;
    }
    Some(out)
}

/// The link tail equal to `needle`, at or after `floor`, nearest `expected`.
fn locate(
    hay: &str,
    tails: &[Range<usize>],
    needle: &str,
    expected: usize,
    floor: usize,
) -> Option<usize> {
    tails
        .iter()
        .filter(|t| t.start >= floor && hay.get(t.start..t.end) == Some(needle))
        .map(|t| t.start)
        .min_by_key(|at| at.abs_diff(expected))
}

struct Cx<'a> {
    path: &'a Path,
    new_from: &'a Path,
    moves: &'a Moves,
    before: &'a Catalog,
    after: &'a Catalog,
}

/// The edit that keeps one link pointing at what it did, if it needs one.
fn edit_for(text: &str, s: &LinkSpan, cx: &Cx) -> Option<Edit> {
    let target = &text[s.target.clone()];
    if target.trim().is_empty() {
        return None;
    }
    let new_text = match s.kind {
        SpanKind::Wiki { .. } => {
            let old = cx.before.resolve_wiki(cx.path, target)?.path;
            let want = cx.moves.map(&old).unwrap_or_else(|| old.clone());
            if cx
                .after
                .resolve_wiki(cx.new_from, target)
                .is_some_and(|r| r.path == want)
            {
                return None;
            }
            let new = cx.after.wiki_text(cx.new_from, &want);
            if new.contains(['#', '|', '[', ']']) {
                return None;
            }
            new
        }
        SpanKind::Markdown { image, angle } => markdown_text(text, s, cx, image, angle)?,
        SpanKind::RefDef { angle } => markdown_text(text, s, cx, false, angle)?,
    };
    let edit = s.tail.clone();
    Some(Edit {
        old: text[edit.clone()].to_string(),
        new: format!(
            "{}{new_text}{}",
            &text[edit.start..s.target.start],
            &text[s.target.end..edit.end]
        ),
        range: edit,
    })
}

/// A Markdown link's new path text (target part only).
fn markdown_text(text: &str, s: &LinkSpan, cx: &Cx, image: bool, angle: bool) -> Option<String> {
    let end = s.suffix.as_ref().map_or(s.target.end, |r| r.end);
    let url = &text[s.target.start..end];
    if url.contains('\\') {
        return None;
    }
    let path_raw = &text[s.target.clone()];
    let suffix = s.suffix.as_ref().map_or("", |r| &text[r.clone()]);
    let old = if image {
        match cx
            .before
            .resolve_image(cx.path, &ImageSource::Path(url.to_string()))
        {
            ImageTarget::File(p) => p,
            _ => return None,
        }
    } else {
        match cx.before.resolve_markdown(cx.path, url) {
            MdTarget::Note(p) | MdTarget::File(p) => p,
            _ => return None,
        }
    };
    let want = cx.moves.map(&old).unwrap_or_else(|| old.clone());
    let resolves = |u: &str| {
        if image {
            cx.after
                .resolve_image(cx.new_from, &ImageSource::Path(u.to_string()))
                == ImageTarget::File(want.clone())
        } else {
            matches!(cx.after.resolve_markdown(cx.new_from, u),
                MdTarget::Note(p) | MdTarget::File(p) if p == want)
        }
    };
    if resolves(url) {
        return None;
    }
    let mut new_path = markdown_url(cx.new_from, &want);
    // Keep a link that was written without `.md` without it, if that works.
    let had_md = path_raw.to_lowercase().ends_with(".md");
    if !had_md
        && new_path.to_lowercase().ends_with(".md")
        && let stripped = &new_path[..new_path.len() - 3]
        && resolves(&format!("{stripped}{suffix}"))
    {
        new_path.truncate(stripped.len());
    }
    // `<…>` links that weren't escaped keep their spaces as written.
    if angle && !has_escape(path_raw) {
        new_path = new_path.replace("%20", " ");
    }
    Some(new_path)
}

/// `%XX` in a URL.
fn has_escape(s: &str) -> bool {
    s.as_bytes()
        .windows(3)
        .any(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit())
}
