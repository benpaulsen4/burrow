//! VLT-07, NAV-05, NAV-06: the vault's index and its search worker. The
//! index builds on a worker and every change after that is pushed to it
//! (and to the search worker) on the main thread; windows are told what
//! changed, debounced (LINK-03, LINK-05).

use super::*;
use crate::app::search_service::{Found, Job, Reply, SearchService};
use crate::app::vault_index::{self as vix, IndexState, MAIN_THREAD_READS, Status};
use crate::app::window::SideMsg;
use burrow_core::index::Index;
use std::time::Instant;

/// How long a burst of catalog changes is gathered before the windows are
/// told to restyle their links (LINK-05).
pub(super) const RESTYLE_DEBOUNCE: Duration = Duration::from_millis(150);

/// What the index's worker threads send back to the main loop.
pub(super) enum IndexMsg {
    /// The build finished: the index, the auto-titled notes that are already
    /// linked to (NOTE-03), and the build's own time. `None` is a panic.
    Built {
        build: u64,
        result: Option<Box<(Index, Vec<PathBuf>, Duration)>>,
    },
    /// Notes re-read for an outside change too big for the main thread.
    /// `stamp` is `Clock::stamp` when the batch was sent: what changed since
    /// is newer than what the worker read.
    Texts {
        build: u64,
        stamp: u64,
        ops: Vec<IndexOp>,
    },
}

/// The vault index (VLT-07) and the search worker (NAV-05), with what
/// tells the windows they changed.
pub(super) struct IndexHub {
    /// The vault index (VLT-07): building until the worker is done.
    pub(super) index: IndexState,
    /// How the workers reach the main loop; set by `start_indexing`.
    pub(super) index_tx: Option<relm4::Sender<IndexMsg>>,
    /// When the build in flight began, for the trace.
    pub(super) index_started: Instant,
    /// NAV-05, NAV-06: the vault's text on its worker; set by
    /// `start_indexing`, dropped (the worker ends) when the vault closes.
    pub(super) search: Option<SearchService>,
    /// Notes `apply` found new or changed, read at its end.
    pub(super) index_reads: BTreeSet<PathBuf>,
    /// Orders changes against re-reads in flight on a worker.
    pub(super) clock: vix::Clock,
    /// Re-read batches on a worker that haven't come back.
    pub(super) reads_in_flight: usize,
    /// Bumped whenever what links resolve against changes (LINK-05).
    pub(super) catalog_gen: u64,
    /// NAV-01: the Tags section's list (`Vault::tags`), and each note's
    /// tags when it was made, to tell whether a change touched any.
    pub(super) tags_list: Option<Rc<Vec<(String, usize)>>>,
    pub(super) tags_seen: HashMap<PathBuf, Vec<String>>,
    /// A restyle is already scheduled.
    pub(super) restyle_pending: bool,
    /// An `IndexChanged` is already scheduled (LINK-03).
    pub(super) index_pending: bool,
    /// The paths the index's changes named since the last `IndexChanged`.
    pub(super) index_touched: BTreeSet<PathBuf>,
}

impl IndexHub {
    pub(super) fn new() -> Self {
        IndexHub {
            index: IndexState::default(),
            index_tx: None,
            index_started: Instant::now(),
            search: None,
            index_reads: BTreeSet::new(),
            clock: vix::Clock::default(),
            reads_in_flight: 0,
            catalog_gen: 0,
            tags_list: None,
            tags_seen: HashMap::new(),
            restyle_pending: false,
            index_pending: false,
            index_touched: BTreeSet::new(),
        }
    }

    /// The vault is going away (`close_all`): no more builds or re-reads
    /// land, and the search worker ends with its queue.
    pub(super) fn retire(&mut self) {
        self.index_tx = None;
        self.index.retire();
        self.search = None;
    }

    /// The window has gone: the search worker drops its questions.
    pub(super) fn forget(&mut self, win: WinId) {
        if let Some(s) = self.search.as_mut() {
            s.forget(win);
        }
    }

    /// A rescan builds again: the re-reads `apply` queued are moot.
    pub(super) fn drop_reads(&mut self) {
        self.index_reads.clear();
    }

