//! Fixtures shared by the vault service's tests.

use super::*;

/// The one place a test vault is opened.
pub(crate) fn vault_in(dir: &Path) -> Vault {
    Vault::open(dir.to_path_buf(), crate::settings::in_memory()).unwrap()
}

/// Write `text` to `rel` under `root`, making the folders it needs.
pub(crate) fn write(root: &Path, rel: &str, text: &str) -> PathBuf {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

/// A vault of `files` (relative path, text), opened and not yet indexed.
pub(crate) fn vault_of(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    for (rel, text) in files {
        write(dir.path(), rel, text);
    }
    let v = vault_in(dir.path());
    (dir, v)
}

/// `vault_of`, with the index build finished.
pub(crate) fn built_vault_of(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
    let (dir, v) = vault_of(files);
    finish_build(&v);
    (dir, v)
}

/// Stand in for the worker: the index of what is on disk now, delivered
/// as the build in flight.
pub(crate) fn finish_build(v: &Vault) {
    let files: Vec<PathBuf> = vault::scan(&v.root())
        .unwrap()
        .into_iter()
        .filter(|e| e.kind != EntryKind::Folder)
        .map(|e| e.path)
        .collect();
    finish_build_of(v, &files);
}

/// `finish_build` for a file list taken earlier than the disk is now.
pub(crate) fn finish_build_of(v: &Vault, files: &[PathBuf]) {
    let build = v.0.borrow().index.current();
    let ix = Index::build(&v.root(), files);
    let auto = v.0.borrow().state.auto_titled.clone();
    let fixes = vix::fixed_by_links(&ix, &auto);
    v.index_msg(IndexMsg::Built {
        build,
        result: Some(Box::new((ix, fixes, Duration::ZERO))),
    });
}

pub(crate) fn links_of(v: &Vault, rel: &str) -> Vec<String> {
    v.with_index(|ix| {
        ix.note(Path::new(rel))
            .map(|n| n.links.iter().map(|l| l.target.clone()).collect())
            .unwrap_or_default()
    })
    .unwrap()
}

pub(crate) fn sent(v: &Vault) -> Vec<(WinId, String)> {
    std::mem::take(&mut v.0.borrow_mut().sent)
}

pub(crate) fn present(path: &str, is_dir: bool) -> Change {
    Change::Present {
        path: path.into(),
        is_dir,
    }
}

pub(crate) fn note_paths(v: &Vault) -> Vec<String> {
    v.notes()
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

pub(crate) fn backlinked(v: &Vault, rel: &str) -> bool {
    v.with_index(|ix| ix.has_backlinks(Path::new(rel))).unwrap()
}

/// Stands in for the search worker's thread: the jobs wait in `jobs`
/// until `pump` runs them through a real `Worker`.
pub(crate) struct Searcher {
    jobs: std::sync::mpsc::Receiver<Job>,
    worker: crate::app::search_service::Worker,
}

impl Searcher {
    /// Run everything queued as one batch; the replies are not given
    /// to the vault yet.
    pub(crate) fn run(&mut self) -> Vec<Reply> {
        let batch: Vec<Job> = self.jobs.try_iter().collect();
        if batch.is_empty() {
            return Vec::new();
        }
        self.worker.run(batch)
    }

    /// Run everything queued and hand the replies to the vault, until
    /// nothing more is queued (a fill's replies can queue reads).
    pub(crate) fn pump(&mut self, v: &Vault) {
        loop {
            let replies = self.run();
            if replies.is_empty() && self.jobs.try_iter().next().is_none() {
                return;
            }
            for r in replies {
                v.search_reply(r);
            }
        }
    }
}

/// `start_indexing`'s search half, with no thread: the fill is queued.
pub(crate) fn start_search(v: &Vault) -> Searcher {
    let (s, jobs) = SearchService::detached();
    v.0.borrow_mut().search = Some(s);
    v.begin_fill();
    Searcher {
        jobs,
        worker: Default::default(),
    }
}

/// The `Found` messages sent since the last call: `(window, what)`,
/// where what is `"indexing <gen>"`, `"search <gen>: <paths>"` or
/// `"tagged <gen>: <path:title:lines>"`.
pub(crate) fn found(v: &Vault) -> Vec<(u32, String)> {
    let found = std::mem::take(&mut v.0.borrow_mut().found);
    found
        .into_iter()
        .map(|(w, f)| {
            let what = match f {
                Found::Indexing { generation } => format!("indexing {generation}"),
                Found::Search {
                    generation,
                    results,
                    ..
                } => {
                    let paths: Vec<String> = results
                        .notes
                        .iter()
                        .map(|n| n.path.to_string_lossy().into_owned())
                        .collect();
                    format!("search {generation}: {}", paths.join(" "))
                }
                Found::Tagged {
                    generation, notes, ..
                } => {
                    let notes: Vec<String> = notes
                        .iter()
                        .map(|(p, t, lines)| {
                            let lines: Vec<String> =
                                lines.iter().map(|l| l.line.to_string()).collect();
                            format!("{}:{t}:{}", p.display(), lines.join(","))
                        })
                        .collect();
                    format!("tagged {generation}: {}", notes.join(" "))
                }
            };
            (w.0, what)
        })
        .collect()
}
