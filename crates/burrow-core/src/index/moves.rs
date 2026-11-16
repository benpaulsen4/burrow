//! Planning a move or rename (NOTE-04, NOTE-05, NOTE-06): which notes need
//! their links looked at, and what the catalog looks like afterwards. Pure:
//! the caller reads the notes, runs [`rewrite`](crate::links::rewrite::rewrite)
//! and writes.

use super::Index;
use crate::links::Catalog;
use crate::links::rewrite::Moves;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// What a set of moves touches.
#[derive(Clone, Debug)]
pub struct MovePlan {
    /// Every file the moves carry (a folder's files included), where it is
    /// now.
    pub moved: Vec<PathBuf>,
    /// The catalog once the moves have happened (aliases follow their
    /// notes).
    pub after: Catalog,
    /// The notes whose links might need rewriting, where they are now, in
    /// path order:
    /// - notes that link to a moved file (`Index::linking_notes`)
    /// - notes with a link that a moved name could capture
    ///   (`Index::linking_by_names`, Ben, 2026-11-15)
    /// - moved notes that have links of their own (NOTE-06)
    pub affected: Vec<PathBuf>,
}

impl Index {
    /// Plan `moves` against the index as it is. The index knows the notes as
    /// last read, so a caller whose buffers hold newer text (an open note's
    /// unsaved link) adds those notes to `affected` itself.
    pub fn plan_move(&self, moves: &Moves) -> MovePlan {
        let before = self.catalog();
        let moved: Vec<PathBuf> = before
            .files()
            .filter(|f| moves.map(f).is_some())
            .map(PathBuf::from)
            .collect();
        let mut after = before.clone();
        for f in &moved {
            after.remove(f);
        }
        for f in &moved {
            let Some(to) = moves.map(f) else { continue };
            after.insert(to.clone());
            if let Some(info) = self.note(f) {
                after.set_aliases(&to, info.aliases.clone());
            }
        }
        let mut affected: BTreeSet<PathBuf> = BTreeSet::new();
        affected.extend(self.linking_notes(&moved));
        affected.extend(self.linking_by_names(&moves.new_names(&after)));
        affected.extend(
            moved
                .iter()
                .filter(|f| self.note(f).is_some_and(|n| !n.links.is_empty()))
                .cloned(),
        );
        MovePlan {
            moved,
            after,
            affected: affected.into_iter().collect(),
        }
    }
}