    /// A re-read batch came back from its worker. The history is only for
    /// batches in flight.
    fn read_returned(&mut self) {
        self.reads_in_flight = self.reads_in_flight.saturating_sub(1);
        if self.reads_in_flight == 0 {
            self.clock.settle();
        }
    }

    /// One change, to the index (queued while it builds) and the search
    /// worker. True if the catalog changed.
    fn push(&mut self, op: &IndexOp) -> bool {
        match op {
            IndexOp::Update(p, _) => self.clock.updated(p),
            IndexOp::Rename(from, to) => self.clock.renamed(from, to),
            _ => {}
        }
        // NAV-05: the search worker gets every change too, queued before
        // any later question, so a window that re-runs its query on
        // `IndexChanged` (sent later) sees it.
        if let Some(s) = self.search.as_mut() {
            s.op(op);
        }
        self.index.push(op.clone())
    }

    /// LINK-03: note the paths `ops` name. True if no `IndexChanged` is
    /// scheduled yet: the caller schedules one.
    fn touch(&mut self, ops: &[IndexOp]) -> bool {
        for op in ops {
            match op {
                IndexOp::Update(p, _) | IndexOp::AddFile(p) | IndexOp::Remove(p) => {
                    self.index_touched.insert(p.clone());
                }
                IndexOp::Rename(from, to) => {
                    self.index_touched.insert(from.clone());
                    self.index_touched.insert(to.clone());
                }
            }
        }
        !std::mem::replace(&mut self.index_pending, true)
    }

    /// The scheduled `IndexChanged` goes now, with the paths since the last.
    fn take_touched(&mut self) -> std::sync::Arc<[PathBuf]> {
        self.index_pending = false;
        std::mem::take(&mut self.index_touched)
            .into_iter()
            .collect()
    }

    /// LINK-05: what links resolve against changed. True if no restyle is
    /// scheduled yet: the caller schedules one.
    fn catalog_bumped(&mut self) -> bool {
        self.catalog_gen += 1;
        !std::mem::replace(&mut self.restyle_pending, true)
    }

    /// The scheduled restyle goes now; the generation it is for.
    fn restyled(&mut self) -> u64 {
        self.restyle_pending = false;
        self.catalog_gen
    }

    /// `Vault::tags`: the list is made again only when a note's tags
    /// changed.
    fn tags(&mut self, changed: Option<&[PathBuf]>) -> Option<Rc<Vec<(String, usize)>>> {
        let Some(ix) = self.index.index() else {
            self.tags_list = None;
            self.tags_seen.clear();
            return None;
        };
        let now = |p: &Path| ix.note(p).map_or(&[][..], |n| &n.tags[..]);
        let stale = match (changed, &self.tags_list) {
            (Some(paths), Some(_)) => paths
                .iter()
                .any(|p| self.tags_seen.get(p).map_or(&[][..], |v| &v[..]) != now(p)),
            _ => true,
        };
        if stale {
            self.tags_seen = ix
                .catalog()
                .notes()
                .filter(|p| !now(p).is_empty())
                .map(|p| (p.to_path_buf(), now(p).to_vec()))
                .collect();
            self.tags_list = Some(Rc::new(ix.tags()));
        }
        self.tags_list.clone()
    }
}

impl Vault {
    /// VLT-07: build the index on a worker thread, now. The windows work
    /// meanwhile (links look resolved, the index isn't `Ready`); every change
    /// that arrives is queued and replayed on the built index. Results come
    /// back down a channel to a future on the main loop, which holds only a
    /// `Weak`, like the watcher's.
    pub fn start_indexing(&self) {
        let (tx, rx) = relm4::channel::<IndexMsg>();
        self.0.borrow_mut().hub.index_tx = Some(tx);
        let weak = Rc::downgrade(&self.0);
        relm4::spawn_local(async move {
            while let Some(msg) = rx.recv().await {
                let Some(inner) = weak.upgrade() else { break };
                Vault(inner).index_msg(msg);
            }
        });
        let (tx, rx) = relm4::channel::<Reply>();
        self.0.borrow_mut().hub.search = SearchService::start(tx);
        let weak = Rc::downgrade(&self.0);
        relm4::spawn_local(async move {
            while let Some(reply) = rx.recv().await {
                let Some(inner) = weak.upgrade() else { break };
                Vault(inner).search_reply(reply);
            }
        });
        self.begin_fill();
        self.begin_build();
    }

