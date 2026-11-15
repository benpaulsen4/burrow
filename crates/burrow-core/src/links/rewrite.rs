//! Rewriting links when notes, images or folders move (NOTE-05, NOTE-06).
//!
//! Pure text work: [`rewrite`] reads one note and returns the [`Edit`]s that
//! keep its links pointing at what they pointed at. Nothing here touches the
//! disk; the caller applies the edits and writes the files.
//!
//! Choices the spec leaves open:
//! - **Own scan, parser for code only.** `Model::links` omits block
//!   references, embeds and Markdown images, so the links are found by a
//!   small scan of the text (`[[…]]`, `![[…]]`, `[…](…)`, `![…](…)`). The
//!   parsed [`Model`] only says where code is: inline code, fenced and
//!   indented blocks, front matter. Table cells get no inline code spans from
//!   the parser, so those lines are checked by pairing backtick runs. The
//!   parse runs only when the scan found something to change.
//! - **Edit spans.** A wikilink edit covers the whole `[[…]]` (with its `!`);
//!   a Markdown link edit covers `](destination "title")`, so a link inside
//!   another link's text (`[![alt](a.png)](b.md)`) never overlaps it. Both
//!   are long enough for [`revert`] to find again.
//! - **Leave it if it still resolves.** A link is only rewritten when the
//!   text, read from the note's new place against the new catalog, no longer
//!   reaches the moved target. Relative (`./`, `../`) and anchored (`/`)
//!   wikilinks, `.md` suffixes and alias links all follow that rule, so a
//!   folder renamed together with its notes changes nothing.
//! - **What is written.** Wikilinks: [`Catalog::wiki_text`] (never `./`, `../`
//!   or a leading `/`, and no `.md`). Markdown links: [`markdown_url`], with
//!   the `.md` dropped if the link had none and it still resolves, `<…>`
//!   kept, spaces raw inside `<…>` unless the link used `%XX` escapes. The
//!   `#fragment` or `?query` stays.
//! - **Left alone:** links that don't resolve (before), URLs with a scheme,
//!   self links (`[[#H]]`, `(#h)`), Markdown destinations with backslash
//!   escapes, Markdown links whose text spans lines, and a new wikilink
//!   target that would contain `#`, `|` or brackets (it can't be written).

use super::{Catalog, ImageTarget, MdTarget, markdown_url};
use crate::markdown::{self, ElementKind, ImageSource, Style};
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

    pub fn inverse(&self) -> Moves {
        Moves::new(
            self.pairs
                .iter()
                .map(|(a, b)| (b.clone(), a.clone()))
                .collect(),
        )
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
    let new_from = moves.map(path).unwrap_or_else(|| path.to_path_buf());
    let cx = Cx {
        path,
        new_from: &new_from,
        moves,
        before,
        after,
    };
    let mut edits = Vec::new();
    scan(text, &cx, &mut edits);
    if edits.is_empty() {
        return edits;
    }
    let code = code_spans(text);
    edits.retain(|e| {
        !code
            .iter()
            .any(|c| e.range.start < c.end && c.start < e.range.end)
    });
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
/// Each edit is looked for nearest to where the shift so far predicts it,
/// and never before the previous one, so repeated identical links pair up in
/// order.
pub fn revert(current: &str, edits: &[Edit]) -> Option<Vec<Edit>> {
    let mut out = Vec::with_capacity(edits.len());
    let mut floor = 0;
    // Where the previous edit's end is now, minus where it was.
    let mut shift: isize = 0;
    for e in edits {
        let expected = (e.range.start as isize + shift).max(0) as usize;
        let at = locate(current, &e.new, expected, floor)?;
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

/// The occurrence of `needle` at or after `floor` nearest to `expected`.
fn locate(hay: &str, needle: &str, expected: usize, floor: usize) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut from = floor;
    while let Some(i) = hay.get(from..)?.find(needle) {
        let at = from + i;
        if best.is_none_or(|b| at.abs_diff(expected) < b.abs_diff(expected)) {
            best = Some(at);
        }
        if at >= expected {
            break;
        }
        from = at + hay[at..].chars().next().map_or(1, char::len_utf8);
    }
    best
}

struct Cx<'a> {
    path: &'a Path,
    new_from: &'a Path,
    moves: &'a Moves,
    before: &'a Catalog,
    after: &'a Catalog,
}

impl Cx<'_> {
    fn moved(&self, target: &Path) -> PathBuf {
        self.moves
            .map(target)
            .unwrap_or_else(|| target.to_path_buf())
    }

    /// True when a link to `target` can be left as written: neither it nor
    /// the note moved.
    fn untouched(&self, target: &Path) -> bool {
        self.new_from == self.path && self.moves.map(target).is_none()
    }
}

