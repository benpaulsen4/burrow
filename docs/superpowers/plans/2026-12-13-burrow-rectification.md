# Burrow rectification sweep: roadmap and findings ledger

> **For agentic workers:** each milestone below gets its own detailed plan
> (the `superpowers:writing-plans` skill), written and committed at the start
> of that milestone as
> `docs/superpowers/plans/YYYY-MM-DD-burrow-r<N>-<name>.md`, then executed
> with superpowers:subagent-driven-development. This file is the ledger: tick
> a finding when the commit that fixes it lands, or waive it with a reason.

**Goal:** every finding of the 2026-12-13 slop audit is fixed or waived with
a reason, with no user-visible change beyond the agreed defect fixes.

**Spec:** `docs/superpowers/specs/2026-12-13-burrow-rectification-design.md`
(the rules every milestone follows are in its §3). Behaviour stays defined by
`docs/superpowers/specs/2026-11-08-burrow-v1-design.md`.

**Baseline:** `docs/superpowers/audit/2026-12-13-slop-audit.json`. Open the
`.html` beside it in a browser for each finding's evidence, reasoning and fix
hint; filter by ID.

## Roadmap

Each milestone is a branch off `main`, ends with Ben's checklist, and is
merged by Ben.

| # | Branch | Delivers | Findings |
|---|---|---|---|
| R1 | `r1-quick-wins` | CI runs tests as non-root with loud skips; `dev` and `fixture` Cargo features; residue and dead scaffolding deleted; isolated defects fixed | 28 |
| R2 | `r2-safety-net` | One fidelity harness kit; checks that can fail; `fidelity.rs` split; shared vault fixtures; injected seams instead of `cfg(test)` forks | 14 |
| R3 | `r3-core-rules` | One core function per text rule, called by editor, properties and app; no tags inside HTML; small helper copies merged | 27 |
| R4 | `r4-note-pipeline` | One note reader, one builder for index and search, structured snippets, visible search failure | 9 |
| R5 | `r5-app-components` | NoteWindow split into child components; Sidebar, Pane, switcher and move dialog as Relm4 components; `menu!`; one open-routing function | 14 |
| R6 | `r6-editor-structure` | LiveEditor and large core/properties files split; one completion controller; later fixes backfilled | 9 |

## Findings ledger

IDs, severities and titles are the audit's. A fix lands in a commit whose
message names the ID (`SA-F09`); IDs never go into code.

### R1 · Quick wins and isolated defects

- [x] **D2** (medium) Add property stores the type vault-wide before the add, and never rolls it back when the add is refused
- [x] **D3** (medium) Decoded image textures (including failures) are cached for the editor's lifetime and never invalidated
- [x] **D4** (low) The parser's private image-extension list lacks .bmp, which the vault's list has
- [x] **D5** (low) Unresolved wikilinks like [[2026.Q1]] or [[Mr.Smith]] can never be created
- [x] **D8** (low) Any command-line argument routes into the dev-mode parser
- [x] **D9** (low) Middle-click opens search/tag rows in a new window but does nothing on tree rows
- [x] **D10** (low) Temp/backup names can collide with leftovers from an earlier run, and nothing retries
- [x] **D11** (low) Quick switcher strips only '.md'/'.MD', despite 'ignoring case'
- [x] **F12** (high) Every permission-failure test silently passes as root, and CI runs cargo test as root
- [x] **F15** (medium) Plan-scaffolding #[allow(dead_code)]s survive with stale 'later task' / 'for tests' justifications, keeping dead code alive
- [x] **F26** (medium) Dev harness and its editor hooks ship ungated in the release binary
- [x] **F29** (medium) Review-round, checklist and plan-task references in source comments that resolve nowhere
- [x] **F45** (medium) ~60 test-harness-only pub methods live on the product LiveEditor API
- [x] **F52** (low) Stale docs: dev modes 'replaced in milestone 3', a misplaced doc comment, and an outdated spec header and AGENTS.md
- [x] **F55** (low) Agent review-round residue in test files
- [x] **F60** (low) Checklist item IDs B1–B4 in code collide with the spec's board IDs
- [x] **F62** (low) SidebarItem 'path' GObject property is vestigial
- [x] **F64** (low) Dead bench branch behind an always-true const, citing an old task
- [x] **F65** (low) is_code_block doc promises indented blocks that never produce an element
- [x] **F69** (low) splice_for has match arms that can't be reached
- [x] **F70** (low) M2 header-spike flags and probe still kept after the real properties block replaced them
- [x] **F71** (low) Superseded and stale Xvfb scripts
- [x] **F73** (low) Metainfo store copy says tasks are kept in front matter
- [x] **F74** (low) Block-placement rule documented three times
- [x] **F75** (low) Test/bench fixture generator compiled into the production library
- [x] **F81** (low) Spacing code comments narrate the previous tag-based implementation
- [x] **F84** (low) Hard-coded date fallback and hand-declared glibc FFI in the date picker
- [x] **F87** (low) Recursive file count runs synchronously on the main thread before trashing a folder