    /// NAV-05: the search worker reads the vault's notes afresh (at open,
    /// and on a rescan, since events were lost). Changes after this queue
    /// behind the read and apply on top of it.
    pub(super) fn begin_fill(&self) {
        let mut b = self.0.borrow_mut();
        let notes: Vec<PathBuf> = b
            .entries
            .iter()
            .filter(|e| matches!(e.kind, EntryKind::Note { .. }))
            .map(|e| e.path.clone())
            .collect();
        let root = b.root.clone();
        if let Some(s) = b.hub.search.as_mut() {
            s.fill(root, notes);
        }
    }

    /// NAV-05: run `query` over the vault's text on the search worker
    /// (PERF-05). The answer goes to `win` as
    /// `WinMsg::Side(SideMsg::Found(Found::Search))`; before the text is
    /// read, `Found::Indexing` goes at once and the answer follows. A newer
    /// search from the same window makes older
    /// answers stale: they are never sent. A window should use one counter
    /// for `generation` across `search` and `tagged`, so `Indexing { generation }` names
    /// the question it is about.
    /// If the worker couldn't start, an empty answer goes at once; a closed
    /// vault sends nothing.
    pub fn search(&self, win: WinId, generation: u64, query: &str) {
        let filled = {
            let mut b = self.0.borrow_mut();
            // A closed vault (`close_all`) answers nothing.
            if b.wins.quitting {
                return;
            }
            b.hub.search.as_mut().map(|s| {
                s.ask(Job::Search {
                    win,
                    generation,
                    query: query.to_string(),
                })
            })
        };
        let Some(filled) = filled else {
            // No worker (it couldn't start): nothing is found, said at once
            // so the window doesn't wait.
            let results = Default::default();
            let query = query.to_string();
            let found = Found::Search {
                generation,
                query,
                results,
            };
            self.send(win, WinMsg::Side(SideMsg::Found(found)));
            return;
        };
        if !filled {
            self.send(
                win,
                WinMsg::Side(SideMsg::Found(Found::Indexing { generation })),
            );
        }
    }

    /// NAV-06: the notes using `tag` (or a tag nested under it), in path
    /// order, with their titles and lines, as
    /// `WinMsg::Side(SideMsg::Found(Found::Tagged))`.
    /// Which notes is the index's answer (`Index::notes_with_tag`, here);
    /// their lines are found on the search worker. While the index builds
    /// or the text is being read, `Found::Indexing` goes at once and the
    /// answer follows. Staleness is as `search`'s, per kind.
    pub fn tagged(&self, win: WinId, generation: u64, tag: &str) {
        let waits = {
            let mut b = self.0.borrow_mut();
            if b.wins.quitting {
                return;
            }
            let building = b.hub.index.status() == Status::Building;
            match b.hub.search.as_mut() {
                Some(s) if building => s.wait_for_index(win, generation, tag),
                Some(_) => {}
                None => {
                    drop(b);
                    // No worker (see `search`): no notes, at once.
                    let found = Found::Tagged {
                        generation,
                        tag: tag.to_string(),
                        notes: Vec::new().into(),
                    };
                    self.send(win, WinMsg::Side(SideMsg::Found(found)));
                    return;
                }
            }
            building
        };
        let filled = if waits {
            false
        } else {
            self.ask_tagged(win, generation, tag)
        };
        if !filled {
            self.send(
                win,
                WinMsg::Side(SideMsg::Found(Found::Indexing { generation })),
            );
        }
    }