/// Finds every link in `text` and pushes an edit for those that need one.
fn scan(text: &str, cx: &Cx, edits: &mut Vec<Edit>) {
    let b = text.as_bytes();
    let mut i = 0;
    while let Some(off) = text[i..].find('[') {
        i += off;
        if escaped(b, i) {
            i += 1;
            continue;
        }
        if b.get(i + 1) == Some(&b'[') {
            if let Some(close) = wiki_end(b, i + 2) {
                let embed = i > 0 && b[i - 1] == b'!' && !escaped(b, i - 1);
                let start = if embed { i - 1 } else { i };
                wikilink(text, start, i + 2, close, cx, edits);
                i = close + 2;
                continue;
            }
        } else if let Some(link) = md_link(text, i) {
            markdown_link(text, &link, cx, edits);
        }
        i += 1;
    }
}

/// An odd run of backslashes before `at`.
fn escaped(b: &[u8], at: usize) -> bool {
    b[..at].iter().rev().take_while(|&&c| c == b'\\').count() % 2 == 1
}

/// The index of the `]]` closing a wikilink whose inside starts at `from`:
/// on the same line, with no bracket inside.
fn wiki_end(b: &[u8], from: usize) -> Option<usize> {
    let rest = &b[from..];
    let end = rest
        .iter()
        .position(|&c| matches!(c, b']' | b'[' | b'\n' | b'\r'))?;
    (rest[end] == b']' && rest.get(end + 1) == Some(&b']')).then_some(from + end)
}

fn wikilink(text: &str, start: usize, inner: usize, close: usize, cx: &Cx, edits: &mut Vec<Edit>) {
    let body = &text[inner..close];
    let mut t_end = body.find(['#', '|']).unwrap_or(body.len());
    // A table cell's escaped pipe, `[[A\|alias]]`, isn't part of the target.
    if body[..t_end].ends_with('\\') {
        t_end -= 1;
    }
    let raw = &body[..t_end];
    let target = raw.trim();
    if target.is_empty() {
        return;
    }
    let Some(old) = cx.before.resolve_wiki(cx.path, target) else {
        return;
    };
    if cx.untouched(&old.path) {
        return;
    }
    let new_target = cx.moved(&old.path);
    if cx
        .after
        .resolve_wiki(cx.new_from, target)
        .is_some_and(|r| r.path == new_target)
    {
        return;
    }
    let new = cx.after.wiki_text(cx.new_from, &new_target);
    if new.contains(['#', '|', '[', ']']) {
        return;
    }
    let lead = raw.len() - raw.trim_start().len();
    let a = inner + lead;
    let b = a + target.len();
    edits.push(Edit {
        range: start..close + 2,
        old: text[start..close + 2].to_string(),
        new: format!("{}{new}{}", &text[start..a], &text[b..close + 2]),
    });
}

/// A Markdown link's tail: `](` through `)`.
struct MdLink {
    /// Index of the `]`.
    tail_start: usize,
    /// Index just past the `)`.
    tail_end: usize,
    /// The destination, inside any `<…>`.
    dest: Range<usize>,
    angle: bool,
    image: bool,
}

/// Parses the link whose `[` is at `open`: the text up to its matching `]`
/// (same line), then `(destination "title")`.
fn md_link(text: &str, open: usize) -> Option<MdLink> {
    let b = text.as_bytes();
    let image = open > 0 && b[open - 1] == b'!';
    let mut depth = 0usize;
    let mut i = open;
    let close = loop {
        match *b.get(i)? {
            b'\\' => i += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    break i;
                }
            }
            b'\n' | b'\r' => return None,
            _ => {}
        }
        i += 1;
    };
    if b.get(close + 1) != Some(&b'(') {
        return None;
    }
    let mut j = close + 2;
    while matches!(b.get(j), Some(b' ' | b'\t')) {
        j += 1;
    }
    let (dest, angle) = if b.get(j) == Some(&b'<') {
        let s = j + 1;
        let mut k = s;
        loop {
            match *b.get(k)? {
                b'>' => break,
                b'\\' => k += 1,
                b'<' | b'\n' | b'\r' => return None,
                _ => {}
            }
            k += 1;
        }
        j = k + 1;
        (s..k, true)
    } else {
        let s = j;
        let mut parens = 0usize;
        loop {
            match b.get(j) {
                Some(b'\\') => j += 1,
                Some(b'(') => parens += 1,
                Some(b')') if parens == 0 => break,
                Some(b')') => parens -= 1,
                Some(b' ' | b'\t' | b'\n' | b'\r') | None => break,
                _ => {}
            }
            j += 1;
        }
        (s..j, false)
    };
    while matches!(b.get(j), Some(b' ' | b'\t')) {
        j += 1;
    }
    if let Some(&q @ (b'"' | b'\'' | b'(')) = b.get(j) {
        let end_q = if q == b'(' { b')' } else { q };
        j += 1;
        loop {
            match *b.get(j)? {
                c if c == end_q => break,
                b'\\' => j += 1,
                b'\n' | b'\r' => return None,
                _ => {}
            }
            j += 1;
        }
        j += 1;
        while matches!(b.get(j), Some(b' ' | b'\t')) {
            j += 1;
        }
    }
    (b.get(j) == Some(&b')')).then_some(MdLink {
        tail_start: close,
        tail_end: j + 1,
        dest,
        angle,
        image,
    })
}

