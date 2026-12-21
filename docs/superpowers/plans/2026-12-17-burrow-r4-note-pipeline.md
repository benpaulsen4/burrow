# Burrow R4: One note pipeline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** close the nine R4 findings of the 2026-12-13 slop audit:
F04, F05, F06, F13, F21, F50, F51, F77 and F80. The changes:
- One rule decides what a note's text is.
- The index and search share one parallel reader and one path-tree logic.
- One core routine builds every snippet the app shows.
- A search that can't read the vault says so.

**Architecture:**
- **`search.rs` is split first** (Task 1). It is a pure move, so later tasks
  edit small files and can run in parallel.
- **The note-text rule lives in `burrow-core::fs`** (Task 2). Every reader
  calls it: the editor's open, the index, search, the app's re-reads and
  moves.
- **Tree helpers live in `burrow-core::vault`** (Tasks 3 and 4): the
  parallel read, the "everything under a path" scan, the prefix move, and
  path remapping. The index and the search corpus become thin users of them.
- **Snippets live in a new `burrow-core::snippet` module** (Task 6). It is
  built from the parser's model, so the app shows the snippet it is given
  and deletes its own strippers and clippers.
- **The search failure state is an answer, not an empty result** (Task 5).
  The view decides how to draw it.

**Tech Stack:** Rust 2024, comrak (via `markdown::parse`), Relm4/GTK 4
(callers only).

