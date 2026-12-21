//! The search service (NAV-05, NAV-06, PERF-05): the vault's text, kept in
//! memory on one worker thread, and the questions windows ask of it.
//!
//! How it works (spec §20, "Decided while planning milestone 6"):
//! - **Its own read.** When the vault opens (and on a rescan) the worker
//!   fills a `search::Corpus` from the disk, off the main thread. Search
//!   never writes (FILE-01).
//! - **Kept current.** Every `IndexOp` the index gets is sent here too, down
//!   the same queue as the questions, so a question asked after a change is
//!   answered from text that has it. A note hidden for the trash is removed
//!   like any other (NOTE-07), and a restore adds it back.
//! - **Generations.** Each question carries the asking window's generation.
//!   The worker takes everything queued at once and answers only the newest
//!   question of each kind per window, after applying every change in the
//!   batch; the asking window drops any answer that isn't the newest it
//!   asked.
//! - **A fill that panics** leaves the corpus empty. The next question reads
//!   the vault once more before it is answered; if that panics too, it and
//!   every later question is answered `Found::Unavailable` until the next
//!   fill (spec §20, R4). A question that panics is `Unavailable` too.
//! - **Before the fill ends** a question gets `Found::Indexing` at once (the
//!   vault sends it) and its answer once the fill is done.
//!
//! No GTK in here: `Vault` wires it to the main loop.

use super::vault::WinId;
use super::vault_index::{self as vix, IndexOp};
use burrow_core::search::{Corpus, Query, Results};
use burrow_core::tags::{self, TagLine};
use burrow_core::vault::reprefix;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// What a window asked for, answered on the main thread.
#[derive(Clone, Debug)]
pub enum Found {
    /// `Vault::search` results for generation `generation`.
    Search {
        generation: u64,
        query: String,
        results: Arc<Results>,
    },
    /// `Vault::tagged` results: the notes using `tag`, in path order, each
    /// with its title (the index's) and its lines (`tags::tag_lines`; empty
    /// when none could be placed), for generation `generation`.
    Tagged {
        generation: u64,
        tag: String,
        notes: Arc<[(PathBuf, String, Vec<TagLine>)]>,
    },
    /// The vault's text (or, for a tag, the index) isn't ready yet; the
    /// answer for `generation` follows once it is.
    Indexing { generation: u64 },
    /// The vault's text couldn't be read (the fill panicked, and so did the
    /// one more try), or the question itself panicked: neither search nor a
    /// tag filter can say what the notes hold. For `generation`.
    Unavailable { generation: u64 },
}

/// The two kinds of question. A newer question makes older ones of the same
/// kind from that window stale; a search never makes a tag filter stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Search,
    Tagged,
}

/// What the main thread sends the worker, in order.
pub enum Job {
    /// Read the vault's notes into a new corpus (vault-relative paths).
    Fill {
        fill: u64,
        root: PathBuf,
        notes: Vec<PathBuf>,
    },
    /// A change the index got.
    Op(IndexOp),
    /// Read again, from the disk, every note the corpus holds at or under
    /// these paths: where renames during a fill put notes the fill may
    /// have missed under their old names.
    Reread(Vec<PathBuf>),
    Search {
        win: WinId,
        generation: u64,
        query: String,
    },
    /// `notes` are the index's notes using the tag, with titles; `None` when
    /// there is no index (its worker failed): every note is looked at.
    Tagged {
        win: WinId,
        generation: u64,
        tag: String,
        notes: Option<Vec<(PathBuf, String)>>,
    },
}

impl Job {
    /// Who asked and what, for a question.
    fn asker(&self) -> Option<(WinId, Kind)> {
        match self {
            Job::Search { win, .. } => Some((*win, Kind::Search)),
            Job::Tagged { win, .. } => Some((*win, Kind::Tagged)),
            Job::Fill { .. } | Job::Op(_) | Job::Reread(_) => None,
        }
    }
}

/// What the worker sends back.
#[derive(Debug)]
pub enum Reply {
    /// Fill `fill` is done: how many notes and bytes it holds, how long it
    /// took. `ok` is false if it panicked (the corpus is then empty).
    Filled {
        fill: u64,
        notes: usize,
        bytes: usize,
        took: Duration,
        ok: bool,
    },
    Found(WinId, Found),
}

/// What the worker reads and asks with. These are `Corpus`'s own; a test
/// swaps one for a function that panics, to see what the worker does then.
struct Tools {
    build: Build,
    search: Search,
}