    /// Send a tag question to the worker, with the index's notes for it
    /// (none if the index failed: the worker then reads every note). True if
    /// the text is filled.
    pub(super) fn ask_tagged(&self, win: WinId, generation: u64, tag: &str) -> bool {
        let mut b = self.0.borrow_mut();
        let notes = b.hub.index.index().map(|ix| {
            ix.notes_with_tag(tag)
                .into_iter()
                .map(|p| {
                    let title = ix.note(&p).map(|n| n.title.clone()).unwrap_or_default();
                    (p, title)
                })
                .collect()
        });
        let Some(s) = b.hub.search.as_mut() else {
            return true;
        };
        s.ask(Job::Tagged {
            win,
            generation,
            tag: tag.to_string(),
            notes,
        })
    }

    /// The index is built (or failed): the tag questions that waited for
    /// it are asked now. Their `Indexing` was already sent.
    pub(super) fn ask_waiting_tags(&self) {
        let waiting = match self.0.borrow_mut().hub.search.as_mut() {
            Some(s) => s.take_waiting(),
            None => return,
        };
        for (win, generation, tag) in waiting {
            self.ask_tagged(win, generation, &tag);
        }
    }

    /// The search worker's reply, on the main loop. An answer goes to its
    /// window only if it is the newest that window asked of its kind.
    pub(super) fn search_reply(&self, reply: Reply) {
        if self.0.borrow().wins.quitting {
            return;
        }
        match reply {
            Reply::Filled {
                fill,
                notes,
                bytes,
                took,
                ok,
            } => {
                // A current fill also has the worker read again where
                // renames put notes meanwhile (`SearchService::filled`).
                let Some(since) = self
                    .0
                    .borrow_mut()
                    .hub
                    .search
                    .as_mut()
                    .and_then(|s| s.filled(fill))
                else {
                    return;
                };
                if trace_index() {
                    eprintln!(
                        "burrow: search: {notes} notes read in {:.0} ms, {:.1} MB held (ready {:.0} ms after start{})",
                        took.as_secs_f64() * 1000.0,
                        bytes as f64 / 1e6,
                        since.as_secs_f64() * 1000.0,
                        if ok { "" } else { "; it panicked" },
                    );
                }
            }
            // Staleness is the window's call: it drops a generation that is
            // not its newest.
            Reply::Found(win, found) => self.send(win, WinMsg::Side(SideMsg::Found(found))),
        }
    }