**Spec:** `docs/superpowers/specs/2026-12-13-burrow-rectification-design.md`
(§3 rules, §4 R4). Behaviour is defined by
`docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Each finding's
evidence is in `docs/superpowers/audit/2026-12-13-slop-audit.json`. The
audit's line numbers predate R3, so find each site by name.

**Roadmap and ledger:** `docs/superpowers/plans/2026-12-13-burrow-rectification.md`.

## Ben's decisions for R4 (2026-12-17)

Each goes in the v1 spec's §20, under a new group
`**Decided for the rectification sweep (R4, 2026-12-17):**`, in the same
commit as its code.

1. **A note with a NUL byte is treated like invalid UTF-8 everywhere**
   (Task 2). The index and search know it by title only. Its links don't
   count as backlinks and don't move with renames, and its text isn't
   searched. This follows FILE-01, and the link rewrite already skips such
   notes.
2. **Search, backlinks and the tag filter show snippets one way** (Task 6):
   - the line's visible text, as the editor shows it with no element
     active, cut to about 120 characters around the first highlight
   - every marker the editor hides is hidden, so backlinks now also hide
     bold and code markers, and search now also hides single `*` and `_`
   - the tag filter still leaves its tags out of the line
3. **A failed search fill shows a status page** (Task 5):
   - title "Search Unavailable", description "Burrow couldn’t read the
     notes for search."
   - the next question starts one new fill, as a move starts one new index
     build after a failed build
   - the tag filter shows the same page

## Global Constraints

- **Plans name interfaces, tests and files, not code bodies** (rectification
  spec §3). Read the code around each change and match its idiom.
- **The only user-visible changes are Ben's three decisions above.** Each
  starts with a failing test. Any other change a user could see stops the
  task and goes to the controller.
- **When copies disagree, choose explicitly.** Before deleting a copy, write
  a table of the cases where it differs from the survivor, with a test per
  case showing which behaviour wins. Keep the behaviour of the caller users
  see today, unless a decision above says otherwise. If merging would
  change a visible result that no decision covers, stop and report it. Put
  the table in the task's report.
- **No coverage is lost.** Every test that pinned a copy's behaviour moves
  to the shared code or stays at its caller.
- **The fidelity check names must not drift.** Run the comparison against
  the baseline recorded in Task 1:

  ```sh
  make container-fidelity
  tools/xvfb/fidelity-names.sh build > /tmp/after.txt
  diff build/r4-fidelity-baseline.txt /tmp/after.txt
  ```

  The diff must be empty unless the task says otherwise. Run it for
  Tasks 5 and 6, and at close-out.
- **Audit IDs go in commit messages only**, as `SA-<id>`, never in code.
- **Every commit passes:**
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `cargo clippy -p burrow --no-default-features --locked -- -D warnings`
  - `cargo test -p burrow-core --locked`
  - `cargo test -p burrow-core --no-default-features --locked`

  Run `-p burrow` tests only through `make container-check`.
- **Performance:** tasks that touch the index or corpus build (2, 3, 6)
  run `cargo run --release -p burrow-core --example index_bench` before
  and after, and report both medians. A slowdown over 10% stops the task.
- **Never run the app, `-p burrow` tests or `make check` on a desktop
  session.** Use the containers. Never amend, rebase or force-push commits
  that are already pushed.
- Rust edition 2024, `rust-version = "1.93"`.

## Order and parallelism

Ben wants light parallelism. Tasks in one wave run at the same time, each
in its own worktree, and the controller merges their branches into
`r4-note-pipeline` before the next wave.

| Wave | Tasks | Why they don't collide |
|---|---|---|
| A | 1 | Everything else edits the files it creates. |
| B | 2, 4 | 2: the readers. 4: path helpers, `search/body.rs`'s `merge` only. |
| C | 3, 5 | 3: the builds and tree scans. 5: `search_service`, the views' status pages. |
| D | 6 | It touches the index, search, tags and three app views. |
| E | 7 | Close-out. |

---

### Task 1: Split `search.rs` (and the fidelity baseline)

**Findings:** F50.

**Files:**
- Move: `crates/burrow-core/src/search.rs` → `crates/burrow-core/src/search/mod.rs`
  (the existing `search/tests.rs` stays as it is)
- Create: `search/query.rs` (`Query`), `search/corpus.rs` (`Corpus`,
  `Note`, the note reader), `search/body.rs` (`Body`, `Front`, the hit
  finding, `merge`, `Unproject`, line mapping), `search/fold.rs`
  (`fold_text`, `fold_visible`, `fold_line`, `fold_str`, `fold_char`,
  `folds_as_ascii_case`, `special_lines`, `marks_of`), and
  `search/snippet.rs` (`snippet`, which Task 6 deletes)
- Create: `build/r4-fidelity-baseline.txt` (not committed; `build/` is
  ignored)

**Interfaces:**
- The public API of `burrow_core::search` is unchanged: `Query`, `Corpus`,
  `LineHit`, `NoteResult`, `Results`, `MatchGroup`, `MAX_LINES`,
  `match_groups`, `match_groups_with`, `matches_in` and `match_pieces` are
  re-exported from `search/mod.rs`. No caller outside `search` changes.
- Folding stays in `search/fold.rs`. Search folding (decompose, drop
  combining marks, lowercase) is not `title::fold` (NFC, lowercase): the
  two rules differ on purpose. Say so in `fold.rs`'s module doc instead of
  moving it to a shared module.

- [x] **Step 1: Record the fidelity baseline.** Run `make container-fidelity`,
  then `tools/xvfb/fidelity-names.sh build > build/r4-fidelity-baseline.txt`.
  Every line must be PASS, or SKIP on a non-`r1` fixture.
- [x] **Step 2: Move the code.** Keep each item's doc comment with it. Split
  the 57-line module doc so each file keeps the paragraphs about its own
  concern. `mod.rs` keeps the overview, the types and the free functions.
  Items become `pub(super)` where a sibling needs them, never `pub`.
- [x] **Step 3: Verify.** Run the core tests, with the same count as before
  the move, and the clippy commands. Running `git diff --stat -M` shows only
  moves and new `use` lines.
- [x] **Step 4: Commit.** `refactor(core): search split by concern (SA-F50, NAV-05)`

### Task 2: One note-text rule

**Findings:** F05. Ben's decision 1.

**Files:**
- Modify: `crates/burrow-core/src/fs.rs` (`ReadError` and `read_note`)
- Modify: `crates/burrow-core/src/doc.rs` (`open_note` and `ReadOnly`)
- Modify: `crates/burrow-core/src/index/mod.rs` (its private `read_note`)
- Modify: `crates/burrow-core/src/search/corpus.rs` (its private `read_note`)
- Modify: `crates/burrow/src/app/vault_index.rs` (`read_text`)
- Modify: `crates/burrow/src/app/vault/moving.rs` (`read_closed`)
- Test: `crates/burrow-core/tests/fs.rs`, `crates/burrow-core/tests/doc.rs`,
  `crates/burrow-core/src/index/tests.rs`, `crates/burrow-core/src/search/tests.rs`

**Interfaces:**
- Produces, in `burrow_core::fs`:
  - `pub enum ReadOnly { NotUtf8, TooLarge }`, moved from `doc.rs`.
    `doc` re-exports it, so its users don't change.
  - `pub struct Refused { pub why: ReadOnly, pub bytes: Vec<u8> }`
  - `pub fn note_text(bytes: Vec<u8>) -> Result<String, Refused>`. This is
    FILE-01's rule, the one place it is written:
    - a file over `LARGE_NOTE_BYTES` gives `TooLarge`
    - invalid UTF-8 or a NUL byte gives `NotUtf8`
    - if a file is both, `NotUtf8` wins. That matches `open_note` today.
  - `pub fn read_note(path: &Path) -> io::Result<Option<String>>`. It
    returns the text Burrow edits, or `None` for a file the rule refuses.
    It checks the size from metadata before reading, as the index does now,
    so a 2 GB file is never read. It replaces `ReadError`.
- Callers:
  - `doc::open_note` calls `note_text` and builds its lossy, U+FFFD text
    from `Refused::bytes`.
  - `moving::read_closed` hashes the bytes, then calls `note_text`.
  - The index, the corpus and `vault_index::read_text` call `read_note`.
    The file being gone and the rule refusing it are both "title only", as
    today.

- [x] **Step 1: Write the failing tests.**
  - A NUL note is title-only in the index: no links, tags, headings or
    properties, and it is not in `backlinks` of a note it links to.
  - `Corpus::search` doesn't find its body text, but does find its title.
  - The app's `vault_index::read_text` returns `None` for it. This is a
    unit test in that file and runs in the container.
  - `note_text` is tested for each of these: valid; over size; invalid
    UTF-8; a NUL byte; both over size and invalid.
- [x] **Step 2: Run them.** Expected: the index and corpus tests fail (the
  NUL note is indexed today), and the `note_text` tests fail to compile.
- [x] **Step 3: Implement.** Delete the four private readers' rules. Each
  caller keeps only what it does with the result.
- [x] **Step 4: Add §20 decision 1**, in the R4 group, worded for users.
- [x] **Step 5: Verify.** Run the core tests, `make container-check`, and
  `index_bench` before and after.
- [x] **Step 6: Commit.** `fix(core): one note-text rule; a note with a NUL byte is title-only in the index and search (SA-F05, FILE-01)`

### Task 3: One parallel reader and one tree logic for the index and search

**Findings:** F06, F51.

**Files:**
- Create: `crates/burrow-core/src/vault/tree.rs` (re-exported from `vault`)
- Modify: `crates/burrow-core/src/index/mod.rs` (`build_with_threads`,
  `rename`, `files_under`)
- Modify: `crates/burrow-core/src/search/corpus.rs` (`build`, `rename`, `under`)
- Test: `vault/tree.rs`'s own tests, `crates/burrow-core/src/index/tests.rs`,
  `crates/burrow-core/src/search/tests.rs`

**Interfaces:**
- Produces, in `burrow_core::vault`:
  - `pub fn read_all<T: Send>(paths: &[&PathBuf], threads: usize, read: impl Fn(&Path) -> T + Sync) -> Vec<(PathBuf, T)>`.
    It runs `read` over the paths in path order on up to `threads` scoped
    threads, at least one, each with `PARSER_STACK` bytes of stack. A
    worker's panic propagates, as now, so callers' `catch_unwind` still
    sees it.
  - `pub const PARSER_STACK: usize = 8 << 20`, with the comment that the
    Markdown parser recurses with the document's nesting.
  - `pub fn under<'a, V>(map: &'a BTreeMap<PathBuf, V>, path: &Path) -> impl Iterator<Item = &'a PathBuf> + 'a`.
    It yields `path` itself and every key beneath it, by component
    (`a/b` is not under `a/bc`), using one range scan.
  - `pub fn move_under<V>(map: &mut BTreeMap<PathBuf, V>, from: &Path, to: &Path) -> Vec<(PathBuf, V)>`.
    It takes every entry under `from` out of the map and returns them keyed
    by their new path (`reprefix`). Anything already at one of those new
    paths, or under it, is removed first: whatever was at the destination
    is overwritten, as both copies do today. It never inserts; the caller
    decides what goes back in (retitled, dropped for a non-note extension,
    and so on).
- `Index::files` may become a `BTreeMap<PathBuf, ()>` so it can use
  `under`, or `under` may take any sorted `PathBuf` range through a small
  trait. Choose one, and say which in the report.
- `Corpus::build` gets the same threads rule as `Index::build`
  (`available_parallelism`). It runs on 8 MiB stacks, which fixes F51.

- [x] **Step 1: Write the failing test for F51.** Build a corpus from a
  note nested deeply enough to overflow a 2 MiB stack in
  `markdown::parse`. Find the depth by trying it with the index's 8 MiB
  stack, and take one that passes there. An overflow aborts the test
  binary, so put this test in its own file,
  `crates/burrow-core/tests/deep_nesting.rs`, and say why in its doc
  comment.
- [x] **Step 2: Run it.** Expected: the test binary aborts with a stack
  overflow.
- [x] **Step 3: Write `tree.rs` with its unit tests:**
  - `under` with a sibling that shares a prefix (`a/b` and `a/bc`)
  - `move_under` onto an occupied destination, both a file and a folder
  - `move_under` of a path that is absent, which returns nothing
  - `read_all` with more threads than paths, and with no paths
- [x] **Step 4: Switch the index and the corpus to it.** Delete their
  chunking, scoped threads, range scans and prefix moves. Their existing
  rename and build tests must pass unchanged.
- [x] **Step 5: Verify.** Run the core tests, `make container-check`, and
  `index_bench` before and after.
- [x] **Step 6: Commit.** `refactor(core): the index and search share one reader and one tree logic; search parses on parser-sized stacks (SA-F06, SA-F51, PERF-05)`

### Task 4: Path and range helpers

**Findings:** F21, F80.

**Files:**
- Modify: `crates/burrow-core/src/vault/mod.rs` (next to `reprefix`)
- Modify: `crates/burrow-core/src/vault/watch.rs` (`remap`, `relative`)
- Modify: `crates/burrow-core/src/links/rewrite.rs` (`Moves::map`)
- Modify: `crates/burrow-core/src/trash.rs` (`remap`)
- Modify: `crates/burrow-core/src/fs.rs` (`follow_renames`)
- Modify: `crates/burrow/src/app/sidebar.rs` (the rename loop, about line 390)
- Modify: `crates/burrow-core/src/attach.rs` (`lexical`),
  `crates/burrow-core/src/links/mod.rs` (`normalize`, `outside_path`)
- Modify: `crates/burrow-core/src/links/scan.rs` (`merge`),
  `crates/burrow-core/src/search/body.rs` (`merge`)
- Test: each touched module's existing tests, plus the new helpers' own

**Interfaces:**
- Consumes `vault::reprefix(p, from, to) -> Option<PathBuf>`, unchanged.
  All five hand-written copies call it.
- Produces `vault::remap_longest(path: &Path, pairs: &[(PathBuf, PathBuf)]) -> Option<PathBuf>`.
  The pair with the deepest `from` that `path` is under wins, and `None`
  means no pair covers `path`. `watch::remap` becomes
  `remap_longest(..).unwrap_or_else(|| path.to_path_buf())`, and
  `Moves::map` calls it directly.
- Produces one lexical normaliser, for example
  `vault::lexical(p: &Path) -> PathBuf`, which resolves `.` and `..` and
  keeps any leading `..`. `links::normalize` and `links::outside_path`
  become thin wrappers or disappear, but `normalize`'s `None` when a link
  climbs out of the vault, and `outside_path`'s result for `Missing`, stay
  exactly as they are. Their tests in `links` pin them. The three copies
  split on different separators (`Path` components against `'/'`), so
  write the copies-disagree table first.
- `watch::relative` uses `vault::is_hidden_name`.
- Produces one range coalescer,
  `pub(crate) fn merge_ranges(ranges: Vec<Range<usize>>, join_touching: bool) -> Vec<Range<usize>>`,
  in a small shared place (for example `crate::ranges`). Today scan joins
  touching ranges and search does not; both keep their behaviour through
  the flag. scan's version drops empty ranges and search's doesn't, so put
  that in the table too.

- [x] **Step 1: Write the tests for the new helpers,** including
  `remap_longest`'s deepest-wins case with the pairs given in either order.
- [x] **Step 2: Run them.** Expected: they fail to compile.
- [x] **Step 3: Implement, and switch every site.** Delete the copies,
  including the "join("") leaves a trailing slash" comments that
  `reprefix` makes unnecessary.
- [x] **Step 4: Verify.** Run the core tests and `make container-check`.
- [x] **Step 5: Commit.** `refactor(core): one prefix remap, one longest-match remap, one lexical path rule, one range merge (SA-F21, SA-F80, VLT-06)`

### Task 5: Search says when it can't read the vault

**Findings:** F77. Ben's decision 3.

**Files:**
- Modify: `crates/burrow/src/app/search_service.rs` (`Found`, `Worker`)
- Modify: `crates/burrow/src/app/vault.rs` (the `Reply::Filled` handling)
- Modify: `crates/burrow/src/app/search_view.rs`, `crates/burrow/src/app/tag_view.rs`
  (their status pages)
- Modify: `po/burrow.pot` (regenerate as the R3 tag message did)
- Modify: `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` §20

**Interfaces:**
- Produces `Found::Unavailable { generation: u64 }`. The worker answers it,
  for both kinds of question, when the corpus isn't there.
- The `Worker` remembers that its last fill failed. It keeps the fill's
  root and note list (it keeps the root already). The first question after
  a failed fill runs one new fill before answering. If that fill fails
  too, the question, and every later one until the next `Job::Fill`, gets
  `Unavailable`. A fill that works clears the state.
- A query or tag lookup that panics answers `Unavailable` too, not an
  empty result. The panic is logged, as now.
- The views show a status page with the same layout as C4 ("No Results"):
  - title "Search Unavailable"
  - description "Burrow couldn’t read the notes for search."
  - an icon in C4's style; take `dialog-warning-symbolic` unless the
    mockups or the icon set suggest a better one

  Both strings are translatable.

- [x] **Step 1: Write the failing tests.** They are worker tests and run
  without GTK. Make the fill panic through the seam the worker tests
  already use, or add one, injected rather than `#[cfg(test)]`, as R2 did.
  - A failed fill, then a search: one refill runs, and the answer is
    `Search` when the refill works.
  - The same with a refill that fails: the answer is `Unavailable`, and a
    second search doesn't refill again.
  - A panicking query: the answer is `Unavailable`.
  - A failed fill, then a tag filter: `Unavailable`.
