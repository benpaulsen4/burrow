//! NOTE-04, NOTE-05, NOTE-06: rename or move one note or folder, and keep
//! every link pointing where it did. Every path that renames or moves
//! (the title field, the folder popover, Move To…, drag and drop) goes
//! through [`Vault::move_item`], and Undo through [`Vault::undo_move`].
//!
//! How it divides the work (Task 9, decisions in spec §20):
//! - **Closed notes** (not in any window) are written by one
//!   `fs::apply_batch` together with the rename: all or nothing. Each write
//!   carries the hash of the bytes its edits were computed on, so a file
//!   changed from outside in between is never overwritten (FILE-02).
//! - **Open notes** are never in the batch: their buffer is the truth, and
//!   the autosave writes them (NOTE-05). Their edits go into the buffer
//!   *after* the batch succeeded, as one undo step each, so a failed batch
//!   leaves every buffer untouched and nothing needs undoing.
//! - **Nothing is written that did not change** (FILE-03): `rewrite` returns
//!   no edits for a link that is still right, and a note with no edits is not
//!   in the batch.

use super::*;
use crate::i18n::{gettext, gettext_f, ngettext_f};
use burrow_core::fs::{BatchError, BatchRename, BatchWrite, apply_batch};
use burrow_core::links::rewrite::{Edit, Moves, apply, revert, rewrite};
use burrow_core::vault::LARGE_NOTE_BYTES;

/// What a successful move did.
#[derive(Debug)]
pub struct MoveOutcome {
    /// How many notes had links rewritten (E2's N).
    pub updated: usize,
    /// What Undo needs; `None` when nothing was rewritten (no toast).
    pub undo: Option<MoveUndo>,
}

/// Everything `Vault::undo_move` needs to take a move back.
#[derive(Clone, Debug)]
pub struct MoveUndo {
    from: PathBuf,
    to: PathBuf,
    /// For each rewritten note, where it was before the move and the edits
    /// made to its text.
    edits: Vec<(PathBuf, Vec<Edit>)>,
}

/// Why a move was refused or failed. Whatever the variant, nothing has
/// changed on disk (or `Links { unrestored: true }` says what might have).
#[derive(Debug)]
pub enum MoveError {
    /// The source is missing, or the target is inside the source, or the
    /// target's folder doesn't exist.
    Invalid,
    /// Something with that name (in any case) is already at the target.
    Taken,
    /// The index isn't built yet, so the links that need rewriting aren't
    /// known. Moving without it would break them.
    Indexing,
    /// The rename itself failed.
    Rename(io::Error),
    /// A note's links couldn't be written (or the note changed on disk since
    /// it was read): the rename was reverted too. `unrestored` is true when
    /// the batch's own rollback failed for some file.
    Links { name: String, unrestored: bool },
}

/// Where a candidate note's text comes from.
enum Source {
    /// In a window: the buffer is the truth, and the autosave writes it.
    Open(PaneSlot),
    /// Not open: the file, with the hash of the bytes read.
    Closed(ContentHash),
}

/// One note whose links change.
struct Job {
    /// Where the note is before this operation's rename.
    path: PathBuf,
    text: String,
    edits: Vec<Edit>,
    source: Source,
}

