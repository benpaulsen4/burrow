//! The vault index as the app holds it (VLT-07, LINK-05, NOTE-03): the pure
//! half. `IndexState` is the index while it is built on a worker thread and
//! once it is ready; `IndexOp` is one change to it. Changes that arrive while
//! it builds are queued and replayed on top of the built index, so none is
//! lost. No GTK in here: the `Vault` service wires it to the main loop.

use burrow_core::index::Index;
use burrow_core::vault::{LARGE_NOTE_BYTES, is_note_path};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Notes an outside batch may re-read on the main thread before the worker
/// does it (one note is a fraction of a millisecond; hundreds are not).
pub const MAIN_THREAD_READS: usize = 16;

/// One change to the index. Every op is safe to apply twice and in a
/// different order from the disk's, because each is judged against the paths
/// it names: a replayed `Rename` whose `from` is gone moves nothing, an
/// `Update` is the text itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IndexOp {
    /// A note's text (Burrow's own save, or a re-read after an outside edit).
    Update(PathBuf, String),
    /// A file that exists (a note's text isn't known yet, or an image).
    AddFile(PathBuf),
    /// A file, or a folder and everything under it.
    Remove(PathBuf),
    Rename(PathBuf, PathBuf),
}

impl IndexOp {
    /// Apply it. True if what links resolve against changed (a file came,
    /// went or moved, or a note's aliases or headings are different), so a
    /// window should restyle its links (LINK-05).
    pub fn apply(&self, ix: &mut Index) -> bool {
        match self {
            IndexOp::Update(path, text) => {
                let shape = |ix: &Index| {
                    ix.note(path).map(|n| {
                        let heads: Vec<&str> = n.headings.iter().map(|h| h.text.as_str()).collect();
                        (n.aliases.clone(), heads.join("\n"))
                    })
                };
                let before = shape(ix);
                ix.update(path, text);
                before.is_none() || before != shape(ix)
            }
            IndexOp::AddFile(path) => {
                let new = !ix.catalog().contains(path);
                ix.add_file(path.clone());
                new
            }
            IndexOp::Remove(path) => {
                let any = ix.catalog().files().any(|f| f.starts_with(path));
                ix.remove(path);
                any
            }
            IndexOp::Rename(from, to) => {
                let any = from != to && ix.catalog().files().any(|f| f.starts_with(from));
                ix.rename(from, to);
                any
            }
        }
    }
}

/// Where the index is. `Failed` is a worker that panicked: the app goes on
/// with nothing in the way of links being flagged (everything resolved).
enum Phase {
    Building(Vec<IndexOp>),
    Ready(Index),
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Tasks 6 and 8 read it through `Vault::index_status`
pub enum Status {
    Building,
    Ready,
    Failed,
}

pub struct IndexState {
    phase: Phase,
    /// The build that counts: a result from an older one (a rescan started
    /// another) is dropped.
    build: u64,
}

impl Default for IndexState {
    fn default() -> Self {
        IndexState {
            phase: Phase::Building(Vec::new()),
            build: 0,
        }
    }
}

impl IndexState {
    #[allow(dead_code)] // as `Status`
    pub fn status(&self) -> Status {
        match self.phase {
            Phase::Building(_) => Status::Building,
            Phase::Ready(_) => Status::Ready,
            Phase::Failed => Status::Failed,
        }
    }

    pub fn index(&self) -> Option<&Index> {
        match &self.phase {
            Phase::Ready(ix) => Some(ix),
            _ => None,
        }
    }

    /// A build begins (the first, or a rescan's): the id its result carries.
    /// A ready index goes back to building, since a rescan means the events
    /// were lost and the index can't be trusted; ops queue until it is done.
    pub fn start(&mut self) -> u64 {
        self.build += 1;
        if !matches!(self.phase, Phase::Building(_)) {
            self.phase = Phase::Building(Vec::new());
        }
        self.build
    }

    /// A change. Applied if ready (true if the catalog changed), queued if
    /// building, dropped if the build failed.
    pub fn push(&mut self, op: IndexOp) -> bool {
        match &mut self.phase {
            Phase::Ready(ix) => op.apply(ix),
            Phase::Building(queue) => {
                queue.push(op);
                false
            }
            Phase::Failed => false,
        }
    }

    /// The worker's result for build `build`. If it is the current build, the
    /// queued ops are replayed on top and returned (for the caller's
    /// NOTE-03 check); `None` if it is stale.
    pub fn finish(&mut self, build: u64, mut built: Index) -> Option<Vec<IndexOp>> {
        if build != self.build {
            return None;
        }
        let Phase::Building(queue) = std::mem::replace(&mut self.phase, Phase::Failed) else {
            return None;
        };
        for op in &queue {
            op.apply(&mut built);
        }
        self.phase = Phase::Ready(built);
        Some(queue)
    }

    /// The worker for build `build` panicked. True if that was the current one.
    pub fn fail(&mut self, build: u64) -> bool {
        if build != self.build {
            return false;
        }
        self.phase = Phase::Failed;
        true
    }

