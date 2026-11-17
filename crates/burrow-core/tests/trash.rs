use burrow_core::trash::TrashQueue;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[test]
fn push_queues_with_a_delay_and_returns_new_ids() {
    let mut q = TrashQueue::default();
    let t0 = Instant::now();
    let (id1, committed) = q.push(p("a.md"), t0);
    assert!(committed.is_empty());
    assert!(q.hides(Path::new("a.md")));
    let (id2, _) = q.push(p("b.md"), t0);
    assert_ne!(id1, id2);
}

#[test]
fn a_new_deletion_commits_the_previous_ones() {
    let mut q = TrashQueue::default();
    let t0 = Instant::now();
    let (id1, _) = q.push(p("a.md"), t0);
    let (_, committed) = q.push(p("b.md"), t0 + Duration::from_secs(1));
    assert_eq!(committed.len(), 1);
    assert_eq!(committed[0].id, id1);
    assert_eq!(committed[0].path, p("a.md"));
    assert!(
        !q.hides(Path::new("a.md")),
        "committed items are not pending"
    );
    assert!(q.hides(Path::new("b.md")));
}

#[test]
fn undo_cancels_once() {
    let mut q = TrashQueue::default();
    let (id, _) = q.push(p("a.md"), Instant::now());
    let got = q.undo(id).unwrap();
    assert_eq!(got.path, p("a.md"));
    assert!(q.undo(id).is_none());
    assert!(!q.hides(Path::new("a.md")));
}

#[test]
fn due_returns_items_after_the_delay() {
    let mut q = TrashQueue::default();
    let t0 = Instant::now();
    q.push(p("a.md"), t0);
    assert!(
        q.due(t0 + TrashQueue::DELAY - Duration::from_millis(1))
            .is_empty()
    );
    let due = q.due(t0 + TrashQueue::DELAY);
    assert_eq!(due.len(), 1);
    assert!(q.due(t0 + TrashQueue::DELAY).is_empty(), "taken once");
    assert!(q.undo(due[0].id).is_none());
}

#[test]
fn creating_a_path_commits_a_conflicting_pending_trash() {
    let mut q = TrashQueue::default();
    q.push(p("Recipes"), Instant::now());
    assert!(q.take_conflicting(Path::new("Other.md")).is_empty());
    assert!(q.take_conflicting(Path::new("Recipes.md")).is_empty());
    let got = q.take_conflicting(Path::new("Recipes/Soup.md"));
    assert_eq!(got.len(), 1);
    assert!(!q.hides(Path::new("Recipes")));

    q.push(p("Gift ideas.md"), Instant::now());
    assert_eq!(q.take_conflicting(Path::new("Gift ideas.md")).len(), 1);
}

#[test]
fn drain_takes_everything() {
    let mut q = TrashQueue::default();
    let t0 = Instant::now();
    q.push(p("a.md"), t0);
    assert_eq!(q.drain().len(), 1);
    assert!(q.drain().is_empty());
}

#[test]
fn hides_the_path_and_everything_under_it() {
    let mut q = TrashQueue::default();
    q.push(p("Recipes"), Instant::now());
    assert!(q.hides(Path::new("Recipes")));
    assert!(q.hides(Path::new("Recipes/Soup.md")));
    assert!(
        !q.hides(Path::new("Recipes.md")),
        "not a string prefix match"
    );
    assert!(!q.hides(Path::new("Other/Recipes")));
}

#[test]
fn remap_follows_renames_and_moves() {
    let mut q = TrashQueue::default();
    q.push(p("Old/a.md"), Instant::now());
    q.remap(Path::new("Old"), Path::new("New/Old2"));
    assert!(q.hides(Path::new("New/Old2/a.md")));
    assert!(!q.hides(Path::new("Old/a.md")));
    q.remap(Path::new("Unrelated"), Path::new("X"));
    assert!(q.hides(Path::new("New/Old2/a.md")));
    q.remap(Path::new("New/Old2/a.md"), Path::new("b.md"));
    assert!(q.hides(Path::new("b.md")));
}

#[test]
fn conflicts_are_case_insensitive_like_note_04() {
    let mut q = TrashQueue::default();
    q.push(p("Gift ideas.md"), Instant::now());
    assert_eq!(q.take_conflicting(Path::new("gift ideas.md")).len(), 1);

    q.push(p("Recipes"), Instant::now());
    assert_eq!(q.take_conflicting(Path::new("RECIPES/Soup.md")).len(), 1);
}

#[test]
fn count_files_counts_every_file_below_a_folder() {
    use burrow_core::trash::count_files;
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path().join("Recipes");
    std::fs::create_dir_all(r.join("Soups/Cold")).unwrap();
    std::fs::create_dir_all(r.join("Empty")).unwrap();
    std::fs::write(r.join("Pie.md"), "x").unwrap();
    std::fs::write(r.join("photo.jpg"), "x").unwrap();
    std::fs::write(r.join(".hidden"), "x").unwrap();
    std::fs::write(r.join("Soups/Gazpacho.md"), "x").unwrap();
    std::fs::write(r.join("Soups/Cold/Vichyssoise.md"), "x").unwrap();
    assert_eq!(count_files(&r).unwrap(), 5, "notes, images and dotfiles");
    assert_eq!(count_files(&r.join("Empty")).unwrap(), 0);
    // A symlink is one file; the folder it points at is not entered.
    std::os::unix::fs::symlink(&r, r.join("loop")).unwrap();
    assert_eq!(count_files(&r).unwrap(), 6);
    assert!(count_files(&dir.path().join("missing")).is_err());
}

#[test]
fn remap_of_the_item_itself_leaves_no_trailing_slash() {
    let mut q = TrashQueue::default();
    q.push(p("a.md"), Instant::now());
    q.remap(Path::new("a.md"), Path::new("Z/b.md"));
    let left = q.drain();
    assert_eq!(left[0].path.as_os_str(), "Z/b.md");
    assert_eq!(left[0].path.to_str().unwrap(), "Z/b.md");
}
