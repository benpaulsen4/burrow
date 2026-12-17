//! YAML aliases can't make reading front matter costly (PROP-06): a node
//! aliased many times costs no more than its id. Its own binary, and the
//! count is per thread, so the allocator counts only the test's own reads
//! while the tests run in parallel.

use burrow_core::frontmatter::{self, Parsed};
use burrow_core::index::front::{self, Front};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    // Const-initialised with no destructor, so the allocator can use it.
    static ALLOCATED: Cell<usize> = const { Cell::new(0) };
}

fn count(bytes: usize) {
    // During thread teardown the slot may be gone; those bytes aren't a test's.
    let _ = ALLOCATED.try_with(|n| n.set(n.get() + bytes));
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Bytes this thread allocated while running `f`, in total (not at the peak).
fn allocated<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = ALLOCATED.with(Cell::get);
    let out = f();
    (out, ALLOCATED.with(Cell::get) - before)
}

#[test]
fn aliases_cost_no_more_than_the_text() {
    let items = vec!["x"; 10_000].join(",");
    let aliases = vec!["*a"; 15_000].join(",");
    let notes = [
        // A list of n items aliased m times, under any key and as tags.
        format!("---\na: &a [{items}]\nb: [{aliases}]\n---\n"),
        format!("---\na: &a [{items}]\ntags: [{aliases}]\n---\n"),
        // A big scalar aliased many times.
        format!(
            "---\na: &a {}\nb: [{}]\n---\n",
            "x".repeat(30_000),
            vec!["*a"; 10_000].join(",")
        ),
        format!(
            "---\na: &a {}\naliases: [{}]\n---\n",
            "x".repeat(30_000),
            vec!["*a"; 10_000].join(",")
        ),
    ];
    // A plain list as long as any of them, under the size cap.
    let plain = format!("---\nb: [{}]\n---\n", vec!["x"; 32_510].join(","));
    let (_, plain_parse) = allocated(|| frontmatter::parse(&plain));
    let (_, plain_read) = allocated(|| front::read(&plain));
    for text in &notes {
        assert!(text.len() <= plain.len(), "no longer than the plain note");
        let (parsed, bytes) = allocated(|| frontmatter::parse(text));
        assert!(matches!(parsed, Parsed::Block(_)), "the properties read");
        assert!(
            bytes < 2 * plain_parse,
            "parse allocated {bytes} bytes, a plain note {plain_parse}"
        );
        let (f, bytes) = allocated(|| front::read(text));
        assert_eq!(
            f,
            Front::default(),
            "past the budget, the index gets nothing"
        );
        assert!(
            bytes < 2 * plain_read,
            "read allocated {bytes} bytes, a plain note {plain_read}"
        );
    }
}

/// Once the expanded tags and aliases pass the 1 MiB cap, later entries
/// build no strings: a note with a thousand more of them allocates only
/// a little more than the note that crosses the cap, not 30 KB each.
#[test]
fn nothing_is_built_once_past_the_index_cap() {
    let head = format!(
        "---\na: &a {}\ntags: [{}]\n",
        "x".repeat(30_000),
        vec!["*a"; 40].join(",")
    );
    let crossing = format!("{head}---\n");
    let more = format!("{head}{}---\n", "aliases: *a\n".repeat(1_000));
    let (_, base) = allocated(|| front::read(&crossing));
    let (f, bytes) = allocated(|| front::read(&more));
    assert_eq!(f, Front::default(), "past the cap, the index gets nothing");
    assert!(
        bytes < 3 * base,
        "read allocated {bytes} bytes, the note that crosses the cap {base}"
    );
}