    /// The id of the current build.
    pub fn current(&self) -> u64 {
        self.build
    }
}

/// NOTE-03: which of `auto` (the auto-titled notes) are linked to by another
/// note, among those to fix after `updated` notes were saved or re-read.
/// `updated` empty means every note counts (the index just became ready).
///
/// `linking_notes` is one pass over the links, about 3 ms on the PERF-05
/// vault; the per-note `has_backlinks` that settles self links costs the
/// same each, so it only runs when an updated note links to some auto-titled
/// note at all.
pub fn fixed_by_links(ix: &Index, auto: &BTreeSet<PathBuf>, updated: &[PathBuf]) -> Vec<PathBuf> {
    if auto.is_empty() {
        return Vec::new();
    }
    let cands: Vec<PathBuf> = auto.iter().cloned().collect();
    if !updated.is_empty() {
        let linkers = ix.linking_notes(&cands);
        if !updated.iter().any(|u| linkers.contains(u)) {
            return Vec::new();
        }
    }
    linked_among(ix, &cands)
}

/// The notes of `cands` that another note links to.
pub fn linked_among(ix: &Index, cands: &[PathBuf]) -> Vec<PathBuf> {
    cands
        .iter()
        .filter(|c| ix.has_backlinks(c))
        .cloned()
        .collect()
}

/// What a replayed batch touched: the notes with new text, and the paths
/// that arrived (a new note, a rename's target).
pub fn touched(ops: &[IndexOp]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut updated, mut arrived) = (Vec::new(), Vec::new());
    for op in ops {
        match op {
            IndexOp::Update(p, _) => updated.push(p.clone()),
            IndexOp::AddFile(p) | IndexOp::Rename(_, p) => arrived.push(p.clone()),
            IndexOp::Remove(_) => {}
        }
    }
    (updated, arrived)
}

/// A note's text for the index, or `None` if it can't be read as text (gone,
/// not UTF-8, or too large to index; the index keeps it as a note with no
/// info, like the build does).
pub fn read_text(root: &Path, rel: &Path) -> Option<String> {
    let full = root.join(rel);
    if !is_note_path(rel) || std::fs::metadata(&full).ok()?.len() > LARGE_NOTE_BYTES {
        return None;
    }
    String::from_utf8(std::fs::read(full).ok()?).ok()
}