type Build = Box<dyn Fn(&Path, &[PathBuf]) -> Corpus>;
type Search = Box<dyn Fn(&Corpus, &Query) -> Results>;

impl Default for Tools {
    fn default() -> Self {
        Tools {
            build: Box::new(|root, notes| {
                // Developer check: the vault can't be read.
                if crate::hooks::trace(crate::hooks::Trace::SearchFillFails) {
                    panic!("BURROW_TRACE_SEARCH_FILL_FAILS is set");
                }
                Corpus::build(root, notes)
            }),
            search: Box::new(Corpus::search),
        }
    }
}

/// Whether the corpus is there.
#[derive(Default)]
enum Health {
    #[default]
    Ready,
    /// The last fill panicked, so the corpus is empty. The notes it was given
    /// (kept current by the changes since) wait for the one more try that
    /// the next question makes.
    Failed(BTreeSet<PathBuf>),
    /// That try panicked too: every question is unavailable until the next
    /// `Job::Fill`.
    Unavailable,
}

/// The worker's state: the corpus. `run` is the whole of its work, so the
/// tests drive it without a thread.
pub struct Worker {
    corpus: Corpus,
    /// The vault the last fill read, for `Reread` and the one more try.
    root: PathBuf,
    health: Health,
    tools: Tools,
}

impl Default for Worker {
    fn default() -> Self {
        Worker::new(Tools::default())
    }
}

impl Worker {
    fn new(tools: Tools) -> Worker {
        Worker {
            corpus: Corpus::default(),
            root: PathBuf::new(),
            health: Health::default(),
            tools,
        }
    }

    /// One batch: every fill and change in order, then the newest question
    /// of each kind per window.
    pub fn run(&mut self, batch: Vec<Job>) -> Vec<Reply> {
        let mut replies = Vec::new();
        let mut asks: Vec<Job> = Vec::new();
        for job in batch {
            match job {
                Job::Fill { fill, root, notes } => {
                    replies.push(self.fill(fill, &root, &notes));
                    self.root = root;
                }
                Job::Reread(paths) => {
                    let read = catch_unwind(AssertUnwindSafe(|| self.reread(&paths)));
                    if read.is_err() {
                        eprintln!("burrow: search: a re-read panicked and was skipped");
                    }
                }
                Job::Op(op) => {
                    if let Health::Failed(notes) = &mut self.health {
                        follow(notes, &op);
                    }
                    let applied = catch_unwind(AssertUnwindSafe(|| self.apply(&op)));
                    if applied.is_err() {
                        eprintln!("burrow: search: a change panicked and was skipped");
                    }
                }
                ask => {
                    let who = ask.asker();
                    asks.retain(|a| a.asker() != who);
                    asks.push(ask);
                }
            }
        }
        replies.extend(asks.into_iter().filter_map(|a| self.answer(a)));
        replies
    }

    fn fill(&mut self, fill: u64, root: &Path, notes: &[PathBuf]) -> Reply {
        let t = Instant::now();
        let ok = self.read(root, notes);
        self.health = if ok {
            Health::Ready
        } else {
            Health::Failed(notes.iter().cloned().collect())
        };
        Reply::Filled {
            fill,
            notes: self.corpus.texts().count(),
            bytes: self.corpus.heap_size(),
            took: t.elapsed(),
            ok,
        }
    }

    /// Read `notes` into a new corpus. False if that panicked (the corpus is
    /// then empty).
    fn read(&mut self, root: &Path, notes: &[PathBuf]) -> bool {
        // Developer check, as the index's: hold the read back so a test can
        // search (and change the vault) while it waits.
        crate::hooks::delay(crate::hooks::Delay::Index);
        let built = catch_unwind(AssertUnwindSafe(|| (self.tools.build)(root, notes)));
        let ok = built.is_ok();
        if !ok {
            eprintln!("burrow: search: reading the vault panicked; search is unavailable");
        }
        self.corpus = built.unwrap_or_default();
        ok
    }

    /// After a failed fill, the first question reads the vault once more.
    fn try_again(&mut self) {
        let Health::Failed(notes) = &mut self.health else {
            return;
        };
        let notes: Vec<PathBuf> = std::mem::take(notes).into_iter().collect();
        // Unavailable unless this read works.
        self.health = Health::Unavailable;
        let root = self.root.clone();
        if self.read(&root, &notes) {
            self.health = Health::Ready;
        }
    }