- [x] **Step 2: Run them** in the container. Expected: they fail.
- [x] **Step 3: Implement the worker, and the views' status page.**
- [x] **Step 4: Add a fidelity or layout check** if the harness can fail
  the fill. The dev feature has hooks for this, such as the index delay.
  Otherwise, say in the report why the unit tests are the guard.
- [x] **Step 5: Add §20 decision 3, and regenerate `po/burrow.pot`.**
- [x] **Step 6: Verify.** Run `make container-check` and the fidelity
  comparison. The diff is empty, or only the new check.
- [x] **Step 7: Commit.** `fix(search): a search that can't read the vault says so, and tries once more (SA-F77, NAV-05, NAV-06)`

### Task 6: One snippet routine

**Findings:** F04, F13. Ben's decision 2.

**Files:**
- Create: `crates/burrow-core/src/snippet.rs`
- Modify: `crates/burrow-core/src/search/mod.rs` and `search/body.rs`
  (`LineHit`), and delete `search/snippet.rs`
- Modify: `crates/burrow-core/src/index/mod.rs` (`Backlink`, `analyze`,
  `snippet`, `SNIPPET_MAX`, `SNIPPET_CONTEXT`)
- Modify: `crates/burrow-core/src/tags.rs` (`TagLine`, `snippet`,
  `heading_len`)