fn markdown_link(text: &str, l: &MdLink, cx: &Cx, edits: &mut Vec<Edit>) {
    let url = &text[l.dest.clone()];
    if url.contains('\\') {
        return;
    }
    let cut = url.find(['#', '?']).unwrap_or(url.len());
    let (path_raw, suffix) = url.split_at(cut);
    if path_raw.trim().is_empty() {
        return;
    }
    let old = if l.image {
        match cx
            .before
            .resolve_image(cx.path, &ImageSource::Path(url.to_string()))
        {
            ImageTarget::File(p) => p,
            _ => return,
        }
    } else {
        match cx.before.resolve_markdown(cx.path, url) {
            MdTarget::Note(p) | MdTarget::File(p) => p,
            _ => return,
        }
    };
    if cx.untouched(&old) {
        return;
    }
    let new_target = cx.moved(&old);
    let resolves = |u: &str| {
        if l.image {
            cx.after
                .resolve_image(cx.new_from, &ImageSource::Path(u.to_string()))
                == ImageTarget::File(new_target.clone())
        } else {
            matches!(cx.after.resolve_markdown(cx.new_from, u),
                MdTarget::Note(p) | MdTarget::File(p) if p == new_target)
        }
    };
    if resolves(url) {
        return;
    }
    let mut new_path = markdown_url(cx.new_from, &new_target);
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
    if l.angle && !has_escape(path_raw) {
        new_path = new_path.replace("%20", " ");
    }
    let a = l.dest.start;
    let tail = l.tail_start..l.tail_end;
    edits.push(Edit {
        old: text[tail.clone()].to_string(),
        new: format!(
            "{}{new_path}{}",
            &text[tail.start..a],
            &text[a + path_raw.len()..tail.end]
        ),
        range: tail,
    });
}

/// `%XX` in a URL.
fn has_escape(s: &str) -> bool {
    s.as_bytes()
        .windows(3)
        .any(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit())
}

/// Byte ranges that are code or front matter, where links stay as written.
fn code_spans(text: &str) -> Vec<Range<usize>> {
    let m = markdown::parse(text);
    let src = markdown::Src::new(text);
    let abs = |r: markdown::Range| src.offset(r.start)..src.offset(r.end);
    let mut out: Vec<Range<usize>> = Vec::new();
    out.extend(m.front_matter.map(abs));
    out.extend(
        m.styles
            .iter()
            .filter(|(s, _)| matches!(s, Style::InlineCode | Style::CodeBlock))
            .map(|(_, r)| abs(*r)),
    );
    out.extend(
        m.elements
            .iter()
            .filter(|e| e.kind.is_code_block())
            .map(|e| abs(e.range)),
    );
    // The parser gives table cells no inline code spans.
    for e in m.elements.iter().filter(|e| e.kind == ElementKind::Table) {
        let r = abs(e.range);
        let mut at = r.start;
        for line in text[r.clone()].split_inclusive(['\n', '\r']) {
            backtick_spans(line, at, &mut out);
            at += line.len();
        }
    }
    out
}

/// Pairs up backtick runs of equal length on one line, as inline code does.
fn backtick_spans(line: &str, base: usize, out: &mut Vec<Range<usize>>) {
    let b = line.as_bytes();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'`' {
            let s = i;
            while i < b.len() && b[i] == b'`' {
                i += 1;
            }
            runs.push((s, i - s));
        } else {
            i += 1;
        }
    }
    let mut k = 0;
    while k < runs.len() {
        match runs[k + 1..].iter().position(|r| r.1 == runs[k].1) {
            Some(d) => {
                let (s, _) = runs[k];
                let (e, n) = runs[k + 1 + d];
                out.push(base + s..base + e + n);
                k += d + 2;
            }
            None => k += 1,
        }
    }
}