/// `Update` ops for the notes of `paths` that can be read.
pub fn read_ops(root: &Path, paths: &[PathBuf]) -> Vec<IndexOp> {
    paths
        .iter()
        .filter_map(|p| Some(IndexOp::Update(p.clone(), read_text(root, p)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn built(notes: &[(&str, &str)]) -> Index {
        let mut ix = Index::default();
        for (n, t) in notes {
            ix.update(Path::new(n), t);
        }
        ix
    }

    #[test]
    fn ops_queue_while_building_and_replay_on_the_built_index() {
        let mut s = IndexState::default();
        let build = s.start();
        assert_eq!(s.status(), Status::Building);
        assert!(s.index().is_none());
        // The disk had a.md before the build's scan; these happened during it.
        assert!(!s.push(IndexOp::Update(p("a.md"), "[[B]]".into())));
        assert!(!s.push(IndexOp::AddFile(p("B.md"))));
        assert!(!s.push(IndexOp::Rename(p("old.md"), p("new.md"))));
        let replayed = s.finish(build, built(&[("old.md", "x")])).unwrap();
        assert_eq!(replayed.len(), 3);
        assert_eq!(s.status(), Status::Ready);
        let ix = s.index().unwrap();
        assert!(ix.note(Path::new("a.md")).is_some());
        assert!(ix.catalog().contains(Path::new("B.md")));
        assert!(ix.catalog().contains(Path::new("new.md")));
        assert!(!ix.catalog().contains(Path::new("old.md")));
        assert!(ix.has_backlinks(Path::new("B.md")));
    }

    #[test]
    fn replay_is_harmless_when_the_build_already_saw_the_change() {
        let mut s = IndexState::default();
        let build = s.start();
        s.push(IndexOp::Rename(p("old.md"), p("new.md")));
        s.push(IndexOp::Remove(p("gone.md")));
        s.push(IndexOp::Update(p("new.md"), "text".into()));
        // The scan came after all three.
        s.finish(build, built(&[("new.md", "text")])).unwrap();
        let ix = s.index().unwrap();
        assert!(ix.catalog().contains(Path::new("new.md")));
        assert!(!ix.catalog().contains(Path::new("old.md")));
        assert!(!ix.catalog().contains(Path::new("gone.md")));
    }

    #[test]
    fn ready_applies_at_once_and_reports_catalog_changes() {
        let mut s = IndexState::default();
        let build = s.start();
        s.finish(build, built(&[("a.md", "# A")])).unwrap();
        // A new file: links may resolve differently.
        assert!(s.push(IndexOp::AddFile(p("B.md"))));
        assert!(!s.push(IndexOp::AddFile(p("B.md"))));
        // Text with no new aliases or headings: no.
        assert!(!s.push(IndexOp::Update(p("a.md"), "# A\nmore [[B]]".into())));
        // A new heading or alias: yes.
        assert!(s.push(IndexOp::Update(p("a.md"), "# A\n## Sub".into())));
        assert!(s.push(IndexOp::Update(
            p("a.md"),
            "---\naliases: [Ay]\n---\n# A\n## Sub".into()
        )));
        assert!(s.push(IndexOp::Update(p("c.md"), "new note".into())));
        assert!(s.push(IndexOp::Rename(p("c.md"), p("d.md"))));
        assert!(!s.push(IndexOp::Rename(p("c.md"), p("d.md"))));
        assert!(s.push(IndexOp::Remove(p("d.md"))));
        assert!(!s.push(IndexOp::Remove(p("d.md"))));
    }

    #[test]
    fn a_stale_build_is_dropped_and_a_rescan_goes_back_to_building() {
        let mut s = IndexState::default();
        let first = s.start();
        s.push(IndexOp::AddFile(p("x.md")));
        // A rescan during the first build: the queue is kept, the old result
        // is stale.
        let second = s.start();
        assert!(s.finish(first, Index::default()).is_none());
        assert_eq!(s.status(), Status::Building);
        let replayed = s.finish(second, Index::default()).unwrap();
        assert_eq!(replayed, [IndexOp::AddFile(p("x.md"))]);
        // From ready, a rescan starts over with an empty queue.
        let third = s.start();
        assert_eq!(s.status(), Status::Building);
        assert!(s.finish(second, Index::default()).is_none());
        assert!(s.finish(third, Index::default()).unwrap().is_empty());
    }

    #[test]
    fn a_failed_build_leaves_no_index_and_drops_ops() {
        let mut s = IndexState::default();
        let build = s.start();
        assert!(!s.fail(build + 1));
        assert!(s.fail(build));
        assert_eq!(s.status(), Status::Failed);
        assert!(s.index().is_none());
        assert!(!s.push(IndexOp::AddFile(p("a.md"))));
        // A rescan tries again.
        let again = s.start();
        assert_eq!(s.status(), Status::Building);
        s.finish(again, Index::default()).unwrap();
        assert_eq!(s.status(), Status::Ready);
    }

    fn auto(names: &[&str]) -> BTreeSet<PathBuf> {
        names.iter().map(|n| p(n)).collect()
    }

    #[test]
    fn a_note_is_fixed_by_another_notes_link() {
        let ix = built(&[("Untitled.md", "hello"), ("a.md", "see [[Untitled]]")]);
        let a = auto(&["Untitled.md"]);
        assert_eq!(fixed_by_links(&ix, &a, &[]), [p("Untitled.md")]);
        assert_eq!(fixed_by_links(&ix, &a, &[p("a.md")]), [p("Untitled.md")]);
    }

    #[test]
    fn a_link_to_itself_does_not_fix_a_note() {
        let ix = built(&[("Untitled.md", "me: [[Untitled]]")]);
        let a = auto(&["Untitled.md"]);
        assert!(fixed_by_links(&ix, &a, &[]).is_empty());
        assert!(fixed_by_links(&ix, &a, &[p("Untitled.md")]).is_empty());
    }

    #[test]
    fn only_saved_notes_that_link_to_an_auto_titled_note_start_the_check() {
        let ix = built(&[
            ("Untitled.md", ""),
            ("old.md", "[[Untitled]]"),
            ("b.md", "no links"),
        ]);
        let a = auto(&["Untitled.md"]);
        // b.md was saved and doesn't link to it: nothing to look at (old.md's
        // link was counted when old.md was saved).
        assert!(fixed_by_links(&ix, &a, &[p("b.md")]).is_empty());
        assert!(fixed_by_links(&ix, &BTreeSet::new(), &[]).is_empty());
    }

    #[test]
    fn a_renamed_note_that_a_link_now_resolves_to_is_fixed() {
        let mut ix = built(&[("Untitled.md", "x"), ("a.md", "[[Idea]]")]);
        assert!(linked_among(&ix, &[p("Untitled.md")]).is_empty());
        IndexOp::Rename(p("Untitled.md"), p("Idea.md")).apply(&mut ix);
        assert_eq!(linked_among(&ix, &[p("Idea.md")]), [p("Idea.md")]);
    }

    #[test]
    fn touched_splits_updates_from_arrivals() {
        let ops = [
            IndexOp::Update(p("a.md"), String::new()),
            IndexOp::AddFile(p("b.md")),
            IndexOp::Rename(p("c.md"), p("d.md")),
            IndexOp::Remove(p("e.md")),
        ];
        let (updated, arrived) = touched(&ops);
        assert_eq!(updated, [p("a.md")]);
        assert_eq!(arrived, [p("b.md"), p("d.md")]);
    }

    #[test]
    fn read_ops_skip_what_isnt_readable_text() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "text").unwrap();
        std::fs::write(dir.path().join("bin.md"), [0xff, 0xfe]).unwrap();
        std::fs::write(dir.path().join("pic.png"), "x").unwrap();
        let ops = read_ops(
            dir.path(),
            &[p("a.md"), p("bin.md"), p("pic.png"), p("missing.md")],
        );
        assert_eq!(ops, [IndexOp::Update(p("a.md"), "text".into())]);
    }
}