- Modify: `crates/burrow/src/app/search_view.rs`: delete `shown`, `plain`,
  `block_marker`, `shorten` and `SNIPPET_CHARS`
- Modify: `crates/burrow/src/app/window/backlinks.rs`: delete `snippet`,
  `unwrap_link` and `clip`; keep `chipped`, `chipped_all` and
  `snippet_attrs`
- Modify: `crates/burrow/src/app/tag_view.rs` (its `search_view::shown` call)
- Modify: `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` §20
- Test: `snippet.rs`'s own tests, and the callers' tests

**Interfaces:**
- Produces, in `burrow_core::snippet`:
  - `pub struct Snippet { pub text: String, pub marks: Vec<Range<usize>> }`.
    `marks` are the highlights in `text`, as bytes, ascending and not
    overlapping. They are the search matches, the backlink's link, or
    nothing for the tag filter.
  - `pub const CHARS: usize = 120`
  - `pub fn of_line(text: &str, model: &Model, line: i32, marks: &[Range<usize>], omit: &[Range<usize>]) -> Snippet`.
    `marks` and `omit` are byte ranges in the line as written. The result
    follows these rules:
    - **Visible text.** Every marker of every element that touches the
      line is left out, as the editor hides it with no element active
      (`Element::markers`): heading `#`s, list and task markers, quote `>`s,
      the emphasis, code, highlight and strikethrough markers, a
      wikilink's brackets (and its target when it has an alias), and a
      Markdown link's brackets and URL. Front matter is never shown by
      these callers.
    - **A marker inside a mark is kept,** so no highlight loses text. This
      is search's rule today.
    - **`omit` is left out** too. The tag filter passes its tags.
    - **Whitespace.** Runs of whitespace become one space, and the result
      is trimmed.
    - **The cut.** Text longer than `CHARS` characters is cut around the
      first mark: the mark first, then a third of the room left before it
      and the rest after it, with "…" at each cut (backlinks' `clip`). A
      mark the cut splits is clipped; one wholly outside is dropped.
    - **Where the editor draws a widget instead of text** (an image or
      embed, a rule, a table, a callout header), the snippet keeps
      today's search snippet for that case. List each such case in the
      copies-disagree table. If one has no clear answer, stop and report.
- Callers:
  - `LineHit` loses `snippet` and `snippet_ranges` and gains
    `snippet: Snippet`.
  - `index::Backlink` loses `snippet` and `snippet_range` and gains
    `snippet: Snippet`, with one mark, the link.
  - `TagLine::snippet` becomes a `Snippet` with no marks. It is empty for a
    front-matter use, as today.
  - The app passes `Snippet::text` and `marks` straight to `chipped_all`.
- The index stores each link's `Snippet` when it analyses the note, as it
  stores today's snippet. It has the model in hand there. Check the index's
  `heap_size` or memory test, if it has one, since snippets get shorter.

- [x] **Step 1: Write the copies-disagree table.** Run every existing
  snippet test from search, `search_view`, backlinks, tags and the index
  against the new rule on paper. Mark each case "same", "changed by
  decision 2", or "changed, no decision". Any "no decision" row stops the
  task.
- [x] **Step 2: Write the failing tests** in `snippet.rs`:
  - each marker kind hidden
  - a match across a hidden marker
  - a wikilink with and without an alias
  - a Markdown link
  - single `*` and `_` emphasis hidden, while `2 * 3` and `snake_case`
    stay as written
  - `omit`
  - whitespace collapsing
  - the cut at the start, the middle and the end, with multibyte
    characters
  - a mark longer than `CHARS`
- [x] **Step 3: Run them.** Expected: they fail to compile.
- [x] **Step 4: Implement `snippet.rs`.** Switch search, the index and tags
  to it. Move the callers' snippet tests to assert on the new `Snippet`,
  updating the expectations that decision 2 changes, and only those.
- [x] **Step 5: Switch the app,** and delete its strippers and clippers. The
  app's snippet tests become tests of what a row shows, built from a core
  `Snippet`.
- [x] **Step 6: Add §20 decision 2.** Update NAV-05's snippet bullet ("the
  matching line, trimmed and shown as plain text") only if it now says
  less than the truth. The §20 entry is the detail.
- [x] **Step 7: Verify.** Run the core tests, `make container-check`,
  `index_bench` before and after, and the fidelity comparison. Any
  difference in the fidelity check names is listed in the report, with
  the decision that explains it. Then run `make container-layout` and
  look at the screenshots of the search (C2), backlinks (B4) and tag
  filter (C3) boards against `design/mockups/`.
- [x] **Step 8: Commit.** `refactor(core): one snippet routine from the parser's visible text; the app shows what it is given (SA-F04, SA-F13, NAV-05, NAV-06, LINK-03)`

### Task 7: Close-out

- [x] **Step 1: Run every check.**
  - `make container-check`
  - `make container-fidelity`, plus the comparison against the Task 1
    baseline: only the differences Tasks 5 and 6 listed
  - `make container-layout` and `make container-a11y`
  - `index_bench`, against the medians before Task 2

  Push, and confirm CI is green.
- [x] **Step 2: Tick the R4 findings** in the rectification ledger, and this
  plan's steps.
- [x] **Step 3: Write As built.** Cover every copies-disagree table's
  outcome, and Ben's three decisions.
- [x] **Step 4: Tell Ben what to look at.** All three decisions are
  user-visible. The search failure page is the one an agent can't easily
  show in the real app, so say how it was checked.

## As built

R4 landed on `r4-note-pipeline`, 2026-12-21. All nine R4 findings are
fixed. Every task passed a task review, some after fix rounds. The whole
branch passed a final review, and its fixes were docs only.

**How it ran.** Ben asked for light parallelism, "especially for these
slower tasks". So the waves were a floor, not a ceiling:
- Tasks 4 and 5 started alongside Task 1's move.
- Tasks 2 and 3 ran together once the split landed.
- Task 6 started before Task 5 was merged.

Each task worked in its own worktree, and its branch was merged into
`r4-note-pipeline`. The parallel branches met in `fs.rs` (2 and 4), the
index and corpus (2 and 3), and the search and tag views and §20 (5 and 6).
Only §20 and one `use` line conflicted. A weekly API limit paused Task 6's
second fix round for three days. Its uncommitted work was intact in its
worktree, and the same agent resumed it.

**Ben's decisions** (§20, R4 group):
- A note with a NUL byte is title-only in the index and search, like
  invalid UTF-8 (Task 2).
- Search, backlinks and the tag filter show snippets one way: the line's
  visible text, cut to about 120 characters around the first highlight
  (Task 6).
- A failed search fill shows "Search Unavailable" and tries once more
  (Task 5).

**Rulings on Ben's behalf that he should confirm.** §20 marks both as
awaiting him:
- **Snippets that now show more than before.** Taking "as the editor shows
  it" literally, ordered-list numbers, note embeds (`![[Note]]`, which a
  backlink from an embed now reads as), mid-line images, block references
  and code lines show as written. Search and backlinks used to unwrap these.
  If Ben wants embeds unwrapped, it's a small change in `snippet.rs`.
