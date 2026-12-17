# Burrow R3: One rule per concept in core Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** close the 27 R3 findings of the 2026-12-13 slop audit. Each text
rule (line breaks, list markers, table rows, tags, dates, case folding,
front matter, splices, and so on) gets one implementation in `burrow-core`.
The editor, the properties block and the app call it instead of keeping
their own copies. The small helper copies in the app are merged.

**Architecture:**
- **Rules live in `burrow-core`, next to the module that owns them.**
  - Line breaks and list markers go in `markdown`.
  - Tags go in `tags`.
  - Dates and key validation go in `frontmatter`.
  - Name folding goes in `title`.

  Each rule is a `pub` function with its own unit tests. The copies are
  deleted, and their callers switch to it.
- **Behaviour changes only where the audit found a defect** (D1, D6, D7) or
  where Ben decides (Task 6). Everywhere else, the copies are merged towards
  the behaviour users see today. Where copies disagree, the task names the
  survivor and says why, and every caller's tests pin it.
- **Pure text logic moves out of the GUI crate** (Task 10), so it can be
  tested without GTK.

**Tech Stack:** Rust 2024, comrak, saphyr, Relm4/GTK 4 (callers only).

**Spec:** `docs/superpowers/specs/2026-12-13-burrow-rectification-design.md`
(§3 rules, §4 R3, §5 decisions). Behaviour is defined by
`docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Each finding's
evidence is in `docs/superpowers/audit/2026-12-13-slop-audit.json`: pull
the IDs you need with `python3 -c`.

**Roadmap and ledger:** `docs/superpowers/plans/2026-12-13-burrow-rectification.md`.

## Global Constraints

- **Plans name interfaces, tests and files, not code bodies** (rectification
  spec §3). Read the code around each change and match its idiom.
- **The only user-visible changes are D1, D6, D7 and Ben's Task 6
  decision.** Each defect fix starts with a failing test. Each decision
  gets an entry in the v1 spec's §20, under a new group
  `**Decided for the rectification sweep (R3, 2026-12-14):**`, in the same
  commit as its code. Any other change a user could see stops the task and
  goes to the controller.
- **When copies disagree, choose explicitly.** Before deleting a copy, write
  a table of the cases where it differs from the survivor, with a test per
  case showing which behaviour wins. Keep the behaviour of the caller users
  see today. If merging would change a visible result, that is a decision:
  stop and report it.
- **No coverage is lost.** Every test that pinned a copy's behaviour moves
  to the shared rule or stays at its caller. For editor and properties
  changes, run the fidelity check-name comparison:

  ```sh
  make container-fidelity
  tools/xvfb/fidelity-names.sh build > /tmp/after.txt
  diff build/r3-fidelity-baseline.txt /tmp/after.txt
  ```

  The baseline is recorded once, in Task 1. The diff must be empty unless
  the task says otherwise.
- **Audit IDs go in commit messages only**, as `SA-<id>`, never in code.
- **Every commit passes:**
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `cargo clippy -p burrow --no-default-features --locked -- -D warnings`
  - `cargo test -p burrow-core --locked`
  - `cargo test -p burrow-core --no-default-features --locked`

  Run `-p burrow` tests only through `make container-check`.
- **Never run the app, `-p burrow` tests or `make check` on a desktop
  session.** Use the containers. Never amend, rebase or force-push commits
  that are already pushed.
- Rust edition 2024, `rust-version = "1.93"`.

---

### Task 1: One line-break rule (and the fidelity baseline)

**Findings:** F09.

**Files:**
- Modify: `crates/burrow-core/src/markdown/pos.rs` (`line_table` at ~114)
- Modify: `crates/burrow-core/src/search.rs:~952-965`
- Modify: `crates/burrow/src/editor/restyle.rs:~41-84`,
  `crates/burrow/src/editor/find.rs:~58-84`
- Create: `build/r3-fidelity-baseline.txt` (not committed; `build/` is ignored)

**Interfaces:**
- Produces `burrow_core::markdown::line_breaks(text: &str) -> impl Iterator<Item = Range<usize>>`.
  It yields each line's byte range, without its break, using GTK's rule:
  `\n`, `\r\n`, a lone `\r`, and U+2029. It is built on `pos.rs`'s
  `line_table`, so there is one tokenizer. If `paragraph_separator_breaks`
  matters to a caller, expose
  `line_breaks_with(text, paragraph_separator_breaks: bool)` too, and name
  which callers need which.

- [x] **Step 1: Record the fidelity baseline.** Run `make container-fidelity`,
  then `tools/xvfb/fidelity-names.sh build > build/r3-fidelity-baseline.txt`.
  Every line must be PASS, or SKIP on a non-`r1` fixture.
- [x] **Step 2: Write the failing test** in `pos.rs`'s tests:

```rust
#[test]
fn line_breaks_follow_gtk() {
    let t = "a\nb\r\nc\rd\u{2029}e";
    let got: Vec<&str> = line_breaks(t).map(|r| &t[r]).collect();
    assert_eq!(got, ["a", "b", "c", "d", "e"]);
    assert_eq!(line_breaks("").count(), 1);
    assert_eq!(line_breaks("x\n").map(|r| r.len()).collect::<Vec<_>>(), [1, 0]);
}
```

- [x] **Step 3: Run it.** Expected: FAIL to compile.
- [x] **Step 4: Implement `line_breaks`.** Switch `search.rs`,
  `restyle.rs` (both sites) and `find.rs` to it, and delete their loops.
  Follow the copies-disagree rule (Global Constraints) for any copy that
  treats `\r` or U+2029 differently.
- [x] **Step 5: Verify.** Run the core tests, `make container-check`, and the
  fidelity comparison (empty).
- [x] **Step 6: Commit.** `refactor(core): one line-break rule (SA-F09, ED-02)`

### Task 2: One list and task marker rule

**Findings:** F19.

**Files:**
- Modify: `crates/burrow-core/src/edit.rs:~94-168` (`prefix`, the survivor)
- Modify:
  - `crates/burrow-core/src/markdown/parse.rs:~11-12,~778-799,~837-849`
  - `crates/burrow-core/src/title.rs:~20-22`
  - `crates/burrow-core/src/tags.rs:~193-213`
  - `crates/burrow-core/src/attach.rs:~258-276`
  - `crates/burrow/src/app/search_view.rs:~159`

**Interfaces:**
- `burrow_core::edit::prefix(line: &str) -> Prefix` stays the one
  recogniser. Add whatever the other callers need from it (for example
  `Prefix::marker_len()` or `Prefix::is_task()`) rather than letting them
  re-derive it.
- If `parse.rs` needs a regex for performance, the regex lives next to
  `prefix`, and a test proves the two agree on a table of inputs.

- [x] **Step 1: Write the comparison table.** Cover every recogniser's
  answers on these inputs:
  - `- x`, `* x`, `+ x`
  - `1. x`, `1) x`, `1234567890. x` (10 digits), `-\tx`, `- [ ] x`,
    `- [x] x`, `- [X] x`
  - `  - x` (indented), `-x` (no space), `> - x`, and an empty line

  Mark where they differ. Today's rules have drifted on tabs and digit
  counts. CommonMark allows 1–9 digits and a space or tab after the marker:
  pick that, and name every caller whose visible result changes. If any
  does, stop and report it as a decision.
- [x] **Step 2: Write the failing test** in `edit.rs` that pins the table
  for `prefix`.
- [x] **Step 3: Switch every caller** and delete its copy.
- [x] **Step 4: Verify.** Run the core tests, `make container-check`, and the
  fidelity comparison (empty).
- [x] **Step 5: Commit.** `refactor(core): one list and task marker rule (SA-F19, ED-19)`

### Task 3: Small core rules

**Findings:** F59, F53, F24, F57, F68.

**Files:**
- **Callout regex (F59):** `markdown/parse.rs:~13-14`, `callout.rs:~20-23`,
  `title.rs:~21`. One `pub(crate) static CALLOUT_HEADER` in `callout.rs`.
- **Tab-stop columns (F53):** `edit.rs:~328-335`, `parse.rs:~754-761`.
  One `pub(crate) fn columns` in `markdown/pos.rs`.
- **Percent-decoding (F24):** `burrow-core/src/links/mod.rs:~500`
  becomes `pub fn percent_decode`. Delete
  `burrow/src/editor/images.rs:~12-29`. Switch `app/follow.rs` and
  `editor/overlays.rs` to core's version.
  - The two differ. On invalid UTF-8, the editor copy returns the raw
    string and core decodes lossily. The editor copy also reads `%+A`
    oddly.
  - Write the comparison table, and keep core's behaviour unless an
    editor-visible result changes. An image path that fails to decode
    showing differently counts as visible; if that happens, stop and
    report it.
- **YAML line-break set (F57):** `frontmatter/edit.rs:~195-199`
  (`single_line`) becomes `pub fn is_single_line(s: &str) -> bool`. Switch
  `properties/editors.rs:~81-84`, `chips.rs:~72-75` and `rename.rs:~24` to
  it.
- **Key validation (F68):** add
  `pub fn key_problem(key: &str) -> Option<KeyProblem>` in
  `frontmatter/edit.rs`, where `enum KeyProblem { Empty, LineBreak, Reserved, TooLong }`.
  `written_key` uses it. `properties/rename.rs`'s `key_problem` maps
  `KeyProblem` to its existing messages, keeping its own "already taken"
  check. Add a message for `TooLong`, a new user-visible string; this
  closes the drift R1's D2 found:

  > A property name can be at most 1,024 characters

  It follows §15 copy rules and goes through `gettext`.

- [x] **Step 1: Write the failing tests.** For each rule, add a test in its
  survivor module that pins the merged behaviour, including the comparison
  cases where copies differed. For F68, also add a test that a 1,025-char
  key gives `KeyProblem::TooLong`.
- [x] **Step 2: Implement**, one rule at a time, building after each.
- [x] **Step 3: Verify.** Run the core tests, `make container-check`, and the
  fidelity comparison (empty).
- [x] **Step 4: Commit.** Make one commit per rule, each naming its ID.
  F68's commit adds the §20 entry:

  > Property names over 1,024 characters are refused in the popover with a
  > message, matching the editor's rule.

### Task 4: One table-row splitter

**Findings:** D6 (a defect).

**Files:**
- Modify: `crates/burrow-core/src/markdown/parse.rs:~849-880` (`split_row`,
  to be deleted) and the `Widget::Table` builder
- Modify: `crates/burrow-core/src/table.rs:~84-128` (`cells_from`, the
  survivor)

**Interfaces:**
- `Widget::Table` rows are built from `table::cells_from`. The grid and the
  editing helpers then agree on every row, including a trailing `\\|` and
  trimming (spaces and tabs only, as `table.rs` does).

- [x] **Step 1: Write the failing test** (`tests/markdown.rs`):

```rust
#[test]
fn a_row_ending_in_an_escaped_backslash_has_no_phantom_cell() {
    let m = parse("| a | b |\n| - | - |\n| x \\\\| y \\\\|\n");
    let rows = match &m.widgets[..] {
        [Widget::Table { rows, .. }] => rows,
        w => panic!("{w:?}"),
    };
    assert_eq!(rows[1].len(), burrow_core::table::cells("| x \\\\| y \\\\|").len());
}
```

  Adjust the field names to `Widget::Table`'s real shape. Keep the claim:
  the grid's cell count equals `table::cells`'s.
- [x] **Step 2: Run it.** Expected: FAIL (3 cells against 2).
- [x] **Step 3: Implement.** Build the rows from `cells_from` and delete
  `split_row`.
- [x] **Step 4: Verify.** Run the core tests, `make container-check`, and the
  fidelity comparison (empty: the table fixtures have no such rows).
- [x] **Step 5: Commit.** `fix(core): the table grid splits rows the way editing does (SA-D6, ED-14)`

### Task 5: Tags: none inside HTML; one tag normaliser

**Findings:** D1, D7 (defects; D1's rule was decided by Ben, rectification
spec §5).

**Files:**
- Modify: `crates/burrow-core/src/markdown/parse.rs:~738` (`visit`: add the
  HTML arms) and `:~882-934` (`tags`)
- Modify: `crates/burrow-core/src/tags.rs` (where the normaliser goes)
- Modify: `crates/burrow-core/src/index/front.rs:~127-178`,
  `crates/burrow/src/properties/display.rs:~241-256` (`list_items`),
  `crates/burrow/src/properties/chips.rs:~556-561`

**Interfaces:**
- **D1:** `visit()` records `HtmlBlock`, `HtmlInline` and HTML-comment
  ranges into the same exclusion that keeps links out of them.
  `#word` inside those ranges is not a tag.