    /// `Job::Reread`. A note that can't be read now (gone, moved on, not
    /// text) keeps what the corpus has; a later change brings it.
    fn reread(&mut self, paths: &[PathBuf]) {
        let notes: Vec<PathBuf> = self
            .corpus
            .texts()
            .filter(|(p, _)| paths.iter().any(|d| p.starts_with(d)))
            .map(|(p, _)| p.to_path_buf())
            .collect();
        for p in notes {
            if let Some(text) = vix::read_text(&self.root, &p) {
                self.corpus.update(&p, &text);
            }
        }
    }

    fn apply(&mut self, op: &IndexOp) {
        let c = &mut self.corpus;
        match op {
            IndexOp::Update(p, text) => c.update(p, text),
            IndexOp::AddFile(p) => c.add_file(p),
            IndexOp::Remove(p) => c.remove(p),
            IndexOp::Rename(from, to) => c.rename(from, to),
        }
    }

    /// The answer to a question: `Unavailable` where the corpus isn't there
    /// (after a failed fill, the first question reads once more before it
    /// is answered), and where the question itself panicked.
    fn answer(&mut self, ask: Job) -> Option<Reply> {
        let (win, _) = ask.asker()?;
        self.try_again();
        let found = match ask {
            Job::Search {
                generation, query, ..
            } => match self.guarded("a query", |w| {
                (w.tools.search)(&w.corpus, &Query::parse(&query))
            }) {
                Some(results) => Found::Search {
                    generation,
                    query,
                    results: Arc::new(results),
                },
                None => Found::Unavailable { generation },
            },
            Job::Tagged {
                generation,
                tag,
                notes,
                ..
            } => match self.guarded("a tag lookup", |w| w.tag_lines(&tag, notes)) {
                Some(found) => Found::Tagged {
                    generation,
                    tag,
                    notes: found.into(),
                },
                None => Found::Unavailable { generation },
            },
            Job::Fill { .. } | Job::Op(_) | Job::Reread(_) => return None,
        };
        Some(Reply::Found(win, found))
    }

    /// What `ask` makes of the corpus, or `None` if it isn't there or `ask`
    /// panicked (logged, so the window isn't left waiting).
    fn guarded<T>(&self, what: &str, ask: impl FnOnce(&Worker) -> T) -> Option<T> {
        if matches!(self.health, Health::Unavailable) {
            return None;
        }
        catch_unwind(AssertUnwindSafe(|| ask(self)))
            .inspect_err(|_| eprintln!("burrow: search: {what} panicked"))
            .ok()
    }

    /// NAV-06: each note's uses of `tag`. With the index's list every note
    /// on it that the corpus holds is kept, even one whose uses can't be
    /// placed; a path the corpus doesn't hold is gone (removed, trashed or
    /// renamed by a change in the same batch) and is dropped. Without the
    /// index's list, the notes with a use are found by reading every note.
    fn tag_lines(
        &self,
        tag: &str,
        notes: Option<Vec<(PathBuf, String)>>,
    ) -> Vec<(PathBuf, String, Vec<TagLine>)> {
        match notes {
            Some(notes) => notes
                .into_iter()
                .filter_map(|(path, title)| {
                    let lines = tags::tag_lines(self.corpus.text(&path)?, tag);
                    Some((path, title, lines))
                })
                .collect(),
            None => self
                .corpus
                .texts()
                .filter_map(|(path, text)| {
                    let lines = tags::tag_lines(text, tag);
                    let title = burrow_core::title::of_path(path);
                    (!lines.is_empty()).then(|| (path.to_path_buf(), title, lines))
                })
                .collect(),
        }
    }
}

/// A change the index got, applied to the notes a failed fill was given, so
/// the one more try reads the notes as they are now (the disk has the text).
fn follow(notes: &mut BTreeSet<PathBuf>, op: &IndexOp) {
    match op {
        IndexOp::Update(p, _) | IndexOp::AddFile(p) => {
            notes.insert(p.clone());
        }
        IndexOp::Remove(p) => notes.retain(|n| !n.starts_with(p)),
        IndexOp::Rename(from, to) => {
            *notes = std::mem::take(notes)
                .into_iter()
                .map(|n| reprefix(&n, from, to).unwrap_or(n))
                .collect();
        }
    }
}

