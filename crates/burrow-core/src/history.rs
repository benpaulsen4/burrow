//! A window's Back and Forward stacks (NAV-07): pure, so the rules are tested
//! without a window.

use std::path::{Path, PathBuf};

use crate::vault::watch::remap;

/// What showing a history entry came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The note is on screen now.
    Shown,
    /// The note no longer exists: the entry is dropped and the next is tried.
    Gone,
    /// The note can't show here now (another window has it): the entry is
    /// kept, in place, and the next is tried.
    Skip,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct History {
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
}

impl History {
    /// The window moved on from `from` to a note of its own choosing: `from`
    /// becomes the Back entry, and Forward is forgotten.
    pub fn visit(&mut self, from: Option<&Path>) {
        self.back.extend(from.map(Path::to_path_buf));
        self.forward.clear();
    }

    /// Back to the newest entry `try_show` says is `Shown`; `current` (if the
    /// window has a note) joins Forward. False if nothing showed, and then
    /// nothing changed except that `Gone` entries are dropped.
    pub fn back(&mut self, current: Option<&Path>, try_show: impl FnMut(&Path) -> Step) -> bool {
        go(&mut self.back, &mut self.forward, current, try_show)
    }

    /// As `back`, the other way.
    pub fn forward(&mut self, current: Option<&Path>, try_show: impl FnMut(&Path) -> Step) -> bool {
        go(&mut self.forward, &mut self.back, current, try_show)
    }

    /// Whether `back` (or `forward`) would show anything: some entry in that
    /// direction, is a candidate. Lets the caller
    /// decide before it saves the note or asks anything.
    pub fn target(&self, back: bool, is_candidate: impl Fn(&Path) -> bool) -> bool {
        let stack = if back { &self.back } else { &self.forward };
        stack.iter().any(|p| is_candidate(p))
    }

    /// Notes and folders were renamed, all at once (`watch::remap`).
    pub fn rename(&mut self, renames: &[(PathBuf, PathBuf)]) {
        for p in self.back.iter_mut().chain(self.forward.iter_mut()) {
            *p = remap(p, renames);
        }
    }

    /// The note was deleted: it leaves both stacks.
    pub fn remove(&mut self, gone: &Path) {
        self.back.retain(|p| p != gone);
        self.forward.retain(|p| p != gone);
    }
}