- **D7:** `burrow_core::tags::front_matter_tags(value: &Value) -> Vec<String>`
  is the one way a front-matter `tags` value becomes tag names:
  - split every item (and a scalar) on commas and whitespace
  - strip a leading `#`
  - drop empty and all-digit names

  The index uses it. The properties block shows one chip per name it
  returns, so a chip always names a tag the index knows.

- [x] **Step 1: Write the failing tests:**

```rust
// tests/markdown.rs
#[test]
fn no_tags_inside_html() {
    for src in ["<!-- #draft -->\n", "<span style=\"color: #ff0000\">x</span>\n", "<pre>\n#inpre\n</pre>\n"] {
        assert!(parse(src).tags.is_empty(), "{src:?}");
    }
    assert_eq!(parse("text #real\n").tags.len(), 1);
}
```

  The D7 test goes in `tags.rs` tests. Feed `tags: [a b, "#c", 2024]` through
  `front_matter_tags` and assert the result is `["a", "b", "c"]`. Then
  assert that the index (`index::front`) produces the same names for that
  note.
- [x] **Step 2: Run them.** Expected: FAIL.
- [x] **Step 3: Implement.** Switch `display.rs`'s `list_items` (for
  `PropType::Tags`) and `chips.rs` to `front_matter_tags`.
