//! Deep nesting and the stacks notes are read on (PERF-05, NAV-05).
//!
//! These live in their own test binary because a stack overflow aborts the
//! whole process: in the library's test binary it would take every other test
//! down with it, and this file is the one place that may crash.

use burrow_core::index::Index;
use burrow_core::search::{Corpus, Query};
use burrow_core::vault::{PARSER_STACK, read_all};
use std::fs;
use std::path::{Path, PathBuf};

/// Recurses `depth` frames of about 4 KiB each. A stand-in for the parser
/// walking a deeply nested note: 1,000 frames need about 4 MB, which is more
/// than the 2 MiB a spawned thread has by default and less than
/// `PARSER_STACK`.
#[inline(never)]
fn recurse(depth: usize) -> usize {
    let pad = [depth as u8; 4096];
    std::hint::black_box(&pad);
    if depth == 0 {
        0
    } else {
        1 + recurse(depth - 1)
    }
}

const FRAMES: usize = 1000;

#[test]
fn readers_run_on_parser_sized_stacks() {
    const { assert!(PARSER_STACK >= 8 << 20) };
    let list = [PathBuf::from("a.md"), PathBuf::from("b.md")];
    let refs: Vec<&PathBuf> = list.iter().collect();
    let got = read_all(&refs, 2, |_| recurse(FRAMES));
    assert_eq!(got.iter().map(|(_, n)| *n).sum::<usize>(), 2 * FRAMES);
}

/// How the search corpus and the index read notes nested as deep as the
/// parser lets them (comrak caps list nesting at 100; quotes and emphasis
/// nest as far as the text goes).
#[test]
fn deeply_nested_notes_are_read_by_the_corpus_and_the_index() {
    let dir = tempfile::tempdir().unwrap();
    let nested: [(&str, String); 4] = [
        ("quote.md", format!("{}needle\n", "> ".repeat(2000))),
        (
            "emphasis.md",
            format!("{}needle{}\n", "*a ".repeat(2000), "*".repeat(2000)),
        ),
        (
            "yaml.md",
            format!(
                "---\ntags: {}x{}\n---\nneedle\n",
                "[".repeat(5000),
                "]".repeat(5000)
            ),
        ),
        ("list.md", format!("{}needle\n", "- ".repeat(5000))),
    ];
    let mut files = Vec::new();
    for (name, text) in &nested {
        fs::write(dir.path().join(name), text).unwrap();
        files.push(Path::new(name).to_path_buf());
    }
    let corpus = Corpus::build(dir.path(), &files);
    let found = corpus.search(&Query::parse("needle"));
    assert_eq!(found.notes.len(), nested.len());
    let index = Index::build(dir.path(), &files);
    assert_eq!(index.titles().count(), nested.len());
}