/// Walk `from` newest first. The entry that shows is popped, `current` goes
/// onto `to`, and so do the entries skipped on the way (after `current`, in
/// the order met), so the stacks still read in the order the notes were
/// visited.
fn go(
    from: &mut Vec<PathBuf>,
    to: &mut Vec<PathBuf>,
    current: Option<&Path>,
    mut try_show: impl FnMut(&Path) -> Step,
) -> bool {
    let mut skipped = Vec::new();
    let mut shown = false;
    while let Some(entry) = from.pop() {
        if Some(entry.as_path()) == current {
            continue; // a rename or a duplicate: already here
        }
        match try_show(&entry) {
            Step::Shown => {
                shown = true;
                break;
            }
            Step::Gone => {}
            Step::Skip => skipped.push(entry),
        }
    }
    if shown {
        to.extend(current.map(Path::to_path_buf));
        to.extend(skipped);
    } else {
        // Nothing moved: the skipped entries go back as they were.
        from.extend(skipped.into_iter().rev());
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    /// A history of `back` and `forward` (oldest first).
    fn hist(back: &[&str], forward: &[&str]) -> History {
        History {
            back: back.iter().map(|s| p(s)).collect(),
            forward: forward.iter().map(|s| p(s)).collect(),
        }
    }

    fn names(v: &[PathBuf]) -> Vec<&str> {
        v.iter().map(|p| p.to_str().unwrap()).collect()
    }

    #[test]
    fn visit_pushes_and_clears_forward() {
        let mut h = hist(&["a"], &["z"]);
        h.visit(Some(Path::new("b")));
        assert_eq!(names(&h.back), ["a", "b"]);
        assert!(h.forward.is_empty());
        h.visit(None);
        assert_eq!(names(&h.back), ["a", "b"]);
    }

    #[test]
    fn back_and_forward_walk_the_stacks() {
        let mut h = hist(&["a", "b"], &[]);
        assert!(h.back(Some(Path::new("c")), |_| Step::Shown));
        assert_eq!((names(&h.back), names(&h.forward)), (vec!["a"], vec!["c"]));
        assert!(h.back(Some(Path::new("b")), |_| Step::Shown));
        assert!(!h.back(Some(Path::new("a")), |_| panic!("empty")));
        assert!(h.forward(Some(Path::new("a")), |e| {
            assert_eq!(e, Path::new("b"));
            Step::Shown
        }));
        assert_eq!((names(&h.back), names(&h.forward)), (vec!["a"], vec!["c"]));
    }

    #[test]
    fn gone_notes_are_dropped_and_passed() {
        let mut h = hist(&["a", "gone", "gone2"], &[]);
        let mut tried = Vec::new();
        assert!(h.back(Some(Path::new("c")), |e| {
            tried.push(e.to_path_buf());
            if e == Path::new("a") {
                Step::Shown
            } else {
                Step::Gone
            }
        }));
        assert_eq!(names(&tried), ["gone2", "gone", "a"]);
        assert!(h.back.is_empty());
        assert_eq!(names(&h.forward), ["c"]);
    }

    #[test]
    fn all_gone_empties_the_stack_and_changes_nothing_else() {
        let mut h = hist(&["x", "y"], &["f"]);
        assert!(!h.back(Some(Path::new("c")), |_| Step::Gone));
        assert!(h.back.is_empty());
        assert_eq!(names(&h.forward), ["f"]);
    }

    #[test]
    fn busy_notes_are_skipped_but_kept_in_order() {
        // visited a, c, b, then d is open.
        let mut h = hist(&["a", "c", "b"], &[]);
        assert!(h.back(Some(Path::new("d")), |e| {
            if e == Path::new("a") {
                Step::Shown
            } else {
                Step::Skip
            }
        }));
        assert!(h.back.is_empty());
        // Forward from a: c, then b, then d.
        assert_eq!(names(&h.forward), ["d", "b", "c"]);
        let mut order = Vec::new();
        let mut here = p("a");
        while h.forward(Some(&here), |e| {
            order.push(e.to_path_buf());
            Step::Shown
        }) {
            here = order.last().unwrap().clone();
        }
        assert_eq!(names(&order), ["c", "b", "d"]);
    }

    #[test]
    fn nothing_shown_restores_skipped_entries() {
        let mut h = hist(&["a", "b"], &["f"]);
        assert!(!h.back(Some(Path::new("c")), |_| Step::Skip));
        assert_eq!(names(&h.back), ["a", "b"]);
        assert_eq!(names(&h.forward), ["f"]);
    }

    #[test]
    fn the_current_note_is_not_a_destination() {
        let mut h = hist(&["a", "c"], &[]);
        assert!(h.back(Some(Path::new("c")), |e| {
            assert_eq!(e, Path::new("a"));
            Step::Shown
        }));
        assert_eq!(names(&h.forward), ["c"]);
    }

    #[test]
    fn rename_follows_notes_and_folders() {
        let mut h = hist(&["A/x.md", "AB/y.md"], &["A"]);
        h.rename(&[(p("A"), p("Z/Q"))]);
        assert_eq!(names(&h.back), ["Z/Q/x.md", "AB/y.md"]);
        assert_eq!(names(&h.forward), ["Z/Q"]);
    }

    #[test]
    fn rename_batch_is_simultaneous() {
        let mut h = hist(&["a.md", "b.md", "c.md"], &[]);
        h.rename(&[(p("a.md"), p("b.md")), (p("b.md"), p("a.md"))]);
        assert_eq!(names(&h.back), ["b.md", "a.md", "c.md"]);
    }

    #[test]
    fn remove_leaves_both_stacks() {
        let mut h = hist(&["a", "b", "a"], &["a", "c"]);
        h.remove(Path::new("a"));
        assert_eq!((names(&h.back), names(&h.forward)), (vec!["b"], vec!["c"]));
    }

    #[test]
    fn target_is_false_for_an_empty_stack() {
        let h = hist(&[], &[]);
        assert!(!h.target(true, |_| true));
        assert!(!h.target(false, |_| true));
    }

    #[test]
    fn target_is_false_when_all_are_gone_or_busy() {
        let h = hist(&["a", "b"], &["c"]);
        assert!(!h.target(true, |_| false));
        assert!(!h.target(false, |_| false));
        assert!(!h.target(true, |e| e == Path::new("c")), "wrong stack");
    }

    #[test]
    fn target_is_true_for_a_mix_and_skips_the_current_note() {
        let h = hist(&["a", "gone", "busy"], &["a"]);
        assert!(h.target(true, |e| e == Path::new("a")));
        assert!(h.target(false, |e| e == Path::new("a")));
        let h = hist(&["a"], &[]);
        assert!(!h.target(true, |_| false));
    }

    #[test]
    fn forward_skips_busy_and_keeps_them_in_order() {
        // visited a (now here), then b, c, d; Forward from a with b busy.
        let mut h = hist(&[], &["d", "c", "b"]);
        assert!(h.forward(Some(Path::new("a")), |e| {
            if e == Path::new("b") {
                Step::Skip
            } else {
                Step::Shown
            }
        }));
        // c is here now: back reads a, b (in visit order), forward d.
        assert_eq!(names(&h.back), ["a", "b"]);
        assert_eq!(names(&h.forward), ["d"]);
    }
}