### R2 · Safety net

- [x] **F01** (high) Per-feature fidelity modules each re-implement the same setup helpers
- [x] **F11** (high) fidelity.rs is a 4,100-line god file with 350–540-line check functions
- [x] **F27** (medium) Four separate PASS/FAIL reporters across the harness
- [x] **F28** (medium) Vault fixture setup copy-pasted in 60 tests, while two identical vault_of helpers exist
- [x] **F33** (medium) ~48 #[cfg(test)] forks swap production paths inside the vault service, so 120+ vault tests run a differently compiled Vault
- [x] **F37** (medium) AT-SPI 'editor text' screen prints the hidden-marker counts but never judges them
- [x] **F38** (medium) Fixed 500 ms sleep-loop `settle()` is called 70 times in fidelity.rs, while condition waits already exist
- [x] **F46** (medium) Self-contained feature checks rerun unchanged once per fidelity fixture
- [x] **F47** (medium) Layout probe can't fail a run: exit status ignores FAILs and it isn't in CI
- [x] **F48** (medium) Window-message assertions match Debug strings, and the negative ones can pass vacuously
- [x] **F72** (low) a11y.rs and layout.rs each carry their own widget walker and timed step queue; the leak probe lives in app/
- [x] **F85** (low) Source-grepping lint test with a hand-rolled Rust lexer and hard-coded per-file popover counts
- [x] **F90** (low) Watcher scenarios bundled into one timing-sensitive mega-test
- [x] **F91** (low) Trivial paths tested twice or as restated config

### R3 · One rule per concept in core

- [x] **D1** (medium) Tags are found inside HTML blocks, comments and attributes, where links are not
- [x] **D6** (low) Two table-row splitters disagree: the grid shows a phantom cell that editing doesn't see
- [x] **D7** (low) Tag chips split tags differently from the tag index, so a chip can name a tag that doesn't exist
- [x] **F03** (high) YAML date and date-time parsing implemented three times with different validation
- [x] **F09** (high) GTK line-break tokenizing (\n, \r\n, lone \r, U+2029) reimplemented five times
- [x] **F14** (medium) Identical file-stem 'title' helper copied seven times
- [x] **F17** (medium) Path-for-display `tilde` reimplemented as `display_path`; `stem` duplicated
- [x] **F19** (medium) List and task marker recognition reimplemented about 7 times with drifting rules
- [x] **F22** (medium) .obsidian/app.json read and parsed in four places
- [x] **F24** (medium) Two divergent percent_decode implementations (editor vs core)
- [x] **F30** (medium) Case-insensitive name/tag comparison hand-rolled in many places with three different folds
- [x] **F31** (medium) Two YAML front-matter readers parse every note, with conflicting duplicate-key rules
- [x] **F34** (medium) Marker-tag rules encoded twice: full restyle vs incremental reveal
- [x] **F35** (medium) Two near-identical point-to-iter hit-testers in view.rs, each with its own 'is hidden' test
- [x] **F44** (medium) Core/editor seam drawn inconsistently: pure text logic kept in the GUI crate
- [x] **F53** (low) Identical tab-stop `columns` helper in two modules
- [x] **F54** (low) The dashed unresolved-link underline is copied from editor/view.rs
- [x] **F56** (low) Identical inode helpers and a third 'name taken in any case' check
- [x] **F57** (low) The YAML line-break character set is written out in four places
- [x] **F58** (low) Layout magic numbers and strings are duplicated instead of shared
- [x] **F59** (low) Callout-header regex copied three times
- [x] **F63** (low) The entry invalid-state toggle is copied five times
- [x] **F67** (low) 'Text of the cursor's line' fetched by six hand-rolled iter walks
- [x] **F68** (low) The app's key validation mirrors core's written_key and has already drifted from it
- [x] **F78** (low) Small ceremony: a type alias for nothing, a duplicated app.json read, triple staleness checks
- [x] **F79** (low) Four Splice shapes and three line-ending notions across the text layer
- [x] **F83** (low) Embeds re-scanned from raw line text on every restyle, beside the model's own wikilink parse

### R4 · One note pipeline

Plan: `2026-12-17-burrow-r4-note-pipeline.md`. Ben's decisions are in it (NUL notes title-only, one snippet look, a search failure page).