fn stem_of(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The toast for a failed move or rename. `what` is the moved item's name;
/// `verb` says which ("rename", "move", "undo" … as a finished sentence).
pub fn failure_text(e: &MoveError, what: &str, rename: bool) -> String {
    match e {
        MoveError::Links { name, unrestored } => {
            let base = gettext_f("Couldn't update links in “{name}”", &[("name", name)]);
            if *unrestored {
                // Honest: the rollback itself failed, so some files may hold
                // the new links without the rename, or the reverse.
                format!("{base}. {}", gettext("The vault may be partly changed."))
            } else {
                base
            }
        }
        MoveError::Indexing => gettext("Burrow is still reading the vault. Try again in a moment."),
        MoveError::Taken => gettext("An item with this name already exists there"),
        MoveError::Invalid => gettext_f("Couldn't move “{name}” there", &[("name", what)]),
        MoveError::Rename(_) if rename => gettext_f("Couldn't rename “{name}”", &[("name", what)]),
        MoveError::Rename(_) => gettext_f("Couldn't move “{name}”", &[("name", what)]),
    }
}

/// The toast after Undo, or none: how many notes were left as they are.
pub fn skipped_text(skipped: usize) -> Option<String> {
    (skipped > 0).then(|| {
        ngettext_f(
            "Undone. Links in {n} note had changed since, so they were left as they are.",
            "Undone. Links in {n} notes had changed since, so they were left as they are.",
            skipped as u32,
            &[("n", &skipped.to_string())],
        )
    })
}

/// The text E2 shows.
pub fn updated_text(n: usize) -> String {
    ngettext_f(
        "Updated links in {n} note",
        "Updated links in {n} notes",
        n as u32,
        &[("n", &n.to_string())],
    )
}

impl Vault {
    /// Move or rename `from` (a note or a folder) to `to`, both vault-relative
    /// and `to` the item's full new path. Rewrites links (NOTE-05, NOTE-06):
    /// see the module docs. On `Ok` the tree, claims, history, `state.json`,
    /// index and windows follow, and the caller shows E2's toast for
    /// `updated > 0`. On `Err` nothing has changed.
    pub fn move_item(&self, from: &Path, to: &Path) -> Result<MoveOutcome, MoveError> {
        self.check_move(from, to)?;
        let moves = Moves::new(vec![(from.to_path_buf(), to.to_path_buf())]);
        // While the index builds the links aren't known: refuse rather than
        // break them. If the worker failed there are none to know, and the
        // rename goes ahead (links are not rewritten; §20).
        let status = self.index_status();
        if status == Status::Building {
            return Err(MoveError::Indexing);
        }
        let mut jobs = Vec::new();
        if status == Status::Ready {
            let (plan, before) = self
                .with_index(|ix| (ix.plan_move(&moves), ix.catalog().clone()))
                .ok_or(MoveError::Indexing)?;
            // An open note's buffer can hold a link the index hasn't seen
            // (typed, not yet saved): look at every open note too.
            let mut candidates: BTreeSet<PathBuf> = plan.affected.iter().cloned().collect();
            let open: Vec<PathBuf> = self.claimed().into_iter().map(|(_, n)| n).collect();
            candidates.extend(open);
            for path in candidates {
                let required = plan.affected.contains(&path);
                let Some((text, source)) = self.text_of(&path, required)? else {
                    continue;
                };
                let edits = rewrite(&text, &path, &moves, &before, &plan.after);
                if !edits.is_empty() {
                    jobs.push(Job {
                        path,
                        text,
                        edits,
                        source,
                    });
                }
            }
        }
        let undo = MoveUndo {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            edits: jobs
                .iter()
                .map(|j| (j.path.clone(), j.edits.clone()))
                .collect(),
        };
        let updated = jobs.len();
        self.run_move(&moves, jobs)?;
        Ok(MoveOutcome {
            updated,
            undo: (updated > 0).then_some(undo),
        })
    }

    /// E2's Undo: the inverse rename, and the inverse of each rewrite applied
    /// to the notes' *current* text, so later edits survive. A note whose
    /// rewritten links no longer read as they did is skipped; the count comes
    /// back so the caller can say so.
    pub fn undo_move(&self, undo: &MoveUndo) -> Result<usize, MoveError> {
        self.check_move(&undo.to, &undo.from)?;
        let forward = Moves::new(vec![(undo.from.clone(), undo.to.clone())]);
        let back = forward.inverse();
        let mut jobs = Vec::new();
        let mut skipped = 0;
        for (before, edits) in &undo.edits {
            // Where the note is now.
            let path = forward.map(before).unwrap_or_else(|| before.clone());
            let Some((text, source)) = self.text_of(&path, true)? else {
                skipped += 1;
                continue;
            };
            match revert(&text, edits) {
                Some(rev) if !rev.is_empty() => jobs.push(Job {
                    path,
                    text,
                    edits: rev,
                    source,
                }),
                Some(_) => {}
                None => skipped += 1,
            }
        }
        self.run_move(&back, jobs)?;
        Ok(skipped)
    }

    /// NAV-02: the link to the note at `rel`, brackets and all, written as
    /// LINK-06 says from the vault root: the shortest name that is
    /// unambiguous, else the vault path. Until the index is built the vault
    /// path (always unambiguous) stands in.
    pub fn link_text(&self, rel: &Path) -> String {
        let text = self
            .with_index(|ix| ix.catalog().wiki_text(Path::new(""), rel))
            .unwrap_or_else(|| rel.with_extension("").to_string_lossy().into_owned());
        format!("[[{text}]]")
    }

    /// The refusals that need no index.
    fn check_move(&self, from: &Path, to: &Path) -> Result<(), MoveError> {
        let root = self.root();
        if from == to
            || from.as_os_str().is_empty()
            || to.as_os_str().is_empty()
            || to.starts_with(from)
            || std::fs::symlink_metadata(root.join(from)).is_err()
        {
            return Err(MoveError::Invalid);
        }
        let dir = root.join(to.parent().unwrap_or(Path::new("")));
        if !dir.is_dir() {
            return Err(MoveError::Invalid);
        }
        // Any case, as NOTE-04 says; the item's own name differing only in
        // case is a rename, not a clash.
        let want = to.file_name().map(|n| n.to_string_lossy().to_lowercase());
        let taken = std::fs::read_dir(&dir)
            .map_err(MoveError::Rename)?
            .filter_map(Result::ok)
            .any(|e| {
                e.path() != root.join(from)
                    && Some(e.file_name().to_string_lossy().to_lowercase()) == want
            });
        if taken {
            return Err(MoveError::Taken);
        }
        Ok(())
    }

    /// A candidate note's text: its buffer if a window has it, else the file.
    /// `None` skips the note (gone, not text Burrow edits, or an open note
    /// that has nothing to rewrite). `required` is true for a note the index
    /// says links to the move: one that can't be read or whose window can't
    /// take the edit fails the move, since its links would be left broken.
    fn text_of(&self, path: &Path, required: bool) -> Result<Option<(String, Source)>, MoveError> {
        let fail = || MoveError::Links {
            name: stem_of(path),
            unrestored: false,
        };
        let slot = {
            let b = self.0.borrow();
            b.claims
                .owner(path)
                .and_then(|w| b.windows.get(&w))
                .map(|e| e.slot.clone())
        };
        if let Some(slot) = slot {
            // A note the pane hasn't loaded, or whose edits are stuck behind
            // a disk banner, can't take the rewrite.
            let text = {
                let pane = slot.borrow();
                pane.as_ref().filter(|p| !p.is_stuck()).and_then(Pane::text)
            };
            return match text {
                Some(text) => Ok(Some((text, Source::Open(slot)))),
                None if required => Err(fail()),
                None => Ok(None),
            };
        }
        let full = self.root().join(path);
        let bytes = match std::fs::read(&full) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return if required { Err(fail()) } else { Ok(None) },
        };
        if bytes.len() as u64 > LARGE_NOTE_BYTES {
            return Ok(None);
        }
        let hash = content_hash(&bytes);
        // Burrow never rewrites a file that isn't valid UTF-8 text (FILE-01).
        Ok(String::from_utf8(bytes)
            .ok()
            .filter(|t| !t.contains('\0'))
            .map(|t| (t, Source::Closed(hash))))
    }

    /// Do it: the batch, then everything that follows from it.
    fn run_move(&self, moves: &Moves, jobs: Vec<Job>) -> Result<(), MoveError> {
        let root = self.root();
        let (from, to) = moves.pairs().first().cloned().ok_or(MoveError::Invalid)?;
        let writes: Vec<BatchWrite> = jobs
            .iter()
            .filter_map(|j| match j.source {
                Source::Closed(hash) => Some(BatchWrite {
                    path: root.join(&j.path),
                    contents: apply(&j.text, &j.edits),
                    expected: Some(hash),
                }),
                Source::Open(_) => None,
            })
            .collect();
        let renames = [BatchRename {
            from: root.join(&from),
            to: root.join(&to),
        }];
        if let Err(e) = apply_batch(&writes, &renames) {
            let name_of = |p: &Path| stem_of(p.strip_prefix(&root).unwrap_or(p));
            return Err(match e {
                BatchError::Write {
                    path, unrestored, ..
                }
                | BatchError::Conflict { path, unrestored } => MoveError::Links {
                    name: name_of(&path),
                    unrestored: !unrestored.is_empty(),
                },
                BatchError::Rename {
                    error, unrestored, ..
                } => {
                    if !unrestored.is_empty() {
                        MoveError::Links {
                            name: stem_of(&from),
                            unrestored: true,
                        }
                    } else if error.kind() == io::ErrorKind::AlreadyExists {
                        MoveError::Taken
                    } else {
                        MoveError::Rename(error)
                    }
                }
            });
        }
        // The disk is done. The rest is Burrow's own bookkeeping.
        self.path_renamed(&from, &to);
        for j in &jobs {
            let now = moves.map(&j.path).unwrap_or_else(|| j.path.clone());
            let text = apply(&j.text, &j.edits);
            match &j.source {
                Source::Closed(_) => {
                    // Before the watcher sees the write (VLT-08).
                    self.note_written(&now, content_hash(text.as_bytes()));
                    self.note_saved(&now, &text);
                }
                Source::Open(slot) => {
                    let edits: Vec<(std::ops::Range<usize>, String)> = j
                        .edits
                        .iter()
                        .map(|e| (e.range.clone(), e.new.clone()))
                        .collect();
                    let done = slot
                        .borrow()
                        .as_ref()
                        .is_some_and(|p| p.apply_link_edits(&j.text, &edits));
                    if done {
                        // The index follows the buffer now; the autosave
                        // writes the same text a moment later.
                        self.index_changed(vec![IndexOp::Update(now, text)]);
                    } else {
                        eprintln!(
                            "burrow: the open note {} changed under the rewrite",
                            j.path.display()
                        );
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests_support::*;
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn read(v: &Vault, rel: &str) -> String {
        std::fs::read_to_string(v.root().join(rel)).unwrap()
    }

    /// A vault of `files`, index built.
    fn vault_of(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        for (p, t) in files {
            write(dir.path(), p, t);
        }
        let v = vault_in(dir.path());
        finish_build(&v);
        (dir, v)
    }

    #[test]
    fn a_rename_rewrites_the_notes_that_link_and_only_those() {
        let (_d, v) = vault_of(&[
            ("A.md", "See [[Old]] and [x](Old.md).\n"),
            ("B.md", "Nothing here.\n"),
            ("Old.md", "# Old\n"),
        ]);
        let b_mtime = std::fs::metadata(v.root().join("B.md"))
            .unwrap()
            .modified()
            .unwrap();
        let out = v
            .move_item(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        assert_eq!(out.updated, 1);
        assert_eq!(read(&v, "A.md"), "See [[New]] and [x](New.md).\n");
        assert!(v.root().join("New.md").is_file() && !v.root().join("Old.md").exists());
        // FILE-03: the note that didn't change wasn't touched.
        let after = std::fs::metadata(v.root().join("B.md"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(b_mtime, after);
        // The index follows: the link resolves, and A is backlinked.
        assert!(backlinked(&v, "New.md"));
    }

    #[test]
    fn a_move_that_changes_nothing_reports_zero_and_offers_no_undo() {
        let (_d, v) = vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", ""), ("Dir/x.md", "")]);
        // Moving into a folder: [[Old]] still resolves by name.
        let out = v
            .move_item(Path::new("Old.md"), Path::new("Dir/Old.md"))
            .unwrap();
        assert_eq!(out.updated, 0);
        assert!(out.undo.is_none());
        assert_eq!(read(&v, "A.md"), "[[Old]]\n");
    }

    #[test]
    fn a_folder_move_rewrites_what_changes_and_links_inside_it() {
        let (_d, v) = vault_of(&[
            ("F/Inner.md", "[[Out]] and [rel](../Out.md)\n"),
            ("Out.md", "[[Inner]]\n"),
            ("Other/Out.md", ""),
        ]);
        let out = v.move_item(Path::new("F"), Path::new("Other/F")).unwrap();
        // `[[Out]]` is an exact vault path and keeps meaning the root note;
        // the relative link must climb one folder more (NOTE-06).
        assert_eq!(out.updated, 1);
        assert_eq!(
            read(&v, "Other/F/Inner.md"),
            "[[Out]] and [rel](../../Out.md)\n"
        );
        assert_eq!(read(&v, "Out.md"), "[[Inner]]\n");
        assert!(!v.root().join("F").exists());
    }

    #[test]
    fn undo_puts_back_the_rename_and_the_links_but_keeps_later_edits() {
        let (_d, v) = vault_of(&[("A.md", "[[Old]] one\n"), ("Old.md", "x\n")]);
        let out = v
            .move_item(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        // The user edits A afterwards.
        write(&v.root(), "A.md", "[[New]] one\nand more\n");
        let skipped = v.undo_move(out.undo.as_ref().unwrap()).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(read(&v, "A.md"), "[[Old]] one\nand more\n");
        assert!(v.root().join("Old.md").is_file());
    }

    #[test]
    fn undo_skips_a_note_whose_links_changed_and_says_so() {
        let (_d, v) = vault_of(&[
            ("A.md", "[[Old]]\n"),
            ("B.md", "[[Old]]\n"),
            ("Old.md", "x\n"),
        ]);
        let out = v
            .move_item(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        assert_eq!(out.updated, 2);
        write(&v.root(), "A.md", "no link now\n");
        let skipped = v.undo_move(out.undo.as_ref().unwrap()).unwrap();
        assert_eq!(skipped, 1);
        assert_eq!(read(&v, "A.md"), "no link now\n");
        assert_eq!(read(&v, "B.md"), "[[Old]]\n");
        assert!(skipped_text(1).unwrap().contains("1 note"));
    }

    #[test]
    fn a_taken_name_is_refused_in_any_case_and_nothing_changes() {
        let (_d, v) = vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", ""), ("new.md", "mine\n")]);
        let e = v
            .move_item(Path::new("Old.md"), Path::new("New.md"))
            .unwrap_err();
        assert!(matches!(e, MoveError::Taken), "{e:?}");
        assert_eq!(read(&v, "A.md"), "[[Old]]\n");
        assert!(v.root().join("Old.md").is_file());
    }

    #[test]
    fn a_folder_into_itself_or_a_missing_folder_is_refused() {
        let (_d, v) = vault_of(&[("F/a.md", ""), ("F/G/b.md", "")]);
        for to in ["F/G/F", "F/F", "Nowhere/F"] {
            let e = v.move_item(Path::new("F"), Path::new(to)).unwrap_err();
            assert!(matches!(e, MoveError::Invalid), "{to}: {e:?}");
        }
    }

    #[test]
    fn while_the_index_builds_a_move_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "A.md", "[[Old]]");
        write(dir.path(), "Old.md", "");
        let v = vault_in(dir.path());
        let e = v
            .move_item(Path::new("Old.md"), Path::new("New.md"))
            .unwrap_err();
        assert!(matches!(e, MoveError::Indexing), "{e:?}");
        assert!(v.root().join("Old.md").is_file());
    }

    #[test]
    fn a_note_changed_on_disk_since_it_was_read_is_never_overwritten() {
        // Planning reads A, then an outside program changes it before the
        // batch: simulated by editing between `text_of` and `run_move`.
        let (_d, v) = vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", "")]);
        let moves = Moves::new(vec![("Old.md".into(), "New.md".into())]);
        let (plan, before) = v
            .with_index(|ix| (ix.plan_move(&moves), ix.catalog().clone()))
            .unwrap();
        let (text, source) = v.text_of(Path::new("A.md"), true).unwrap().unwrap();
        let edits = rewrite(&text, Path::new("A.md"), &moves, &before, &plan.after);
        write(&v.root(), "A.md", "[[Old]]\nsomeone else typed this\n");
        let e = v
            .run_move(
                &moves,
                vec![Job {
                    path: "A.md".into(),
                    text,
                    edits,
                    source,
                }],
            )
            .unwrap_err();
        assert!(
            matches!(&e, MoveError::Links { name, unrestored: false } if name == "A"),
            "{e:?}"
        );
        assert_eq!(read(&v, "A.md"), "[[Old]]\nsomeone else typed this\n");
        assert!(v.root().join("Old.md").is_file());
    }

    #[test]
    fn an_unwritable_linking_note_fails_the_move_and_reverts_everything() {
        let (_d, v) = vault_of(&[
            ("Ok.md", "[[Old]]\n"),
            ("Locked/L.md", "[[Old]]\n"),
            ("Old.md", "x\n"),
        ]);
        let locked = v.root().join("Locked");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(locked.join("probe"), "").is_ok() {
            // Running as root: the folder is writable regardless. The
            // container run covers this with BURROW_APP_UID.
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let e = v
            .move_item(Path::new("Old.md"), Path::new("New.md"))
            .unwrap_err();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            matches!(&e, MoveError::Links { name, unrestored: false } if name == "L"),
            "{e:?}"
        );
        // Everything is as it was: no rename, no partial rewrite, no litter.
        assert_eq!(read(&v, "Ok.md"), "[[Old]]\n");
        assert_eq!(read(&v, "Locked/L.md"), "[[Old]]\n");
        assert!(v.root().join("Old.md").is_file() && !v.root().join("New.md").exists());
        let litter: Vec<_> = std::fs::read_dir(v.root())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with(".burrow-"))
            .collect();
        assert!(litter.is_empty(), "{litter:?}");
        assert!(backlinked(&v, "Old.md"));
    }

    #[test]
    fn a_rename_the_disk_refuses_is_a_plain_rename_failure() {
        let (_d, v) = vault_of(&[("Locked/Old.md", "x\n"), ("A.md", "[[Old]]\n")]);
        let locked = v.root().join("Locked");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(locked.join("probe"), "").is_ok() {
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let e = v
            .move_item(Path::new("Locked/Old.md"), Path::new("Locked/New.md"))
            .unwrap_err();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(e, MoveError::Rename(_)), "{e:?}");
        assert_eq!(read(&v, "A.md"), "[[Old]]\n");
        assert_eq!(
            failure_text(&e, "Old", true),
            "Couldn't rename “Old”".to_string()
        );
    }

    #[test]
    fn burrows_own_rewrites_and_rename_are_not_outside_changes() {
        let (_d, v) = vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", "")]);
        v.move_item(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        // A was written by Burrow, and its hash is remembered under its path.
        assert!(v.is_own_write(Path::new("A.md")));
        // The watcher's report of the rename finds nothing new to do.
        assert!(!v.knows(Path::new("Old.md")) && v.knows(Path::new("New.md")));
    }

    #[test]
    fn a_copied_link_is_the_shortest_name_that_is_unambiguous() {
        let (_d, v) = vault_of(&[
            ("Homelab/NAS.md", ""),
            ("Work/Plan.md", ""),
            ("Work/Notes.md", ""),
            ("Journal/Notes.md", ""),
        ]);
        assert_eq!(v.link_text(Path::new("Homelab/NAS.md")), "[[NAS]]");
        assert_eq!(v.link_text(Path::new("Work/Notes.md")), "[[Work/Notes]]");
        // Before the index is built: the vault path.
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "A/B.md", "");
        let early = vault_in(dir.path());
        assert_eq!(early.link_text(Path::new("A/B.md")), "[[A/B]]");
    }

    #[test]
    fn failure_copy() {
        let e = MoveError::Links {
            name: "Plan".into(),
            unrestored: false,
        };
        assert_eq!(
            failure_text(&e, "x", true),
            "Couldn't update links in “Plan”"
        );
        let e = MoveError::Links {
            name: "Plan".into(),
            unrestored: true,
        };
        assert_eq!(
            failure_text(&e, "x", true),
            "Couldn't update links in “Plan”. The vault may be partly changed."
        );
        assert_eq!(updated_text(1), "Updated links in 1 note");
        assert_eq!(updated_text(3), "Updated links in 3 notes");
        assert!(skipped_text(0).is_none());
    }
}