- **The tag filter's cut.** With no highlight, a long line is cut from its
  start. Before, a line over 300 bytes showed the part near the tag.

**What changed against the plan:**
- **Task 2:** the size-before-read test couldn't fail. The controller
  rewrote it with an unreadable over-limit file, and checked that it fails
  when the size check is removed. A note that gains a NUL from an outside
  edit keeps its old entry until a rescan, as a note made invalid UTF-8
  does today.
- **Task 3:**
  - The review caught a regression: a plain file renamed onto notes left
    them in the index. The controller fixed it, with tests.
  - **F51** couldn't be reproduced: comrak caps list nesting at 100, so
    `markdown::parse` doesn't overflow a 2 MiB stack. Search now parses on
    `PARSER_STACK` like the index. The failing-first test pins
    `vault::read_all`'s stack instead of `Corpus::build`. The finding is
    fixed as "made consistent", not as a reproduced crash.
  - `Index::files` became a `BTreeMap<PathBuf, ()>`.
- **Task 4:** search's private `merge` was left to Task 3's merge, because
  Task 1 was moving it. It now calls `merge_ranges(.., false)`.
  `follow_renames` stays sequential: it chains renames, so it can't use
  `remap_longest`.
- **Task 6:** the plan's "build every snippet in core" interface broke
  the 10% performance rule. The build was 17% slower and a common-word
  search 38% slower, though both were still inside PERF-05. So:
  - Snippets are built when a row shows them: `LineHit` carries a window of
    the line and what's hidden in it, and the index keeps each linking line
    once per note (`snippet::Kept`).
  - The first lazy version doubled the index's heap (40 → 83 MB on the
    bench fixture). The lines are now kept once per note with compact hidden
    ranges: about 46 MB, +15%.
  - Backlinks have their own entry point, `of_link`. With search's "markers
    inside a highlight stay" rule, every backlink would read raw.
  - The review's duplicate (search marks against snippet markers) became one
    `Src::spans`.