- [x] **Step 4: Verify.** Run the core tests and `make container-check`. Run
  the fidelity comparison: it may only differ where a fixture had `#` inside
  HTML. List any such checks.
- [x] **Step 5: Commit.** Make two commits.
  - `fix(core): no tags inside HTML (SA-D1, LINK-04)`. It carries the §20
    entry:

    > `#word` inside HTML blocks, inline HTML or HTML comments is not a
    > tag, as links there are not links (Ben, 2026-12-13).
  - `fix: a tag chip names a tag the index knows (SA-D7, PROP-01)`

### Task 6: One front-matter reader

**Findings:** F31. **Ben's decision (2026-12-14): the last occurrence wins** (option (a) below).

**Files:**
- Modify: `crates/burrow-core/src/index/front.rs` (delete its saphyr
  `YamlLoader` path and its constants)
- Modify: `crates/burrow-core/src/index/mod.rs:~646`,
  `crates/burrow-core/src/tags.rs:~80`
- Read: `crates/burrow-core/src/frontmatter/parse.rs` (`props`,
  `mark_duplicates`)

**Interfaces:**
- The index derives `aliases` and `tags` from `frontmatter::parse`'s props
  (tags through Task 5's `front_matter_tags`). One reader parses every
  note, with one size cap and one depth cap.
- **The decision.** Today the index's loader lets the **last** occurrence of
  a duplicated `tags:` or `aliases:` key win. The properties block, per a
  §20 decision, shows every occurrence read-only with **no value**. Merged,
  one rule must win:
  - **(a)** the index keeps reading the last occurrence (frontmatter exposes
    the duplicate's raw value for the index only), or
  - **(b)** a duplicated key gives no tags or aliases, consistent with the
    property block.

  Ben chose **(a)**. The §20 entry, in this task's commit:

  > For the tag and alias index, a duplicated `tags` or `aliases` key reads
  > as its last occurrence, as before. The properties block still shows
  > every occurrence read-only (Ben, 2026-12-14).

- [x] **Step 1: Write the failing test** for Ben's chosen rule, on a note
  with `tags: [a]` then `tags: [b]`.
- [x] **Step 2: Implement.** Delete the loader path and run the index's
  existing tests unchanged; they must still pass.
- [x] **Step 3: Verify.** Run the core tests and `make container-check`.
- [x] **Step 4: Commit.**
  `refactor(core): one front-matter reader for properties and the index (SA-F31, PROP-01, LINK-04)`

### Task 7: Dates in core

**Findings:** F03.

**Files:**
- Move: `crates/burrow/src/properties/dates.rs`'s `Day`, `Time` and
  `parse_date_time` (`:~7-51,~165-190`) into
  `crates/burrow-core/src/frontmatter/dates.rs`
- Modify: `crates/burrow-core/src/frontmatter/mod.rs:~269-311`
  (`is_date` and `is_date_time` are built on them)
- Modify: `crates/burrow/src/properties/dates.rs`,
  `crates/burrow/src/properties/display.rs:~281-320`

**Interfaces:**
- `burrow_core::frontmatter::dates::{Day, Time, parse_date(&str) -> Option<Day>, parse_date_time(&str) -> Option<(Day, Time)>}`
  is the one validator. Core's type inference, the properties editors and
  display formatting all use it.
- The comparison table covers:
  - leap days and Feb 30
  - single-digit months
  - `T` versus a space separator
  - seconds and fractions
  - a trailing `Z` and offsets
  - surrounding whitespace

  Today's type inference must not change for any value a user has. If the
  three copies disagree on a value, keep core's inference result and say
  so; if that changes how a property displays, stop and report it.

- [x] **Step 1: Write the table test** in core, and run it against the
  three copies to show where they differ (a temporary harness is fine; it
  isn't committed).
- [x] **Step 2: Move the code and switch callers.** The properties block
  keeps only formatting and picker code.
- [x] **Step 3: Verify.** Run the core tests, `make container-check`, and the
  fidelity comparison (empty).
- [x] **Step 4: Commit.** `refactor: one date parser, in core (SA-F03, PROP-02)`

### Task 8: One name fold; path and title helpers

**Findings:** F30, F56, F14, F17.

**Files:**
- Modify (core):
  - `title.rs:~194-197`
  - `fs.rs:~279-281`
  - `trash.rs:~8-12`
  - `index/mod.rs:~611,~618`
  - `links/mod.rs:~414`
  - `vault/mod.rs:~153`
  - `search.rs:~1194`
- Modify (app):
  - `app/vault.rs:~1966-1975,~2038-2040`
  - `app/vault/moving.rs:~128,~1071-1101`
  - `app/vault/trashing.rs:~70-75`
  - `app/window/mod.rs:~621-646,~2686-2706`
  - `app/window/pane.rs:~1467`
  - `app/search_view.rs:~140`
  - `app/quick_switcher.rs:~155`
  - `app/preferences.rs:~75-82`
  - `app/switcher.rs:~62`
  - `properties/chips.rs:~52-60`
- Create: `crates/burrow/src/app/paths.rs`

**Interfaces:**
- `burrow_core::title::fold(name: &str) -> String` is the one
  case-insensitive fold for note and folder names.
- `burrow_core::title::names_clash(a: &str, b: &str) -> bool` is the clash
  test built on it.
- `burrow_core::title::is_taken(name: &str, names: impl IntoIterator<Item = impl AsRef<str>>) -> bool`
  checks a name against a set.
- `burrow_core::title::of_path(p: &Path) -> String` is the file-stem title.
- `app::paths::{tilde(p: &Path) -> String, ident(p: &Path) -> Option<FileIdent>}`
  hold the display path and inode helpers. Use the real type of today's
  helpers.
- Tags keep their own fold if §20 or LINK-04 defines one differently
  (check). Otherwise they use `fold` too.
- **The comparison table** covers three folds today: ASCII, Unicode
  lowercase, and NFC plus lowercase. Fixtures: `ß`/`SS`, `İ`/`i`, `é`
  composed versus decomposed, and `Straße`. The survivor is the strictest
  fold that today's rename/move clash checks already use. If a caller's
  visible result changes (a rename now refused or allowed), stop and report
  it.

- [x] **Step 1: Write the comparison table**, and the failing tests for
  `fold`, `names_clash`, `is_taken` and `of_path`.
- [x] **Step 2: Implement.** Switch the callers one file at a time and
  delete the copies.
- [x] **Step 3: Verify.** Run the core tests, `make container-check`, and the
  fidelity comparison (empty).
- [x] **Step 4: Commit.** Make two commits:
  - `refactor: one name fold and clash rule (SA-F30, SA-F56, NOTE-03)`
  - `refactor: one title-of-path and display-path helper (SA-F14, SA-F17)`

### Task 9: One `Splice`

**Findings:** F79.

**Files:**
- Modify:
  - `crates/burrow-core/src/edit.rs:~12-39`
  - `crates/burrow-core/src/frontmatter/edit.rs:~17-22`
  - `crates/burrow/src/editor/complete.rs:~157-164`
  - `crates/burrow-core/src/frontmatter/mod.rs:~212-221`
  - `frontmatter/edit.rs:~379-383`
  - `crates/burrow-core/src/fs.rs:~23-28`

**Interfaces:**
- `burrow_core::edit::Splice { range: Range<usize>, text: String }`, with
  `fn apply(&self, text: &mut String)`, replaces the other three shapes.
  Extra data a caller needed (a cursor position, a select-after range)
  stays on that caller's own result type, which wraps a `Splice`.
- One CR-aware line-ending detector, `fs::detect_line_ending`, is the
  survivor. `frontmatter`'s own copy calls it.

- [x] **Step 1: List each `Splice` shape's fields and users,** and the
  mapping to the shared type.
- [x] **Step 2: Convert one shape at a time.** The existing tests (for
  edit, frontmatter edits and completion) must pass unchanged.
- [x] **Step 3: Verify.** Run the core tests, `make container-check`, and the
  fidelity comparison (empty).
- [x] **Step 4: Commit.** `refactor(core): one Splice and one line-ending detector (SA-F79)`

### Task 10: Pure text logic out of the editor

**Findings:** F44, F83.

**Files:**
- Move to core:
  - `editor/complete.rs:~105-320` (`context`, `splice_*`, `clean`,
    `rank_headings`) → `burrow-core/src/links/complete.rs`
  - `editor/find.rs:~47-127` (`Edit`) → `burrow-core/src/search.rs`, or a
    `find` module if `search.rs` is still being split in R4. Ask the
    controller.
  - `editor/spell.rs:~95-110` (`embeds`) → replaced by the model (below)
  - `editor/images.rs:~75-110` (`display_size`) →
    `burrow-core/src/markdown/` (`images.rs`)
- Modify: `crates/burrow-core/src/markdown/parse.rs:~392-446`,
  `crates/burrow/src/editor/mod.rs:~2115-2124`

**Interfaces:**
- **F83:** the model records note embeds. Either `Style::Embed` ranges or a
  `no_spell: Vec<Range>` on the model; pick what restyle and spell need. The
  editor's per-restyle re-scan of raw line text goes.
- **The moves** keep their names and signatures. Their tests move with them,
  from `#[cfg(test)]` in the GUI crate into core tests. That's GTK-free, so
  they run on the host.

- [x] **Step 1: Move each unit with its tests** and build. No behaviour
  changes.
- [x] **Step 2: Implement F83.** Add a failing core test that an embed's
  range is in the model, then switch spell and restyle to it.
- [x] **Step 3: Verify.** Run the core tests, `make container-check`, and the
  fidelity comparison (empty).
- [x] **Step 4: Commit.** Make two commits:
  - `refactor: completion, find and image sizing are core text logic (SA-F44)`
  - `refactor: embeds come from the model (SA-F83, ED-11)`

### Task 11: Editor helpers

**Findings:** F34, F35, F67.

**Files:** `crates/burrow/src/editor/mod.rs:~1625-1670,~2090-2124,~2356-2366,~2611-2647`,
`editor/view.rs:~513-523,~545-675,~998-1000`, `editor/writing.rs:~371-382`,
`editor/complete.rs:~894-908,~1171-1184`

**Interfaces:**
- `marker_tags(el, kind, shown) -> …` is the one rule for which tags a
  marker gets. Both the full restyle and the incremental reveal use it
  (F34).
- `view::display_row_at(y)` and `view::hit_on_row(row, x, policy)` replace
  the two hit-testers. `is_hidden` is used everywhere (F35).
- `Inner::line_text(line)`, or a view-level `line_str(iter)`, replaces the
  six hand-rolled walks to get the cursor line's text (F67).

- [x] **Step 1: Read docs/spike/FINDINGS.md and spec §6.1** before touching
  the editor (AGENTS.md).
- [x] **Step 2: Implement each helper** and switch its callers.
- [x] **Step 3: Verify.** Run `make container-check`, the fidelity
  comparison (empty), and the release bench on long-5000. Keystroke and
  restyle times must stay within noise of the base.
- [x] **Step 4: Commit.** `refactor(editor): one marker-tag rule, one hit-tester, one line-text helper (SA-F34, SA-F35, SA-F67, ED-03)`

### Task 12: App and properties helpers

**Findings:** F22, F78, F54, F58, F63.

**Files:**
- **`.obsidian/app.json` (F22, F78):** `app/window/pane.rs:~442`,
  `app/preferences.rs:~356`, `app/vault.rs:~368,~465`. Add one
  `Vault::attachment_folder_for(note)` (or an
  `attachments_folder(root, settings)` helper). Also drop the type alias at
  `app/vault/properties.rs:~24`, and keep the generation check in one layer
  (`search_view.rs:~733`, `window/mod.rs:~1712`,
  `properties/mod.rs:~948`).
- **The dashed underline (F54):** `properties/links.rs:~11-15,~84-97` and
  `editor/view.rs:~1024-1028`. Export the constants and a
  `draw_dashes(snapshot, x1, x2, y, colour)` helper from `view.rs`.
- **Layout constants (F58):** `properties/mod.rs:~437-439`, `row.rs:~18-19`,
  `date.rs:~434-441`, `types_menu.rs:~36-49`. Use `row::KEY_COLUMN` and
  `types_menu::type_name`.
- **The invalid-entry toggle (F63):** `properties/{editors,date,chips,rename,add}.rs`.
  Add one `set_entry_invalid(&gtk::Entry, Option<&str>)`.

- [x] **Step 1: Implement each helper** and switch its callers.
- [x] **Step 2: Verify.** Run `make container-check` and the fidelity
  comparison (empty).
- [x] **Step 3: Commit.** Make one commit per finding group.

### Task 13: Close-out

- [x] **Step 1: Run every check.**
  - `make container-check`
  - `make container-fidelity`, plus the comparison against the Task 1
    baseline: only Task 5's listed differences
  - `make container-layout` and `make container-a11y`
  - the release bench

  Push and confirm CI is green. One known flake to watch: R2's CI once
  failed the `r1` fidelity check "choosing German from the menu re-checks
  the note in German" (the word wasn't underlined within 15 s), and it
  passed on a re-run. If it fails again, find the race and fix it; don't
  just re-run.
- [x] **Step 2: Tick the R3 findings** in the rectification ledger, and this
  plan's steps.
- [x] **Step 3: Write As built.** Cover every comparison table's outcome,
  where copies disagreed and which behaviour won, and Ben's Task 6
  decision.
- [x] **Step 4: Tell Ben what to look at.** D1, D6, D7, the new key-length
  message and Task 6 are user-visible. Say which of them an agent couldn't
  check.

## As built

R3 landed on `r3-core-rules` (draft PR #5), 2026-12-17. All 27 R3 findings
are fixed. One was partly waived: F79's line-ending half (see below). Every
task passed a task review, many after a fix round. The whole branch passed
a final review, and its fix wave passed a scoped re-review.

**How it ran.** Ben asked for light parallelism, so independent tasks ran at
the same time, each in its own worktree, and their branches were merged into
`r3-core-rules`:
- Tasks 2c, 4, 9 and 11, the Task 6 fix, and two follow-ups.

Two API session-limit stops interrupted agents mid-task. In each case the
work was resumed from the files the agent had left, and none was lost.

**Ben's decisions** (all in §20, R3 group):
- Titles, tag snippets and search snippets follow the editor's list marker
  rule (CommonMark).
- For the index, a duplicated `tags`/`aliases` key reads as its last
  occurrence.
- One accent-aware name comparison (NFC + lowercase) for clashes, links,
  tags and chips. Existing clashing notes are left alone.
- No tags inside HTML.
- Tag chips show the index's tag names. Adding or removing a chip changes
  only the item it touches, so untouched items stay byte for byte. A typed
  all-digit tag is refused with "A tag needs at least one letter".
- A link or image path with an invalid %-sequence is used as written.
- Front matter Burrow can't read as properties adds nothing to the index.
- A 1 MiB cap on expanded tag/alias text. Aliases are shared, not copied,
  under a 100,000-node budget, as with saphyr.
- "A property name can be at most 1,024 characters".
- Two more libspelling bugs fixed, plus the last word of a note is now
  checked.

**Extra work beyond the plan:**
- **Task 2b:** the German spell-check flake was a product bug. libspelling
  0.4.11 lets a stale check land after a language change. Fixed by
  discarding the running check first.
- **Task 2c and its follow-up:**
  - The same race on toggle, Add to Dictionary and Ignore.
  - Cursor moves and edits dropping the next word's underline.
  - The last word of a note never being checked.
- All four are fixed from Burrow's side and documented in editor-notes. A
  residual race remains until libspelling ships upstream commit b4e1fe04.

**Controller rulings:**
- **Key-length message:** an allowed visible change. Ben later confirmed
  the wording.
- **Find code:** `find::Edit` lives in a new `burrow-core/src/find.rs`, not
  `search.rs`, which R4 splits.
- **Table grid trim:** the grid trims only spaces and tabs, like table
  editing (§20).
- **Out of the fold's scope:** property-key comparison (`same_key`) and the
  NFD sort fold.
- **Two line-ending detectors stay:** `fs::detect_line_ending` and
  `frontmatter::newline` differ on a lone `\r`, and merging them would
  change saved files. Each comment explains why. This waives F79's
  line-ending half.
- **Adding a tag to a scalar `tags: a b`:** it becomes a block list, keeping
  `- a b`.
- **Hit-testing:** drops and right-clicks keep their two policies
  (`Hit::{Nearest, LeftOf}`), because they differ in one wrapped-line edge
  case.
- **Spell check and embeds:** spell check skips only what renders as an
  embed, so an escaped `![[…]]` is checked like text (§20).

**Caught by review and fixed:**
- **Task 6:** front-matter aliases could take gigabytes on the UI thread.
  YAML tags were ignored. A `>+` scalar changed.
- **Task 5:** chip edits rewrote whole tag lists, dropped non-name words and
  changed separators.
- **Task 10:** sized embeds in table cells were dropped.
- **Task 8:** the quick switcher compared names without accents.
- **Final review:** typed all-digit tags vanished, renames of accent twins
  weren't atomic, and long quoted keys were refused late.

**Known and accepted:**
- Notes that already hold accent twins keep both. A pending trash conflicts
  with creating an accent twin.
- Some minors are deferred; the final review triaged them as "can wait":
  - `nth_line` has a backwards precondition
  - `apply_splice` has no direct test
  - Add to Dictionary has no fidelity check
  - other open notes don't re-check after Add or Ignore (pre-existing)

