//! The vault index as the app holds it (VLT-07, LINK-05, NOTE-03): the pure
//! half. `IndexState` is the index while it is built on a worker thread and
//! once it is ready; `IndexOp` is one change to it. Changes that arrive while
//! it builds are queued and replayed on top of the built index, so none is
//! lost. No GTK in here: the `Vault` service wires it to the main loop.

use burrow_core::index::Index;
use burrow_core::vault::{is_note_path, reprefix};
use std::collections::{BTreeSet, HashMap};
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
    /// The index goes back to building with an empty queue: a rescan means
    /// events were lost, and the new build reads everything fresh, so ops
    /// queued for an older snapshot would replay onto a newer one. Ops queue
    /// from here until it is done.
    pub fn start(&mut self) -> u64 {
        self.build += 1;
        self.phase = Phase::Building(Vec::new());
        self.build
    }

    /// The vault is retired (switched away from): no more building, no more
    /// results; changes are dropped.
    pub fn retire(&mut self) {
        self.build += 1;
        self.phase = Phase::Failed;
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

/// NOTE-03, the build's pass (on the worker): which of `auto` (the
/// auto-titled notes) another note links to. One `has_backlinks` per
/// auto-titled note, about 3 ms each on the PERF-05 vault: never on the
/// main thread.
pub fn fixed_by_links(ix: &Index, auto: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
    let cands: Vec<PathBuf> = auto.iter().cloned().collect();
    linked_among(ix, &cands)
}

/// NOTE-03 after `updated` notes were saved or re-read: the auto-titled
/// notes they link to, other than themselves. Resolves only those notes'
/// links (`Index::link_targets`), so the cost is what they contain.
pub fn fixed_by_saved(ix: &Index, auto: &BTreeSet<PathBuf>, updated: &[PathBuf]) -> Vec<PathBuf> {
    if auto.is_empty() {
        return Vec::new();
    }
    let mut out = BTreeSet::new();
    for u in updated {
        out.extend(
            ix.link_targets(u)
                .into_iter()
                .filter(|t| t != u && auto.contains(t)),
        );
    }
    out.into_iter().collect()
}

/// The notes of `cands` that another note links to (`has_backlinks` each:
/// keep `cands` few on the main thread).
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

/// Orders changes against work in flight on a worker. Every `Update` and
/// `Rename` the vault applies or queues ticks it; a batch of re-read texts
/// carries the tick it was sent at, and anything changed since is newer than
/// what the worker read.
#[derive(Default)]
pub struct Clock {
    now: u64,
    updated: HashMap<PathBuf, u64>,
    renames: Vec<(u64, PathBuf, PathBuf)>,
}

impl Clock {
    /// What a batch sent now carries.
    pub fn stamp(&self) -> u64 {
        self.now
    }

    pub fn updated(&mut self, path: &Path) {
        self.now += 1;
        self.updated.insert(path.to_path_buf(), self.now);
    }

    pub fn renamed(&mut self, from: &Path, to: &Path) {
        self.now += 1;
        self.renames
            .push((self.now, from.to_path_buf(), to.to_path_buf()));
        self.updated = std::mem::take(&mut self.updated)
            .into_iter()
            .map(|(p, t)| (reprefix(&p, from, to).unwrap_or(p), t))
            .collect();
    }

    /// Text read at `stamp` for `path` is no older than the latest change.
    pub fn is_fresh(&self, path: &Path, stamp: u64) -> bool {
        self.updated.get(path).is_none_or(|t| *t <= stamp)
    }

    /// Where `path` is now, if it moved after `stamp`.
    pub fn current_path(&self, path: &Path, stamp: u64) -> PathBuf {
        self.renames
            .iter()
            .filter(|(t, _, _)| *t > stamp)
            .fold(path.to_path_buf(), |p, (_, from, to)| {
                reprefix(&p, from, to).unwrap_or(p)
            })
    }

    /// Nothing is in flight: the history isn't needed.
    pub fn settle(&mut self) {
        self.updated.clear();
        self.renames.clear();
    }
}

/// Where the replayed renames put things: notes there were read under their
/// old names, possibly after the move, and need reading again.
pub fn renamed_to(ops: &[IndexOp]) -> Vec<PathBuf> {
    ops.iter()
        .filter_map(|op| match op {
            IndexOp::Rename(_, to) => Some(to.clone()),
            _ => None,
        })
        .collect()
}

/// A note's text for the index, or `None` if it can't be read as text (gone,
/// or refused by FILE-01's rule: not UTF-8, a NUL byte, or too large; the
/// index keeps it as a note with no info, like the build does).
pub fn read_text(root: &Path, rel: &Path) -> Option<String> {
    if !is_note_path(rel) {
        return None;
    }
    burrow_core::fs::read_note(&root.join(rel)).ok().flatten()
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
    fn read_text_is_the_text_burrow_edits() {
        let dir = tempfile::tempdir().unwrap();
        let write =
            |name: &str, bytes: &[u8]| std::fs::write(dir.path().join(name), bytes).unwrap();
        write("ok.md", b"# ok");
        write("bad.md", &[0xff, 0xfe]);
        // FILE-01: a NUL byte is refused like invalid UTF-8.
        write("nul.md", b"a\0b");
        write("pic.png", b"# not a note");
        let text = |name: &str| read_text(dir.path(), Path::new(name));
        assert_eq!(text("ok.md").as_deref(), Some("# ok"));
        assert_eq!(text("bad.md"), None);
        assert_eq!(text("nul.md"), None);
        assert_eq!(text("pic.png"), None);
        assert_eq!(text("gone.md"), None);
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
        // A rescan during the first build: the old result is stale, and the
        // old queue isn't replayed onto the newer snapshot.
        let second = s.start();
        assert!(s.finish(first, Index::default()).is_none());
        assert_eq!(s.status(), Status::Building);
        s.push(IndexOp::AddFile(p("y.md")));
        let replayed = s.finish(second, Index::default()).unwrap();
        assert_eq!(replayed, [IndexOp::AddFile(p("y.md"))]);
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
    fn the_build_pass_finds_every_linked_auto_titled_note() {
        let ix = built(&[("Untitled.md", "hello"), ("a.md", "see [[Untitled]]")]);
        assert_eq!(
            fixed_by_links(&ix, &auto(&["Untitled.md"])),
            [p("Untitled.md")]
        );
        let alone = built(&[("Untitled.md", "me: [[Untitled]]")]);
        assert!(fixed_by_links(&alone, &auto(&["Untitled.md"])).is_empty());
    }

    #[test]
    fn a_saved_note_fixes_the_auto_titled_notes_it_links_to() {
        let ix = built(&[
            ("Untitled.md", ""),
            ("Untitled 2.md", ""),
            ("a.md", "see [[Untitled]] and [[Untitled 2]] and [[b]]"),
            ("b.md", ""),
        ]);
        let a = auto(&["Untitled.md", "Untitled 2.md"]);
        assert_eq!(
            fixed_by_saved(&ix, &a, &[p("a.md")]),
            [p("Untitled 2.md"), p("Untitled.md")]
        );
        assert!(fixed_by_saved(&ix, &a, &[p("b.md")]).is_empty());
        assert!(fixed_by_saved(&ix, &BTreeSet::new(), &[p("a.md")]).is_empty());
    }

    #[test]
    fn a_link_to_itself_does_not_fix_a_note() {
        let ix = built(&[("Untitled.md", "me: [[Untitled]]")]);
        let a = auto(&["Untitled.md"]);
        assert!(fixed_by_saved(&ix, &a, &[p("Untitled.md")]).is_empty());
    }

    #[test]
    fn a_renamed_note_that_a_link_now_resolves_to_is_fixed() {
        let mut ix = built(&[("Untitled.md", "x"), ("a.md", "[[Idea]]")]);
        assert!(linked_among(&ix, &[p("Untitled.md")]).is_empty());
        IndexOp::Rename(p("Untitled.md"), p("Idea.md")).apply(&mut ix);
        assert_eq!(linked_among(&ix, &[p("Idea.md")]), [p("Idea.md")]);
    }

    #[test]
    fn the_clock_drops_what_changed_after_a_batch_was_sent() {
        let mut c = Clock::default();
        c.updated(p("old.md").as_path());
        let stamp = c.stamp();
        assert!(c.is_fresh(Path::new("old.md"), stamp));
        assert!(c.is_fresh(Path::new("never.md"), stamp));
        c.updated(Path::new("a.md"));
        assert!(!c.is_fresh(Path::new("a.md"), stamp));
        assert!(c.is_fresh(Path::new("a.md"), c.stamp()));
        c.settle();
        assert!(c.is_fresh(Path::new("a.md"), stamp));
    }

    #[test]
    fn the_clock_follows_renames_after_the_stamp() {
        let mut c = Clock::default();
        c.renamed(Path::new("x"), Path::new("early"));
        let stamp = c.stamp();
        c.renamed(Path::new("a.md"), Path::new("b.md"));
        c.renamed(Path::new("dir"), Path::new("moved"));
        assert_eq!(c.current_path(Path::new("a.md"), stamp), p("b.md"));
        assert_eq!(
            c.current_path(Path::new("dir/n.md"), stamp),
            p("moved/n.md")
        );
        assert_eq!(c.current_path(Path::new("x/n.md"), stamp), p("x/n.md"));
        // An update's tick follows the note to its new name.
        c.updated(Path::new("b.md"));
        c.renamed(Path::new("b.md"), Path::new("c.md"));
        assert!(!c.is_fresh(Path::new("c.md"), stamp));
    }

    #[test]
    fn a_retired_index_takes_nothing() {
        let mut s = IndexState::default();
        let build = s.start();
        s.retire();
        assert_eq!(s.status(), Status::Failed);
        assert!(s.finish(build, Index::default()).is_none());
        assert!(!s.push(IndexOp::AddFile(p("a.md"))));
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
        assert_eq!(renamed_to(&ops), [p("d.md")]);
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