    /// Start a build from the scan in `entries`. A worker that can't start
    /// or panics leaves `Failed`: links stay unflagged, and the app lives.
    pub(super) fn begin_build(&self) {
        let (build, tx, root, files, auto) = {
            let mut b = self.0.borrow_mut();
            let Some(tx) = b.hub.index_tx.clone() else {
                return;
            };
            b.hub.index_started = Instant::now();
            let build = b.hub.index.start();
            let files: Vec<PathBuf> = b
                .entries
                .iter()
                .filter(|e| e.kind != EntryKind::Folder)
                .map(|e| e.path.clone())
                .collect();
            (
                build,
                tx,
                b.root.clone(),
                files,
                b.state.auto_titled.clone(),
            )
        };
        let job = {
            let tx = tx.clone();
            move || {
                // Developer check: hold the build back so a test can change
                // the vault while it waits (the file list is already taken).
                crate::hooks::delay(crate::hooks::Delay::Index);
                let t = Instant::now();
                let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let ix = Index::build(&root, &files);
                    // NOTE-03 for the notes already linked, off the main thread.
                    let fixes = vix::fixed_by_links(&ix, &auto);
                    (ix, fixes, t.elapsed())
                }));
                tx.send(IndexMsg::Built {
                    build,
                    result: built.ok().map(Box::new),
                })
                .ok();
            }
        };
        if let Err(e) = std::thread::Builder::new()
            .name("burrow-index".into())
            .spawn(job)
        {
            eprintln!("burrow: can't start the index worker: {e}");
            tx.send(IndexMsg::Built {
                build,
                result: None,
            })
            .ok();
        }
    }

    /// `Building`, `Ready`, or `Failed` (the worker panicked: nothing will be
    /// built, so a window shows no spinner and flags no link).
    pub fn index_status(&self) -> Status {
        self.0.borrow().hub.index.status()
    }

    /// Read the index, if it is ready. `f` runs with the vault borrowed: keep
    /// it short and pure. It must not call GTK or any `Vault` method that
    /// writes (that would panic), so collect what you need and return it.
    /// A note waiting to be trashed (NOTE-07) is not in the index: hiding it
    /// removes it, so no result names it and nobody needs to filter.
    /// The index's updates parse on the main thread (see `note_saved`).
    pub fn with_index<R>(&self, f: impl FnOnce(&Index) -> R) -> Option<R> {
        self.0.borrow().hub.index.index().map(f)
    }

    /// NAV-01: the vault's tags with how many notes carry each
    /// (`Index::tags`), or `None` while there is no index. The list is made
    /// again only when a note's tags changed: `changed` names the notes an
    /// index change touched (`None`: anything may have, after a build).
    /// Every window shares it, so an autosave that touches no tag costs a
    /// lookup per changed note, not a walk over the vault's tags.
    pub fn tags(&self, changed: Option<&[PathBuf]>) -> Option<Rc<Vec<(String, usize)>>> {
        self.0.borrow_mut().hub.tags(changed)
    }

    /// Bumped whenever what links resolve against changes: a file came, went
    /// or moved, a note's aliases or headings changed, or the index just
    /// became ready (LINK-05).
    pub fn catalog_generation(&self) -> u64 {
        self.0.borrow().hub.catalog_gen
    }

    /// A worker's result, on the main loop. A retired vault (`close_all`)
    /// ignores it: an old instance must not write state any more.
    pub(super) fn index_msg(&self, msg: IndexMsg) {
        let texts = matches!(msg, IndexMsg::Texts { .. });
        if !self.0.borrow().wins.quitting {
            self.index_msg_inner(msg);
        }
        if texts {
            // The history is only for batches in flight.
            self.0.borrow_mut().hub.read_returned();
        }
    }

    pub(super) fn index_msg_inner(&self, msg: IndexMsg) {
        match msg {
            IndexMsg::Built { build, result } => {
                let Some((ix, fixes, took)) = result.map(|r| *r) else {
                    if self.0.borrow_mut().hub.index.fail(build) {
                        eprintln!("burrow: the index worker panicked; links won't be flagged");
                        self.ask_waiting_tags();
                        self.send_all(|| WinMsg::IndexReady);
                    }
                    return;
                };
                let n = ix.catalog().notes().count();
                let (replayed, since) = {
                    let mut b = self.0.borrow_mut();
                    (b.hub.index.finish(build, ix), b.hub.index_started.elapsed())
                };
                let Some(replayed) = replayed else { return };
                if trace_index() {
                    eprintln!(
                        "burrow: index: {n} notes built in {:.0} ms (ready {:.0} ms after start, {} queued changes replayed)",
                        took.as_secs_f64() * 1000.0,
                        since.as_secs_f64() * 1000.0,
                        replayed.len(),
                    );
                }
                self.fix_titles(&fixes);
                let (updated, arrived) = vix::touched(&replayed);
                self.check_fixes(&updated, &arrived);
                // The worker may have read a note under its old name, before
                // or after a replayed rename moved it: read those again.
                self.queue_reads_under(&vix::renamed_to(&replayed));
                if trace_index() && !self.0.borrow().hub.index_reads.is_empty() {
                    eprintln!(
                        "burrow: index: {} notes moved during the build are read again",
                        self.0.borrow().hub.index_reads.len()
                    );
                }
                self.flush_index_reads(&[]);
                self.catalog_changed();
                self.ask_waiting_tags();
                self.send_all(|| WinMsg::IndexReady);
            }
            IndexMsg::Texts { build, stamp, ops } => {
                if build != self.0.borrow().hub.index.current() {
                    return;
                }
                // Text for a note that changed since the batch was sent is
                // older than what the index has. One that moved is read
                // again at its new name.
                let mut keep = Vec::new();
                let mut again = Vec::new();
                {
                    let b = self.0.borrow();
                    for op in ops {
                        let IndexOp::Update(p, _) = &op else { continue };
                        let now = b.hub.clock.current_path(p, stamp);
                        if now != *p {
                            again.push(now);
                        } else if b.entries.iter().any(|e| e.path == *p)
                            && b.hub.clock.is_fresh(p, stamp)
                        {
                            keep.push(op);
                        }
                    }
                }
                self.index_changed(keep);
                self.queue_reads_under(&again);
                self.flush_index_reads(&[]);
            }
        }
    }

    /// The notes at or under `paths` (as `entries` has them now) are read
    /// at the next `flush_index_reads`.
    pub(super) fn queue_reads_under(&self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        let mut b = self.0.borrow_mut();
        let notes: Vec<PathBuf> = b
            .entries
            .iter()
            .filter(|e| matches!(e.kind, EntryKind::Note { .. }))
            .filter(|e| paths.iter().any(|p| e.path.starts_with(p)))
            .map(|e| e.path.clone())
            .collect();
        b.hub.index_reads.extend(notes);
    }

    /// Apply `ops`: at once if the index is ready, queued if it is building.
    /// Returns true if the catalog changed (the windows are told, debounced).
    pub(super) fn push_index_ops(&self, ops: &[IndexOp]) -> bool {
        let mut changed = false;
        {
            let mut b = self.0.borrow_mut();
            for op in ops {
                changed |= b.hub.push(op);
            }
        }
        if changed {
            self.catalog_changed();
        }
        if !ops.is_empty() {
            self.index_touched(ops);
        }
        changed
    }

    /// LINK-03: the index took a change (any text, not only what links
    /// resolve against): the backlinks may differ. Windows are told once the
    /// burst is over.
    pub(super) fn index_touched(&self, ops: &[IndexOp]) {
        if self.0.borrow_mut().hub.touch(ops) {
            self.schedule_index_changed();
        }
    }

    pub(super) fn schedule_index_changed(&self) {
        let weak = Rc::downgrade(&self.0);
        self.fx().after(
            RESTYLE_DEBOUNCE,
            Box::new(move || {
                let Some(inner) = weak.upgrade() else { return };
                let v = Vault(inner);
                let paths = v.0.borrow_mut().hub.take_touched();
                v.send_all(|| WinMsg::IndexChanged(paths.clone()));
            }),
        );
    }

    /// `push_index_ops`, then NOTE-03 for what the ops touched.
    pub(super) fn index_changed(&self, ops: Vec<IndexOp>) {
        self.push_index_ops(&ops);
        let (updated, arrived) = vix::touched(&ops);
        self.check_fixes(&updated, &arrived);
    }

    /// Burrow saved `rel` with this text: the index follows (VLT-08, LINK-05,
    /// NOTE-03). Call it with `note_written`. `Index::update` parses the text
    /// here, on the main thread, and has no panic guard of its own: it relies
    /// on the core parser's depth guards (the same ones the build's workers
    /// rely on), and a panic here would take the app down like any other.
    pub fn note_saved(&self, rel: &Path, text: &str) {
        // NOTE-07: see `note_written`.
        if self.0.borrow().trash.hides(rel) {
            return;
        }
        self.index_changed(vec![IndexOp::Update(rel.to_path_buf(), text.to_string())]);
    }

    /// NOTE-03: auto-titled notes that another note links to become fixed.
    /// `updated` are notes with new text: the auto-titled notes they link to
    /// (not themselves) are fixed, from `Index::link_targets`, which resolves
    /// only those notes' links. `arrived` are notes that are new or moved:
    /// an auto-titled one is checked with `has_backlinks`, since links
    /// elsewhere may now resolve to it. A no-op until the index is ready;
    /// the worker checks every auto-titled note once when it is, and the
    /// queue replay covers the rest.
    pub(super) fn check_fixes(&self, updated: &[PathBuf], arrived: &[PathBuf]) {
        let fixes = {
            let b = self.0.borrow();
            let Some(ix) = b.hub.index.index() else {
                return;
            };
            let auto = &b.state.auto_titled;
            let mut v = vix::fixed_by_saved(ix, auto, updated);
            let arr: Vec<PathBuf> = arrived
                .iter()
                .filter(|a| auto.contains(*a) && !v.contains(a))
                .cloned()
                .collect();
            v.extend(vix::linked_among(ix, &arr));
            v
        };
        self.fix_titles(&fixes);
    }

    /// `fix_title` for several notes, with one write of `state.json`.
    pub(super) fn fix_titles(&self, rels: &[PathBuf]) {
        let changed = {
            let mut b = self.0.borrow_mut();
            let mut changed = false;
            for r in rels {
                changed |= b.state.auto_titled.remove(r);
            }
            changed
        };
        if changed {
            self.save_state();
        }
    }

    /// LINK-05: what links resolve against changed. Windows are told once
    /// the burst is over, so a folder of notes arriving restyles once.
    pub(super) fn catalog_changed(&self) {
        if self.0.borrow_mut().hub.catalog_bumped() {
            self.schedule_restyle();
        }
    }

    pub(super) fn schedule_restyle(&self) {
        let weak = Rc::downgrade(&self.0);
        self.fx().after(
            RESTYLE_DEBOUNCE,
            Box::new(move || {
                let Some(inner) = weak.upgrade() else { return };
                let v = Vault(inner);
                let generation = v.0.borrow_mut().hub.restyled();
                if trace_index() {
                    eprintln!("burrow: index: catalog generation {generation}, windows restyle");
                }
                v.send_all(|| WinMsg::CatalogChanged);
            }),
        );
    }

    /// The scan found these entries new and those gone (VLT-08): the index
    /// follows. New notes are read at the end of `apply`.
    pub(super) fn index_synced(&self, added: &[Entry], removed: &[Entry]) {
        let mut ops: Vec<IndexOp> = removed
            .iter()
            .map(|e| IndexOp::Remove(e.path.clone()))
            .collect();
        let mut reads = Vec::new();
        for e in added.iter().filter(|e| e.kind != EntryKind::Folder) {
            ops.push(IndexOp::AddFile(e.path.clone()));
            if matches!(e.kind, EntryKind::Note { .. }) {
                reads.push(e.path.clone());
            }
        }
        self.push_index_ops(&ops);
        self.0.borrow_mut().hub.index_reads.extend(reads);
    }

    /// The end of `apply`: re-read the notes it found new or changed. A few
    /// are read here; a folder's worth go to a worker (VLT-07), and their
    /// texts come back as `IndexMsg::Texts`. Burrow's own saves are skipped
    /// (`note_saved` did them).
    pub(super) fn flush_index_reads(&self, present: &[PathBuf]) {
        let mut paths: BTreeSet<PathBuf> = std::mem::take(&mut self.0.borrow_mut().hub.index_reads);
        paths.extend(present.iter().filter(|p| vault::is_note_path(p)).cloned());
        if paths.is_empty() {
            return;
        }
        let (root, tx, build, stamp) = {
            let b = self.0.borrow();
            (
                b.root.clone(),
                b.hub.index_tx.clone(),
                b.hub.index.current(),
                b.hub.clock.stamp(),
            )
        };
        let paths: Vec<PathBuf> = paths.into_iter().collect();
        match tx {
            Some(tx) if paths.len() > MAIN_THREAD_READS => {
                if trace_index() {
                    eprintln!("burrow: index: {} notes re-read on a worker", paths.len());
                }
                let spawned = std::thread::Builder::new()
                    .name("burrow-index-reads".into())
                    .spawn(move || {
                        let ops = vix::read_ops(&root, &paths);
                        tx.send(IndexMsg::Texts { build, stamp, ops }).ok();
                    });
                match spawned {
                    Ok(_) => self.0.borrow_mut().hub.reads_in_flight += 1,
                    Err(e) => eprintln!("burrow: can't start the index worker: {e}"),
                }
            }
            _ => {
                let ops: Vec<IndexOp> = paths
                    .iter()
                    .filter(|p| !self.is_own_write(p))
                    .filter_map(|p| Some(IndexOp::Update(p.clone(), vix::read_text(&root, p)?)))
                    .collect();
                self.index_changed(ops);
            }
        }
    }

    /// The file holds what Burrow last wrote there.
    pub(super) fn is_own_write(&self, rel: &Path) -> bool {
        let Some(last) = self.last_written(rel) else {
            return false;
        };
        std::fs::read(self.root().join(rel)).is_ok_and(|b| content_hash(&b) == last)
    }
}