/// The worker's loop: take what is queued, all of it, and run it. Ends when
/// the main thread drops its end (the vault closed or switched).
fn work(jobs: mpsc::Receiver<Job>, out: relm4::Sender<Reply>) {
    let mut worker = Worker::default();
    while let Ok(first) = jobs.recv() {
        let mut batch = vec![first];
        batch.extend(jobs.try_iter());
        for reply in worker.run(batch) {
            if out.send(reply).is_err() {
                return;
            }
        }
    }
}

/// The main thread's half: the queue to the worker and what was asked.
pub struct SearchService {
    jobs: mpsc::Sender<Job>,
    /// The fill that counts, and whether it is done.
    fill: u64,
    filled: bool,
    /// When the fill in flight began, for the trace.
    started: Instant,
    /// Where renames during the fill put things: the fill may have read
    /// those notes under their old names, so they are read again.
    renamed: Vec<PathBuf>,
    /// Tag questions waiting for the index (a window's newest).
    waiting_tags: BTreeMap<WinId, (u64, String)>,
}

impl SearchService {
    /// Start the worker thread; its replies go to `out`. `None` if the
    /// thread can't start (search then finds nothing, and says so).
    pub fn start(out: relm4::Sender<Reply>) -> Option<SearchService> {
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("burrow-search".into())
            .spawn(move || work(rx, out))
        {
            Ok(_) => Some(SearchService::with(tx)),
            Err(e) => {
                eprintln!("burrow: can't start the search worker: {e}");
                None
            }
        }
    }

    /// Tests: a service whose jobs wait in the returned queue, for a
    /// `Worker` the test runs.
    #[cfg(test)]
    pub fn detached() -> (SearchService, mpsc::Receiver<Job>) {
        let (tx, rx) = mpsc::channel();
        (SearchService::with(tx), rx)
    }

    fn with(jobs: mpsc::Sender<Job>) -> SearchService {
        SearchService {
            jobs,
            fill: 0,
            filled: false,
            started: Instant::now(),
            renamed: Vec::new(),
            waiting_tags: BTreeMap::new(),
        }
    }

    /// Read the vault afresh (at open, or a rescan: events were lost).
    pub fn fill(&mut self, root: PathBuf, notes: Vec<PathBuf>) {
        self.fill += 1;
        self.filled = false;
        self.started = Instant::now();
        self.renamed.clear();
        let fill = self.fill;
        self.jobs.send(Job::Fill { fill, root, notes }).ok();
    }

    /// A change the index got, in the order it got them.
    pub fn op(&mut self, op: &IndexOp) {
        if let (false, IndexOp::Rename(_, to)) = (self.filled, op) {
            self.renamed.push(to.clone());
        }
        self.jobs.send(Job::Op(op.clone())).ok();
    }

    /// Queue a question (a newer one from the same window replaces it while
    /// it waits). Returns true if the vault's text is filled (else the
    /// window is told it's still indexing).
    pub fn ask(&mut self, job: Job) -> bool {
        if let Some((win, Kind::Tagged)) = job.asker() {
            self.waiting_tags.remove(&win);
        }
        self.jobs.send(job).ok();
        self.filled
    }

    /// A tag question that waits for the index.
    pub fn wait_for_index(&mut self, win: WinId, generation: u64, tag: &str) {
        self.waiting_tags.insert(win, (generation, tag.to_string()));
    }

    /// The tag questions that waited for the index, to ask now.
    pub fn take_waiting(&mut self) -> Vec<(WinId, u64, String)> {
        std::mem::take(&mut self.waiting_tags)
            .into_iter()
            .map(|(w, (g, t))| (w, g, t))
            .collect()
    }

    /// Fill `fill` is done. If it is the current one: the worker reads
    /// again where renames put notes meanwhile (every rename sent until now,
    /// so a rename queued just after the fill ended is covered too; Burrow's
    /// own saves are read as well, since the fill may have missed them), and
    /// the time since it began.
    pub fn filled(&mut self, fill: u64) -> Option<Duration> {
        if fill != self.fill {
            return None;
        }
        self.filled = true;
        let renamed = std::mem::take(&mut self.renamed);
        if !renamed.is_empty() {
            self.jobs.send(Job::Reread(renamed)).ok();
        }
        Some(self.started.elapsed())
    }