**Close-out checks (de4347a, then docs-only 720b5ae):**
- `make container-check`: pass.
- `make container-fidelity`: 1,699 PASS, 0 FAIL, and the check names are
  identical to the Task 1 baseline.
- `make container-layout`: 84 PASS, 0 FAIL.
- `tools/xvfb/a11y-audit.sh`: 0 FAIL, with LIMIT entries only.
- `index_bench`, medians of three runs, against the pre-R4 numbers:
  - scan and build: 162–170 ms, against 177 ms
  - corpus fill: 72–77 ms, against 79 ms
  - searches: within 1–3% of the pre-Task-6 numbers
  - `match_groups` on the long line: 11.2–11.4 ms

**How the "Search Unavailable" page was checked.**
- Five worker tests run without GTK. They use an injected build seam, and
  cover the retry, a failing retry, a panicking query and the tag filter.
- Screenshots in the Xvfb container, with every read failing through the dev
  hook:

  ```sh
  BURROW_APP_ENV="BURROW_TRACE_SEARCH_FILL_FAILS=1" tools/xvfb/app.sh t5-search-unavailable "<open search; type a word>" tools/xvfb/vaults/Notes
  ```

  The search page and the tag filter both show the C4-style page with the
  agreed copy.
- No fidelity or layout probe covers it: those harnesses have no search
  path.

**For Ben to check by hand** (agents can't judge these):
- dark mode on the search, backlinks and tag-filter snippets and on the
  Unavailable page
- Orca reading a search row and a backlink row as plain text, and the
  Unavailable page's title and description
- Enter on the Unavailable page doing nothing

**Deferred minors** (the final review triaged them as not blocking):
- private doc links in `search/mod.rs`; `cargo doc -D warnings` fails on
  `main` already
- Task 4 naming and visibility nits
- Task 5's delay hook moved into `read()`
- a long line with links at both ends keeps nearly the whole line