- [x] **F04** (high) Five separate snippet-windowing implementations, plus a second pass in the app
- [x] **F05** (high) 'Read a note as text' implemented five times, and the copies have drifted on NUL and size rules
- [x] **F06** (high) Index and search Corpus are parallel copies: build, rename, under, title_of, snippet
- [x] **F13** (high) The app re-strips Markdown markers heuristically from snippets that core already parsed
- [x] **F21** (medium) vault::reprefix exists but is reimplemented in five places, and Moves::map duplicates watch::remap
- [x] **F50** (medium) search.rs is a 1212-line module with six concerns
- [x] **F51** (medium) Corpus::build parses on default-stack threads; Index::build gives the same parser 8 MiB 'because it recurses'
- [x] **F77** (low) A panicked search fill silently becomes 'No notes contain …'
- [x] **F80** (low) Small helpers re-implemented: lexical path normalising x3, hidden-name check, range merge

### R5 · App structure and Relm4

Plan: `2026-12-21-burrow-r5-app-components.md`. Ben's decisions are in it (R4's as-written rows confirmed, the tag cut around its tag, one Show in Files failure toast). R3's parked chips-row test moves to R6, with the properties split.

- [x] **F02** (high) vault.rs is a god service: ~2,440 non-test lines around a ~50-field Inner
- [x] **F07** (high) NoteWindow is a 3,645-line god component that owns every window feature
- [x] **F08** (high) Sidebar::new is a ~600-line constructor of nested closures and Rc<RefCell> webs
- [x] **F16** (medium) 'Shown here / owner window / new window / open here' dispatch copy-pasted four times
- [x] **F18** (medium) SearchView and TagView are parallel near-copies
- [x] **F23** (medium) RenameFailure mirrors MoveError, and the window converts it back to MoveError to build text
- [x] **F32** (medium) Pane::open is a ~190-line constructor with 7 parameters
- [x] **F41** (medium) Main menu hand-built as gio::Menu despite the 'menus are declared' rule
- [x] **F42** (medium) Pane keeps four copies of its note path and wires callbacks two different ways
- [x] **F43** (medium) Three different component styles for sibling sidebar/search views
- [x] **F61** (low) History-walk closure and the 'nothing left to show' fallback duplicated
- [x] **F66** (low) 'Not behind a dialog' guard and 'Still updating links' toast repeated inline
- [x] **F76** (low) Launcher error handling written three ways despite the LaunchWith abstraction
- [x] **F86** (low) Shared UI helpers live in whichever feature module wrote them first

### R6 · Editor and properties structure

Plan: `2026-12-22-burrow-r6-editor-structure.md`. Ben's decisions are in it (lists wrap everywhere, the editor's `]` rule, stale text edits refused, R5's Preferences toast confirmed). R3's parked chips-row test is in its Task 6.

- [x] **F10** (high) editor/mod.rs is a god module: 400-line constructor, ~50-field Inner, restyle and spacing engine inline
- [x] **F20** (medium) markdown::parse's visit() is a single 525-line match
- [x] **F25** (medium) link_entry.rs re-implements the editor's wikilink-autocomplete controller
- [x] **F36** (medium) Three near-1,000-line files that mix concerns
- [x] **F39** (medium) Fixes adopted from M6 onward never backfilled: ISO_Enter, IME-preedit tracking, list stepping
- [x] **F40** (medium) edit.rs bundles five unrelated editing features in one file
- [x] **F82** (low) Two debounce idioms side by side
- [x] **F88** (low) Token-tag application loop duplicated between highlight_edited and highlight_block
- [x] **F89** (low) Set edits have no staleness check, but SetList edits do

### Waived

- [x] **F49** Plans embed ~95k lines of Rust: a frozen, diverged shadow of the codebase. Waived: the old plans are history; from R1 on, plans name interfaces, not code bodies (rectification design §3).

## Sweep done (2026-12-22)

The rectification sweep is complete. Every finding of the 2026-12-13 slop
audit is fixed, or waived with a reason (F49; F79's line-ending half, in
R3). The sweep ran in six milestones, R1 to R6, each merged through its
own PR (#3 to #8 and R6's), with each plan's "As built" recording what
changed, how and why.

**What changed across the sweep:**
- **R1:** CI runs as a non-root user, the dev harness sits behind a `dev`
  feature, and the isolated defects are fixed.
- **R2:** one harness kit, checks that can fail, and injected seams.
- **R3:** one core rule per text concept.
- **R4:** one note pipeline and one snippet routine.
- **R5:** the app's components and Relm4.
- **R6:** the editor's and properties' structure, and one key vocabulary.

**Guards added along the way:**
- every fidelity check runs on every fixture
- the layout probe (84 → 146 checks)
- the accessibility audit, with its baselines
- the parser pin
- `check-pot.sh`
- the Xvfb container guard

**Left for Ben to check by hand**, from each milestone's As built:
- dark mode across the app
- Orca: the sidebar, menus, side panel, snippets, pickers and the property
  link entry
- IME composing in the editor, the chips and the link entry
- drag and drop in the sidebar
- focus after pickers close
- wrap feel in lists
- the toasts Ben confirmed or is asked to confirm (R5 Preferences, R6's
  any-refusal restore)