    /// The window has gone: nothing more is sent to it.
    pub fn forget(&mut self, win: WinId) {
        self.waiting_tags.remove(&win);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn search(win: u32, generation: u64, q: &str) -> Job {
        Job::Search {
            win: WinId(win),
            generation,
            query: q.into(),
        }
    }

    fn update(path: &str, text: &str) -> Job {
        Job::Op(IndexOp::Update(p(path), text.into()))
    }

    /// `(window, generation, paths found)` for each search answer.
    fn answers(replies: &[Reply]) -> Vec<(u32, u64, Vec<String>)> {
        replies
            .iter()
            .filter_map(|r| match r {
                Reply::Found(
                    w,
                    Found::Search {
                        generation,
                        results,
                        ..
                    },
                ) => Some((
                    w.0,
                    *generation,
                    results
                        .notes
                        .iter()
                        .map(|n| n.path.to_string_lossy().into_owned())
                        .collect(),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_the_newest_question_per_window_and_kind_runs_after_every_change() {
        let mut w = Worker::default();
        let replies = w.run(vec![
            update("a.md", "apple"),
            search(1, 1, "apple"),
            search(2, 7, "apple"),
            update("b.md", "apple pie"),
            search(1, 2, "pie"),
            Job::Tagged {
                win: WinId(1),
                generation: 3,
                tag: "x".into(),
                notes: Some(Vec::new()),
            },
        ]);
        // Window 1's first search is stale; window 2's runs after b.md came.
        assert_eq!(
            answers(&replies),
            [
                (2, 7, vec!["a.md".into(), "b.md".into()]),
                (1, 2, vec!["b.md".into()])
            ]
        );
        assert!(
            replies
                .iter()
                .any(|r| matches!(r, Reply::Found(_, Found::Tagged { generation: 3, .. })))
        );
    }

    #[test]
    fn a_fill_reads_the_disk_and_changes_apply_on_top() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "apple").unwrap();
        std::fs::write(dir.path().join("pic.png"), "apple").unwrap();
        let mut w = Worker::default();
        let replies = w.run(vec![
            Job::Fill {
                fill: 4,
                root: dir.path().into(),
                notes: vec![p("a.md"), p("pic.png")],
            },
            Job::Op(IndexOp::Rename(p("a.md"), p("b.md"))),
            search(1, 1, "apple"),
        ]);
        assert!(matches!(
            replies[0],
            Reply::Filled {
                fill: 4,
                notes: 1,
                ok: true,
                ..
            }
        ));
        assert_eq!(answers(&replies), [(1, 1, vec!["b.md".into()])]);
    }

    #[test]
    fn tag_lines_come_from_the_corpus_text() {
        let mut w = Worker::default();
        let replies = w.run(vec![
            update("a.md", "one\nsee #proj/x here"),
            update("b.md", "#other"),
            update("gone.md", "#proj"),
            Job::Tagged {
                win: WinId(1),
                generation: 1,
                tag: "proj".into(),
                notes: Some(vec![
                    (p("a.md"), "A".into()),
                    (p("b.md"), "B".into()),
                    (p("gone.md"), "Gone".into()),
                ]),
            },
            // Trashed after the index listed it, in the same batch.
            Job::Op(IndexOp::Remove(p("gone.md"))),
            Job::Tagged {
                win: WinId(2),
                generation: 1,
                tag: "#proj".into(),
                notes: None,
            },
        ]);
        let tagged: Vec<_> = replies
            .iter()
            .filter_map(|r| match r {
                Reply::Found(w, Found::Tagged { notes, .. }) => Some((w.0, notes.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(tagged.len(), 2);
        let (_, from_index) = &tagged[0];
        assert_eq!(
            from_index.len(),
            2,
            "a note the corpus doesn't hold is gone"
        );
        assert_eq!(from_index[0].1, "A");
        assert_eq!(from_index[0].2.len(), 1);
        assert_eq!(from_index[0].2[0].line, 1);
        // A note that is there keeps its row, even with no use placed.
        assert_eq!(from_index[1].0, p("b.md"));
        assert!(from_index[1].2.is_empty());
        let (_, scanned) = &tagged[1];
        assert_eq!(scanned.len(), 1);
        assert_eq!(
            (scanned[0].0.as_path(), scanned[0].1.as_str()),
            (Path::new("a.md"), "a")
        );
    }

    /// A worker whose first `bad` fills (and one more tries) panic, and a
    /// count of every read it was asked for.
    fn reading(bad: usize) -> (Worker, Rc<Cell<usize>>) {
        let reads = Rc::new(Cell::new(0));
        let count = Rc::clone(&reads);
        let tools = Tools {
            build: Box::new(move |root, notes| {
                count.set(count.get() + 1);
                if count.get() <= bad {
                    panic!("the read panicked");
                }
                Corpus::build(root, notes)
            }),
            ..Tools::default()
        };
        (Worker::new(tools), reads)
    }

    fn fill(dir: &Path, notes: &[&str]) -> Job {
        Job::Fill {
            fill: 1,
            root: dir.into(),
            notes: notes.iter().map(|n| p(n)).collect(),
        }
    }

    fn tagged(win: u32, generation: u64, tag: &str, notes: Option<Vec<(PathBuf, String)>>) -> Job {
        Job::Tagged {
            win: WinId(win),
            generation,
            tag: tag.into(),
            notes,
        }
    }

    /// What each question was told: `search a.md b.md`, `tagged a.md` or
    /// `unavailable`, with its generation.
    fn told(replies: &[Reply]) -> Vec<String> {
        replies
            .iter()
            .filter_map(|r| match r {
                Reply::Found(
                    _,
                    Found::Search {
                        generation,
                        results,
                        ..
                    },
                ) => {
                    let paths: Vec<_> = results
                        .notes
                        .iter()
                        .map(|n| n.path.display().to_string())
                        .collect();
                    Some(format!("{generation} search {}", paths.join(" ")))
                }
                Reply::Found(
                    _,
                    Found::Tagged {
                        generation, notes, ..
                    },
                ) => {
                    let paths: Vec<_> = notes
                        .iter()
                        .map(|(p, ..)| p.display().to_string())
                        .collect();
                    Some(format!("{generation} tagged {}", paths.join(" ")))
                }
                Reply::Found(_, Found::Unavailable { generation }) => {
                    Some(format!("{generation} unavailable"))
                }
                _ => None,
            })
            .collect()
    }

    fn vault_with_apple() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "apple #fruit").unwrap();
        dir
    }

    #[test]
    fn a_search_after_a_failed_fill_reads_once_more_and_answers() {
        let dir = vault_with_apple();
        let (mut w, reads) = reading(1);
        let replies = w.run(vec![fill(dir.path(), &["a.md"]), search(1, 1, "apple")]);
        assert!(matches!(replies[0], Reply::Filled { ok: false, .. }));
        assert_eq!(told(&replies), ["1 search a.md"]);
        assert_eq!(reads.get(), 2, "the fill, and one more try");
        // The try worked: nothing reads again.
        let replies = w.run(vec![search(1, 2, "apple"), tagged(2, 1, "fruit", None)]);
        assert_eq!(told(&replies), ["2 search a.md", "1 tagged a.md"]);
        assert_eq!(reads.get(), 2);
    }

    #[test]
    fn a_failed_second_read_makes_every_question_unavailable_until_the_next_fill() {
        let dir = vault_with_apple();
        let (mut w, reads) = reading(2);
        let replies = w.run(vec![fill(dir.path(), &["a.md"]), search(1, 1, "apple")]);
        assert_eq!(told(&replies), ["1 unavailable"]);
        assert_eq!(reads.get(), 2);
        // No third read for the questions that follow, of either kind.
        let replies = w.run(vec![search(1, 2, "apple"), tagged(1, 3, "fruit", None)]);
        assert_eq!(told(&replies), ["2 unavailable", "3 unavailable"]);
        assert_eq!(reads.get(), 2);
        // A fill that works clears it.
        let replies = w.run(vec![fill(dir.path(), &["a.md"]), search(1, 4, "apple")]);
        assert_eq!(told(&replies), ["4 search a.md"]);
        assert_eq!(reads.get(), 3);
    }

    #[test]
    fn a_tag_filter_after_a_failed_fill_is_unavailable_or_answered_by_the_second_read() {
        let dir = vault_with_apple();
        let notes = || Some(vec![(p("a.md"), "A".to_string())]);
        let (mut w, _) = reading(2);
        let replies = w.run(vec![
            fill(dir.path(), &["a.md"]),
            tagged(1, 1, "fruit", notes()),
        ]);
        assert_eq!(told(&replies), ["1 unavailable"]);
        let (mut w, reads) = reading(1);
        let replies = w.run(vec![
            fill(dir.path(), &["a.md"]),
            tagged(1, 1, "fruit", notes()),
        ]);
        assert_eq!(told(&replies), ["1 tagged a.md"]);
        assert_eq!(reads.get(), 2);
    }

    #[test]
    fn the_second_read_has_the_notes_as_changes_since_left_them() {
        let dir = vault_with_apple();
        let (mut w, _) = reading(1);
        w.run(vec![fill(dir.path(), &["a.md", "gone.md"])]);
        std::fs::rename(dir.path().join("a.md"), dir.path().join("b.md")).unwrap();
        std::fs::write(dir.path().join("c.md"), "apple pie").unwrap();
        let replies = w.run(vec![
            Job::Op(IndexOp::Rename(p("a.md"), p("b.md"))),
            Job::Op(IndexOp::AddFile(p("c.md"))),
            Job::Op(IndexOp::Remove(p("gone.md"))),
            search(1, 1, "apple"),
        ]);
        assert_eq!(told(&replies), ["1 search b.md c.md"]);
    }

    #[test]
    fn a_query_that_panics_is_unavailable_not_empty() {
        let tools = Tools {
            search: Box::new(|_, _| panic!("the query panicked")),
            ..Tools::default()
        };
        let mut w = Worker::new(tools);
        let replies = w.run(vec![update("a.md", "apple"), search(1, 7, "apple")]);
        assert_eq!(told(&replies), ["7 unavailable"]);
        // The corpus is still there for what doesn't panic.
        let replies = w.run(vec![tagged(1, 8, "x", Some(Vec::new()))]);
        assert_eq!(told(&replies), ["8 tagged "]);
    }

    #[test]
    fn a_reread_reads_the_notes_under_each_path_from_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "apple").unwrap();
        let mut w = Worker::default();
        // The fill's list names a note that moved before it was read.
        w.run(vec![
            Job::Fill {
                fill: 1,
                root: dir.path().into(),
                notes: vec![p("a.md"), p("old.md")],
            },
            Job::Op(IndexOp::Rename(p("old.md"), p("G/new.md"))),
        ]);
        std::fs::create_dir(dir.path().join("G")).unwrap();
        std::fs::write(dir.path().join("G/new.md"), "pear").unwrap();
        std::fs::write(dir.path().join("a.md"), "changed on disk").unwrap();
        let replies = w.run(vec![
            Job::Reread(vec![p("G"), p("gone")]),
            search(1, 1, "pear"),
            search(2, 1, "apple"),
        ]);
        // Only what is under the paths is read: a.md keeps the fill's text.
        assert_eq!(
            answers(&replies),
            [(1, 1, vec!["G/new.md".into()]), (2, 1, vec!["a.md".into()])]
        );
    }

    #[test]
    fn the_service_tracks_the_newest_question_and_the_current_fill() {
        let (mut s, rx) = SearchService::detached();
        let jobs = |rx: &mpsc::Receiver<Job>| -> Vec<String> {
            rx.try_iter()
                .map(|j| match j {
                    Job::Fill { fill, .. } => format!("fill {fill}"),
                    Job::Op(_) => "op".into(),
                    Job::Reread(p) => format!("reread {p:?}"),
                    Job::Search { generation, .. } => format!("search {generation}"),
                    Job::Tagged { generation, .. } => format!("tagged {generation}"),
                })
                .collect()
        };
        s.fill(p("/v"), vec![p("a.md")]);
        s.op(&IndexOp::Rename(p("d"), p("e")));
        assert!(!s.ask(search(1, 1, "x")));
        assert!(!s.ask(search(1, 2, "x")));
        assert_eq!(jobs(&rx), ["fill 1", "op", "search 1", "search 2"]);
        // A rescan's fill makes the first one stale, and reads everything
        // afresh: the first fill's renames are forgotten.
        s.fill(p("/v"), vec![]);
        assert!(s.filled(1).is_none());
        s.op(&IndexOp::Rename(p("f"), p("g")));
        assert!(s.filled(2).is_some());
        assert_eq!(jobs(&rx), ["fill 2", "op", r#"reread ["g"]"#]);
        assert!(s.ask(search(1, 3, "x")));
        s.op(&IndexOp::Rename(p("h"), p("i")));
        assert!(s.filled(2).is_some());
        assert_eq!(jobs(&rx), ["search 3", "op"], "only renames during a fill");
        s.wait_for_index(WinId(2), 5, "t");
        assert_eq!(s.take_waiting(), [(WinId(2), 5, "t".to_string())]);
        assert!(s.take_waiting().is_empty());
        s.forget(WinId(1));
    }
}
