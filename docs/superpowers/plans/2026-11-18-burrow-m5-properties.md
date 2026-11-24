# Burrow Milestone 5: Properties Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The properties block in the note header: front matter shown as typed rows, edited surgically so the YAML diff is minimal, with Add property, type changes stored the way Obsidian stores them, list chips with suggestions from the vault, and date pickers.

**Architecture:**
- **burrow-core gains the pure parts, test-first:**
  - `frontmatter`: the model (`parse` with byte spans, `infer`, `fits`), and `frontmatter::edit`, surgical edits whose every splice is re-parsed and checked before it's returned
  - `frontmatter::types`: `types.json`, read and written without losing anything Obsidian put there
  - the index learns property names and values (`Index::property_names`, `property_values`).
- **burrow:**
  - `properties/` is the block in the note header (ED-24): rows per type, editors, chips, the date picker, the Add property popover and the type menu.
  - Every edit goes through one path in the pane: re-read the buffer, check the row still names the same key, splice, and apply as one undo step. Autosave writes it, so FILE-02's rules apply unchanged.

**Tech Stack:** Rust 2024, Relm4 0.11 (`libadwaita`, `gnome_49`), gtk4-rs 0.11, libadwaita-rs 0.9, sourceview5 0.11 (`v5_22`), comrak 0.59, saphyr and saphyr-parser =0.3.4, serde_json (with `preserve_order`), gettext-rs 0.8. GNOME 51 runtime (GTK 4.24, libadwaita 1.10, GtkSourceView 5.22).

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Read these first:
- §7, all of it (PROP-01 to PROP-06)
- §6: ED-05, ED-06, ED-24 and §6.1
- §5: NOTE-02, NOTE-03; FILE-01 to FILE-04
- §15
- §20, especially "Decided while planning milestone 5".

**Roadmap:** `docs/superpowers/plans/2026-11-08-burrow-v1.md`, milestone 5. The narrow summary row (G1) moved to milestone 8 (Ben, 2026-11-18).

## Global Constraints

The constraints are in `.superpowers/sdd/2026-11-18-burrow-m5-properties/global-constraints.md`, and every task is bound by them. In short:
- Milestone 4's constraints still hold: versions, files on disk are the truth (FILE-01 to FILE-03), buffer integrity, GTK safety (G1, G2, G3, G11), no colour literals, §15 copy through gettext, re-entrancy, and the Xvfb-only GUI.
- YAML is read only with `saphyr` and `saphyr-parser` =0.3.4, with the 64 KB and depth-64 guards.
- Static UI is declared with Relm4's `view!`.
- Controls for later milestones stay out until they're built: the Tags section and tag clicks (M6), the callout picker (M7), the backlinks bottom sheet and the properties summary row (M8).

## Execution order and parallelism

| Stage | Tasks | How |
|---|---|---|
| A1 | 1 | In its own worktree off `m5-draft`. |
| A2 | 2, 3, 4 | In parallel, each in its own worktree, after Task 1 merges. |
| B | 5 → 6 → 7 → 8 → 9 | One at a time on `m5-draft`. |
| C | 10 | Last. |

## How this plan was built, and how it executes

Every task below was built for real while this plan was being written. Each section comes from verified code, not written ahead of it.

**The work ran in this order:**
1. **Stage A (core):** Task 1 first, then Tasks 2, 3 and 4 in parallel worktrees, each test-first, reviewed, fixed, and merged into the staging branch `m5-draft`. Task 2, which splices bytes into users' notes, had a fuzzing review and a scoped re-review.
2. **Stage B (app):** Tasks 5–9 ran one at a time on `m5-draft`.
3. **Reviews:** a separate agent reviewed each task, and its findings were fixed. Tasks 8 and 9 were finished and reviewed on Sonnet after the Opus limit ran out on 2026-11-19.

**Controller steps:** four small fixes were made by the controller and appear as the last steps of Tasks 4, 6 and 8: the core rulings in §20, a removal check for duplicated keys, Esc in the title with Caps Lock on, and a crash on opening a note holding a NUL byte (milestone 3's).

**Rulings:** every ruling made along the way is in spec §20, under "Decided while planning milestone 5", including Ben's answers of 2026-11-18.

**Reading the steps:** each task's steps reproduce its commits on `m5-draft` exactly. Fix rounds are folded into each section, so read every task to its end.

**Execution, once Ben approves this plan:** merge `m5-draft` into `m5-properties`, then do Task 10. Nobody reimplements Tasks 1–9 from this text. The text is the record and the review surface.

## File structure

| File | Responsibility | Task |
|---|---|---|
| `crates/burrow-core/src/frontmatter/mod.rs`, `parse.rs` | The model: `parse` with byte spans, `PropType`, `Value`, `ReadOnly`, `infer`, `fits` | 1 |
| `crates/burrow-core/src/frontmatter/edit.rs` | Surgical edits: `set_value`, `rename_key`, `remove`, `add`, and the check every splice passes | 2 |
| `crates/burrow-core/src/frontmatter/types.rs` | `types.json`: `TypesFile`, `types_path`, `load`, `save` | 3 |
| `crates/burrow-core/src/index/front.rs`, `index/mod.rs` | Property names and values across the vault | 4 |
| `crates/burrow/src/properties/mod.rs`, `row.rs`, `display.rs` | The block, its rows, and pure display logic | 5 |
| `crates/burrow/src/properties/editors.rs`, `rename.rs` | Text, number and checkbox editors; rename and remove | 6 |
| `crates/burrow/src/properties/chips.rs`, `suggest.rs`, `links.rs` | List chips, suggestions, links in values | 7 |
| `crates/burrow/src/properties/date.rs`, `dates.rs` | The date and date-time picker; pure date rules | 8 |
| `crates/burrow/src/properties/add.rs`, `types_menu.rs` | Add property (B1), the first property, the type menu | 9 |
| `crates/burrow/src/app/window/pane.rs`, `note_header.rs`, `app/vault.rs`, `editor/mod.rs`, `app/context_menu.rs` | The edit path, the header, the vault's types, invalid front matter left visible, the shared pointer-menu helper | 5–9 |
| `tools/sample-vault.sh` | `Properties.md` and `Broken properties.md` for hand testing | 5–8 |

## Tasks

### Task 1: Front matter model: parse with spans, types, inference

**Requirements:** PROP-01, PROP-02, PROP-05, PROP-06, and spec §20 "Decided while planning milestone 5".

**Files:**
- Create: `crates/burrow-core/src/frontmatter/mod.rs` (public types, `parse`, `infer`, `fits`)
- Create: `crates/burrow-core/src/frontmatter/parse.rs` (the YAML walk)
- Create: `crates/burrow-core/src/frontmatter/tests.rs`
- Modify: `crates/burrow-core/src/lib.rs` (`pub mod frontmatter;`)

**Interfaces:**

````rust
pub enum PropType { Text, List, Number, Checkbox, Date, DateTime, Tags, Aliases }
impl PropType {
    pub fn as_str(self) -> &'static str;
    pub fn from_name(name: &str) -> Option<PropType>;
    pub fn special(key: &str) -> Option<PropType>;
}
pub enum ListStyle { Flow, Block }
pub enum Value { Empty, Bool(bool), Number(String), Text(String), List { items: Vec<String>, style: ListStyle } }
pub enum ReadOnly { Nested, MultiLine, AnchorOrAlias, DuplicateKey, ComplexKey, CommentInList }
pub struct Prop { pub key: String, pub key_span: Range<usize>, pub value_span: Range<usize>, pub entry_span: Range<usize>, pub value: Value, pub read_only: Option<ReadOnly>, pub raw: String }
pub struct Block { pub span: Range<usize>, pub body: Range<usize>, pub newline: &'static str, pub props: Vec<Prop> }
pub enum Parsed { None, Invalid { span: Range<usize> }, Block(Block) }
pub fn parse(text: &str) -> Parsed;
pub fn infer(value: &Value) -> PropType;
pub fn fits(value: &Value, ty: PropType) -> bool;
````

**Verification:** unit-tested. `cargo test -p burrow-core frontmatter` ran 51 tests, including every char-boundary truncation of a representative block in LF, CRLF and CR. `cargo test --workspace` (708 passed), `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check` all pass.

- [x] **Step 1: Write the failing tests**

In `crates/burrow-core/src/lib.rs`, add this line after `pub mod fixture;`:

````rust
pub mod frontmatter;
````

Create `crates/burrow-core/src/frontmatter/mod.rs` holding only:

````rust
#[cfg(test)]
mod tests;
````

Create `crates/burrow-core/src/frontmatter/tests.rs`:

````rust
use super::*;

/// The block of a note that must have valid front matter.
fn block(text: &str) -> Block {
    match parse(text) {
        Parsed::Block(b) => b,
        other => panic!("expected a block in {text:?}, got {other:?}"),
    }
}

/// A note whose front matter body is `yaml`.
fn note(yaml: &str) -> String {
    format!("---\n{yaml}---\n# Body\n")
}

/// The only property of `yaml`.
fn one(text: &str) -> Prop {
    let mut props = block(text).props;
    assert_eq!(props.len(), 1, "{text:?}");
    props.remove(0)
}

/// Asserts what each span of `p` covers in `text`.
#[track_caller]
fn spans(text: &str, p: &Prop, key: &str, value: &str, entry: &str) {
    assert_eq!(&text[p.key_span.clone()], key, "key span");
    assert_eq!(&text[p.value_span.clone()], value, "value span");
    assert_eq!(&text[p.entry_span.clone()], entry, "entry span");
    assert_eq!(p.raw, value, "raw");
}

fn text(s: &str) -> Value {
    Value::Text(s.into())
}

fn number(s: &str) -> Value {
    Value::Number(s.into())
}

fn list(items: &[&str], style: ListStyle) -> Value {
    Value::List {
        items: items.iter().map(|s| s.to_string()).collect(),
        style,
    }
}

#[track_caller]
fn read_only(yaml: &str, why: ReadOnly, raw: &str) {
    let t = note(yaml);
    let p = &block(&t).props[0];
    assert_eq!(p.read_only, Some(why), "{yaml:?}");
    assert_eq!(p.value, Value::Empty, "{yaml:?}");
    assert_eq!(p.raw, raw, "{yaml:?}");
    assert_eq!(&t[p.value_span.clone()], raw, "{yaml:?}");
}

#[track_caller]
fn invalid(t: &str) {
    assert!(matches!(parse(t), Parsed::Invalid { .. }), "{t:?}");
}

// The block itself.

#[test]
fn block_spans_with_exact_bytes() {
    let t = "---\ntitle: Hello\n---\n# Body\n";
    let b = block(t);
    assert_eq!(b.span, 0..21);
    assert_eq!(b.body, 4..17);
    assert_eq!(b.newline, "\n");
    let p = &b.props[0];
    assert_eq!(p.key, "title");
    assert_eq!(p.key_span, 4..9);
    assert_eq!(p.value_span, 11..16);
    assert_eq!(p.entry_span, 4..17);
    assert_eq!(p.value, text("Hello"));
    assert_eq!(p.read_only, None);
    assert_eq!(p.raw, "Hello");
}

#[test]
fn a_block_at_the_end_of_the_text_has_no_final_newline() {
    let t = "---\na: 1\n---";
    let b = block(t);
    assert_eq!(b.span, 0..t.len());
    assert_eq!(b.body, 4..9);
}

#[test]
fn an_empty_block_is_an_empty_map() {
    let t = "---\n\n---\nBody";
    let b = block(t);
    assert_eq!(b.span, 0..9);
    assert_eq!(b.body, 4..5);
    assert!(b.props.is_empty());
    assert!(block("---\n# only a comment\n---\n").props.is_empty());
}

#[test]
fn no_front_matter() {
    for t in [
        "",
        "# Note\n",
        "---\na: 1\n",
        "\n---\na: 1\n---\n",
        "# Note\n---\na: 1\n---\n",
        "---\n---\n",
        " ---\na: 1\n---\n",
        "---\na: 1\n...\n",
    ] {
        assert_eq!(parse(t), Parsed::None, "{t:?}");
    }
}

#[test]
fn bom_is_outside_the_block() {
    let t = "\u{feff}---\na: 1\n---\nBody";
    let b = block(t);
    assert_eq!(b.span, 3..16);
    assert_eq!(b.body, 7..12);
    assert_eq!(b.props[0].key_span, 7..8);
    assert_eq!(b.props[0].value_span, 10..11);
}

#[test]
fn crlf() {
    let t = "---\r\na: 1 # one\r\nb:\r\n  - x\r\n  - y\r\nc: |\r\n  k\r\nd:\r\n---\r\nBody";
    let b = block(t);
    assert_eq!(b.newline, "\r\n");
    assert_eq!(&t[b.span.clone()], &t[..t.len() - 4]);
    assert_eq!(&t[b.body.clone()], &t[5..t.len() - 9]);
    spans(t, &b.props[0], "a", "1", "a: 1 # one\r\n");
    spans(
        t,
        &b.props[1],
        "b",
        "- x\r\n  - y",
        "b:\r\n  - x\r\n  - y\r\n",
    );
    assert_eq!(b.props[1].value, list(&["x", "y"], ListStyle::Block));
    spans(t, &b.props[2], "c", "|\r\n  k", "c: |\r\n  k\r\n");
    assert_eq!(b.props[2].read_only, Some(ReadOnly::MultiLine));
    spans(t, &b.props[3], "d", "", "d:\r\n");
}

#[test]
fn lone_cr() {
    let t = "---\ra: 1\rb: [x]\rc:\r---\rBody";
    let b = block(t);
    assert_eq!(b.newline, "\r");
    assert_eq!(b.body, 4..19);
    spans(t, &b.props[0], "a", "1", "a: 1\r");
    spans(t, &b.props[1], "b", "[x]", "b: [x]\r");
    spans(t, &b.props[2], "c", "", "c:\r");
}

// Scalars.

#[test]
fn plain_and_quoted_scalars() {
    let t = note("a: plain words\nb: 'it''s'\nc: \"say \\\"hi\\\"\\n\\u00e9\"\nd: ''\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "plain words", "a: plain words\n");
    assert_eq!(b.props[0].value, text("plain words"));
    spans(&t, &b.props[1], "b", "'it''s'", "b: 'it''s'\n");
    assert_eq!(b.props[1].value, text("it's"));
    let c = "\"say \\\"hi\\\"\\n\\u00e9\"";
    spans(&t, &b.props[2], "c", c, &format!("c: {c}\n"));
    assert_eq!(b.props[2].value, text("say \"hi\"\né"));
    spans(&t, &b.props[3], "d", "''", "d: ''\n");
    assert_eq!(b.props[3].value, text(""));
}

#[test]
fn comments_stay_out_of_values() {
    let t = note(
        "# top\na: 1   # one\n# between\nb: 'q'  # two\nc: \"r\" # three\nd: [x, y]   # four\ne: # five\n# end\n",
    );
    let b = block(&t);
    assert_eq!(b.props.len(), 5);
    spans(&t, &b.props[0], "a", "1", "a: 1   # one\n");
    spans(&t, &b.props[1], "b", "'q'", "b: 'q'  # two\n");
    spans(&t, &b.props[2], "c", "\"r\"", "c: \"r\" # three\n");
    spans(&t, &b.props[3], "d", "[x, y]", "d: [x, y]   # four\n");
    spans(&t, &b.props[4], "e", "", "e: # five\n");
    assert_eq!(b.props[4].value, Value::Empty);
}

#[test]
fn an_empty_value_sits_at_the_end_of_the_key() {
    let t = note("a:\nb :\n'c':   \nd:\n");
    let b = block(&t);
    assert_eq!(b.props[0].value_span, 6..6);
    assert_eq!(&t[..6], "---\na:");
    spans(&t, &b.props[1], "b", "", "b :\n");
    assert_eq!(&t[..b.props[1].value_span.start], "---\na:\nb :");
    assert_eq!(&t[..b.props[2].value_span.start], "---\na:\nb :\n'c':");
    assert!(b.props.iter().all(|p| p.value == Value::Empty));
}

#[test]
fn a_scalar_on_the_line_after_its_key() {
    let t = note("a: # why\n  hello\nb: 1\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "hello", "a: # why\n  hello\n");
    assert_eq!(b.props[0].value, text("hello"));
}

#[test]
fn an_empty_value_at_the_end_of_the_text() {
    let t = "---\nkey:\n---";
    let p = one(t);
    assert_eq!(p.value_span, 8..8);
    assert_eq!(p.entry_span, 4..9);
    assert_eq!(p.value, Value::Empty);
}

#[test]
fn null_is_empty_but_keeps_its_span() {
    for v in ["null", "Null", "NULL", "~"] {
        let t = note(&format!("a: {v}\n"));
        let p = one(&t);
        assert_eq!(p.value, Value::Empty, "{v}");
        assert_eq!(&t[p.value_span.clone()], v);
    }
    assert_eq!(one(&note("a: 'null'\n")).value, text("null"));
}

#[test]
fn multi_byte_keys_and_values() {
    let t = note("日本: 語 # ñ\né: [ü, \"ö\"]\n");
    let b = block(&t);
    spans(&t, &b.props[0], "日本", "語", "日本: 語 # ñ\n");
    assert_eq!(b.props[0].key, "日本");
    assert_eq!(b.props[0].key_span, 4..10);
    assert_eq!(b.props[0].value_span, 12..15);
    spans(&t, &b.props[1], "é", "[ü, \"ö\"]", "é: [ü, \"ö\"]\n");
    assert_eq!(b.props[1].value, list(&["ü", "ö"], ListStyle::Flow));
}

#[test]
fn quoted_keys_are_decoded_and_span_their_quotes() {
    let t = note("'it''s': 1\n\"a\\tb\" : 2\nordered parts: 3\n");
    let b = block(&t);
    spans(&t, &b.props[0], "'it''s'", "1", "'it''s': 1\n");
    assert_eq!(b.props[0].key, "it's");
    spans(&t, &b.props[1], "\"a\\tb\"", "2", "\"a\\tb\" : 2\n");
    assert_eq!(b.props[1].key, "a\tb");
    assert_eq!(b.props[2].key, "ordered parts");
}

#[test]
fn yaml_1_2_numbers() {
    for v in [
        "0", "12", "-3", "+4", "1.5", "-0.5", ".5", "5.", "1e3", "1.5E-3", "0x1F", "0o17", ".inf",
        "-.INF", "+.Inf", ".nan", ".NaN", ".NAN",
    ] {
        let p = one(&note(&format!("a: {v}\n")));
        assert_eq!(p.value, number(v), "{v}");
        assert_eq!(infer(&p.value), PropType::Number, "{v}");
    }
    for v in [
        "1_000", "0b11", "017x", "1.2.3", "0xZZ", "0o8", "e3", "+", ".", "inf", "nan", "1e",
    ] {
        let p = one(&note(&format!("a: {v}\n")));
        assert_eq!(p.value, text(v), "{v}");
        assert_eq!(infer(&p.value), PropType::Text, "{v}");
    }
    assert_eq!(one(&note("a: '12'\n")).value, text("12"));
}

#[test]
fn only_yaml_1_2_booleans_are_booleans() {
    for (v, b) in [
        ("true", true),
        ("True", true),
        ("TRUE", true),
        ("false", false),
        ("False", false),
        ("FALSE", false),
    ] {
        let p = one(&note(&format!("a: {v}\n")));
        assert_eq!(p.value, Value::Bool(b), "{v}");
        assert_eq!(infer(&p.value), PropType::Checkbox);
    }
    for v in ["yes", "no", "on", "off", "y", "n", "tRUE"] {
        let p = one(&note(&format!("a: {v}\n")));
        assert_eq!(p.value, text(v), "{v}");
        assert_eq!(infer(&p.value), PropType::Text);
    }
    assert_eq!(one(&note("a: \"true\"\n")).value, text("true"));
}

// Lists.

#[test]
fn flow_lists() {
    let t = note("a: [x, 'y z', \"w\", 1, true] # c\nb: []\nc: [p,\n  q]\nd: 1\n");
    let b = block(&t);
    spans(
        &t,
        &b.props[0],
        "a",
        "[x, 'y z', \"w\", 1, true]",
        "a: [x, 'y z', \"w\", 1, true] # c\n",
    );
    assert_eq!(
        b.props[0].value,
        list(&["x", "y z", "w", "1", "true"], ListStyle::Flow)
    );
    spans(&t, &b.props[1], "b", "[]", "b: []\n");
    assert_eq!(b.props[1].value, list(&[], ListStyle::Flow));
    spans(&t, &b.props[2], "c", "[p,\n  q]", "c: [p,\n  q]\n");
    assert_eq!(b.props[2].value, list(&["p", "q"], ListStyle::Flow));
    assert_eq!(b.props[2].read_only, None);
}

#[test]
fn indented_block_lists() {
    let t = note("a:\n  - x\n  - 'y' # c\n# own line\nb: 1\n");
    let b = block(&t);
    spans(
        &t,
        &b.props[0],
        "a",
        "- x\n  - 'y'",
        "a:\n  - x\n  - 'y' # c\n",
    );
    assert_eq!(b.props[0].value, list(&["x", "y"], ListStyle::Block));
    assert_eq!(b.props[1].key, "b");
}

#[test]
fn unindented_block_lists() {
    let t = note("a: # head\n- x\n- y\nb:\n- z\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "- x\n- y", "a: # head\n- x\n- y\n");
    assert_eq!(b.props[0].value, list(&["x", "y"], ListStyle::Block));
    spans(&t, &b.props[1], "b", "- z", "b:\n- z\n");
}

#[test]
fn a_block_list_ending_in_an_empty_item() {
    let t = note("a:\n  - x\n  -\nb: 1\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "- x\n  -", "a:\n  - x\n  -\n");
    assert_eq!(b.props[0].value, list(&["x", ""], ListStyle::Block));
}

// Read-only values (PROP-05, §20).

#[test]
fn multi_line_strings() {
    read_only("a: |\n  x\n  y\nb: 1\n", ReadOnly::MultiLine, "|\n  x\n  y");
    read_only("a: >-\n  x\n  y\n", ReadOnly::MultiLine, ">-\n  x\n  y");
    read_only("a: plain\n  fold\n", ReadOnly::MultiLine, "plain\n  fold");
    read_only(
        "a: 'quoted\n  fold'\n",
        ReadOnly::MultiLine,
        "'quoted\n  fold'",
    );
    read_only(
        "a: \"dq\n  fold\" # c\n",
        ReadOnly::MultiLine,
        "\"dq\n  fold\"",
    );
    read_only("a: |\nb: 1\n", ReadOnly::MultiLine, "|");
    read_only("a:\n  - |\n    x\n", ReadOnly::MultiLine, "- |\n    x");
    read_only("a:\n  - x\n    y\n", ReadOnly::MultiLine, "- x\n    y");
}

#[test]
fn a_block_scalars_entry_stops_before_what_follows_it() {
    let t = note("a: |\n  x\n\n# later\nb: 1\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "|\n  x", "a: |\n  x\n");
    assert_eq!(b.props[1].key, "b");
}

#[test]
fn nested_values() {
    read_only("a:\n  b: 1\n  c: 2\n", ReadOnly::Nested, "b: 1\n  c: 2");
    read_only("a: {b: 1} # c\n", ReadOnly::Nested, "{b: 1}");
    read_only(
        "a:\n  - b: 1\n    c: 2\n  - d\n",
        ReadOnly::Nested,
        "- b: 1\n    c: 2\n  - d",
    );
    read_only("a: [x, [y]]\n", ReadOnly::Nested, "[x, [y]]");
    read_only("a: [x, {y: 1}]\n", ReadOnly::Nested, "[x, {y: 1}]");
    read_only("a: [x: 1, y]\n", ReadOnly::Nested, "[x: 1, y]");
    read_only("a:\n  b:\n# later\nc: 1\n", ReadOnly::Nested, "b:");
}

#[test]
fn a_nested_entry_stops_before_a_following_comment() {
    let t = note("a:\n  b: 1\n# later\nc: 2\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "b: 1", "a:\n  b: 1\n");
    assert_eq!(b.props[1].key, "c");
    assert_eq!(b.props[1].value, number("2"));
}

#[test]
fn anchors_aliases_and_tags() {
    let t = note(
        "a: &x 1\nb: *x # c\nc: &y [p]\nd: &z\n  - q\ne: [*x, r]\nf: &w 'q' # c\ng: !!str 5\nh: !t\n  i: 1\n",
    );
    let b = block(&t);
    let raws = [
        "&x 1",
        "*x",
        "&y [p]",
        "&z\n  - q",
        "[*x, r]",
        "&w 'q'",
        "!!str 5",
        "!t\n  i: 1",
    ];
    for (p, raw) in b.props.iter().zip(raws) {
        assert_eq!(p.read_only, Some(ReadOnly::AnchorOrAlias), "{}", p.key);
        assert_eq!(p.value, Value::Empty);
        assert_eq!(p.raw, raw);
    }
    assert_eq!(b.props.len(), raws.len());
}

#[test]
fn a_key_given_twice_makes_both_read_only() {
    let t = note("a: 1\nb: 2\n\"a\": [x]\n");
    let b = block(&t);
    assert_eq!(b.props[0].read_only, Some(ReadOnly::DuplicateKey));
    assert_eq!(b.props[0].value, Value::Empty);
    assert_eq!(b.props[0].raw, "1");
    assert_eq!(b.props[1].read_only, None);
    assert_eq!(b.props[1].value, number("2"));
    assert_eq!(b.props[2].read_only, Some(ReadOnly::DuplicateKey));
    assert_eq!(b.props[2].raw, "[x]");
}

#[test]
fn complex_keys() {
    let t = note("[a, b]: 1\n{c: d}: 2\n? e\n: 3\n? [f]\n: 4\n&g h: 5\n*g : 6\n: 7\n? i\n");
    let b = block(&t);
    let keys = ["[a, b]", "{c: d}", "e", "[f]", "&g h", "*g", "", "i"];
    assert_eq!(b.props.len(), keys.len());
    for (p, key) in b.props.iter().zip(keys) {
        assert_eq!(p.read_only, Some(ReadOnly::ComplexKey), "{key:?}");
        assert_eq!(p.value, Value::Empty);
        assert_eq!(&t[p.key_span.clone()], key);
    }
    assert_eq!(b.props[0].key, "[a, b]");
    assert_eq!(b.props[0].raw, "1");
    assert_eq!(&t[b.props[2].entry_span.clone()], "? e\n: 3\n");
    assert_eq!(b.props[7].raw, "");
}

#[test]
fn a_comment_inside_a_list_makes_it_read_only() {
    for (yaml, raw) in [
        ("t:\n  - x # keep\n  - y\n", "- x # keep\n  - y"),
        ("t:\n  - x\n  # keep\n  - y\n", "- x\n  # keep\n  - y"),
        ("t:\n- x\n# keep\n- y\n", "- x\n# keep\n- y"),
        ("t:\n  - # keep\n    x\n", "- # keep\n    x"),
        ("t:\n  - # keep\n  - y\n", "- # keep\n  - y"),
        ("t: [a, # keep\n  b]\n", "[a, # keep\n  b]"),
        ("t: [ # keep\n  a, b]\n", "[ # keep\n  a, b]"),
        ("t: [a, b # keep\n  ]\n", "[a, b # keep\n  ]"),
        ("t: [ # keep\n  ]\n", "[ # keep\n  ]"),
    ] {
        read_only(yaml, ReadOnly::CommentInList, raw);
    }
}

#[test]
fn a_comment_outside_a_lists_span_leaves_it_editable() {
    for yaml in [
        "t: # head\n  - x\n  - y\n",
        "t:\n  # head\n  - x\n  - y\n",
        "t:\n  - x\n  - y # tail\n",
        "t:\n  - x\n  - y\n  # after\n",
        "t: [x, y] # tail\n",
        "t: ['#a', \"#b\", c#d]\n",
        "t:\n  - '#a'\n  - c#d\n",
    ] {
        let p = one(&note(yaml));
        assert_eq!(p.read_only, None, "{yaml:?}");
        assert!(matches!(p.value, Value::List { .. }), "{yaml:?}");
    }
}

#[test]
fn a_stronger_reason_wins_over_a_comment_in_a_list() {
    read_only(
        "t: [[a], # keep\n  b]\n",
        ReadOnly::Nested,
        "[[a], # keep\n  b]",
    );
}

#[test]
fn a_paragraph_separator_in_the_block_is_invalid() {
    // GTK and `Src` break lines at U+2029 and YAML doesn't, so an edit could
    // remove the only line break before the closing fence.
    let t = "---\ntitle: Hello\u{2029}---\nBody\n";
    assert_eq!(parse(t), Parsed::Invalid { span: 0..23 });
    invalid("---\u{2029}a: 1\n---\n");
    invalid("---\na: x\u{2029}y\n---\n");
    invalid("---\na: 1 # x\u{2029}y\n---\n");
    invalid("---\na: 1\n---\u{2029}Body\n");
    // After the block it's ordinary text.
    assert_eq!(block("---\na: 1\n---\nBo\u{2029}dy\n").props.len(), 1);
}

#[test]
fn a_document_end_with_no_map_before_it_is_invalid() {
    invalid("---\n...\n---\n");
    invalid("---\n# c\n...\n---\n");
    invalid("---\n... # end\n---\n");
    invalid("---\r\n...\r\n---\r\n");
    invalid("---\r...\r---\r");
    assert!(block("---\n# ...\n---\n").props.is_empty());
    assert!(block("---\n  # ...\n\n---\n").props.is_empty());
}

#[test]
fn entries_that_overlap_or_are_empty_are_invalid() {
    invalid(&note("? a\n:b: 1\n"));
    invalid(&note("?\n+:\n"));
    invalid(&note("\t?\n"));
}

#[test]
fn a_tab_between_the_colon_and_the_value_is_invalid() {
    for yaml in [
        "a:\t\u{e9}\n",
        "a:\t'q'\n",
        "a:\t\"q\"\n",
        "a:\t[x]\n",
        "a:\t~\n",
        "a: \t'q'\n",
        "a:\tword\n",
        "a:\t1\n",
        "a:\ttrue\n",
        "b: 1\na:\t'q'\n",
    ] {
        invalid(&note(yaml));
    }
}

#[test]
fn a_tab_elsewhere_is_fine() {
    let t = note("a: # why\tnot\n  hello\nb: 'x\ty'\nc: 1\t# tail\n");
    let b = block(&t);
    assert_eq!(b.props[0].value, text("hello"));
    assert_eq!(b.props[1].value, text("x\ty"));
    assert_eq!(b.props[2].value, number("1"));
}

// Invalid front matter (PROP-06).

#[test]
fn invalid_yaml() {
    let t = note("a: [unclosed\nb: 'x\n");
    assert_eq!(
        parse(&t),
        Parsed::Invalid {
            span: 0..t.len() - 7
        }
    );
    for yaml in ["a: b: c\n", "a: *nowhere\n", "a: 'x' y\n"] {
        invalid(&note(yaml));
    }
}

#[test]
fn anything_but_a_single_block_map_is_invalid() {
    for yaml in [
        "- a\n- b\n",
        "just text\n",
        "12\n",
        "~\n",
        "[a, b]\n",
        "---\n",
        "a: 1\n--- \nb: 2\n",
    ] {
        invalid(&note(yaml));
    }
}

#[test]
fn maps_burrow_cannot_edit_surgically_are_invalid() {
    invalid(&note("{a: 1, b: 2}\n"));
    invalid(&note("{}\n"));
    invalid(&note("a: 1\n...\n"));
    invalid(&note("a: 1\n...\n# after\n"));
}

#[test]
fn an_explicit_document_start_is_a_map() {
    let t = "---\n--- # doc\na: 1\n---\n";
    assert_eq!(block(t).props[0].key, "a");
}

#[test]
fn size_guard() {
    let at_limit = format!("a: {}\n", "x".repeat(64 * 1024 - 4));
    assert_eq!(block(&note(&at_limit)).props.len(), 1);
    let over = format!("a: {}\n", "x".repeat(64 * 1024 - 3));
    invalid(&note(&over));
}

#[test]
fn depth_guard_never_overflows_the_stack() {
    let run = |t: String| {
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(move || parse(&t))
            .unwrap()
            .join()
            .unwrap()
    };
    let flow = |n: usize| format!("---\na: {}x{}\n---\n", "[".repeat(n), "]".repeat(n));
    // The top-level map is one level.
    assert!(matches!(run(flow(63)), Parsed::Block(_)));
    assert!(matches!(run(flow(64)), Parsed::Invalid { .. }));
    assert!(matches!(run(flow(20_000)), Parsed::Invalid { .. }));
    let block = format!("---\n{}x\n---\n", "- ".repeat(20_000));
    assert!(matches!(run(block), Parsed::Invalid { .. }));
}

// Types.

#[test]
fn prop_type_names() {
    let all = [
        (PropType::Text, "text"),
        (PropType::List, "multitext"),
        (PropType::Number, "number"),
        (PropType::Checkbox, "checkbox"),
        (PropType::Date, "date"),
        (PropType::DateTime, "datetime"),
        (PropType::Tags, "tags"),
        (PropType::Aliases, "aliases"),
    ];
    for (ty, name) in all {
        assert_eq!(ty.as_str(), name);
        assert_eq!(PropType::from_name(name), Some(ty));
    }
    assert_eq!(PropType::from_name("Text"), None);
    assert_eq!(PropType::from_name("list"), None);
}

#[test]
fn special_keys_are_exact() {
    assert_eq!(PropType::special("tags"), Some(PropType::Tags));
    assert_eq!(PropType::special("aliases"), Some(PropType::Aliases));
    for key in ["Tags", "TAGS", "Aliases", "tag", "alias", ""] {
        assert_eq!(PropType::special(key), None, "{key}");
    }
}

#[test]
fn inference() {
    assert_eq!(infer(&Value::Empty), PropType::Text);
    assert_eq!(infer(&Value::Bool(false)), PropType::Checkbox);
    assert_eq!(infer(&number("1")), PropType::Number);
    assert_eq!(infer(&text("words")), PropType::Text);
    assert_eq!(infer(&text("2026-11-18")), PropType::Date);
    assert_eq!(infer(&text("2024-02-29")), PropType::Date);
    assert_eq!(infer(&text("2026-11-18T09:30")), PropType::DateTime);
    assert_eq!(infer(&text("2026-11-18T09:30:59")), PropType::DateTime);
    assert_eq!(infer(&list(&[], ListStyle::Flow)), PropType::List);
    assert_eq!(infer(&list(&["a"], ListStyle::Block)), PropType::List);
}

#[test]
fn a_read_only_value_infers_text() {
    let p = one(&note("a:\n  b: 1\n"));
    assert_eq!(infer(&p.value), PropType::Text);
}

#[test]
fn dates_that_are_not_real_are_text() {
    for v in [
        "2026-02-30",
        "2025-02-29",
        "1900-02-29",
        "2026-13-01",
        "2026-00-10",
        "2026-04-31",
        "2026-01-00",
        "2026-1-01",
        "26-01-01",
        "2026-01-01 ",
        "２０２６-01-01",
        "2026-11-18T24:00",
        "2026-11-18T09:60",
        "2026-11-18T09:30:60",
        "2026-11-18T09",
        "2026-11-18T09:30:",
        "2026-11-18 09:30",
        "2026-02-30T09:30",
    ] {
        let value = text(v);
        assert_eq!(infer(&value), PropType::Text, "{v}");
        assert!(fits(&value, PropType::Text), "{v}");
        assert!(!fits(&value, PropType::Date), "{v}");
        assert!(!fits(&value, PropType::DateTime), "{v}");
    }
    let parsed = one(&note("a: 2026-02-30\n"));
    assert_eq!(parsed.value, text("2026-02-30"));
    assert_eq!(infer(&parsed.value), PropType::Text);
}

#[test]
fn what_fits_each_type() {
    use PropType::*;
    let all = [Text, List, Number, Checkbox, Date, DateTime, Tags, Aliases];
    for ty in all {
        assert!(fits(&Value::Empty, ty), "{ty:?}");
    }
    let fitting =
        |v: &Value| -> Vec<PropType> { all.into_iter().filter(|ty| fits(v, *ty)).collect() };
    assert_eq!(fitting(&Value::Bool(true)), [Text, Checkbox]);
    assert_eq!(fitting(&number("3")), [Text, Number]);
    assert_eq!(fitting(&text("words")), [Text, Tags, Aliases]);
    assert_eq!(fitting(&text("2026-11-18")), [Text, Date, Tags, Aliases]);
    assert_eq!(
        fitting(&text("2026-11-18T09:30")),
        [Text, DateTime, Tags, Aliases]
    );
    assert_eq!(
        fitting(&list(&["a"], ListStyle::Flow)),
        [List, Tags, Aliases]
    );
}

// Robustness.

/// Every span lies on character boundaries, inside the body, in file order.
fn check_invariants(t: &str) {
    let Parsed::Block(b) = parse(t) else { return };
    assert!(
        b.span.start <= b.body.start && b.body.end <= b.span.end,
        "{t:?}"
    );
    let mut last = b.body.start;
    for p in &b.props {
        assert!(last <= p.entry_span.start, "{t:?}");
        assert!(p.entry_span.end <= b.body.end, "{t:?}");
        assert!(p.entry_span.start <= p.key_span.start, "{t:?}");
        assert!(p.key_span.start <= p.key_span.end, "{t:?}");
        assert!(p.key_span.end <= p.value_span.start, "{t:?}");
        assert!(p.value_span.start <= p.value_span.end, "{t:?}");
        assert!(p.value_span.end <= p.entry_span.end, "{t:?}");
        assert_eq!(t[p.value_span.clone()], p.raw, "{t:?}");
        let _ = &t[p.key_span.clone()];
        let _ = &t[p.entry_span.clone()];
        last = p.entry_span.end;
    }
}

const REPRESENTATIVE: &str = "\u{feff}---\r\n# héad\r\ntitle: \"Ünï \\\"q\\\"\" # c\r\n'k''ey': 'v''s'\r\ntags: [a, 'b', \"ç\"]\r\naliases:\r\n  - x\r\n  - 'y' # c\r\nun:\r\n- p\r\n-\r\nn: 1.5e3\r\nb: true\r\nd: 2026-11-18\r\nblank:\r\nlit: |+\r\n  日本\r\n\r\nfold: >-\r\n  a\r\nplain: x\r\n  y\r\nmap:\r\n  in: {f: [1, 2]}\r\na1: &anc 1\r\na2: *anc\r\n? [c, k]\r\n: v\r\ndup: 1\r\ndup: 2\r\nlast:\r\n---\r\n# Body\r\n";

#[test]
fn the_representative_block_parses() {
    let b = block(REPRESENTATIVE);
    assert_eq!(b.props.len(), 19);
    check_invariants(REPRESENTATIVE);
}

#[test]
fn no_truncation_panics_or_breaks_a_span() {
    let lf = REPRESENTATIVE.replace("\r\n", "\n");
    let cr = REPRESENTATIVE.replace("\r\n", "\r");
    for t in [REPRESENTATIVE, &lf, &cr] {
        for (i, _) in t.char_indices() {
            check_invariants(&t[..i]);
            // The prefix as the body of a closed block, too.
            check_invariants(&format!("{}\n---\n", &t[..i]));
        }
    }
}

#[test]
fn odd_characters_never_break_a_span() {
    for yaml in [
        "\u{feff}a: 1\n",
        "a: 1\n\u{feff}b: 2\n",
        "a: x\u{85}y\nb: 2\n",
        "a: x\u{2028}y\nb: 2\n",
        "a: x\u{2029}y\nb: 2\n",
        "a: \u{1}b\n",
        "a:\t1\n",
        "é:\n  - ü\n  -\n",
    ] {
        check_invariants(&note(yaml));
    }
}
````

- [x] **Step 2: Run the tests and see them fail**

Run: `cargo test -p burrow-core frontmatter`

Expected: the test build fails with `error[E0432]` and `use of undeclared type `PropType``, because the module has no items yet.

- [x] **Step 3: Implement the model**

Replace `crates/burrow-core/src/frontmatter/mod.rs` with:

````rust
//! A note's front matter as Burrow's properties see it (spec §7): where the
//! block is, each property's exact bytes, and what type its value has.
//!
//! This is read-only. Every span is a byte range in the note's text, so an
//! edit can replace just those bytes (PROP-05). `index::front` stays the
//! index's own, simpler reader of `tags` and `aliases`.

mod parse;

use crate::markdown::{BOM, Pos, Src, front_matter_close};
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

/// YAML 1.2's core schema numbers: integers, octal, hex, floats, infinities
/// and not-a-number.
static NUMBER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:[-+]?[0-9]+|0o[0-7]+|0x[0-9a-fA-F]+|[-+]?(?:\.[0-9]+|[0-9]+(?:\.[0-9]*)?)(?:[eE][-+]?[0-9]+)?|[-+]?\.(?:inf|Inf|INF)|\.(?:nan|NaN|NAN))$",
    )
    .unwrap()
});

/// PROP-02's types, plus the two special stored kinds of PROP-03.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropType {
    Text,
    List,
    Number,
    Checkbox,
    Date,
    DateTime,
    Tags,
    Aliases,
}

impl PropType {
    /// The `types.json` name: text, multitext, number, checkbox, date,
    /// datetime, tags, aliases.
    pub fn as_str(self) -> &'static str {
        match self {
            PropType::Text => "text",
            PropType::List => "multitext",
            PropType::Number => "number",
            PropType::Checkbox => "checkbox",
            PropType::Date => "date",
            PropType::DateTime => "datetime",
            PropType::Tags => "tags",
            PropType::Aliases => "aliases",
        }
    }

    pub fn from_name(name: &str) -> Option<PropType> {
        Some(match name {
            "text" => PropType::Text,
            "multitext" => PropType::List,
            "number" => PropType::Number,
            "checkbox" => PropType::Checkbox,
            "date" => PropType::Date,
            "datetime" => PropType::DateTime,
            "tags" => PropType::Tags,
            "aliases" => PropType::Aliases,
            _ => return None,
        })
    }

    /// The type a key always has: `tags` → Tags, `aliases` → Aliases (exact,
    /// lower-case keys).
    pub fn special(key: &str) -> Option<PropType> {
        match key {
            "tags" => Some(PropType::Tags),
            "aliases" => Some(PropType::Aliases),
            _ => None,
        }
    }
}

/// How a list is written in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListStyle {
    Flow,
    Block,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `key:` with nothing after it, or `null`/`~`.
    Empty,
    Bool(bool),
    /// A YAML number, as written.
    Number(String),
    /// A plain or quoted single-line string, decoded. Dates are strings here.
    Text(String),
    /// A sequence of scalars, each decoded to its text.
    List {
        items: Vec<String>,
        style: ListStyle,
    },
}

/// Why Burrow won't edit a value (PROP-05, §20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOnly {
    Nested,
    MultiLine,
    AnchorOrAlias,
    DuplicateKey,
    ComplexKey,
    /// A comment inside the list's own span, which rewriting the list would
    /// lose.
    CommentInList,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    /// The key, decoded.
    pub key: String,
    /// Bytes of the key as written (with its quotes) in the note's text.
    pub key_span: Range<usize>,
    /// Bytes of the value as written: empty, at the end of `key:`, for an
    /// empty value. For a block list, from the first `-` to the end of the
    /// last item.
    pub value_span: Range<usize>,
    /// Whole lines of the entry: from the start of the key's line to the
    /// start of the line after its last line (comments on later lines aren't
    /// included).
    pub entry_span: Range<usize>,
    pub value: Value,
    /// `Some` when the value can't be edited; `value` is then `Value::Empty`
    /// and `raw` still shows it.
    pub read_only: Option<ReadOnly>,
    /// The value's source text, for read-only display.
    pub raw: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// The whole block: from the opening `---` (after a BOM) to the start of
    /// the line after the closing `---`, or the end of the text.
    pub span: Range<usize>,
    /// Between the fences: the start of the line after `---`, to the start
    /// of the closing `---` line.
    pub body: Range<usize>,
    /// The line ending the block uses: "\n", "\r\n" or "\r" (the first
    /// line's).
    pub newline: &'static str,
    /// In file order.
    pub props: Vec<Prop>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Parsed {
    /// No front matter.
    None,
    /// PROP-06: there is a block, but it isn't valid YAML, isn't a map (an
    /// empty block IS a valid empty map), breaks the size or depth guard, or
    /// can't be edited surgically. Never edit it.
    Invalid {
        span: Range<usize>,
    },
    Block(Block),
}

/// Finds and reads a note's front matter. Never panics, whatever the text.
pub fn parse(text: &str) -> Parsed {
    let src = Src::new(text);
    let Some(close) = front_matter_close(&src) else {
        return Parsed::None;
    };
    let open = if text.starts_with(BOM) { BOM.len() } else { 0 };
    let end = if close + 1 < src.line_count() {
        src.offset(Pos::new(close + 1, 0))
    } else {
        text.len()
    };
    let span = open..end;
    // GTK and `Src` break lines at U+2029 and YAML doesn't, so it can sit
    // inside a value as the only line break before the closing fence. An edit
    // there would destroy the block.
    if text[span.clone()].contains('\u{2029}') {
        return Parsed::Invalid { span };
    }
    let body = src.offset(Pos::new(1, 0))..src.offset(Pos::new(close, 0));
    match parse::props(text, body.clone()) {
        Some(props) => Parsed::Block(Block {
            span,
            body,
            newline: newline(&text[open + "---".len()..]),
            props,
        }),
        None => Parsed::Invalid { span },
    }
}

/// The line ending at the start of `after_fence`.
fn newline(after_fence: &str) -> &'static str {
    if after_fence.starts_with("\r\n") {
        "\r\n"
    } else if after_fence.starts_with('\r') {
        "\r"
    } else {
        "\n"
    }
}

/// PROP-02's inference for a value with no stored type. `Empty` → Text. A
/// read-only value → Text.
pub fn infer(value: &Value) -> PropType {
    match value {
        Value::Empty => PropType::Text,
        Value::Bool(_) => PropType::Checkbox,
        Value::Number(_) => PropType::Number,
        Value::List { .. } => PropType::List,
        Value::Text(s) if is_date(s) => PropType::Date,
        Value::Text(s) if is_date_time(s) => PropType::DateTime,
        Value::Text(_) => PropType::Text,
    }
}

/// Does `value` fit `ty`? `Empty` fits every type. Any scalar fits Text.
/// List: a `List`. Tags and Aliases: a `List`, or a single `Text` too
/// (Obsidian's `tags: a, b`). Number: `Number`. Checkbox: `Bool`. Date: a
/// real calendar date `YYYY-MM-DD`. DateTime: a real
/// `YYYY-MM-DDTHH:MM[:SS]`.
pub fn fits(value: &Value, ty: PropType) -> bool {
    match (value, ty) {
        (Value::Empty, _) => true,
        (Value::List { .. }, t) => {
            matches!(t, PropType::List | PropType::Tags | PropType::Aliases)
        }
        (_, PropType::Text) => true,
        (Value::Text(_), PropType::Tags | PropType::Aliases) => true,
        (Value::Number(_), PropType::Number) => true,
        (Value::Bool(_), PropType::Checkbox) => true,
        (Value::Text(s), PropType::Date) => is_date(s),
        (Value::Text(s), PropType::DateTime) => is_date_time(s),
        _ => false,
    }
}

/// The value of a plain (unquoted) scalar under YAML 1.2's core schema.
fn plain_scalar(s: &str) -> Value {
    match s {
        "" | "~" | "null" | "Null" | "NULL" => Value::Empty,
        "true" | "True" | "TRUE" => Value::Bool(true),
        "false" | "False" | "FALSE" => Value::Bool(false),
        _ if NUMBER_RE.is_match(s) => Value::Number(s.to_string()),
        _ => Value::Text(s.to_string()),
    }
}

/// The number written in exactly `digits.len()` ASCII digits.
fn digits(written: &[u8]) -> Option<u32> {
    written.iter().try_fold(0, |n, d| {
        d.is_ascii_digit().then(|| n * 10 + u32::from(d - b'0'))
    })
}

/// A real calendar date, `YYYY-MM-DD`.
fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let (Some(year), Some(month), Some(day)) =
        (digits(&b[..4]), digits(&b[5..7]), digits(&b[8..10]))
    else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=last).contains(&day)
}

/// A real date and time, `YYYY-MM-DDTHH:MM[:SS]`.
fn is_date_time(s: &str) -> bool {
    let b = s.as_bytes();
    if !matches!(b.len(), 16 | 19) || b[10] != b'T' || b[13] != b':' {
        return false;
    }
    // Byte 10 is the ASCII `T`, so slicing the date there is safe.
    let in_range = |d: &[u8], max| digits(d).is_some_and(|n| n <= max);
    let seconds = b.len() == 16 || (b[16] == b':' && in_range(&b[17..19], 59));
    is_date(&s[..10]) && in_range(&b[11..13], 23) && in_range(&b[14..16], 59) && seconds
}

#[cfg(test)]
mod tests;
````

Create `crates/burrow-core/src/frontmatter/parse.rs`:

````rust
//! The YAML walk behind [`super::parse`]: `saphyr_parser`'s events and source
//! markers, turned into properties with exact byte spans.
//!
//! The markers need correcting in a few places, all pinned by the tests:
//! - they count characters, not bytes
//! - a quoted scalar's or flow collection's end runs on over trailing spaces
//!   and a comment
//! - an empty mapping value sits at the end of its key, before the `:`
//! - an un-indented block sequence starts at its first item, after the `-`
//! - a block scalar's end runs on over trailing blank lines

use super::{ListStyle, Prop, ReadOnly, Value, plain_scalar};
use saphyr_parser::{Event, Parser, ScalarStyle, Span};
use std::borrow::Cow;
use std::collections::HashMap;
use std::iter::Peekable;
use std::ops::Range;
use std::vec::IntoIter;

/// Front matter bigger than this is refused, as in `index::front`.
const MAX_BYTES: usize = 64 * 1024;
/// Deeper nesting than this is refused, as in `index::front`. It also bounds
/// the recursion in [`Walk::node`].
const MAX_DEPTH: usize = 64;

/// The properties of the YAML in `body`, or `None` when PROP-06 applies.
pub(super) fn props(text: &str, body: Range<usize>) -> Option<Vec<Prop>> {
    let yaml = &text[body.clone()];
    if yaml.len() > MAX_BYTES {
        return None;
    }
    let events = events(yaml)?;
    let chars = yaml
        .char_indices()
        .map(|(i, _)| body.start + i)
        .chain([body.end])
        .collect();
    Walk {
        text,
        body,
        chars,
        events: events.into_iter().peekable(),
    }
    .document()
}

/// All of the YAML's events, or `None` if it's invalid or nests too deep.
/// The parser doesn't recurse, and this stops at the first level too deep.
fn events(yaml: &str) -> Option<Vec<(Event<'_>, Span)>> {
    let mut depth = 0usize;
    let mut out = Vec::new();
    for event in Parser::new_from_str(yaml) {
        let event = event.ok()?;
        match event.0 {
            Event::SequenceStart(..) | Event::MappingStart(..) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return None;
                }
            }
            Event::SequenceEnd | Event::MappingEnd => depth = depth.saturating_sub(1),
            _ => {}
        }
        out.push(event);
    }
    Some(out)
}

/// One YAML node. `span` is in the note's bytes, ending at the node's last
/// character. In [`Kind`], `tagged` means it carries an anchor or a tag.
struct Node<'a> {
    span: Range<usize>,
    kind: Kind<'a>,
}

enum Kind<'a> {
    Scalar {
        text: Cow<'a, str>,
        style: ScalarStyle,
        tagged: bool,
    },
    Alias,
    Seq {
        items: Vec<Node<'a>>,
        tagged: bool,
    },
    Map {
        tagged: bool,
    },
}

impl Node<'_> {
    /// `key:` or `-` with nothing after it.
    fn is_empty_scalar(&self) -> bool {
        matches!(
            &self.kind,
            Kind::Scalar { text, style: ScalarStyle::Plain, tagged: false } if text.is_empty()
        )
    }
}

struct Walk<'a> {
    text: &'a str,
    body: Range<usize>,
    /// The note's byte offset of each character of the body, then its end.
    chars: Vec<usize>,
    events: Peekable<IntoIter<(Event<'a>, Span)>>,
}

impl<'a> Walk<'a> {
    /// The whole stream: nothing at all (an empty map), or one block map.
    ///
    /// A flow map (`{a: 1}`) and a document closed by `...` are refused: both
    /// are valid YAML, but a key added on a new line at the end of the body
    /// wouldn't join the map, so they can't be edited surgically (PROP-05).
    fn document(&mut self) -> Option<Vec<Prop>> {
        matches!(self.events.next()?.0, Event::StreamStart).then_some(())?;
        match self.events.next()?.0 {
            // An empty stream holds only comments, blanks and `...` lines.
            Event::StreamEnd => {
                let mut lines = self.text[self.body.clone()].split(['\n', '\r']);
                return (!lines.any(|l| l.starts_with("..."))).then(Vec::new);
            }
            Event::DocumentStart(_) => {}
            _ => return None,
        }
        matches!(self.events.next()?.0, Event::MappingStart(..)).then_some(())?;
        let mut entries = Vec::new();
        loop {
            if let Some((Event::MappingEnd, span)) = self.events.peek() {
                if span.start.index() != span.end.index() {
                    return None;
                }
                self.events.next();
                break;
            }
            let key = self.node()?;
            let value = self.node()?;
            entries.push(self.prop(key, value)?);
        }
        let (end, span) = self.events.next()?;
        if !matches!(end, Event::DocumentEnd) || span.start.index() != span.end.index() {
            return None;
        }
        matches!(self.events.next()?.0, Event::StreamEnd).then_some(())?;
        separate_lines(&entries).then(|| mark_duplicates(entries))
    }

    /// Reads the next node and everything inside it.
    fn node(&mut self) -> Option<Node<'a>> {
        let (event, span) = self.events.next()?;
        let start = self.byte(span.start.index());
        let end = self.byte(span.end.index());
        Some(match event {
            Event::Scalar(text, style, anchor, tag) => {
                let tagged = anchor != 0 || tag.is_some();
                let end = self.scalar_end(start, end, style, text.is_empty() && !tagged);
                Node {
                    // An empty block scalar's marker is after its header.
                    span: start.min(end)..end,
                    kind: Kind::Scalar {
                        text,
                        style,
                        tagged,
                    },
                }
            }
            Event::Alias(_) => Node {
                span: start..self.trim_end(end),
                kind: Kind::Alias,
            },
            Event::SequenceStart(anchor, tag) => {
                let mut items = Vec::new();
                let mut last = start;
                let end = loop {
                    if let Some((Event::SequenceEnd, close)) = self.events.peek() {
                        let close = *close;
                        self.events.next();
                        break self.collection_end(close, last);
                    }
                    let item = self.node()?;
                    last = last.max(item.span.end);
                    items.push(item);
                };
                Node {
                    span: start..end,
                    kind: Kind::Seq {
                        items,
                        tagged: anchor != 0 || tag.is_some(),
                    },
                }
            }
            Event::MappingStart(anchor, tag) => {
                let mut last = start;
                let end = loop {
                    if let Some((Event::MappingEnd, close)) = self.events.peek() {
                        let close = *close;
                        self.events.next();
                        break self.collection_end(close, last);
                    }
                    last = last.max(self.node()?.span.end);
                };
                Node {
                    span: start..end,
                    kind: Kind::Map {
                        tagged: anchor != 0 || tag.is_some(),
                    },
                }
            }
            _ => return None,
        })
    }

    /// The note's byte offset of a marker's character index.
    fn byte(&self, index: usize) -> usize {
        self.chars[index.min(self.chars.len() - 1)]
    }

    fn bytes(&self) -> &'a [u8] {
        self.text.as_bytes()
    }

    /// `end`, moved back over any spaces and line breaks.
    fn trim_end(&self, mut end: usize) -> usize {
        while end > self.body.start && matches!(self.bytes()[end - 1], b' ' | b'\t' | b'\n' | b'\r')
        {
            end -= 1;
        }
        end
    }

    /// Where a scalar's text really ends. `bare` is a scalar with no text
    /// and no anchor or tag.
    fn scalar_end(&self, start: usize, end: usize, style: ScalarStyle, bare: bool) -> usize {
        match style {
            ScalarStyle::SingleQuoted | ScalarStyle::DoubleQuoted => {
                self.closing_quote(self.after_properties(start))
            }
            ScalarStyle::Plain if bare => {
                // A mapping's empty value is marked before its `:`, a
                // sequence's empty item after its `-`.
                let colon = self.skip_spaces(start);
                if self.bytes().get(colon) == Some(&b':') {
                    colon + 1
                } else {
                    start
                }
            }
            _ => self.trim_end(end),
        }
    }

    /// The end of a collection: its closing bracket, when it has one, or
    /// `last`, the end of its last child.
    fn collection_end(&self, close: Span, last: usize) -> usize {
        let at = self.byte(close.start.index());
        let flow = close.start.index() != close.end.index()
            && matches!(self.bytes().get(at), Some(b']' | b'}'));
        if flow { at + 1 } else { last }
    }

    fn skip_spaces(&self, mut i: usize) -> usize {
        while i < self.body.end && matches!(self.bytes()[i], b' ' | b'\t') {
            i += 1;
        }
        i
    }

    /// The next byte from `i` that isn't a space, a line break or a comment.
    fn skip_blank(&self, mut i: usize) -> usize {
        while i < self.body.end {
            match self.bytes()[i] {
                b' ' | b'\t' | b'\n' | b'\r' => i += 1,
                b'#' => i = self.line_end(i),
                _ => break,
            }
        }
        i
    }

    /// The first byte at or after `i` that ends its line.
    fn line_end(&self, i: usize) -> usize {
        self.text[i..self.body.end]
            .find(['\n', '\r'])
            .map_or(self.body.end, |n| i + n)
    }

    /// The start of the line after the one holding `i`.
    fn next_line(&self, i: usize) -> usize {
        let end = self.line_end(i);
        let rest = &self.text[end..self.body.end];
        end + if rest.starts_with("\r\n") {
            2
        } else {
            usize::from(!rest.is_empty())
        }
    }

    /// The start of the line holding `i`.
    fn line_start(&self, i: usize) -> usize {
        self.text[self.body.start..i]
            .rfind(['\n', '\r'])
            .map_or(self.body.start, |n| self.body.start + n + 1)
    }

    /// Skips a scalar's anchor and tag, which come before its text.
    fn after_properties(&self, mut i: usize) -> usize {
        loop {
            i = self.skip_blank(i);
            match self.bytes().get(i) {
                Some(b'&' | b'!') => {
                    while i < self.body.end
                        && !matches!(self.bytes()[i], b' ' | b'\t' | b'\n' | b'\r')
                    {
                        i += 1;
                    }
                }
                _ => return i,
            }
        }
    }

    /// The end of the quoted scalar opening at `open`. Quotes and backslashes
    /// are ASCII, so stepping by bytes can't stop inside a character.
    fn closing_quote(&self, open: usize) -> usize {
        let bytes = self.bytes();
        let Some(&quote) = bytes.get(open) else {
            return self.body.end;
        };
        let mut i = open + 1;
        while i < self.body.end {
            match bytes[i] {
                b'\\' if quote == b'"' => i += 2,
                b'\'' if quote == b'\'' && bytes.get(i + 1) == Some(&b'\'') => i += 2,
                b if b == quote => return i + 1,
                _ => i += 1,
            }
        }
        self.body.end
    }

    /// Whether a tab separates the `:` ending at `colon_end` from the value
    /// at `value`. Comments in between don't count.
    ///
    /// saphyr accepts this before some values (`a:\t'q'`) and rejects it
    /// before others (`a:\tword`), so an edit could turn a valid block
    /// invalid. Refusing them all treats every form alike.
    fn tab_before_value(&self, colon_end: usize, value: usize) -> bool {
        self.text.get(colon_end..value).is_some_and(|gap| {
            gap.split(['\n', '\r'])
                .any(|line| line.split('#').next().is_some_and(|l| l.contains('\t')))
        })
    }

    /// Builds a property, and says whether its key is a scalar (so a key
    /// given twice can be found). `None` when the block must be refused.
    fn prop(&self, key: Node<'a>, value: Node<'a>) -> Option<Entry> {
        // An empty key is marked at its `:`, which isn't part of the key.
        let key_span = if key.is_empty_scalar() {
            key.span.start..key.span.start
        } else {
            key.span.clone()
        };
        let key_end = key_span.end;
        let after_key = self.skip_spaces(key_end);
        let same_line = self.bytes().get(after_key) == Some(&b':');
        let colon = if same_line {
            Some(after_key)
        } else {
            // `? key` then `: value` on a later line.
            Some(self.skip_blank(key_end)).filter(|&i| self.bytes().get(i) == Some(&b':'))
        };
        let colon_end = colon.map_or(key_end, |c| c + 1);
        let value_span = if value.is_empty_scalar() {
            colon_end..colon_end
        } else {
            let start = self.skip_blank(colon_end).min(value.span.start);
            start..value.span.end.max(start)
        };
        if self.tab_before_value(colon_end, value_span.start) {
            return None;
        }

        let raw_key = &self.text[key_span.clone()];
        let plain_line = self.text[self.line_start(key.span.start)..key.span.start]
            .trim_matches([' ', '\t'])
            .is_empty();
        let (name, scalar_key, simple) = match &key.kind {
            Kind::Scalar {
                text,
                style,
                tagged,
            } => {
                let unnamed = text.is_empty() && *style == ScalarStyle::Plain;
                let simple = !tagged && !unnamed && same_line && plain_line;
                (text.to_string(), true, simple)
            }
            _ => (raw_key.to_string(), false, false),
        };

        let classified = if simple {
            self.classify(&value, &value_span)
        } else {
            Err(ReadOnly::ComplexKey)
        };
        let (value_out, read_only) = match classified {
            Ok(v) => (v, None),
            Err(why) => (Value::Empty, Some(why)),
        };
        let last = value_span.end.max(colon_end);
        Some(Entry {
            scalar_key,
            prop: Prop {
                key: name,
                key_span,
                value_span: value_span.clone(),
                entry_span: self.line_start(key.span.start)..self.next_line(last),
                value: value_out,
                read_only,
                raw: self.text[value_span].to_string(),
            },
        })
    }

    /// A value Burrow can edit, or why it can't.
    fn classify(&self, node: &Node<'a>, span: &Range<usize>) -> Result<Value, ReadOnly> {
        match &node.kind {
            Kind::Scalar { text, style, .. } => {
                self.check_scalar(node, span)?;
                Ok(match style {
                    ScalarStyle::Plain => plain_scalar(text),
                    _ => Value::Text(text.to_string()),
                })
            }
            Kind::Alias => Err(ReadOnly::AnchorOrAlias),
            Kind::Map { tagged: true } | Kind::Seq { tagged: true, .. } => {
                Err(ReadOnly::AnchorOrAlias)
            }
            Kind::Map { tagged: false } => Err(ReadOnly::Nested),
            Kind::Seq { items, .. } => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    match &item.kind {
                        Kind::Scalar { text, .. } => {
                            self.check_scalar(item, &item.span)?;
                            out.push(text.to_string());
                        }
                        Kind::Alias => return Err(ReadOnly::AnchorOrAlias),
                        Kind::Seq { .. } | Kind::Map { .. } => return Err(ReadOnly::Nested),
                    }
                }
                if self.comment_between_items(items, span) {
                    return Err(ReadOnly::CommentInList);
                }
                let style = if self.bytes().get(span.start) == Some(&b'[') {
                    ListStyle::Flow
                } else {
                    ListStyle::Block
                };
                Ok(Value::List { items: out, style })
            }
        }
    }

    /// Whether the list's own span holds a comment: before its first item,
    /// between items, or before a flow list's `]`. Those gaps hold only
    /// separators, spaces and comments, so any `#` starts a comment.
    fn comment_between_items(&self, items: &[Node<'a>], span: &Range<usize>) -> bool {
        let mut from = span.start;
        for item in items {
            if self.text[from..item.span.start.max(from)].contains('#') {
                return true;
            }
            from = from.max(item.span.end);
        }
        self.text[from..span.end.max(from)].contains('#')
    }

    /// Whether a scalar is one Burrow can rewrite.
    fn check_scalar(&self, node: &Node<'a>, span: &Range<usize>) -> Result<(), ReadOnly> {
        let Kind::Scalar { style, tagged, .. } = &node.kind else {
            return Ok(());
        };
        if *tagged {
            return Err(ReadOnly::AnchorOrAlias);
        }
        let block = matches!(style, ScalarStyle::Literal | ScalarStyle::Folded);
        if block || self.text[span.clone()].contains(['\n', '\r']) {
            return Err(ReadOnly::MultiLine);
        }
        Ok(())
    }
}

struct Entry {
    prop: Prop,
    scalar_key: bool,
}

/// Whether every entry has lines of its own. Malformed explicit keys
/// (`? a` then `:b: 1`) can break this, and removing such an entry would
/// delete another's line.
fn separate_lines(entries: &[Entry]) -> bool {
    let spans = || entries.iter().map(|e| &e.prop.entry_span);
    spans().all(|s| !s.is_empty()) && spans().zip(spans().skip(1)).all(|(a, b)| a.end <= b.start)
}

/// §20: every occurrence of a key given twice is read-only.
fn mark_duplicates(entries: Vec<Entry>) -> Vec<Prop> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for e in entries.iter().filter(|e| e.scalar_key) {
        *counts.entry(e.prop.key.clone()).or_default() += 1;
    }
    entries
        .into_iter()
        .map(|mut e| {
            if e.scalar_key && counts[&e.prop.key] > 1 {
                e.prop.read_only = Some(ReadOnly::DuplicateKey);
                e.prop.value = Value::Empty;
            }
            e.prop
        })
        .collect()
}
````

- [x] **Step 4: Run the tests and see them pass**

Run: `cargo test -p burrow-core frontmatter`

Expected: `test result: ok. 51 passed; 0 failed`.

Run: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check`

Expected: both exit 0 with no warnings.

- [x] **Step 5: Commit**

````bash
git add crates/burrow-core/src/lib.rs crates/burrow-core/src/frontmatter
git commit -m "feat(core): front matter model with spans, types and inference (PROP-01, PROP-02, PROP-05, PROP-06)" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
````

### Task 2: Surgical front matter edits

**Requirements:** PROP-04 (the new key goes last, with an empty value), PROP-05 in full, and spec §20 "Decided while planning milestone 5".

**Files:**
- Create: `crates/burrow-core/src/frontmatter/edit.rs`
- Create: `crates/burrow-core/src/frontmatter/edit_tests.rs`
- Modify: `crates/burrow-core/src/frontmatter/mod.rs` (`pub mod edit;`, `Prop::item_spans`, the `ReadOnly::CommentInList` doc comment)
- Modify: `crates/burrow-core/src/frontmatter/parse.rs` (fills `item_spans`; a comment on a block list's last item's line is `CommentInList`; `Meanings`, the decoded values the safety check compares)
- Modify: `crates/burrow-core/src/frontmatter/tests.rs` (Task 1's tests, for the ruling below)

**Ruling (controller):** a comment must never move to a different item (PROP-05). A block list with a comment on its last item's line (`- b # tail`) is read-only with `ReadOnly::CommentInList`. A comment after a flow list's `]` stays editable, because it sits outside the list and doesn't move.

**Rulings on the safety check (controller):**
- Removing one occurrence of a duplicated key is allowed. Survivors with the same key are compared by key and entry bytes only.
- `verify` compares every other key's decoded value before and after, so read-only values and resolved aliases are covered. A key duplicated before the edit is exempt in the same way.
- Each splice is held to what was promised. `Value` and `Key` stay inside the edited entry and keep its comments. `Removed` is exactly the entry's span, or the whole block as §20 allows. `Added` is an empty range at the end of the body, or at the start of the note for a first property.

**Interfaces:**

````rust
// frontmatter::Prop gains:
pub item_spans: Vec<Range<usize>>, // an editable list's item scalars, quotes included; empty otherwise

// frontmatter::edit:
pub struct Splice { pub range: Range<usize>, pub text: String }
pub enum NewValue { Empty, Bool(bool), Number(String), Text(String), List(Vec<String>) }
pub enum EditError { NotEditable, KeyTaken, BadInput, Unsafe }
pub fn set_value(text: &str, block: &Block, index: usize, value: &NewValue) -> Result<Option<Splice>, EditError>;
pub fn rename_key(text: &str, block: &Block, index: usize, new_key: &str) -> Result<Option<Splice>, EditError>;
pub fn remove(text: &str, block: &Block, index: usize) -> Result<Splice, EditError>;
pub fn add(text: &str, parsed: &Parsed, key: &str, value: &NewValue) -> Result<Splice, EditError>;
pub fn apply(text: &str, splice: &Splice) -> String;
````

**Verification:** unit-tested. `cargo test -p burrow-core --lib frontmatter` ran 146 tests (51 in `tests.rs`, 95 in `edit_tests.rs`), including a table of representative blocks against a table of new values. `cargo test --workspace` (803 passed, 1 ignored), `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check` all pass.

- [x] **Step 1: Write the failing tests**

In `crates/burrow-core/src/frontmatter/mod.rs`, add `pub mod edit;` directly above `mod parse;`:

````rust
pub mod edit;
mod parse;
````

Create `crates/burrow-core/src/frontmatter/edit.rs` holding only:

````rust
#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
````

Create `crates/burrow-core/src/frontmatter/edit_tests.rs`:

````rust
use super::*;
use crate::frontmatter::ReadOnly;

fn block(text: &str) -> Block {
    match parse(text) {
        Parsed::Block(b) => b,
        other => panic!("expected a block in {text:?}, got {other:?}"),
    }
}

fn index(b: &Block, key: &str) -> usize {
    b.props.iter().position(|p| p.key == key).unwrap()
}

fn text(s: &str) -> NewValue {
    NewValue::Text(s.into())
}

fn list(items: &[&str]) -> NewValue {
    NewValue::List(items.iter().map(|s| s.to_string()).collect())
}

/// `before` with `key` set to `value` is exactly `after`.
#[track_caller]
fn set(before: &str, key: &str, value: &NewValue, after: &str) {
    let b = block(before);
    let splice = set_value(before, &b, index(&b, key), value)
        .unwrap()
        .unwrap_or_else(|| panic!("no edit for {before:?}"));
    assert_eq!(apply(before, &splice), after);
}

#[track_caller]
fn no_edit(before: &str, key: &str, value: &NewValue) {
    let b = block(before);
    assert_eq!(set_value(before, &b, index(&b, key), value), Ok(None));
}

#[track_caller]
fn refused(before: &str, key: &str, value: &NewValue, why: EditError) {
    let b = block(before);
    assert_eq!(set_value(before, &b, index(&b, key), value), Err(why));
}

#[track_caller]
fn renamed(before: &str, key: &str, new_key: &str, after: &str) {
    let b = block(before);
    let splice = rename_key(before, &b, index(&b, key), new_key)
        .unwrap()
        .unwrap();
    assert_eq!(apply(before, &splice), after);
}

#[track_caller]
fn removed(before: &str, key: &str, after: &str) {
    let b = block(before);
    let splice = remove(before, &b, index(&b, key)).unwrap();
    assert_eq!(apply(before, &splice), after);
}

#[track_caller]
fn added(before: &str, key: &str, value: &NewValue, after: &str) {
    let splice = add(before, &parse(before), key, value).unwrap();
    assert_eq!(apply(before, &splice), after);
}

// The model's item spans.

#[test]
fn item_spans_cover_each_scalar_with_its_quotes() {
    let t = "---\nk: ['a', \"b\", c]\nl:\n  - 'x y'\n  - é\n---\n";
    let b = block(t);
    let of = |p: &Prop| -> Vec<String> {
        p.item_spans
            .iter()
            .map(|s| t[s.clone()].to_string())
            .collect()
    };
    assert_eq!(of(&b.props[0]), ["'a'", "\"b\"", "c"]);
    assert_eq!(of(&b.props[1]), ["'x y'", "é"]);
}

#[test]
fn item_spans_are_empty_unless_the_list_is_editable() {
    for yaml in [
        "k: 1\n",
        "k: [a, {b: 1}]\n",
        "k:\n  - a\n  # c\n  - b\n",
        "k: [a]\nk: [b]\n",
    ] {
        let t = format!("---\n{yaml}---\n");
        assert!(block(&t).props[0].item_spans.is_empty(), "{yaml:?}");
    }
}

// Scalars.

#[test]
fn scalars_that_must_be_quoted() {
    for (value, written) in [
        ("true", r#""true""#),
        ("False", r#""False""#),
        ("12", r#""12""#),
        ("1.5", r#""1.5""#),
        ("0x1f", r#""0x1f""#),
        (".inf", r#"".inf""#),
        ("~", r#""~""#),
        ("null", r#""null""#),
        ("", r#""""#),
        (" a", r#"" a""#),
        ("a ", r#""a ""#),
        ("a: b", r#""a: b""#),
        ("a:", r#""a:""#),
        ("a #b", r#""a #b""#),
        ("- a", r#""- a""#),
        ("-", r#""-""#),
        ("? a", r#""? a""#),
        (": a", r#"": a""#),
        ("[a", r#""[a""#),
        ("]a", r#""]a""#),
        ("{a", r#""{a""#),
        ("}a", r#""}a""#),
        (",a", r#"",a""#),
        ("#a", r##""#a""##),
        ("&a", r#""&a""#),
        ("*a", r#""*a""#),
        ("!a", r#""!a""#),
        ("|a", r#""|a""#),
        (">a", r#"">a""#),
        ("'a", r#""'a""#),
        ("\"a", r#""\"a""#),
        ("%a", r#""%a""#),
        ("@a", r#""@a""#),
        ("`a", r#""`a""#),
        ("---", r#""---""#),
        ("--- a", r#""--- a""#),
        ("...", r#""...""#),
        ("a\tb", r#""a\tb""#),
        ("\"a\\b", r#""\"a\\b""#),
        ("\u{7}", r#""\x07""#),
        ("\u{feff}a", r#""\uFEFFa""#),
    ] {
        let before = "---\nk: old\n---\nBody\n";
        let after = format!("---\nk: {written}\n---\nBody\n");
        set(before, "k", &text(value), &after);
    }
}

#[test]
fn scalars_that_stay_plain() {
    for value in [
        "hello world",
        "2026-11-14",
        "2026-11-14T09:30",
        "a:b",
        "a#b",
        "C#",
        "-x",
        "https://example.org/a?b=c",
        "Zoë 日本語",
        "it's",
        "back\\slash",
    ] {
        let before = "---\nk: old\n---\nBody\n";
        let after = format!("---\nk: {value}\n---\nBody\n");
        set(before, "k", &text(value), &after);
    }
}

#[test]
fn bools_and_numbers_are_plain() {
    set(
        "---\nk: a\n---\n",
        "k",
        &NewValue::Bool(true),
        "---\nk: true\n---\n",
    );
    set(
        "---\nk: a\n---\n",
        "k",
        &NewValue::Bool(false),
        "---\nk: false\n---\n",
    );
    for n in ["12", "-1.50", "1e3", "0x1F", ".inf"] {
        let after = format!("---\nk: {n}\n---\n");
        set("---\nk: a\n---\n", "k", &NewValue::Number(n.into()), &after);
    }
}

#[test]
fn only_the_values_bytes_change() {
    set(
        "---\n# above\nk:    old   # note\n# below\nz: 1\n---\nBody\n",
        "k",
        &text("new"),
        "---\n# above\nk:    new   # note\n# below\nz: 1\n---\nBody\n",
    );
    set(
        "---\n\"k\" : 'old'\n---\n",
        "k",
        &text("new"),
        "---\n\"k\" : new\n---\n",
    );
}

#[test]
fn a_value_on_the_line_after_its_key_stays_there() {
    set(
        "---\nk:\n  old\n---\n",
        "k",
        &text("new"),
        "---\nk:\n  new\n---\n",
    );
}

#[test]
fn empty_values_are_just_the_key_and_colon() {
    set(
        "---\nk: old\n---\n",
        "k",
        &NewValue::Empty,
        "---\nk:\n---\n",
    );
    set(
        "---\nk: old # c\n---\n",
        "k",
        &NewValue::Empty,
        "---\nk: # c\n---\n",
    );
    set(
        "---\nk:\n  old\n---\n",
        "k",
        &NewValue::Empty,
        "---\nk:\n---\n",
    );
    set(
        "---\nk: # a\n  # b\n  old # c\n---\n",
        "k",
        &NewValue::Empty,
        "---\nk: # a\n  # b\n  # c\n---\n",
    );
}

#[test]
fn setting_a_value_on_an_empty_key_inserts_one_space() {
    set("---\nk:\n---\n", "k", &text("v"), "---\nk: v\n---\n");
    set(
        "---\nk: # c\n---\n",
        "k",
        &text("v"),
        "---\nk: v # c\n---\n",
    );
    set(
        "---\nk: ~ # c\n---\n",
        "k",
        &text("v"),
        "---\nk: v # c\n---\n",
    );
    set(
        "---\nk: null\n---\n",
        "k",
        &NewValue::Bool(true),
        "---\nk: true\n---\n",
    );
}

#[test]
fn line_endings_and_multi_byte_text_around_a_value() {
    set(
        "---\r\nk: é\r\nz: 1\r\n---\r\n",
        "k",
        &text("日本"),
        "---\r\nk: 日本\r\nz: 1\r\n---\r\n",
    );
    set(
        "---\rk: é\rz: 1\r---\r",
        "k",
        &text("日本"),
        "---\rk: 日本\rz: 1\r---\r",
    );
    set(
        "\u{feff}---\nk: é\n---\n",
        "k",
        &text("a"),
        "\u{feff}---\nk: a\n---\n",
    );
}

// Flow lists.

#[test]
fn flow_lists_keep_their_separators() {
    let abc = list(&["a", "b", "c"]);
    set(
        "---\nk: [a, b]\n---\n",
        "k",
        &abc,
        "---\nk: [a, b, c]\n---\n",
    );
    set("---\nk: [a,b]\n---\n", "k", &abc, "---\nk: [a,b,c]\n---\n");
    set(
        "---\nk: [ a,  b ]\n---\n",
        "k",
        &abc,
        "---\nk: [ a,  b,  c ]\n---\n",
    );
    set(
        "---\nk: [a, b,]\n---\n",
        "k",
        &abc,
        "---\nk: [a, b, c,]\n---\n",
    );
    set(
        "---\nk: [a]\n---\n",
        "k",
        &list(&["a", "b"]),
        "---\nk: [a, b]\n---\n",
    );
    set(
        "---\nk: []\n---\n",
        "k",
        &list(&["a", "b"]),
        "---\nk: [a, b]\n---\n",
    );
}

#[test]
fn flow_lists_remove_and_change_items() {
    let t = "---\nk: [a, b, c] # note\n---\n";
    set(t, "k", &list(&["b", "c"]), "---\nk: [b, c] # note\n---\n");
    set(t, "k", &list(&["a", "c"]), "---\nk: [a, c] # note\n---\n");
    set(t, "k", &list(&["a", "b"]), "---\nk: [a, b] # note\n---\n");
    set(
        t,
        "k",
        &list(&["a", "x", "c"]),
        "---\nk: [a, x, c] # note\n---\n",
    );
    set(t, "k", &list(&[]), "---\nk: # note\n---\n");
}

#[test]
fn flow_lists_quote_flow_indicators_and_keep_quoted_items() {
    set(
        "---\nk: [a]\n---\n",
        "k",
        &list(&["a", "x,y", "[z]", "{w}", "12"]),
        "---\nk: [a, \"x,y\", \"[z]\", \"{w}\", \"12\"]\n---\n",
    );
    set(
        "---\nk: ['a', \"b\"]\n---\n",
        "k",
        &list(&["a", "b", "c"]),
        "---\nk: ['a', \"b\", c]\n---\n",
    );
    set(
        "---\nk: ['a', \"b\"]\n---\n",
        "k",
        &list(&["b", "a"]),
        "---\nk: [\"b\", 'a']\n---\n",
    );
}

#[test]
fn flow_lists_with_other_line_endings() {
    set(
        "---\r\nk: [é, b]\r\n---\r\n",
        "k",
        &list(&["é"]),
        "---\r\nk: [é]\r\n---\r\n",
    );
    set(
        "---\rk: [é, b]\r---\r",
        "k",
        &list(&["é", "ü"]),
        "---\rk: [é, ü]\r---\r",
    );
    set(
        "\u{feff}---\nk: [é]\n---\n",
        "k",
        &list(&["é", "b"]),
        "\u{feff}---\nk: [é, b]\n---\n",
    );
}

// Block lists.

const BLOCK: &str = "---\nk:\n  - a\n  - b\n  - c\nz: 1\n---\nBody\n";

#[test]
fn block_lists_add_an_item_on_a_new_line() {
    set(
        BLOCK,
        "k",
        &list(&["a", "b", "c", "d"]),
        "---\nk:\n  - a\n  - b\n  - c\n  - d\nz: 1\n---\nBody\n",
    );
}

#[test]
fn adding_a_chip_touches_only_the_new_line() {
    let b = block(BLOCK);
    let splice = set_value(BLOCK, &b, 0, &list(&["a", "b", "c", "d"]))
        .unwrap()
        .unwrap();
    assert_eq!(&BLOCK[splice.range.clone()], "");
    assert_eq!(splice.text, "\n  - d");
    assert_eq!(splice.range.start, BLOCK.find("\nz: 1").unwrap());
}

#[test]
fn block_lists_remove_and_change_items() {
    set(
        BLOCK,
        "k",
        &list(&["b", "c"]),
        "---\nk:\n  - b\n  - c\nz: 1\n---\nBody\n",
    );
    set(
        BLOCK,
        "k",
        &list(&["a", "c"]),
        "---\nk:\n  - a\n  - c\nz: 1\n---\nBody\n",
    );
    set(
        BLOCK,
        "k",
        &list(&["a", "b"]),
        "---\nk:\n  - a\n  - b\nz: 1\n---\nBody\n",
    );
    set(
        BLOCK,
        "k",
        &list(&["a", "x", "c"]),
        "---\nk:\n  - a\n  - x\n  - c\nz: 1\n---\nBody\n",
    );
    set(BLOCK, "k", &list(&[]), "---\nk:\nz: 1\n---\nBody\n");
    set(BLOCK, "k", &NewValue::Empty, "---\nk:\nz: 1\n---\nBody\n");
}

#[test]
fn block_lists_keep_odd_indentation_and_dash_spacing() {
    set(
        "---\nk:\n     -   a\n     -   b\n---\n",
        "k",
        &list(&["a", "b", "c"]),
        "---\nk:\n     -   a\n     -   b\n     -   c\n---\n",
    );
    set(
        "---\nk:\n- a\n---\n",
        "k",
        &list(&["a", "b"]),
        "---\nk:\n- a\n- b\n---\n",
    );
}

#[test]
fn block_lists_keep_quoted_items() {
    set(
        "---\nk:\n  - 'a'\n  - \"b\"\n---\n",
        "k",
        &list(&["a", "x", "b"]),
        "---\nk:\n  - 'a'\n  - x\n  - \"b\"\n---\n",
    );
}

#[test]
fn a_comment_on_the_last_items_line_makes_the_list_read_only() {
    let t = "---\nk:\n  - a\n  - b # tail\nz: 1\n---\n";
    let b = block(t);
    assert_eq!(b.props[0].read_only, Some(ReadOnly::CommentInList));
    assert!(b.props[0].item_spans.is_empty());
    refused(t, "k", &list(&["a", "b", "c"]), EditError::NotEditable);
    refused(t, "k", &list(&[]), EditError::NotEditable);
    refused(t, "k", &text("x"), EditError::NotEditable);
    removed(t, "k", "---\nz: 1\n---\n");
}

#[test]
fn block_lists_leave_comments_around_them_in_place() {
    let t = "---\nk: # head\n  # above\n  - a\n  - b\n  # below\nz: 1\n---\n";
    set(
        t,
        "k",
        &list(&["a", "b", "c"]),
        "---\nk: # head\n  # above\n  - a\n  - b\n  - c\n  # below\nz: 1\n---\n",
    );
    set(
        t,
        "k",
        &list(&["a"]),
        "---\nk: # head\n  # above\n  - a\n  # below\nz: 1\n---\n",
    );
    set(
        t,
        "k",
        &list(&[]),
        "---\nk: # head\n  # above\n  # below\nz: 1\n---\n",
    );
}

#[test]
fn trailing_spaces_stay_with_their_item() {
    let t = "---\nk:\n  - a\n  - b   \n---\n";
    set(
        t,
        "k",
        &list(&["a", "b", "c"]),
        "---\nk:\n  - a\n  - b   \n  - c\n---\n",
    );
    set(t, "k", &list(&["a"]), "---\nk:\n  - a\n---\n");
    set(
        t,
        "k",
        &list(&["a", "x"]),
        "---\nk:\n  - a\n  - x   \n---\n",
    );
}

#[test]
fn a_comment_after_a_flow_list_stays_where_it_is() {
    set(
        "---\nk: [a, b] # tail\n---\n",
        "k",
        &list(&["a", "b", "c"]),
        "---\nk: [a, b, c] # tail\n---\n",
    );
}

#[test]
fn block_lists_with_other_line_endings() {
    set(
        "---\r\nk:\r\n  - é\r\n---\r\nB\r\n",
        "k",
        &list(&["é", "ü"]),
        "---\r\nk:\r\n  - é\r\n  - ü\r\n---\r\nB\r\n",
    );
    set(
        "---\rk:\r  - é\r---\r",
        "k",
        &list(&["é", "ü"]),
        "---\rk:\r  - é\r  - ü\r---\r",
    );
    set(
        "\u{feff}---\nk:\n  - é\n  - b\n---\n",
        "k",
        &list(&["b"]),
        "\u{feff}---\nk:\n  - b\n---\n",
    );
}

#[test]
fn a_block_list_becomes_a_scalar_on_the_keys_line() {
    set(
        "---\nk:\n  - a\n  - b\n---\n",
        "k",
        &text("x"),
        "---\nk: x\n---\n",
    );
    set(
        "---\nk: # a\n  # b\n  - c\n---\n",
        "k",
        &text("x"),
        "---\nk: x # a\n  # b\n---\n",
    );
    set(
        "---\nk: [a, b] # c\n---\n",
        "k",
        &text("x"),
        "---\nk: x # c\n---\n",
    );
}

#[test]
fn an_empty_item_takes_a_value_after_its_dash() {
    set(
        "---\nk:\n  -\n  - b\n---\n",
        "k",
        &list(&["x", "b"]),
        "---\nk:\n  - x\n  - b\n---\n",
    );
    set(
        "---\nk:\n  - a\n  -\n---\n",
        "k",
        &list(&["a", "x"]),
        "---\nk:\n  - a\n  - x\n---\n",
    );
    set(
        "---\nk:\n  -\n  - b\n---\n",
        "k",
        &list(&["b"]),
        "---\nk:\n  - b\n---\n",
    );
}

// New lists.

#[test]
fn a_single_text_becomes_a_block_list() {
    set(
        "---\ntags: a, b\n---\n",
        "tags",
        &list(&["a", "b"]),
        "---\ntags:\n  - a\n  - b\n---\n",
    );
    set(
        "---\ntags: a, b # c\nz: 1\n---\n",
        "tags",
        &list(&["a", "b"]),
        "---\ntags: # c\n  - a\n  - b\nz: 1\n---\n",
    );
}

#[test]
fn a_tab_before_a_comment_does_not_survive_on_the_keys_line() {
    set(
        "---\nk: a\t# c\n---\n",
        "k",
        &list(&["x"]),
        "---\nk: # c\n  - x\n---\n",
    );
    set(
        "---\nk: a\t\n---\n",
        "k",
        &list(&["x"]),
        "---\nk:\n  - x\n---\n",
    );
}

#[test]
fn an_empty_value_becomes_a_block_list() {
    set(
        "---\nk:\n---\n",
        "k",
        &list(&["a"]),
        "---\nk:\n  - a\n---\n",
    );
    set(
        "---\nk: # c\n---\n",
        "k",
        &list(&["a"]),
        "---\nk: # c\n  - a\n---\n",
    );
    set(
        "---\nk: ~\n---\n",
        "k",
        &list(&["12"]),
        "---\nk:\n  - \"12\"\n---\n",
    );
}

#[test]
fn a_new_list_is_indented_under_an_indented_key() {
    set(
        "---\n  k: x\n  z: 1\n---\n",
        "k",
        &list(&["a"]),
        "---\n  k:\n    - a\n  z: 1\n---\n",
    );
}

#[test]
fn new_lists_use_the_blocks_line_ending() {
    set(
        "---\r\nk: x\r\n---\r\n",
        "k",
        &list(&["a", "b"]),
        "---\r\nk:\r\n  - a\r\n  - b\r\n---\r\n",
    );
    set(
        "---\rk: x\r---\r",
        "k",
        &list(&["a", "b"]),
        "---\rk:\r  - a\r  - b\r---\r",
    );
}

#[test]
fn a_value_on_the_next_line_becomes_a_list_after_its_comments() {
    set(
        "---\nk: # a\n  # b\n  old # c\n---\n",
        "k",
        &list(&["x"]),
        "---\nk: # a\n  # b\n  # c\n  - x\n---\n",
    );
    set(
        "---\nk:\n  old   \n---\n",
        "k",
        &list(&["x"]),
        "---\nk:\n  - x\n---\n",
    );
}

// No-ops.

#[test]
fn a_value_the_note_already_has_is_no_edit() {
    no_edit("---\nk:\n---\n", "k", &NewValue::Empty);
    no_edit("---\nk: ~\n---\n", "k", &NewValue::Empty);
    no_edit("---\nk:\n---\n", "k", &list(&[]));
    no_edit("---\nk: []\n---\n", "k", &list(&[]));
    no_edit("---\nk: True\n---\n", "k", &NewValue::Bool(true));
    no_edit("---\nk: 1.50\n---\n", "k", &NewValue::Number("1.50".into()));
    no_edit("---\nk: 'x'\n---\n", "k", &text("x"));
    no_edit("---\nk: \"12\"\n---\n", "k", &text("12"));
    no_edit("---\nk: ['a', b]\n---\n", "k", &list(&["a", "b"]));
    no_edit("---\nk:\n  - 'a'\n  - b\n---\n", "k", &list(&["a", "b"]));
}

#[test]
fn a_different_kind_of_the_same_text_is_an_edit() {
    set(
        "---\nk: 12\n---\n",
        "k",
        &text("12"),
        "---\nk: \"12\"\n---\n",
    );
    set(
        "---\nk: \"12\"\n---\n",
        "k",
        &NewValue::Number("12".into()),
        "---\nk: 12\n---\n",
    );
    set("---\nk: []\n---\n", "k", &NewValue::Empty, "---\nk:\n---\n");
}

#[test]
fn setting_a_value_and_setting_it_back_restores_the_bytes() {
    for (original, other, back) in [
        ("---\nk: a # c\nz: 1\n---\nB\n", text("b"), text("a")),
        ("---\nk:\nz: 1\n---\nB\n", text("b"), NewValue::Empty),
        (
            "---\nk: # c\n---\nB\n",
            NewValue::Number("3".into()),
            NewValue::Empty,
        ),
        (
            "---\nk: true\n---\n",
            NewValue::Bool(false),
            NewValue::Bool(true),
        ),
        (
            "---\nk: 2026-11-14\n---\n",
            text("2026-11-15"),
            text("2026-11-14"),
        ),
        ("---\nk: [a, b]\n---\n", list(&["a"]), list(&["a", "b"])),
        (
            "---\nk:\n  - a\n  - b\n---\n",
            list(&["a", "b", "c"]),
            list(&["a", "b"]),
        ),
        (
            "---\r\nk:\r\n  - a\r\n---\r\n",
            list(&["a", "b"]),
            list(&["a"]),
        ),
    ] {
        let b = block(original);
        let changed = apply(
            original,
            &set_value(original, &b, 0, &other).unwrap().unwrap(),
        );
        let b = block(&changed);
        let restored = apply(
            &changed,
            &set_value(&changed, &b, 0, &back).unwrap().unwrap(),
        );
        assert_eq!(restored, original);
    }
}

// Renames.

#[test]
fn a_rename_changes_only_the_key() {
    renamed(
        "---\na: 1 # c\nb: 2\n---\n",
        "a",
        "z",
        "---\nz: 1 # c\nb: 2\n---\n",
    );
    renamed("---\na  :   1\n---\n", "a", "z", "---\nz  :   1\n---\n");
    renamed("---\n\"a\": 1\n---\n", "a", "z", "---\nz: 1\n---\n");
    renamed(
        "---\n  a: 1\n---\n",
        "a",
        "due date",
        "---\n  due date: 1\n---\n",
    );
    renamed("---\r\na: 1\r\n---\r\n", "a", "é", "---\r\né: 1\r\n---\r\n");
}

#[test]
fn a_rename_quotes_a_key_that_needs_it() {
    for (key, written) in [
        ("true", r#""true""#),
        ("12", r#""12""#),
        ("~", r#""~""#),
        ("a: b", r#""a: b""#),
        ("a #b", r#""a #b""#),
        (" a", r#"" a""#),
        ("#a", r##""#a""##),
        ("---", r#""---""#),
        ("[a]", r#""[a]""#),
    ] {
        let after = format!("---\n{written}: 1\n---\n");
        renamed("---\na: 1\n---\n", "a", key, &after);
    }
}

#[test]
fn a_rename_to_the_same_key_is_no_edit() {
    let t = "---\n'a': 1\n---\n";
    assert_eq!(rename_key(t, &block(t), 0, "a"), Ok(None));
}

#[test]
fn a_rename_refuses_a_taken_or_unusable_key() {
    let t = "---\na: 1\nb: 2\n---\n";
    let b = block(t);
    assert_eq!(rename_key(t, &b, 0, "b"), Err(EditError::KeyTaken));
    for key in ["", "   ", "a\nb", "a\rb", "a\u{2029}b"] {
        assert_eq!(
            rename_key(t, &b, 0, key),
            Err(EditError::BadInput),
            "{key:?}"
        );
    }
}

#[test]
fn a_rename_is_exact_about_case() {
    renamed("---\na: 1\nb: 2\n---\n", "a", "B", "---\nB: 1\nb: 2\n---\n");
}

// Removing.

#[test]
fn removing_takes_the_whole_entry() {
    let t = "---\na: 1\n# keep\nb:\n  - x\n  - y\nc: 3 # gone\n---\nBody\n";
    removed(
        t,
        "a",
        "---\n# keep\nb:\n  - x\n  - y\nc: 3 # gone\n---\nBody\n",
    );
    removed(t, "b", "---\na: 1\n# keep\nc: 3 # gone\n---\nBody\n");
    removed(t, "c", "---\na: 1\n# keep\nb:\n  - x\n  - y\n---\nBody\n");
}

#[test]
fn removing_the_only_property_removes_the_block() {
    removed("---\na: 1\n---\nBody\n", "a", "Body\n");
    removed("---\na: 1 # with it\n---\nBody\n", "a", "Body\n");
    removed("---\n\na: 1\n\n---\nBody\n", "a", "Body\n");
    removed("---\r\na: 1\r\n---\r\nBody\r\n", "a", "Body\r\n");
    removed("---\ra: 1\r---\rBody\r", "a", "Body\r");
    removed("\u{feff}---\na: 1\n---\nBody\n", "a", "\u{feff}Body\n");
    removed("---\na: 1\n---", "a", "");
}

#[test]
fn removing_the_only_property_keeps_a_block_with_comments() {
    removed(
        "---\n# keep\na: 1\n---\nBody\n",
        "a",
        "---\n# keep\n---\nBody\n",
    );
    removed(
        "---\na: 1\n# keep\n---\nBody\n",
        "a",
        "---\n# keep\n---\nBody\n",
    );
}

#[test]
fn removing_works_on_read_only_rows() {
    removed("---\na:\n  b: 1\nz: 2\n---\n", "a", "---\nz: 2\n---\n");
    removed(
        "---\na: |\n  one\n  two\nz: 2\n---\n",
        "a",
        "---\nz: 2\n---\n",
    );
    removed(
        "---\na: 1\na: 2\nz: 3\n---\n",
        "z",
        "---\na: 1\na: 2\n---\n",
    );
}

#[test]
fn removing_a_block_that_would_expose_another_is_unsafe() {
    let t = "---\na: 1\n---\n---\nb: 2\n---\nBody\n";
    assert_eq!(remove(t, &block(t), 0), Err(EditError::Unsafe));
}

// Adding.

#[test]
fn adding_the_first_property_inserts_a_block() {
    added("# Title\n", "k", &text("v"), "---\nk: v\n---\n# Title\n");
    added("", "k", &text("v"), "---\nk: v\n---\n");
    added(
        "no line end",
        "k",
        &NewValue::Empty,
        "---\nk:\n---\nno line end",
    );
    added(
        "# T\r\nb\r\n",
        "k",
        &NewValue::Empty,
        "---\r\nk:\r\n---\r\n# T\r\nb\r\n",
    );
    added("# T\rb\r", "k", &NewValue::Empty, "---\rk:\r---\r# T\rb\r");
    added(
        "\u{feff}# T\n",
        "k",
        &text("v"),
        "\u{feff}---\nk: v\n---\n# T\n",
    );
    added(
        "---\n---\nBody\n",
        "k",
        &text("v"),
        "---\nk: v\n---\n---\n---\nBody\n",
    );
}

#[test]
fn adding_goes_last_in_the_block() {
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &NewValue::Empty,
        "---\na: 1\nk:\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &text("true"),
        "---\na: 1\nk: \"true\"\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &NewValue::Bool(false),
        "---\na: 1\nk: false\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &NewValue::Number("3".into()),
        "---\na: 1\nk: 3\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &list(&["x", "y"]),
        "---\na: 1\nk:\n  - x\n  - y\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &list(&[]),
        "---\na: 1\nk:\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "due date",
        &NewValue::Empty,
        "---\na: 1\ndue date:\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "12",
        &NewValue::Empty,
        "---\na: 1\n\"12\":\n---\nB\n",
    );
}

#[test]
fn adding_to_an_empty_block() {
    added("---\n\n---\nB\n", "k", &text("v"), "---\n\nk: v\n---\nB\n");
    added(
        "---\n# c\n---\nB\n",
        "k",
        &text("v"),
        "---\n# c\nk: v\n---\nB\n",
    );
}

#[test]
fn adding_copies_the_maps_indentation() {
    added(
        "---\n  a: 1\n---\n",
        "k",
        &text("v"),
        "---\n  a: 1\n  k: v\n---\n",
    );
    added(
        "---\n  a: 1\n---\n",
        "k",
        &list(&["x"]),
        "---\n  a: 1\n  k:\n    - x\n---\n",
    );
}

#[test]
fn adding_goes_after_trailing_comments() {
    added(
        "---\na: 1\n# end\n\n---\n",
        "k",
        &text("v"),
        "---\na: 1\n# end\n\nk: v\n---\n",
    );
}

#[test]
fn adding_uses_the_blocks_line_ending() {
    added(
        "---\r\na: 1\r\n---\r\nB\r\n",
        "k",
        &text("v"),
        "---\r\na: 1\r\nk: v\r\n---\r\nB\r\n",
    );
    added(
        "---\ra: 1\r---\rB\r",
        "k",
        &list(&["x"]),
        "---\ra: 1\rk:\r  - x\r---\rB\r",
    );
    added(
        "\u{feff}---\na: 1\n---\n",
        "é",
        &text("ü"),
        "\u{feff}---\na: 1\né: ü\n---\n",
    );
}

#[test]
fn adding_refuses_a_taken_or_unusable_key() {
    let t = "---\na: 1\n---\n";
    let parsed = parse(t);
    assert_eq!(
        add(t, &parsed, "a", &NewValue::Empty),
        Err(EditError::KeyTaken)
    );
    for key in ["", "  ", "a\nb"] {
        assert_eq!(
            add(t, &parsed, key, &NewValue::Empty),
            Err(EditError::BadInput),
            "{key:?}"
        );
    }
    assert_eq!(
        add(t, &parsed, "k", &text("a\nb")),
        Err(EditError::BadInput)
    );
}

#[test]
fn adding_a_key_given_twice_is_taken() {
    let t = "---\na: 1\na: 2\n---\n";
    assert_eq!(
        add(t, &parse(t), "a", &NewValue::Empty),
        Err(EditError::KeyTaken)
    );
}

// Refusals.

#[test]
fn read_only_values_are_refused() {
    for (yaml, why) in [
        ("k:\n  a: 1\n", ReadOnly::Nested),
        ("k: |\n  a\n", ReadOnly::MultiLine),
        ("k: &x 1\n", ReadOnly::AnchorOrAlias),
        ("k: 1\nk: 2\n", ReadOnly::DuplicateKey),
        ("? k\n: 1\n", ReadOnly::ComplexKey),
        ("k:\n  - a\n  # c\n  - b\n", ReadOnly::CommentInList),
    ] {
        let t = format!("---\n{yaml}---\n");
        let b = block(&t);
        assert_eq!(b.props[0].read_only, Some(why));
        assert_eq!(
            set_value(&t, &b, 0, &text("x")),
            Err(EditError::NotEditable),
            "{yaml:?}"
        );
        assert_eq!(
            rename_key(&t, &b, 0, "z"),
            Err(EditError::NotEditable),
            "{yaml:?}"
        );
    }
}

#[test]
fn invalid_front_matter_is_refused() {
    for t in [
        "---\na: [\n---\nB\n",
        "---\n- a\n---\nB\n",
        "---\n{a: 1}\n---\nB\n",
    ] {
        let parsed = parse(t);
        assert!(matches!(parsed, Parsed::Invalid { .. }), "{t:?}");
        assert_eq!(
            add(t, &parsed, "k", &NewValue::Empty),
            Err(EditError::NotEditable)
        );
    }
}

#[test]
fn a_block_from_older_text_is_refused() {
    let old = "---\na: 1\n---\n";
    let new = "---\na: 2\n---\n";
    let b = block(old);
    assert_eq!(
        set_value(new, &b, 0, &text("x")),
        Err(EditError::NotEditable)
    );
    assert_eq!(rename_key(new, &b, 0, "x"), Err(EditError::NotEditable));
    assert_eq!(remove(new, &b, 0), Err(EditError::NotEditable));
    assert_eq!(
        add(new, &Parsed::Block(b), "k", &NewValue::Empty),
        Err(EditError::NotEditable)
    );
}

#[test]
fn an_index_past_the_end_is_refused() {
    let t = "---\na: 1\n---\n";
    let b = block(t);
    assert_eq!(set_value(t, &b, 1, &text("x")), Err(EditError::NotEditable));
    assert_eq!(rename_key(t, &b, 1, "x"), Err(EditError::NotEditable));
    assert_eq!(remove(t, &b, 1), Err(EditError::NotEditable));
}

#[test]
fn unusable_values_are_refused() {
    let t = "---\nk: a\n---\n";
    for value in [
        text("a\nb"),
        text("a\rb"),
        text("a\u{85}b"),
        text("a\u{2028}b"),
        text("a\u{2029}b"),
        list(&["ok", "a\nb"]),
        NewValue::Number("twelve".into()),
        NewValue::Number("".into()),
        NewValue::Number("12\n".into()),
    ] {
        refused(t, "k", &value, EditError::BadInput);
    }
}

#[test]
fn a_block_grown_past_the_size_guard_is_unsafe() {
    let t = "---\nk: a\n---\n";
    let huge = "x".repeat(70 * 1024);
    refused(t, "k", &text(&huge), EditError::Unsafe);
    assert_eq!(add(t, &parse(t), "z", &text(&huge)), Err(EditError::Unsafe));
}

#[test]
fn a_key_too_long_for_yaml_is_refused() {
    let t = "---\nk: a\n---\n";
    let long = "x".repeat(2000);
    assert_eq!(rename_key(t, &block(t), 0, &long), Err(EditError::BadInput));
    assert_eq!(
        add(t, &parse(t), &long, &NewValue::Empty),
        Err(EditError::BadInput)
    );
}

// The safety check itself.

const CHECKED: &str = "---\na: 1\nb: 2\n---\nBody\n";

#[track_caller]
fn check(range: Range<usize>, new: &str, expect: Expect) -> Result<(), EditError> {
    let splice = Splice {
        range,
        text: new.into(),
    };
    verify(CHECKED, Some(&block(CHECKED)), &splice, expect)
}

#[test]
fn the_check_passes_an_honest_edit() {
    let want = NewValue::Number("9".into());
    assert_eq!(
        check(
            7..8,
            "9",
            Expect::Value {
                index: 0,
                value: &want
            }
        ),
        Ok(())
    );
}

#[test]
fn the_check_catches_a_changed_neighbour() {
    let want = NewValue::Number("1".into());
    let got = check(
        12..13,
        "9",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_value_that_reads_back_differently() {
    let want = text("9");
    let got = check(
        7..8,
        "9",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_an_invalid_result() {
    let want = text("x");
    let got = check(
        7..8,
        "[",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_changed_note_body() {
    let want = NewValue::Number("1".into());
    let at = CHECKED.find("Body").unwrap();
    let got = check(
        at..at + 4,
        "Bady",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_lost_or_extra_property() {
    let want = NewValue::Number("1".into());
    let got = check(
        9..14,
        "",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
    let got = check(
        9..9,
        "c: 3\n",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
    assert_eq!(
        check(4..14, "", Expect::Removed { index: 0 }),
        Err(EditError::Unsafe)
    );
}

#[test]
fn the_check_catches_every_property_gone() {
    let t = "---\n# c\na: 1\n---\n";
    let want = text("x");
    let at = t.find("a: 1\n").unwrap();
    let splice = Splice {
        range: at..at + 5,
        text: String::new(),
    };
    let b = block(t);
    let value = Expect::Value {
        index: 0,
        value: &want,
    };
    assert_eq!(verify(t, Some(&b), &splice, value), Err(EditError::Unsafe));
    let key = Expect::Key { index: 0, key: "z" };
    assert_eq!(verify(t, Some(&b), &splice, key), Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_wrong_rename() {
    let got = check(4..5, "z", Expect::Key { index: 0, key: "y" });
    assert_eq!(got, Err(EditError::Unsafe));
    assert_eq!(check(4..5, "y", Expect::Key { index: 0, key: "y" }), Ok(()));
}

#[test]
fn the_check_catches_a_wrong_addition() {
    let want = text("v");
    let at = CHECKED.find("---\nBody").unwrap();
    let good = check(
        at..at,
        "c: v\n",
        Expect::Added {
            key: "c",
            value: &want,
        },
    );
    assert_eq!(good, Ok(()));
    let first = check(
        4..4,
        "c: v\n",
        Expect::Added {
            key: "c",
            value: &want,
        },
    );
    assert_eq!(first, Err(EditError::Unsafe));
    let other = check(
        at..at,
        "c: w\n",
        Expect::Added {
            key: "c",
            value: &want,
        },
    );
    assert_eq!(other, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_block_removal_that_leaves_front_matter() {
    let t = "---\na: 1\n---\n---\nb: 2\n---\n";
    let b = block(t);
    let splice = Splice {
        range: b.span.clone(),
        text: String::new(),
    };
    assert_eq!(
        verify(t, Some(&b), &splice, Expect::BlockRemoved),
        Err(EditError::Unsafe)
    );
}

#[test]
fn the_check_catches_a_first_block_that_swallows_the_note() {
    // Inserted without its closing fence, the new block would end at the
    // note's own `---`.
    let t = "Intro\n---\nmore\n";
    let want = text("v");
    let splice = Splice {
        range: 0..0,
        text: "---\nk: v\n".into(),
    };
    let got = verify(
        t,
        None,
        &splice,
        Expect::Added {
            key: "k",
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

// Fix round 1: removing a key given twice (I1).

#[track_caller]
fn removed_at(before: &str, index: usize, after: &str) {
    let splice = remove(before, &block(before), index).unwrap();
    assert_eq!(apply(before, &splice), after);
}

#[test]
fn either_occurrence_of_a_key_given_twice_can_be_removed() {
    let t = "---\ndup: 1\ndup: 2\n---\nB\n";
    removed_at(t, 0, "---\ndup: 2\n---\nB\n");
    removed_at(t, 1, "---\ndup: 1\n---\nB\n");
    let t = "---\ndup: 1\nx: 2\ndup: 3\n---\n";
    removed_at(t, 0, "---\nx: 2\ndup: 3\n---\n");
    removed_at(t, 2, "---\ndup: 1\nx: 2\n---\n");
}

#[test]
fn any_occurrence_of_a_key_given_three_times_can_be_removed() {
    let t = "---\ndup: 1\ndup: 2\ndup: 3\n---\n";
    removed_at(t, 0, "---\ndup: 2\ndup: 3\n---\n");
    removed_at(t, 1, "---\ndup: 1\ndup: 3\n---\n");
    removed_at(t, 2, "---\ndup: 1\ndup: 2\n---\n");
}

#[test]
fn removing_a_duplicate_still_checks_the_other_keys() {
    let t = "---\ndup: 1\ndup: 2\nz: 3\n---\n";
    let b = block(t);
    let at = t.find("z: 3").unwrap();
    let splice = Splice {
        range: b.props[0].entry_span.clone(),
        text: String::new(),
    };
    assert_eq!(
        verify(t, Some(&b), &splice, Expect::Removed { index: 0 }),
        Ok(())
    );
    let wrong = Splice {
        range: at..at + 5,
        text: String::new(),
    };
    let got = verify(t, Some(&b), &wrong, Expect::Removed { index: 0 });
    assert_eq!(got, Err(EditError::Unsafe));
}

// Fix round 1: a stale `Parsed::None` (I2).

#[test]
fn adding_with_a_stale_none_is_refused() {
    for t in ["---\na: 1\n---\nBody\n", "---\na: [\n---\nBody\n"] {
        let got = add(t, &Parsed::None, "k", &NewValue::Empty);
        assert_eq!(got, Err(EditError::NotEditable), "{t:?}");
    }
}

// Fix round 1: what a removal does to its neighbours' meaning (I3).

#[test]
fn removing_an_entry_that_would_change_a_block_scalar_is_unsafe() {
    for t in [
        "---\nn: |+\n  lit\ny: 4\n\nz: 1\n---\n",
        "---\nn: |\n  lit\ny: 4\n   \nz: 1\n---\n",
        "---\nn: >\n  lit\ny: 4\n    \nz: 1\n---\n",
    ] {
        let b = block(t);
        assert_eq!(remove(t, &b, 1), Err(EditError::Unsafe), "{t:?}");
    }
}

#[test]
fn removing_an_anchor_that_changes_an_alias_is_unsafe() {
    let t = "---\na: &x 1\nm: &x 2\nb: *x\n---\n";
    assert_eq!(remove(t, &block(t), 1), Err(EditError::Unsafe));
}

#[test]
fn removing_beside_a_block_scalar_that_keeps_its_meaning() {
    removed(
        "---\nn: |\n  lit\ny: 4\nz: 1\n---\n",
        "y",
        "---\nn: |\n  lit\nz: 1\n---\n",
    );
    removed(
        "---\na: &x 1\nm: 2\nb: *x\n---\n",
        "m",
        "---\na: &x 1\nb: *x\n---\n",
    );
}

#[test]
fn edits_beside_read_only_values_are_allowed() {
    set(
        "---\na: &x 1\nb: *x\nn: |\n  lit\ndup: 1\ndup: 2\nk: v\n---\n",
        "k",
        &text("w"),
        "---\na: &x 1\nb: *x\nn: |\n  lit\ndup: 1\ndup: 2\nk: w\n---\n",
    );
    added(
        "---\nn: |+\n  lit\n\ndup: 1\ndup: 2\n---\n",
        "k",
        &text("v"),
        "---\nn: |+\n  lit\n\ndup: 1\ndup: 2\nk: v\n---\n",
    );
}

#[test]
fn the_check_catches_a_changed_read_only_value() {
    let t = "---\nn: |\n  lit\nk: v\n---\n";
    let b = block(t);
    let at = t.find("lit").unwrap();
    let want = text("v");
    let splice = Splice {
        range: at..at + 3,
        text: "off".into(),
    };
    let got = verify(
        t,
        Some(&b),
        &splice,
        Expect::Value {
            index: 1,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

// Fix round 1: what each kind of edit may touch (I4).

#[test]
fn the_check_catches_a_lost_comment_between_entries() {
    let t = "---\na: 1\n# keep me\nb: 2\n---\nBody\n";
    let b = block(t);
    let want = NewValue::Number("9".into());
    let at = t.find('1').unwrap();
    let end = t.find("\nb: 2").unwrap();
    let splice = Splice {
        range: at..end,
        text: "9".into(),
    };
    let got = verify(
        t,
        Some(&b),
        &splice,
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_lost_comment_on_the_edited_line() {
    let t = "---\na: 1 # keep\nb: 2\n---\nBody\n";
    let b = block(t);
    let want = NewValue::Number("9".into());
    let at = t.find('1').unwrap();
    let end = t.find("\nb: 2").unwrap();
    let splice = Splice {
        range: at..end,
        text: "9".into(),
    };
    let got = verify(
        t,
        Some(&b),
        &splice,
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_rename_that_loses_a_comment() {
    let t = "---\na: 1 # keep\n---\n";
    let b = block(t);
    let end = t.find("\n---\n").unwrap();
    let splice = Splice {
        range: 4..end,
        text: "z: 1".into(),
    };
    let got = verify(t, Some(&b), &splice, Expect::Key { index: 0, key: "z" });
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_an_addition_that_wipes_comments() {
    let t = "---\n# one\na: 1\n# two\n---\nBody\n";
    let b = block(t);
    let want = text("v");
    let splice = Splice {
        range: b.body.clone(),
        text: "a: 1\nk: v\n".into(),
    };
    let got = verify(
        t,
        Some(&b),
        &splice,
        Expect::Added {
            key: "k",
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_wants_a_first_property_at_the_start_of_the_note() {
    let t = "# Title\n";
    let want = text("v");
    let at = |range| Splice {
        range,
        text: "---\nk: v\n---\n".into(),
    };
    let expect = Expect::Added {
        key: "k",
        value: &want,
    };
    assert_eq!(verify(t, None, &at(0..0), expect), Ok(()));
    assert_eq!(verify(t, None, &at(0..2), expect), Err(EditError::Unsafe));
    let bom = "\u{feff}# Title\n";
    let start = BOM.len();
    assert_eq!(verify(bom, None, &at(start..start), expect), Ok(()));
    assert_eq!(verify(bom, None, &at(0..0), expect), Err(EditError::Unsafe));
}

#[test]
fn the_check_wants_a_removal_to_be_the_whole_entry() {
    let t = "---\na: 1 # gone\nb: 2\n---\n";
    let b = block(t);
    let short = Splice {
        range: 4..8,
        text: String::new(),
    };
    let got = verify(t, Some(&b), &short, Expect::Removed { index: 0 });
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_keeps_a_block_that_still_holds_comments() {
    let t = "---\n# keep\na: 1\n---\nBody\n";
    let b = block(t);
    let splice = Splice {
        range: b.span.clone(),
        text: String::new(),
    };
    let got = verify(t, Some(&b), &splice, Expect::BlockRemoved);
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_wants_a_block_removal_to_be_the_whole_block() {
    let t = "---\na: 1\n---\nBody\n";
    let b = block(t);
    let splice = Splice {
        range: 0..b.span.end - 1,
        text: "\n".into(),
    };
    let got = verify(t, Some(&b), &splice, Expect::BlockRemoved);
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn comments_of_a_rewritten_entry_pass_the_check() {
    set(
        "---\nk: # a\n  # b\n  old # c\nz: 1\n---\n",
        "k",
        &NewValue::Empty,
        "---\nk: # a\n  # b\n  # c\nz: 1\n---\n",
    );
    set(
        "---\nk: # a\n  # b\n  - x\nz: 1\n---\n",
        "k",
        &text("v"),
        "---\nk: v # a\n  # b\nz: 1\n---\n",
    );
    renamed("---\na#b: 1 # c\n---\n", "a#b", "z", "---\nz: 1 # c\n---\n");
}

// Fix round 1: minor findings.

#[test]
fn adding_after_an_explicit_key_starts_at_the_maps_indentation() {
    added(
        "---\n? a\n: 1\n---\n",
        "k",
        &text("v"),
        "---\n? a\n: 1\nk: v\n---\n",
    );
    added(
        "---\n  ? a\n  : 1\n---\n",
        "k",
        &text("v"),
        "---\n  ? a\n  : 1\n  k: v\n---\n",
    );
}

#[test]
fn a_value_with_an_escaped_line_break_can_stay() {
    no_edit("---\nk: \"a\\nb\"\n---\n", "k", &text("a\nb"));
    no_edit("---\nk:\n  - \"a\\nb\"\n---\n", "k", &list(&["a\nb"]));
}

#[test]
fn a_list_holding_an_escaped_line_break_can_take_a_new_item() {
    set(
        "---\nk:\n  - \"a\\nb\"\n---\n",
        "k",
        &list(&["a\nb", "c"]),
        "---\nk:\n  - \"a\\nb\"\n  - c\n---\n",
    );
    set(
        "---\nk: [\"a\\nb\"]\n---\n",
        "k",
        &list(&["c", "a\nb"]),
        "---\nk: [c, \"a\\nb\"]\n---\n",
    );
    refused(
        "---\nk:\n  - \"a\\nb\"\n---\n",
        "k",
        &list(&["a\nb", "c\nd"]),
        EditError::BadInput,
    );
}

#[test]
fn flow_items_starting_with_a_question_mark_or_colon_are_quoted() {
    set(
        "---\nk: [p]\n---\n",
        "k",
        &list(&["p", "?x", ":x"]),
        "---\nk: [p, \"?x\", \":x\"]\n---\n",
    );
    set(
        "---\nk:\n  - p\n---\n",
        "k",
        &list(&["p", "?x", ":x"]),
        "---\nk:\n  - p\n  - ?x\n  - :x\n---\n",
    );
}

// Every editable property of a table of blocks, against a table of values.

const BLOCKS: &[&str] = &[
    "---\na: 1\nb: two\nc: true\n---\nBody\n",
    "---\n# top\na: old # one\n\n# mid\nb: 'q' # two\n# end\n---\nBody\n",
    "---\r\na: 1\r\nb:\r\n  - x\r\n  - 'y'\r\nc: [p, \"q\"]\r\n---\r\nBody\r\n",
    "---\ra: é\rb:\r  - ü\rc: [日本, b]\r---\rBody\r",
    "\u{feff}---\na: é\nb: [x,y]\n---\nBody\n",
    "---\n  a: 1\n  b:\n    -   x\n    -   y\n    # tail\n  c:\n---\n",
    "---\na:\nb: ~ # none\nc: []\nd: [ x ]\ne:\n- p\n- q\n---\n---\nthematic\n",
    "---\ntags: a, b\naliases: [x]\ndue: 2026-11-14\nat: 2026-11-14T09:30\n---\n",
    "---\nnested:\n  x: 1\nlist:\n  - a\nblock: |\n  text\nz: 1\n---\nBody\n",
    "---\n\"quoted key\": 1\n'single': \"v\"\nnext:\n  value\n---\nBody\n",
];

fn values() -> Vec<NewValue> {
    let mut out = vec![
        NewValue::Empty,
        NewValue::Bool(true),
        NewValue::Bool(false),
        NewValue::Number("42".into()),
        NewValue::Number("-1.5e3".into()),
        list(&[]),
        list(&["one"]),
        list(&["one", "two", "three"]),
        list(&["x", "y"]),
        list(&["y", "x", "new, item", "true", "", " spaced ", "#c", "日本"]),
    ];
    for s in [
        "plain",
        "",
        " ",
        "true",
        "12",
        "~",
        "null",
        "a: b",
        "a # b",
        "---",
        "...",
        "- a",
        "? b",
        "[x]",
        "{y}",
        "*z",
        "&w",
        "!t",
        "|",
        ">",
        "%",
        "@",
        "`",
        "'",
        "\"",
        "\\",
        "a\tb",
        "日本語",
        "2026-11-14",
        "\u{1}",
        "\u{7f}",
        "\u{feff}",
        "a,b",
        "x]",
        ":",
        "-",
        "?",
    ] {
        out.push(text(s));
    }
    out
}

/// What a list or scalar must read back as, checked without the code under
/// test's own comparison.
fn read_back(value: &NewValue) -> Value {
    match value {
        NewValue::Empty => Value::Empty,
        NewValue::Bool(b) => Value::Bool(*b),
        NewValue::Number(n) => Value::Number(n.clone()),
        NewValue::Text(s) => Value::Text(s.clone()),
        NewValue::List(items) if items.is_empty() => Value::Empty,
        NewValue::List(items) => Value::List {
            items: items.clone(),
            style: ListStyle::Block,
        },
    }
}

#[track_caller]
fn same_value(got: &Value, want: &Value, context: &str) {
    match (got, want) {
        (Value::List { items: a, .. }, Value::List { items: b, .. }) => {
            assert_eq!(a, b, "{context}");
        }
        _ => assert_eq!(got, want, "{context}"),
    }
}

/// The invariants of an edit of property `index`, from the outside.
#[track_caller]
fn assert_invariants(before: &str, b: &Block, index: usize, after: &str, want: &Value, why: &str) {
    let a = block(after);
    assert_eq!(&after[a.span.end..], &before[b.span.end..], "{why}");
    assert_eq!(&after[..a.span.start], &before[..b.span.start], "{why}");
    assert_eq!(a.props.len(), b.props.len(), "{why}");
    for (i, (x, y)) in b.props.iter().zip(&a.props).enumerate() {
        assert_eq!(x.key, y.key, "{why}");
        if i == index {
            same_value(&y.value, want, why);
        } else {
            assert_eq!(x.value, y.value, "{why}");
            assert_eq!(
                before[x.entry_span.clone()],
                after[y.entry_span.clone()],
                "{why}"
            );
        }
    }
}

#[test]
fn every_edit_of_every_property_keeps_the_invariants() {
    let values = values();
    for &t in BLOCKS {
        let b = block(t);
        for (i, prop) in b.props.iter().enumerate() {
            if prop.read_only.is_some() {
                continue;
            }
            for value in &values {
                let why = format!("{t:?} [{i}] = {value:?}");
                let Some(splice) = set_value(t, &b, i, value).expect(&why) else {
                    continue;
                };
                let after = apply(t, &splice);
                assert_invariants(t, &b, i, &after, &read_back(value), &why);
            }
        }
    }
}

#[test]
fn every_block_takes_a_new_key_and_loses_each_property() {
    let values = values();
    for &t in BLOCKS {
        let parsed = parse(t);
        let b = block(t);
        for value in &values {
            let why = format!("{t:?} + {value:?}");
            let after = apply(t, &add(t, &parsed, "brand new", value).expect(&why));
            let a = block(&after);
            assert_eq!(a.props.len(), b.props.len() + 1, "{why}");
            let last = a.props.last().unwrap();
            assert_eq!(last.key, "brand new", "{why}");
            same_value(&last.value, &read_back(value), &why);
            assert_eq!(&after[a.span.end..], &t[b.span.end..], "{why}");
            for (x, y) in b.props.iter().zip(&a.props) {
                assert_eq!(
                    t[x.entry_span.clone()],
                    after[y.entry_span.clone()],
                    "{why}"
                );
            }
        }
        for (i, prop) in b.props.iter().enumerate() {
            let why = format!("{t:?} - {}", prop.key);
            let Ok(splice) = remove(t, &b, i) else {
                panic!("{why}");
            };
            let after = apply(t, &splice);
            if b.props.len() > 1 {
                assert_eq!(block(&after).props.len(), b.props.len() - 1, "{why}");
            }
            assert!(after.ends_with(&t[b.span.end..]), "{why}");
        }
    }
}
````

In `crates/burrow-core/src/frontmatter/tests.rs`, make three changes.

In `indented_block_lists`:

Replace:

````rust
    let t = note("a:\n  - x\n  - 'y' # c\n# own line\nb: 1\n");
    let b = block(&t);
    spans(
        &t,
        &b.props[0],
        "a",
        "- x\n  - 'y'",
        "a:\n  - x\n  - 'y' # c\n",
    );
````

with:

````rust
    let t = note("a:\n  - x\n  - 'y'\n# own line\nb: 1\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "- x\n  - 'y'", "a:\n  - x\n  - 'y'\n");
````

In `a_comment_inside_a_list_makes_it_read_only`:

Replace:

````rust
        ("t: [ # keep\n  ]\n", "[ # keep\n  ]"),
````

with:

````rust
        ("t: [ # keep\n  ]\n", "[ # keep\n  ]"),
        ("t:\n  - x\n  - y # keep\n", "- x\n  - y"),
        ("t:\n- y # keep\n", "- y"),
        ("t:\n  - 'y'   # keep\n", "- 'y'"),
        ("t:\n  - x\n  - # keep\n", "- x\n  - # keep"),
````

In `a_comment_outside_a_lists_span_leaves_it_editable`:

Replace:

````rust
        "t:\n  - x\n  - y # tail\n",
        "t:\n  - x\n  - y\n  # after\n",
        "t: [x, y] # tail\n",
````

with:

````rust
        "t:\n  - x\n  - y   \n",
        "t:\n  - x\n  - y\n  # after\n",
        "t: [x, y] # tail\n",
        "t: [x,\n  y] # tail\n",
        "t:\n  [x, y] # tail\n",
````

- [x] **Step 2: Run the tests and see them fail**

Run: `cargo test -p burrow-core --lib frontmatter`

Expected: the test build fails to compile, with errors such as ``use of undeclared type `Expect` `` and no field `item_spans` on `Prop`.

- [x] **Step 3: Update the model**

In `crates/burrow-core/src/frontmatter/mod.rs`, in `pub struct Prop`:

Replace:

````rust
    pub value: Value,
    /// `Some` when the value can't be edited; `value` is then `Value::Empty`
````

with:

````rust
    pub value: Value,
    /// For an editable `Value::List`, the bytes of each item's scalar (with
    /// its quotes), in order. Empty otherwise.
    pub item_spans: Vec<Range<usize>>,
    /// `Some` when the value can't be edited; `value` is then `Value::Empty`
````

In the same file, on `ReadOnly::CommentInList`:

Replace:

````rust
    /// A comment inside the list's own span, which rewriting the list would
    /// lose.
````

with:

````rust
    /// A comment inside the list's own span, which rewriting the list would
    /// lose, or on a block list's last item's line, where it would end up
    /// beside a different item.
````

In `crates/burrow-core/src/frontmatter/parse.rs`, in `Walk::classify`:

Replace:

````rust
                if self.comment_between_items(items, span) {
                    return Err(ReadOnly::CommentInList);
                }
                let style = if self.bytes().get(span.start) == Some(&b'[') {
                    ListStyle::Flow
                } else {
                    ListStyle::Block
                };
                Ok(Value::List { items: out, style })
````

with:

````rust
                let style = if self.bytes().get(span.start) == Some(&b'[') {
                    ListStyle::Flow
                } else {
                    ListStyle::Block
                };
                // A comment on the last item's line belongs to that item, and
                // adding an item after it would leave it between two items.
                let after_last = style == ListStyle::Block
                    && self.text[span.end..self.line_end(span.end)].contains('#');
                if after_last || self.comment_between_items(items, span) {
                    return Err(ReadOnly::CommentInList);
                }
                Ok(Value::List { items: out, style })
````

In `Walk::prop`:

Replace:

````rust
        let last = value_span.end.max(colon_end);
        Some(Entry {
````

with:

````rust
        let item_spans = match (&value.kind, &value_out) {
            (Kind::Seq { items, .. }, Value::List { .. }) => {
                items.iter().map(|item| item.span.clone()).collect()
            }
            _ => Vec::new(),
        };
        let last = value_span.end.max(colon_end);
        Some(Entry {
````

In the `Prop { .. }` literal of the same function:

Replace:

````rust
                value: value_out,
                read_only,
````

with:

````rust
                value: value_out,
                item_spans,
                read_only,
````

In `mark_duplicates`:

Replace:

````rust
                e.prop.value = Value::Empty;
````

with:

````rust
                e.prop.value = Value::Empty;
                e.prop.item_spans.clear();
````

Above the doc comment of `struct Node`, add `Meanings`, which the safety check uses to compare what every other key means:

Replace:

````rust
/// One YAML node. `span` is in the note's bytes, ending at the node's last
````

with:

````rust
/// What YAML nodes mean, with aliases resolved. Nodes that mean the same get
/// the same id, across every document read by one `Meanings`, so an alias is
/// no bigger than its id however often it's repeated.
#[derive(Default)]
pub(super) struct Meanings {
    ids: HashMap<Meaning, usize>,
}

#[derive(PartialEq, Eq, Hash)]
enum Meaning {
    Scalar {
        text: String,
        plain: bool,
        tag: Option<String>,
    },
    Seq {
        items: Vec<usize>,
        tag: Option<String>,
    },
    Map {
        items: Vec<usize>,
        tag: Option<String>,
    },
    /// An alias inside the node it refers to.
    Cycle,
}

impl Meanings {
    /// The meaning of each top-level entry's key and value, in file order and
    /// with a key given twice listed twice. `None` unless `yaml` is a block
    /// [`Walk::document`] accepts.
    pub(super) fn entries(&mut self, yaml: &str) -> Option<Vec<(usize, usize)>> {
        let mut events = events(yaml)?.into_iter().map(|(event, _)| event);
        let mut anchors = HashMap::new();
        matches!(events.next()?, Event::StreamStart).then_some(())?;
        match events.next()? {
            Event::StreamEnd => return Some(Vec::new()),
            Event::DocumentStart(_) => {}
            _ => return None,
        }
        matches!(events.next()?, Event::MappingStart(..)).then_some(())?;
        let mut entries = Vec::new();
        loop {
            let event = events.next()?;
            if matches!(event, Event::MappingEnd) {
                return Some(entries);
            }
            let key = self.node(event, &mut events, &mut anchors)?;
            let event = events.next()?;
            let value = self.node(event, &mut events, &mut anchors)?;
            entries.push((key, value));
        }
    }

    /// The meaning of the node opening with `event`. [`events`] has already
    /// bounded the depth of this recursion.
    fn node<'a>(
        &mut self,
        event: Event<'a>,
        events: &mut impl Iterator<Item = Event<'a>>,
        anchors: &mut HashMap<usize, usize>,
    ) -> Option<usize> {
        let tag_name = |tag: Option<Cow<'_, saphyr_parser::Tag>>| tag.map(|t| format!("{t:?}"));
        let (meaning, anchor) = match event {
            Event::Alias(id) => {
                return Some(match anchors.get(&id) {
                    Some(&meaning) => meaning,
                    None => self.id(Meaning::Cycle),
                });
            }
            Event::Scalar(text, style, anchor, tag) => {
                let meaning = Meaning::Scalar {
                    text: text.into_owned(),
                    plain: style == ScalarStyle::Plain,
                    tag: tag_name(tag),
                };
                (meaning, anchor)
            }
            Event::SequenceStart(anchor, tag) => {
                let mut items = Vec::new();
                loop {
                    let event = events.next()?;
                    if matches!(event, Event::SequenceEnd) {
                        break;
                    }
                    items.push(self.node(event, events, anchors)?);
                }
                let tag = tag_name(tag);
                (Meaning::Seq { items, tag }, anchor)
            }
            Event::MappingStart(anchor, tag) => {
                let mut items = Vec::new();
                loop {
                    let event = events.next()?;
                    if matches!(event, Event::MappingEnd) {
                        break;
                    }
                    items.push(self.node(event, events, anchors)?);
                }
                let tag = tag_name(tag);
                (Meaning::Map { items, tag }, anchor)
            }
            _ => return None,
        };
        let id = self.id(meaning);
        if anchor != 0 {
            anchors.insert(anchor, id);
        }
        Some(id)
    }

    fn id(&mut self, meaning: Meaning) -> usize {
        let next = self.ids.len();
        *self.ids.entry(meaning).or_insert(next)
    }
}

/// One YAML node. `span` is in the note's bytes, ending at the node's last
````

- [x] **Step 4: Implement the edits**

Replace the whole of `crates/burrow-core/src/frontmatter/edit.rs` with:

````rust
//! Surgical edits of a note's front matter (PROP-05): each function returns
//! one [`Splice`] that changes only the bytes it must.
//!
//! Every edit is applied to a copy, parsed again and compared with what was
//! asked for before it's returned ([`verify`]). An edit that fails is refused
//! with [`EditError::Unsafe`], so nothing reaches the note.

use super::parse::Meanings;
use super::{BOM, Block, ListStyle, NUMBER_RE, Parsed, Prop, Value, newline, parse, plain_scalar};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// YAML's limit on the length of an implicit key, in characters.
const MAX_KEY_CHARS: usize = 1024;

/// Replace `range` of the note's text with `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    pub range: Range<usize>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NewValue {
    Empty,
    Bool(bool),
    /// Must be a valid YAML number; written as given.
    Number(String),
    /// Any single-line text. Dates and date-times are passed as text.
    Text(String),
    List(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// The block is invalid (PROP-06) or the value is read-only (PROP-05).
    NotEditable,
    /// Another property in this note already has that key (exact match).
    KeyTaken,
    /// Empty, multi-line, or otherwise unusable as a key or value.
    BadInput,
    /// The result failed the check below; nothing should be written.
    Unsafe,
}

/// Sets property `index` to `value`. `Ok(None)` when the note already says
/// this (FILE-03: no edit, no undo step).
pub fn set_value(
    text: &str,
    block: &Block,
    index: usize,
    value: &NewValue,
) -> Result<Option<Splice>, EditError> {
    let prop = editable(text, block, index)?;
    if already_says(&prop.value, value) {
        return Ok(None);
    }
    check_value(value, Some(&prop.value))?;
    let splice = value_splice(text, block.newline, prop, value);
    verify(text, Some(block), &splice, Expect::Value { index, value })?;
    Ok(Some(splice))
}

/// Renames property `index`, changing only its key's bytes. `Ok(None)` when
/// it already has that key.
pub fn rename_key(
    text: &str,
    block: &Block,
    index: usize,
    new_key: &str,
) -> Result<Option<Splice>, EditError> {
    let prop = editable(text, block, index)?;
    if prop.key == new_key {
        return Ok(None);
    }
    let written = written_key(new_key)?;
    if block.props.iter().any(|p| p.key == new_key) {
        return Err(EditError::KeyTaken);
    }
    let splice = Splice {
        range: prop.key_span.clone(),
        text: written,
    };
    let expect = Expect::Key {
        index,
        key: new_key,
    };
    verify(text, Some(block), &splice, expect)?;
    Ok(Some(splice))
}

/// Removes property `index`'s whole entry. Read-only rows can be removed too
/// (PROP-01's row menu). Removing the last property removes the block, unless
/// comments remain in it (§20).
pub fn remove(text: &str, block: &Block, index: usize) -> Result<Splice, EditError> {
    current(text, block)?;
    let prop = block.props.get(index).ok_or(EditError::NotEditable)?;
    let entry = prop.entry_span.clone();
    let others_remain = block.props.len() > 1
        || !text[block.body.start..entry.start].trim().is_empty()
        || !text[entry.end..block.body.end].trim().is_empty();
    let (splice, expect) = if others_remain {
        let splice = Splice {
            range: entry,
            text: String::new(),
        };
        (splice, Expect::Removed { index })
    } else {
        let splice = Splice {
            range: block.span.clone(),
            text: String::new(),
        };
        (splice, Expect::BlockRemoved)
    };
    verify(text, Some(block), &splice, expect)?;
    Ok(splice)
}

/// Adds a property as the last key in the block. With `Parsed::None`, this is
/// PROP-05's first property.
pub fn add(text: &str, parsed: &Parsed, key: &str, value: &NewValue) -> Result<Splice, EditError> {
    let block = match parsed {
        Parsed::Invalid { .. } => return Err(EditError::NotEditable),
        Parsed::Block(block) => {
            current(text, block)?;
            Some(block)
        }
        Parsed::None if parse(text) != Parsed::None => return Err(EditError::NotEditable),
        Parsed::None => None,
    };
    let written = written_key(key)?;
    check_value(value, None)?;
    if block.is_some_and(|b| b.props.iter().any(|p| p.key == key)) {
        return Err(EditError::KeyTaken);
    }
    let splice = match block {
        Some(block) => {
            let indent = block.props.last().map_or("", |p| key_indent(text, p));
            Splice {
                range: block.body.end..block.body.end,
                text: entry_lines(&written, value, indent, block.newline),
            }
        }
        None => {
            let at = if text.starts_with(BOM) { BOM.len() } else { 0 };
            let nl = first_line_ending(text);
            Splice {
                range: at..at,
                text: format!("---{nl}{}---{nl}", entry_lines(&written, value, "", nl)),
            }
        }
    };
    verify(text, block, &splice, Expect::Added { key, value })?;
    Ok(splice)
}

pub fn apply(text: &str, splice: &Splice) -> String {
    let mut out = String::with_capacity(text.len() + splice.text.len());
    out.push_str(&text[..splice.range.start]);
    out.push_str(&splice.text);
    out.push_str(&text[splice.range.end..]);
    out
}

/// Refuses a `block` that isn't what `text` holds now, so its spans can be
/// trusted.
fn current(text: &str, block: &Block) -> Result<(), EditError> {
    match parse(text) {
        Parsed::Block(now) if now == *block => Ok(()),
        _ => Err(EditError::NotEditable),
    }
}

/// Property `index`, if its key and value can be changed.
fn editable<'a>(text: &str, block: &'a Block, index: usize) -> Result<&'a Prop, EditError> {
    current(text, block)?;
    block
        .props
        .get(index)
        .filter(|p| p.read_only.is_none())
        .ok_or(EditError::NotEditable)
}

/// No line break of any kind: GTK breaks lines at U+2029, and YAML 1.1 readers
/// at U+0085 and U+2028.
fn single_line(s: &str) -> bool {
    !s.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'])
}

/// Whether `value` can be written. A list item that `old` already holds can
/// stay, because it keeps its own bytes.
fn check_value(value: &NewValue, old: Option<&Value>) -> Result<(), EditError> {
    let held: &[String] = match old {
        Some(Value::List { items, .. }) => items,
        _ => &[],
    };
    let usable = match value {
        NewValue::Empty | NewValue::Bool(_) => true,
        NewValue::Number(n) => NUMBER_RE.is_match(n),
        NewValue::Text(s) => single_line(s),
        NewValue::List(items) => items.iter().all(|s| single_line(s) || held.contains(s)),
    };
    usable.then_some(()).ok_or(EditError::BadInput)
}

/// Whether the note's `old` value is already `new`.
fn already_says(old: &Value, new: &NewValue) -> bool {
    match (old, new) {
        (Value::Empty, NewValue::Empty) => true,
        (Value::Empty, NewValue::List(items)) => items.is_empty(),
        (Value::Bool(a), NewValue::Bool(b)) => a == b,
        (Value::Number(a), NewValue::Number(b)) | (Value::Text(a), NewValue::Text(b)) => a == b,
        (Value::List { items: a, .. }, NewValue::List(b)) => a == b,
        _ => false,
    }
}

/// Whether a value read from the note is the `want` that was written.
fn reads_back(got: &Value, want: &NewValue) -> bool {
    match want {
        NewValue::List(items) if items.is_empty() => *got == Value::Empty,
        NewValue::Empty => *got == Value::Empty,
        _ => already_says(got, want),
    }
}

/// Where a scalar is being written, which decides what can stay plain.
#[derive(Clone, Copy)]
enum Context {
    Value,
    BlockItem,
    FlowItem,
    Key,
}

/// `s` as YAML: plain when that's safe, otherwise double-quoted.
fn scalar(s: &str, context: Context) -> String {
    if plain_is_safe(s, context) {
        s.to_string()
    } else {
        quoted(s)
    }
}

/// Whether `s`, written plain, is a string that reads back as itself.
fn plain_is_safe(s: &str, context: Context) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let second = chars.next();
    let indicator = match first {
        ',' | '[' | ']' | '{' | '}' | '#' | '&' | '*' | '!' | '|' | '>' | '\'' | '"' | '%'
        | '@' | '`' => true,
        '-' | '?' | ':' => matches!(second, None | Some(' ')),
        _ => false,
    };
    // libyaml reads `?x` in a flow list as a map and refuses `:x`.
    let flow_clash = matches!(context, Context::FlowItem)
        && (s.contains([',', '[', ']', '{', '}']) || matches!(first, '?' | ':'));
    !indicator
        && !flow_clash
        && !s.starts_with("---")
        && !s.starts_with("...")
        && s.trim_matches(' ') == s
        && s.chars().all(|c| printable(c) && c != '\t')
        && matches!(plain_scalar(s), Value::Text(_))
        && plain_reads_back(s, context)
}

/// Asks the parser itself: `: `, ` #` and a trailing `:` all fail here.
fn plain_reads_back(s: &str, context: Context) -> bool {
    let doc = match context {
        Context::Value => format!("---\nk: {s}\n---\n"),
        Context::BlockItem => format!("---\nk:\n  - {s}\n---\n"),
        Context::FlowItem => format!("---\nk: [{s}, z]\n---\n"),
        Context::Key => format!("---\n{s}: 1\n---\n"),
    };
    let Parsed::Block(block) = parse(&doc) else {
        return false;
    };
    let [prop] = block.props.as_slice() else {
        return false;
    };
    match (context, &prop.value) {
        (Context::Value, Value::Text(got)) => got == s,
        (Context::BlockItem, Value::List { items, .. }) => items == &[s],
        (Context::FlowItem, Value::List { items, .. }) => items == &[s, "z"],
        (Context::Key, Value::Number(_)) => prop.key == s && prop.read_only.is_none(),
        _ => false,
    }
}

/// YAML's printable characters, without the byte order mark.
fn printable(c: char) -> bool {
    matches!(c, '\t' | ' '..='~' | '\u{a0}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
        && c != '\u{feff}'
}

/// `s` double-quoted, with YAML escapes.
fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            c if printable(c) => out.push(c),
            c if u32::from(c) <= 0xff => out.push_str(&format!("\\x{:02X}", u32::from(c))),
            c => out.push_str(&format!("\\u{:04X}", u32::from(c))),
        }
    }
    out.push('"');
    out
}

/// `key` as it will be written, or why it can't be one.
fn written_key(key: &str) -> Result<String, EditError> {
    if key.trim().is_empty() || !single_line(key) {
        return Err(EditError::BadInput);
    }
    let written = scalar(key, Context::Key);
    if written.chars().count() > MAX_KEY_CHARS {
        return Err(EditError::BadInput);
    }
    Ok(written)
}

/// The scalar text of a value that isn't a list. `None` writes nothing.
fn written_scalar(value: &NewValue) -> Option<String> {
    match value {
        NewValue::Empty | NewValue::List(_) => None,
        NewValue::Bool(b) => Some(b.to_string()),
        NewValue::Number(n) => Some(n.clone()),
        NewValue::Text(s) => Some(scalar(s, Context::Value)),
    }
}

/// The spaces at the start of a property's line. An explicit key's `? ` isn't
/// part of them.
fn key_indent<'a>(text: &'a str, prop: &Prop) -> &'a str {
    let before_key = &text[prop.entry_span.start..prop.key_span.start];
    &before_key[..before_key.len() - before_key.trim_start_matches(' ').len()]
}

/// `items` as new block-style lines, joined by `nl` with no final line ending.
fn item_lines(items: &[String], indent: &str, nl: &str) -> String {
    items
        .iter()
        .map(|item| format!("{indent}  - {}", scalar(item, Context::BlockItem)))
        .collect::<Vec<_>>()
        .join(nl)
}

/// A whole new entry, ending with a line ending.
fn entry_lines(key: &str, value: &NewValue, indent: &str, nl: &str) -> String {
    match value {
        NewValue::List(items) if !items.is_empty() => {
            let lines = item_lines(items, indent, nl);
            format!("{indent}{key}:{nl}{lines}{nl}")
        }
        _ => match written_scalar(value) {
            Some(v) => format!("{indent}{key}: {v}{nl}"),
            None => format!("{indent}{key}:{nl}"),
        },
    }
}

/// The note's first line ending, or `\n` if it has none.
fn first_line_ending(text: &str) -> &'static str {
    text.find(['\n', '\r'])
        .map_or("\n", |i| newline(&text[i..]))
}

/// The first byte at or after `i` that ends its line.
fn line_end(text: &str, i: usize) -> usize {
    text[i..].find(['\n', '\r']).map_or(text.len(), |n| i + n)
}

/// The start of the line holding `i`.
fn line_start(text: &str, i: usize) -> usize {
    text[..i].rfind(['\n', '\r']).map_or(0, |n| n + 1)
}

/// `s` without the line ending at its end.
fn without_last_break(s: &str) -> &str {
    s.strip_suffix("\r\n")
        .or_else(|| s.strip_suffix(['\n', '\r']))
        .unwrap_or(s)
}

/// Where a property's value sits around its key's line.
struct Layout<'a> {
    /// Just after the key's `:`.
    colon_end: usize,
    /// The value starts on a later line than its key.
    later_line: bool,
    /// The end of the value's last line, before its line ending.
    end: usize,
    /// What follows the value on its last line: spaces and a comment.
    rest: &'a str,
}

impl<'a> Layout<'a> {
    fn of(text: &'a str, prop: &Prop) -> Layout<'a> {
        // Editable properties have the `:` on the key's line, after spaces.
        let colon = text[prop.key_span.end..].find(':').unwrap_or(0);
        let colon_end = prop.key_span.end + colon + 1;
        let span = &prop.value_span;
        let end = line_end(text, span.end);
        Layout {
            colon_end,
            later_line: text[colon_end..span.start].contains(['\n', '\r']),
            end,
            rest: &text[span.end..end],
        }
    }

    /// For a value on a later line: what's kept from the `:` up to the
    /// value's line, which is the rest of the key's line and any comment
    /// lines, without a final line ending.
    fn kept_above(&self, text: &'a str, prop: &Prop) -> &'a str {
        let start = line_start(text, prop.value_span.start);
        without_last_break(&text[self.colon_end..start])
    }
}

/// The splice that gives `prop` the value `value`.
fn value_splice(text: &str, nl: &str, prop: &Prop, value: &NewValue) -> Splice {
    match (value, &prop.value) {
        (NewValue::List(new), Value::List { items, style }) if !new.is_empty() => {
            rewrite_items(text, nl, prop, items, new, *style)
        }
        (NewValue::List(new), _) if !new.is_empty() => new_block_list(text, nl, prop, new),
        _ => scalar_splice(text, nl, prop, written_scalar(value)),
    }
}

/// Writes a scalar, or nothing when `written` is `None`.
fn scalar_splice(text: &str, nl: &str, prop: &Prop, written: Option<String>) -> Splice {
    let layout = Layout::of(text, prop);
    let span = prop.value_span.clone();
    let was_list = matches!(prop.value, Value::List { .. });
    match written {
        Some(v) if !layout.later_line && span.is_empty() => Splice {
            range: span,
            text: format!(" {v}"),
        },
        Some(v) if !layout.later_line || !was_list => Splice {
            range: span,
            text: v,
        },
        None if !layout.later_line => Splice {
            range: layout.colon_end..span.end,
            text: String::new(),
        },
        written => {
            // The value's lines go. The scalar joins the key's line, and
            // every comment stays on a line of its own.
            let mut out = written.map_or(String::new(), |v| format!(" {v}"));
            out.push_str(layout.kept_above(text, prop));
            if !layout.rest.trim().is_empty() {
                out.push_str(nl);
                out.push_str(&text[line_start(text, span.start)..span.start]);
                out.push_str(layout.rest.trim_start());
            }
            Splice {
                range: layout.colon_end..layout.end,
                text: out,
            }
        }
    }
}

/// Writes a new block-style list over a scalar or an empty value.
fn new_block_list(text: &str, nl: &str, prop: &Prop, items: &[String]) -> Splice {
    let layout = Layout::of(text, prop);
    let lines = item_lines(items, key_indent(text, prop), nl);
    let out = if layout.later_line {
        // The value's comment keeps a line of its own, above the items: on
        // an item's line it would make the new list read-only.
        let above = layout.kept_above(text, prop);
        let comment = layout.rest.trim_start();
        if comment.is_empty() {
            format!("{above}{nl}{lines}")
        } else {
            let start = prop.value_span.start;
            let indent = &text[line_start(text, start)..start];
            format!("{above}{nl}{indent}{comment}{nl}{lines}")
        }
    } else {
        // A tab after the `:` would make the block invalid (see `parse`).
        let gap = layout.rest.len() - layout.rest.trim_start().len();
        let rest = if layout.rest[..gap].contains('\t') {
            let comment = layout.rest.trim_start();
            if comment.is_empty() {
                String::new()
            } else {
                format!(" {comment}")
            }
        } else {
            layout.rest.to_string()
        };
        format!("{rest}{nl}{lines}")
    };
    Splice {
        range: layout.colon_end..layout.end,
        text: out,
    }
}

/// Rewrites an existing list in its own style. Items that stay keep their
/// bytes, and so do the separators between items that stay neighbours.
fn rewrite_items(
    text: &str,
    nl: &str,
    prop: &Prop,
    old: &[String],
    new: &[String],
    style: ListStyle,
) -> Splice {
    let spans = &prop.item_spans;
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else {
        // Only an empty flow list has no items.
        let items: Vec<String> = new.iter().map(|s| scalar(s, Context::FlowItem)).collect();
        return Splice {
            range: prop.value_span.clone(),
            text: format!("[{}]", items.join(", ")),
        };
    };
    let block = style == ListStyle::Block;
    let context = if block {
        Context::BlockItem
    } else {
        Context::FlowItem
    };
    let (range_end, rest) = if block {
        let layout = Layout::of(text, prop);
        (layout.end, layout.rest)
    } else {
        (last.end, "")
    };
    let separator = if block {
        block_separator(text, nl, prop)
    } else {
        flow_separator(text, spans)
    };

    let slot = item_slots(old, new);
    let mut out = String::new();
    for (j, item) in new.iter().enumerate() {
        if j > 0 {
            match (slot[j - 1], slot[j]) {
                (Some(a), Some(b)) if b == a + 1 => {
                    out.push_str(&text[spans[a].end..spans[b].start]);
                }
                _ => out.push_str(&separator),
            }
        }
        // An item the list already holds keeps its quoting, even if it moved.
        let same = slot[j].filter(|&a| old[a] == *item);
        let written = match same.or_else(|| old.iter().position(|o| o == item)) {
            Some(a) => text[spans[a].clone()].to_string(),
            None => scalar(item, context),
        };
        // An empty item's span sits right after its dash.
        let before = if j == 0 { &text[..first.start] } else { &out };
        if block && before.ends_with('-') && !written.is_empty() {
            out.push(' ');
        }
        out.push_str(&written);
        // Spaces after the last item stay with it, and go if it goes.
        if slot[j] == Some(old.len() - 1) {
            out.push_str(rest);
        }
    }
    narrowed(text, first.start..range_end, out)
}

/// For each new item, the old item whose place it takes: the common start and
/// end of the two lists, then the items in between, in order.
fn item_slots(old: &[String], new: &[String]) -> Vec<Option<usize>> {
    let (n, m) = (old.len(), new.len());
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let paired = start + (n - start - end).min(m - start - end);
    (0..m)
        .map(|j| {
            if j >= m - end {
                Some(j + n - m)
            } else {
                (j < paired).then_some(j)
            }
        })
        .collect()
}

/// What goes between two block items: a new line with the list's own
/// indentation and spacing after the dash.
fn block_separator(text: &str, nl: &str, prop: &Prop) -> String {
    let dash = prop.value_span.start;
    let indent = &text[line_start(text, dash)..dash];
    let gap = prop
        .item_spans
        .first()
        .map_or("", |first| text.get(dash + 1..first.start).unwrap_or(""));
    let spacing = if !gap.is_empty() && gap.trim_matches(' ').is_empty() {
        gap
    } else {
        " "
    };
    format!("{nl}{indent}-{spacing}")
}

/// What goes between two flow items: the list's first separator, when it's on
/// one line.
fn flow_separator(text: &str, spans: &[Range<usize>]) -> String {
    match spans {
        [a, b, ..] if !text[a.end..b.start].contains(['\n', '\r']) => {
            text[a.end..b.start].to_string()
        }
        _ => ", ".to_string(),
    }
}

/// The splice of `range` to `new`, without the bytes they share at each end.
fn narrowed(text: &str, range: Range<usize>, new: String) -> Splice {
    let old = &text[range.clone()];
    let start: usize = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    let room = old.len().min(new.len()) - start;
    let mut end = 0;
    for (a, b) in old.chars().rev().zip(new.chars().rev()) {
        if a != b || end + a.len_utf8() > room {
            break;
        }
        end += a.len_utf8();
    }
    Splice {
        range: range.start + start..range.end - end,
        text: new[start..new.len() - end].to_string(),
    }
}

/// What an edit promised to do.
#[derive(Clone, Copy, Debug)]
enum Expect<'a> {
    Value { index: usize, value: &'a NewValue },
    Key { index: usize, key: &'a str },
    Removed { index: usize },
    BlockRemoved,
    Added { key: &'a str, value: &'a NewValue },
}

/// The safety check of PROP-05: applies `splice` to a copy and confirms that
/// it touched only what `expect` promised, the note still parses, nothing
/// outside the block changed, every other property is the same to the byte
/// and means the same, and the edited one reads back as requested. `before` is
/// `None` when the note has no block yet.
fn verify(
    text: &str,
    before: Option<&Block>,
    splice: &Splice,
    expect: Expect,
) -> Result<(), EditError> {
    let new = apply(text, splice);
    let (head, tail) = before.map_or((splice.range.start, splice.range.start), |b| {
        (b.span.start, b.span.end)
    });
    let safe = if matches!(expect, Expect::BlockRemoved) {
        before.is_some_and(|b| removes_whole_block(text, b, &splice.range))
            && parse(&new) == Parsed::None
            && new == format!("{}{}", &text[..head], &text[tail..])
    } else if let Parsed::Block(after) = parse(&new) {
        new[..after.span.start] == text[..head]
            && new[after.span.end..] == text[tail..]
            && Comparison::new(text, before, &new, &after).is_some_and(|c| c.keeps(splice, expect))
    } else {
        false
    };
    safe.then_some(()).ok_or(EditError::Unsafe)
}

/// §20: the whole block goes only with its last property, and only when no
/// comment remains in it.
fn removes_whole_block(text: &str, block: &Block, range: &Range<usize>) -> bool {
    let [prop] = block.props.as_slice() else {
        return false;
    };
    *range == block.span
        && text[block.body.start..prop.entry_span.start]
            .trim()
            .is_empty()
        && text[prop.entry_span.end..block.body.end].trim().is_empty()
}

/// The comments in `region` of `text`, which holds `prop`. Outside its key
/// and value an entry holds only separators, spaces and comments.
fn comments<'a>(text: &'a str, prop: &Prop, region: Range<usize>) -> Option<Vec<&'a str>> {
    let before = text.get(prop.key_span.end..prop.value_span.start)?;
    let after = text.get(prop.value_span.end..region.end)?;
    let lines = before.split(['\n', '\r']).chain(after.split(['\n', '\r']));
    Some(lines.filter_map(|l| l.find('#').map(|i| &l[i..])).collect())
}

/// A note before and after an edit.
struct Comparison<'a> {
    text: &'a str,
    new_text: &'a str,
    /// The block's body before the edit, if it had a block.
    body: Option<Range<usize>>,
    old: &'a [Prop],
    new: &'a [Prop],
    /// What each property's key and value mean, before and after.
    old_meanings: Vec<(usize, usize)>,
    new_meanings: Vec<(usize, usize)>,
    /// Keys given more than once before the edit.
    duplicated: HashSet<&'a str>,
}

impl<'a> Comparison<'a> {
    fn new(
        text: &'a str,
        before: Option<&'a Block>,
        new_text: &'a str,
        after: &'a Block,
    ) -> Option<Comparison<'a>> {
        let old = before.map_or(&[][..], |b| b.props.as_slice());
        let mut meanings = Meanings::default();
        let old_body = before.map_or("", |b| &text[b.body.clone()]);
        let old_meanings = meanings.entries(old_body)?;
        let new_meanings = meanings.entries(&new_text[after.body.clone()])?;
        if old_meanings.len() != old.len() || new_meanings.len() != after.props.len() {
            return None;
        }
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for prop in old {
            *counts.entry(prop.key.as_str()).or_default() += 1;
        }
        Some(Comparison {
            text,
            new_text,
            body: before.map(|b| b.body.clone()),
            old,
            new: &after.props,
            old_meanings,
            new_meanings,
            duplicated: counts
                .into_iter()
                .filter_map(|(key, count)| (count > 1).then_some(key))
                .collect(),
        })
    }

    /// Whether old property `i` is new property `j`, unchanged. `removed` is
    /// the key of a removed property: another occurrence of it stops being a
    /// duplicate, so its value and read-only state are allowed to appear.
    fn unchanged(&self, i: usize, j: usize, removed: Option<&str>) -> bool {
        let (a, b) = (&self.old[i], &self.new[j]);
        let same_fields =
            removed == Some(a.key.as_str()) || (a.value == b.value && a.read_only == b.read_only);
        let same_meaning = self.duplicated.contains(a.key.as_str())
            || self.old_meanings[i] == self.new_meanings[j];
        a.key == b.key
            && same_fields
            && same_meaning
            && self.text[a.entry_span.clone()] == self.new_text[b.entry_span.clone()]
    }

    /// Whether every property but `edited` is unchanged, in the same place.
    fn others_unchanged(&self, edited: usize) -> bool {
        self.old.len() == self.new.len()
            && (0..self.old.len()).all(|i| i == edited || self.unchanged(i, i, None))
    }

    /// Whether the edit stayed inside old property `a`'s entry, which is new
    /// property `b` now, and kept the entry's comments.
    fn inside_entry(&self, a: &Prop, b: &Prop, range: &Range<usize>) -> bool {
        let entry = &a.entry_span;
        if range.start < entry.start || entry.end < range.end {
            return false;
        }
        // The splice is inside the entry, so the entry took all of the change.
        let new_end = entry.end + self.new_text.len() - self.text.len();
        let old = comments(self.text, a, entry.clone());
        old.is_some() && old == comments(self.new_text, b, b.entry_span.start..new_end)
    }

    /// Whether the note changed in exactly the promised way.
    fn keeps(&self, splice: &Splice, expect: Expect) -> bool {
        let range = &splice.range;
        match expect {
            Expect::Value { index, value } => {
                let (Some(a), Some(b)) = (self.old.get(index), self.new.get(index)) else {
                    return false;
                };
                let style_kept = match (&a.value, &b.value) {
                    (Value::List { style: x, .. }, Value::List { style: y, .. }) => x == y,
                    _ => true,
                };
                self.others_unchanged(index)
                    && a.key == b.key
                    && self.text[a.key_span.clone()] == self.new_text[b.key_span.clone()]
                    && b.read_only.is_none()
                    && style_kept
                    && reads_back(&b.value, value)
                    && self.inside_entry(a, b, range)
            }
            Expect::Key { index, key } => {
                let (Some(a), Some(b)) = (self.old.get(index), self.new.get(index)) else {
                    return false;
                };
                self.others_unchanged(index)
                    && b.key == key
                    && a.value == b.value
                    && a.raw == b.raw
                    && b.read_only.is_none()
                    && self.inside_entry(a, b, range)
            }
            Expect::Removed { index } => {
                let Some(gone) = self.old.get(index) else {
                    return false;
                };
                let kept = (0..self.old.len()).filter(|&i| i != index);
                *range == gone.entry_span
                    && self.old.len() == self.new.len() + 1
                    && kept
                        .enumerate()
                        .all(|(j, i)| self.unchanged(i, j, Some(gone.key.as_str())))
            }
            Expect::Added { key, value } => {
                let Some(last) = self.new.last() else {
                    return false;
                };
                let at = match &self.body {
                    Some(body) => body.end,
                    None if self.text.starts_with(BOM) => BOM.len(),
                    None => 0,
                };
                *range == (at..at)
                    && self.new.len() == self.old.len() + 1
                    && (0..self.old.len()).all(|i| self.unchanged(i, i, None))
                    && last.key == key
                    && last.read_only.is_none()
                    && reads_back(&last.value, value)
            }
            Expect::BlockRemoved => false,
        }
    }
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
````

- [x] **Step 5: Run the tests and see them pass**

Run: `cargo test -p burrow-core --lib frontmatter`

Expected: `test result: ok. 146 passed; 0 failed`.

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`

Expected: 803 passed, 1 ignored, and clippy and fmt are clean.

- [x] **Step 6: Commit**

````bash
git add crates/burrow-core/src/frontmatter
git commit -m "feat(core): surgical front matter edits (PROP-04, PROP-05)" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
````

### Task 3: Property types storage

**Requirements:** PROP-03 in full, and spec §20 "Decided while planning milestone 5" (types belong to the key across the vault; "Use Obsidian Property Types" counts as on until M8).

**Files:**
- Create: `crates/burrow-core/src/frontmatter/types.rs` (code and its tests in one file)
- Modify: `crates/burrow-core/src/frontmatter/mod.rs` (add `pub mod types;` after `mod parse;`)
- Modify: `crates/burrow-core/Cargo.toml` (`serde_json = { version = "1", features = ["preserve_order"] }`, so entries keep their order)

**Interfaces:**

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct TypesFile { /* private: root JSON object, trailing_newline */ }
impl Default for TypesFile { /* empty object, no trailing newline */ }
#[derive(Debug)]
pub enum TypesError { Io(std::io::Error), Malformed }

impl TypesFile {
    pub fn parse(json: &str) -> Result<TypesFile, TypesError>;
    pub fn get(&self, key: &str) -> Option<PropType>;
    pub fn set(&mut self, key: &str, ty: PropType) -> bool;
    pub fn to_json(&self) -> String;
}
pub fn types_path(vault_root: &Path, use_obsidian: bool) -> PathBuf;
pub fn load(path: &Path) -> Result<TypesFile, TypesError>;
pub fn save(path: &Path, types: &TypesFile) -> Result<(), TypesError>;
```

**Verification:** unit-tested (`cargo test -p burrow-core frontmatter::types`: 12 tests; plus clippy and fmt).

- [x] **Step 1: Add the dependency feature and module line**

In `crates/burrow-core/Cargo.toml` change the serde_json line to
`serde_json = { version = "1", features = ["preserve_order"] }`. In `crates/burrow-core/src/frontmatter/mod.rs`, directly after `mod parse;`, add `pub mod types;`.

- [x] **Step 2: Write the failing tests**

Create `crates/burrow-core/src/frontmatter/types.rs` containing first only this test module (the implementation items in Step 4 go above it, in the same file):

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rejects_what_is_not_a_types_file() {
        for bad in [
            "",
            "[]",
            "3",
            "\"x\"",
            "{",
            "{\"types\": []}",
            "{\"types\": 3}",
        ] {
            assert!(
                matches!(TypesFile::parse(bad), Err(TypesError::Malformed)),
                "{bad}"
            );
        }
        assert!(TypesFile::parse("{}").is_ok());
        assert!(TypesFile::parse("{\"types\": {}}").is_ok());
    }

    #[test]
    fn get_reads_known_types_and_ignores_unknown_ones() {
        let t = TypesFile::parse(
            r#"{"types": {"due": "date", "n": "number", "odd": "rating", "bad": 3}}"#,
        )
        .unwrap();
        assert_eq!(t.get("due"), Some(PropType::Date));
        assert_eq!(t.get("n"), Some(PropType::Number));
        assert_eq!(t.get("odd"), None);
        assert_eq!(t.get("bad"), None);
        assert_eq!(t.get("missing"), None);
        assert_eq!(TypesFile::default().get("due"), None);
    }

    #[test]
    fn set_reports_whether_anything_changed() {
        let mut t = TypesFile::default();
        assert!(t.set("due", PropType::Date));
        assert!(!t.set("due", PropType::Date));
        assert!(t.set("due", PropType::DateTime));
        assert_eq!(t.get("due"), Some(PropType::DateTime));
    }

    #[test]
    fn set_replaces_an_unknown_type_name() {
        let mut t = TypesFile::parse(r#"{"types": {"odd": "rating"}}"#).unwrap();
        assert!(t.set("odd", PropType::Text));
        assert_eq!(t.get("odd"), Some(PropType::Text));
    }

    #[test]
    fn nothing_is_lost_and_order_is_kept() {
        let src = "{\n  \"other\": {\n    \"a\": 1\n  },\n  \"types\": {\n    \"b\": \"rating\",\n    \"a\": \"text\"\n  },\n  \"z\": [\n    true\n  ]\n}\n";
        let mut t = TypesFile::parse(src).unwrap();
        assert_eq!(t.to_json(), src);
        assert!(t.set("a", PropType::Number));
        assert!(t.set("c", PropType::Tags));
        assert_eq!(
            t.to_json(),
            "{\n  \"other\": {\n    \"a\": 1\n  },\n  \"types\": {\n    \"b\": \"rating\",\n    \"a\": \"number\",\n    \"c\": \"tags\"\n  },\n  \"z\": [\n    true\n  ]\n}\n"
        );
    }

    #[test]
    fn trailing_newline_state_is_kept() {
        let mut t = TypesFile::default();
        t.set("a", PropType::Text);
        assert_eq!(
            t.to_json(),
            "{\n  \"types\": {\n    \"a\": \"text\"\n  }\n}"
        );
        let t = TypesFile::parse("{}\n").unwrap();
        assert_eq!(t.to_json(), "{}\n");
    }

    #[test]
    fn path_prefers_an_existing_obsidian_file_when_on() {
        let dir = tempfile::tempdir().unwrap();
        let burrow = dir.path().join(".burrow").join("types.json");
        assert_eq!(types_path(dir.path(), true), burrow);
        fs::create_dir(dir.path().join(".obsidian")).unwrap();
        assert_eq!(types_path(dir.path(), true), burrow);
        let obsidian = dir.path().join(".obsidian").join("types.json");
        fs::write(&obsidian, "{}").unwrap();
        assert_eq!(types_path(dir.path(), true), obsidian);
        assert_eq!(types_path(dir.path(), false), burrow);
    }

    #[test]
    fn a_missing_file_loads_empty() {
        let dir = tempfile::tempdir().unwrap();
        let t = load(&dir.path().join("types.json")).unwrap();
        assert_eq!(t, TypesFile::default());
    }

    #[test]
    fn a_malformed_file_is_malformed_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("types.json");
        fs::write(&path, "{\"types\": [").unwrap();
        assert!(matches!(load(&path), Err(TypesError::Malformed)));
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"types\": [");
    }

    #[test]
    fn save_creates_the_folder_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".burrow").join("types.json");
        let mut t = load(&path).unwrap();
        t.set("due", PropType::Date);
        save(&path, &t).unwrap();
        assert_eq!(load(&path).unwrap(), t);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "{\n  \"types\": {\n    \"due\": \"date\"\n  }\n}"
        );
    }

    #[test]
    fn save_does_not_write_unchanged_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("types.json");
        fs::write(&path, "{\n  \"types\": {}\n}\n").unwrap();
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        let t = load(&path).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        save(&path, &t).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn save_writes_through_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.json");
        let link = dir.path().join("types.json");
        fs::write(&real, "{}").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut t = load(&link).unwrap();
        t.set("a", PropType::Checkbox);
        save(&link, &t).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(fs::read_to_string(&real).unwrap().contains("checkbox"));
    }
}
```

- [x] **Step 3: Run and see them fail**

Run: `cargo test -p burrow-core frontmatter::types`
Expected: compile errors, `TypesFile`, `TypesError`, `load`, `save`, `types_path` not found.

- [x] **Step 4: Implement**

Put this at the top of `types.rs`, above the `#[cfg(test)]` module:

```rust
//! A vault's stored property types (PROP-03): Obsidian's
//! `{"types": {"due": "date", …}}`, in `.obsidian/types.json` or
//! `.burrow/types.json`.
//!
//! The file is kept as parsed JSON, so other top-level members, entries with
//! type names Burrow doesn't know and the order of entries all survive a load
//! and save.

use super::PropType;
use serde_json::{Map, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// One vault's stored property types: Obsidian's `{"types": {"due": "date", …}}`.
#[derive(Clone, Debug, PartialEq)]
pub struct TypesFile {
    root: Map<String, Value>,
    /// Whether the text it was parsed from ended with a newline. A new file
    /// has none, as Obsidian writes it.
    trailing_newline: bool,
}

impl Default for TypesFile {
    fn default() -> Self {
        TypesFile {
            root: Map::new(),
            trailing_newline: false,
        }
    }
}

#[derive(Debug)]
pub enum TypesError {
    Io(io::Error),
    Malformed,
}

impl From<io::Error> for TypesError {
    fn from(e: io::Error) -> Self {
        TypesError::Io(e)
    }
}

impl TypesFile {
    /// Fails with `Malformed` unless it's a JSON object whose `types` member,
    /// if there, is an object.
    pub fn parse(json: &str) -> Result<TypesFile, TypesError> {
        let Ok(Value::Object(root)) = serde_json::from_str::<Value>(json) else {
            return Err(TypesError::Malformed);
        };
        if root.get("types").is_some_and(|t| !t.is_object()) {
            return Err(TypesError::Malformed);
        }
        Ok(TypesFile {
            root,
            trailing_newline: json.ends_with('\n'),
        })
    }

    /// A key's stored type. An unknown type name reads as none.
    pub fn get(&self, key: &str) -> Option<PropType> {
        self.root
            .get("types")?
            .as_object()?
            .get(key)?
            .as_str()
            .and_then(PropType::from_name)
    }

    /// Store a type. `false` when it already was this type (nothing to write).
    pub fn set(&mut self, key: &str, ty: PropType) -> bool {
        if self.get(key) == Some(ty) {
            return false;
        }
        let types = self
            .root
            .entry("types")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(map) = types {
            // `insert` keeps an existing key's place and appends a new one.
            map.insert(key.to_string(), Value::String(ty.as_str().to_string()));
        }
        true
    }

    /// The file's text.
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(&self.root)
            .expect("a JSON object with string keys serialises");
        if self.trailing_newline {
            text.push('\n');
        }
        text
    }
}

/// PROP-03: `.obsidian/types.json` when `use_obsidian` is on and that file
/// exists; otherwise `.burrow/types.json`.
pub fn types_path(vault_root: &Path, use_obsidian: bool) -> PathBuf {
    let obsidian = vault_root.join(".obsidian").join("types.json");
    if use_obsidian && obsidian.is_file() {
        obsidian
    } else {
        vault_root.join(".burrow").join("types.json")
    }
}

/// A missing file is an empty `TypesFile`.
pub fn load(path: &Path) -> Result<TypesFile, TypesError> {
    match fs::read(path) {
        Ok(bytes) => {
            let text = String::from_utf8(bytes).map_err(|_| TypesError::Malformed)?;
            TypesFile::parse(&text)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(TypesFile::default()),
        Err(e) => Err(TypesError::Io(e)),
    }
}

/// Writes atomically through `crate::fs` (FILE-02), creating `.burrow/` if
/// needed. Doesn't write when the bytes wouldn't change (FILE-03).
pub fn save(path: &Path, types: &TypesFile) -> Result<(), TypesError> {
    let text = types.to_json();
    if fs::read(path).is_ok_and(|old| old == text.as_bytes()) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    crate::fs::write_note(path, &text)?;
    Ok(())
}
```

- [x] **Step 5: Run and see them pass**

Run: `cargo test -p burrow-core frontmatter::types && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`
Expected: 12 passed; clippy and fmt clean.

- [x] **Step 6: Commit**

```
git add -A
git commit -m "feat(core): property types storage (PROP-03)"
```

### Task 4: Property names and values in the vault index

**Files:**
- Modify: `crates/burrow-core/src/index/front.rs`, `crates/burrow-core/src/index/mod.rs`, `crates/burrow-core/src/index/tests.rs`, `crates/burrow-core/examples/index_bench.rs`

**Interfaces:**

```rust
// index/mod.rs
pub struct PropertyName { pub key: String, pub ty: PropType, pub notes: usize }
impl Index {
    pub fn property_names(&self) -> Vec<PropertyName>;
    pub fn property_values(&self, key: &str) -> Vec<(String, usize)>;
}
// index/front.rs
pub struct PropUse { pub key: String, pub vote: Option<PropType>, pub values: Vec<String> }
pub fn properties(text: &str) -> Vec<PropUse>;
```

`front::read` and `Front` are unchanged, so every existing test passes untouched. `properties` is a second function that reads through `frontmatter::parse`; `analyze` calls it once per note, and it returns at once for a note with no front matter. `tags` and `aliases` always have their special types (PROP-02). Ties go to PROP-02's table order: Text, List, Number, Checkbox, Date, Date & Time, Tags, Aliases.

**Verification:** unit-tested (`cargo test -p burrow-core`, clippy, fmt), plus `cargo run --release -p burrow-core --example index_bench` (PERF-05 median 211 and 218 ms before, 183 and 188 ms after; `property_names` 0.4 ms, `property_values` 0.3 ms).

- [x] **Step 1: Write the failing tests**

In `crates/burrow-core/src/index/front.rs`, inside `mod tests`, before `fn lists_and_strings`, add:

```rust
    fn uses(body: &str) -> Vec<(String, Option<PropType>, Vec<String>)> {
        properties(&fm(body))
            .into_iter()
            .map(|u| (u.key, u.vote, u.values))
            .collect()
    }

    #[test]
    fn properties_vote_and_list_values() {
        let u = uses("a: 1\nb: [x, y, x]\nc:\nd: true\ne: 2026-11-14\ntags: [t]\nf: hi");
        let keys: Vec<_> = u.iter().map(|u| u.0.as_str()).collect();
        assert_eq!(keys, ["a", "b", "c", "d", "e", "tags", "f"]);
        assert_eq!(u[0].1, Some(PropType::Number));
        assert_eq!(u[1].2, ["x", "y"], "distinct, in order");
        assert_eq!(u[2], ("c".into(), None, vec![]));
        assert_eq!(u[3].2, ["true"]);
        assert_eq!(u[4].1, Some(PropType::Date));
        assert_eq!(u[5].1, Some(PropType::Tags));
    }

    #[test]
    fn properties_read_only_and_duplicates_name_only() {
        let u = uses("k: 1\nn:\n  x: 1\nk: 2");
        assert_eq!(u[0], ("k".into(), None, vec![]));
        assert_eq!(u[1], ("n".into(), None, vec![]));
        assert_eq!(u.len(), 2, "a repeated key is one use");
    }

    #[test]
    fn properties_of_missing_or_invalid_front_matter_are_none() {
        assert!(properties("# Note\n").is_empty());
        assert!(properties(&fm("a: [unclosed\n  : : {")).is_empty());
        assert!(properties(&fm("- a\n- b")).is_empty());
    }

```

Append to the end of `crates/burrow-core/src/index/tests.rs`:

```rust
fn name_of(ix: &Index, key: &str) -> Option<PropertyName> {
    ix.property_names().into_iter().find(|n| n.key == key)
}

#[test]
fn property_names_are_sorted_naturally_with_counts() {
    let ix = index(&[
        ("a.md", "---\nitem 10: x\nitem 2: y\nStatus: z\n---\n"),
        ("b.md", "---\nitem 2: q\nstatus: z\n---\n"),
        ("c.md", "# no front matter\n"),
    ]);
    let names = ix.property_names();
    let keys: Vec<_> = names.iter().map(|n| n.key.as_str()).collect();
    assert_eq!(keys, ["item 2", "item 10", "Status", "status"]);
    assert_eq!(names[0].notes, 2);
    assert_eq!(names[2].notes, 1, "keys are case-sensitive");
    assert_eq!(names[3].notes, 1);
}

#[test]
fn property_type_is_the_majority_ties_go_to_table_order() {
    let ix = index(&[
        ("a.md", "---\nk: 1\nt: 2026-11-14\nonly:\nmix: 1\n---\n"),
        ("b.md", "---\nk: 2\nt: hello\nonly:\nmix: [a]\n---\n"),
        ("c.md", "---\nk: three\nt: 2026-11-15\nmix: x\n---\n"),
        ("d.md", "---\nk: 4\nmix:\n---\n"),
    ]);
    assert_eq!(name_of(&ix, "k").unwrap().ty, PropType::Number);
    assert_eq!(name_of(&ix, "t").unwrap().ty, PropType::Date);
    assert_eq!(name_of(&ix, "only").unwrap().ty, PropType::Text);
    // Text, List and Text again: Text 2, List 1.
    assert_eq!(name_of(&ix, "mix").unwrap().ty, PropType::Text);
    let ix = index(&[
        ("a.md", "---\nk: 1\n---\n"),
        ("b.md", "---\nk: [x]\n---\n"),
        ("c.md", "---\nk: true\n---\n"),
    ]);
    assert_eq!(
        name_of(&ix, "k").unwrap().ty,
        PropType::List,
        "three-way tie: List comes before Number and Checkbox"
    );
}

#[test]
fn empty_and_read_only_values_name_the_key_without_voting() {
    let ix = index(&[
        ("a.md", "---\nk:\nn:\n  x: 1\ns: 5\n---\n"),
        ("b.md", "---\nk: [a]\nn: 3\ns: 5\ns: 6\n---\n"),
    ]);
    let k = name_of(&ix, "k").unwrap();
    assert_eq!((k.ty, k.notes), (PropType::List, 2));
    let n = name_of(&ix, "n").unwrap();
    assert_eq!((n.ty, n.notes), (PropType::Number, 2));
    let s = name_of(&ix, "s").unwrap();
    assert_eq!((s.ty, s.notes), (PropType::Number, 2));
    assert_eq!(
        ix.property_values("s"),
        [("5".to_string(), 1)],
        "the duplicated key in b.md is read-only and offers no value"
    );
}

#[test]
fn tags_and_aliases_keep_their_special_types() {
    let ix = index(&[("a.md", "---\ntags: a, b\naliases:\n---\n")]);
    assert_eq!(name_of(&ix, "tags").unwrap().ty, PropType::Tags);
    assert_eq!(name_of(&ix, "aliases").unwrap().ty, PropType::Aliases);
}

#[test]
fn property_values_count_notes_and_list_items_most_used_first() {
    let ix = index(&[
        ("a.md", "---\nstatus: Draft\nlabels: [x, y, x]\nn: 2\n---\n"),
        ("b.md", "---\nstatus: Done\nlabels: [y, item 10]\n---\n"),
        (
            "c.md",
            "---\nstatus: Draft\nlabels: [item 2]\nok: true\n---\n",
        ),
        ("d.md", "---\nstatus:\nlabels: ''\n---\n"),
    ]);
    assert_eq!(
        ix.property_values("status"),
        [("Draft".to_string(), 2), ("Done".to_string(), 1)]
    );
    assert_eq!(
        ix.property_values("labels"),
        [
            ("y".to_string(), 2),
            ("item 2".to_string(), 1),
            ("item 10".to_string(), 1),
            ("x".to_string(), 1),
        ],
        "a note counts once per value, ties in natural order"
    );
    assert_eq!(ix.property_values("n"), [("2".to_string(), 1)]);
    assert_eq!(ix.property_values("ok"), [("true".to_string(), 1)]);
    assert!(ix.property_values("missing").is_empty());
    assert!(ix.property_values("Status").is_empty(), "case-sensitive");
}

#[test]
fn an_update_replaces_a_notes_old_properties() {
    let mut ix = index(&[("a.md", "---\nold: 1\nshared: x\n---\n")]);
    ix.update(Path::new("a.md"), "---\nnew: true\nshared: y\n---\n");
    assert!(name_of(&ix, "old").is_none());
    assert_eq!(name_of(&ix, "new").unwrap().ty, PropType::Checkbox);
    assert_eq!(ix.property_values("shared"), [("y".to_string(), 1)]);
    ix.update(Path::new("a.md"), "# front matter removed\n");
    assert!(ix.property_names().is_empty());
}

#[test]
fn remove_and_rename_keep_properties_current() {
    let mut ix = index(&[
        ("dir/a.md", "---\nk: 1\n---\n"),
        ("b.md", "---\nk: 2\nonly-b: x\n---\n"),
    ]);
    ix.rename(Path::new("dir"), Path::new("moved"));
    assert_eq!(name_of(&ix, "k").unwrap().notes, 2);
    ix.remove(Path::new("b.md"));
    assert!(name_of(&ix, "only-b").is_none());
    assert_eq!(ix.property_values("k"), [("1".to_string(), 1)]);
    ix.remove(Path::new("moved"));
    assert!(ix.property_names().is_empty());
    // A rename over a note replaces the note that was there.
    let mut ix = index(&[
        ("a.md", "---\nfrom-a: 1\n---\n"),
        ("b.md", "---\nfrom-b: 1\n---\n"),
    ]);
    ix.rename(Path::new("a.md"), Path::new("b.md"));
    let keys: Vec<_> = ix.property_names().into_iter().map(|n| n.key).collect();
    assert_eq!(keys, ["from-a"]);
}

#[test]
fn invalid_front_matter_contributes_nothing() {
    let ix = index(&[
        ("a.md", "---\nk: [unclosed\n  : : {\n---\n"),
        ("b.md", "---\n- a\n- b\n---\n"),
        ("c.md", "---\nk: 1\n"),
    ]);
    assert!(ix.property_names().is_empty());
}

#[test]
fn build_reads_properties_from_disk() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("A.md"), "---\nk: 1\n---\n# A\n").unwrap();
    let ix = Index::build(dir.path(), &[p("A.md")]);
    assert_eq!(name_of(&ix, "k").unwrap().ty, PropType::Number);
}
```

- [x] **Step 2: Run and see them fail**

Run: `cargo test -p burrow-core index`
Expected: compile errors, `cannot find function properties`, `no method named property_names`, `cannot find type PropertyName`.

- [x] **Step 3: Implement**

Apply this diff (against the Task 1 code; the front.rs tests from Step 1 are not repeated):

```diff
diff --git a/crates/burrow-core/src/index/front.rs b/crates/burrow-core/src/index/front.rs
index 840c292..c09912f 100644
--- a/crates/burrow-core/src/index/front.rs
+++ b/crates/burrow-core/src/index/front.rs
@@ -7,6 +7,7 @@
 //! milestone 5's surgical property edits will need. A serde crate would hide
 //! both.
 
+use crate::frontmatter::{self, Parsed, PropType, Value};
 use crate::markdown::{Src, front_matter_close};
 use saphyr::{Yaml, YamlLoader};
 use saphyr_parser::{Event, Parser};
@@ -26,6 +27,67 @@ pub struct Front {
     pub tags: Vec<String>,
 }
 
+/// One property of a note, as the index keeps it for the vault's property
+/// names and values (PROP-04).
+#[derive(Clone, Debug, PartialEq, Eq)]
+pub struct PropUse {
+    pub key: String,
+    /// The type this note's value votes for. `None` for an empty or
+    /// read-only value, which doesn't vote.
+    pub vote: Option<PropType>,
+    /// The distinct non-empty values as text, in file order (list items one
+    /// by one). Empty for an empty or read-only value.
+    pub values: Vec<String>,
+}
+
+/// The properties a note's front matter uses, one entry per distinct key
+/// (a key given twice is read-only and so votes and offers nothing). A note
+/// with no front matter, or front matter `frontmatter::parse` calls invalid,
+/// yields nothing. `tags` and `aliases` vote for their special types.
+pub fn properties(text: &str) -> Vec<PropUse> {
+    let Parsed::Block(block) = frontmatter::parse(text) else {
+        return Vec::new();
+    };
+    let mut out: Vec<PropUse> = Vec::new();
+    for prop in block.props {
+        if out.iter().any(|u| u.key == prop.key) {
+            continue;
+        }
+        let mut values: Vec<String> = Vec::new();
+        let mut add = |s: &str| {
+            if !s.is_empty() && !values.iter().any(|v| v == s) {
+                values.push(s.to_string());
+            }
+        };
+        let vote = if prop.read_only.is_some() {
+            None
+        } else {
+            match &prop.value {
+                Value::Empty => None,
+                Value::Bool(b) => {
+                    add(if *b { "true" } else { "false" });
+                    Some(frontmatter::infer(&prop.value))
+                }
+                Value::Number(s) | Value::Text(s) => {
+                    add(s);
+                    Some(frontmatter::infer(&prop.value))
+                }
+                Value::List { items, .. } => {
+                    items.iter().for_each(|i| add(i));
+                    Some(frontmatter::infer(&prop.value))
+                }
+            }
+        };
+        let vote = vote.map(|v| PropType::special(&prop.key).unwrap_or(v));
+        out.push(PropUse {
+            key: prop.key,
+            vote,
+            values,
+        });
+    }
+    out
+}
+
 /// Reads `aliases` and `tags`. A note with no front matter, front matter that
 /// isn't a YAML map, invalid YAML, over 64 KB or nested over 64 levels deep,
 /// yields nothing. A key given twice keeps its last value.
diff --git a/crates/burrow-core/src/index/mod.rs b/crates/burrow-core/src/index/mod.rs
index 67d0f9c..45f03e3 100644
--- a/crates/burrow-core/src/index/mod.rs
+++ b/crates/burrow-core/src/index/mod.rs
@@ -29,11 +29,12 @@
 pub mod front;
 pub mod moves;
 
+use crate::frontmatter::PropType;
 use crate::links::scan::{self, LinkSpan, SpanKind};
 use crate::links::{Catalog, MdTarget, percent_decode};
 use crate::markdown::{self, LinkKind, Range, Src, Style};
-use crate::vault::{LARGE_NOTE_BYTES, is_note_path, reprefix};
-use std::collections::{BTreeMap, BTreeSet, HashSet};
+use crate::vault::{LARGE_NOTE_BYTES, is_note_path, natural_cmp, reprefix};
+use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
 use std::path::{Path, PathBuf};
 use std::{fs, thread};
 use unicode_normalization::UnicodeNormalization;
@@ -67,6 +68,32 @@ pub struct NoteInfo {
     pub aliases: Vec<String>,
 }
 
+/// A property key used in the vault.
+#[derive(Clone, Debug, PartialEq, Eq)]
+pub struct PropertyName {
+    pub key: String,
+    /// The inferred type most notes give it (ties: the first in PROP-02's table order). Empty values don't vote; a key only ever empty is Text.
+    pub ty: PropType,
+    /// How many notes use it.
+    pub notes: usize,
+}
+
+/// PROP-02's table order, which breaks ties between types.
+const TYPE_ORDER: [PropType; 8] = [
+    PropType::Text,
+    PropType::List,
+    PropType::Number,
+    PropType::Checkbox,
+    PropType::Date,
+    PropType::DateTime,
+    PropType::Tags,
+    PropType::Aliases,
+];
+
+fn type_rank(ty: PropType) -> usize {
+    TYPE_ORDER.iter().position(|t| *t == ty).unwrap_or(0)
+}
+
 #[derive(Clone, Debug, PartialEq, Eq)]
 pub struct Backlink {
     pub from: PathBuf,
@@ -86,6 +113,9 @@ struct Stored {
     /// The folded, decoded target of each link (see [`link_key`]), so a query
     /// skips most links without resolving them.
     keys: Vec<String>,
+    /// The note's front matter properties (PROP-04); empty without front
+    /// matter.
+    props: Vec<front::PropUse>,
 }
 
 /// The names a set of target files answers to: what a link's key must end
@@ -467,6 +497,65 @@ impl Index {
         counts.into_values().collect()
     }
 
+    /// PROP-04: every property key used in the vault, sorted with
+    /// `natural_cmp`. Keys are exact (case-sensitive).
+    pub fn property_names(&self) -> Vec<PropertyName> {
+        let mut by_key: HashMap<&str, ([usize; 8], usize)> = HashMap::new();
+        for stored in self.notes.values() {
+            for p in &stored.props {
+                let (votes, notes) = by_key.entry(&p.key).or_default();
+                *notes += 1;
+                if let Some(v) = p.vote {
+                    votes[type_rank(v)] += 1;
+                }
+            }
+        }
+        let mut out: Vec<PropertyName> = by_key
+            .into_iter()
+            .map(|(key, (votes, notes))| {
+                // The most votes wins; a tie goes to the earlier type in
+                // PROP-02's table order. No votes at all is Text.
+                let mut best = 0;
+                for (rank, n) in votes.iter().enumerate() {
+                    if *n > votes[best] {
+                        best = rank;
+                    }
+                }
+                PropertyName {
+                    key: key.to_string(),
+                    ty: PropType::special(key).unwrap_or(TYPE_ORDER[best]),
+                    notes,
+                }
+            })
+            .collect();
+        out.sort_by(|a, b| natural_cmp(&a.key, &b.key).then_with(|| a.key.cmp(&b.key)));
+        out
+    }
+
+    /// PROP-04, §20: the distinct non-empty values of `key` across the vault,
+    /// as text, with how many notes use each, most used first, then
+    /// `natural_cmp`.
+    pub fn property_values(&self, key: &str) -> Vec<(String, usize)> {
+        let mut counts: HashMap<&str, usize> = HashMap::new();
+        for stored in self.notes.values() {
+            for p in stored.props.iter().filter(|p| p.key == key) {
+                for v in &p.values {
+                    *counts.entry(v).or_default() += 1;
+                }
+            }
+        }
+        let mut out: Vec<(String, usize)> = counts
+            .into_iter()
+            .map(|(v, n)| (v.to_string(), n))
+            .collect();
+        out.sort_by(|a, b| {
+            b.1.cmp(&a.1)
+                .then_with(|| natural_cmp(&a.0, &b.0))
+                .then_with(|| a.0.cmp(&b.0))
+        });
+        out
+    }
+
     /// Every note's path and title, in path order (for autocomplete).
     pub fn titles(&self) -> impl Iterator<Item = (&Path, &str)> {
         self.notes
@@ -537,6 +626,7 @@ fn analyze(path: &Path, text: &str) -> Stored {
     let model = markdown::parse(text);
     let src = Src::new(text);
     let front = front::read(text);
+    let props = front::properties(text);
 
     let headings = headings_in(&src, &model);
 
@@ -572,6 +662,7 @@ fn analyze(path: &Path, text: &str) -> Stored {
         },
         snippets,
         keys,
+        props,
     }
 }
 
diff --git a/crates/burrow-core/examples/index_bench.rs b/crates/burrow-core/examples/index_bench.rs
index 18fded5..18cc1ab 100644
--- a/crates/burrow-core/examples/index_bench.rs
+++ b/crates/burrow-core/examples/index_bench.rs
@@ -129,4 +129,13 @@ fn main() {
     });
     time("unresolved", &mut || ix.unresolved().len());
     time("tags", &mut || ix.tags().len());
+    time("property_names", &mut || ix.property_names().len());
+    let key = ix
+        .property_names()
+        .into_iter()
+        .max_by_key(|n| n.notes)
+        .map_or(String::new(), |n| n.key);
+    time(&format!("property_values ({key})"), &mut || {
+        ix.property_values(&key).len()
+    });
 }
```

- [x] **Step 4: Run and see them pass**

Run: `cargo test -p burrow-core && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`
Expected: all pass (152 tests in the lib).

Run: `cargo run --release -p burrow-core --example index_bench`
Expected: PERF-05 PASS, median near 190 ms; `property_names` and `property_values` well under 10 ms.

- [x] **Step 5: Commit**

```
feat(core): property names and values in the index (PROP-04)
```

- [x] **Step 6: Controller, after merging Tasks 2, 3 and 4 into `m5-draft`: the core rulings in §20 (commit `6a9bb8b`)**

Merge `m5-t2` (fast-forward), then `m5-t3` and `m5-t4` (no conflicts beyond `frontmatter/mod.rs`'s `pub mod` lines, which keep all three). Then apply this diff:

```diff
6a9bb8b docs: front matter rulings from the core tasks (§20, PROP-05, PROP-06)

diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 8e6073d..5e34967 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -1808,6 +1808,18 @@ with rabbit ears, in `design/icon/`).
   Front matter that is valid YAML but not a map is treated the same way.
 - **"Use Obsidian Property Types" counts as on** until the Preferences dialog
   exists (milestone 8).
+- **A list with a comment inside it is read-only** (PROP-05), with the same
+  tooltip as other values Burrow can't edit. That covers a comment before the
+  first item, between items, before a flow list's `]`, and on a block list's
+  last item's line, because a comment must never end up beside a different
+  item. A comment after a flow list's `]` stays where it is, and the list
+  stays editable.
+- **Rare forms count as invalid (PROP-06):** a top-level flow map (`{a: 1}`),
+  a block closed by `...`, a tab after a key's colon, and a block holding
+  U+2029. A new key or a changed value could break them, so they stay raw.
+- **Removing one occurrence of a key given twice is allowed.** It is how the
+  user resolves the duplicate from the row menu; the other occurrence then
+  becomes editable.
 
 ## 21. Revision history
 
```

- [x] **Step 7: Controller: a removal can't change a duplicated neighbour (commit `ec54fdc`, from Task 2's scoped re-review)**

Test first: the new test fails with `Ok(Splice { … })` before the change to `unchanged`. Apply:

```diff
ec54fdc fix(core): a removal can't change a duplicated neighbour's value (PROP-05)

diff --git a/crates/burrow-core/src/frontmatter/edit.rs b/crates/burrow-core/src/frontmatter/edit.rs
index 99cd8f1..081fa5e 100644
--- a/crates/burrow-core/src/frontmatter/edit.rs
+++ b/crates/burrow-core/src/frontmatter/edit.rs
@@ -7,7 +7,6 @@
 
 use super::parse::Meanings;
 use super::{BOM, Block, ListStyle, NUMBER_RE, Parsed, Prop, Value, newline, parse, plain_scalar};
-use std::collections::{HashMap, HashSet};
 use std::ops::Range;
 
 /// YAML's limit on the length of an implicit key, in characters.
@@ -724,8 +723,6 @@ struct Comparison<'a> {
     /// What each property's key and value mean, before and after.
     old_meanings: Vec<(usize, usize)>,
     new_meanings: Vec<(usize, usize)>,
-    /// Keys given more than once before the edit.
-    duplicated: HashSet<&'a str>,
 }
 
 impl<'a> Comparison<'a> {
@@ -743,10 +740,6 @@ impl<'a> Comparison<'a> {
         if old_meanings.len() != old.len() || new_meanings.len() != after.props.len() {
             return None;
         }
-        let mut counts: HashMap<&str, usize> = HashMap::new();
-        for prop in old {
-            *counts.entry(prop.key.as_str()).or_default() += 1;
-        }
         Some(Comparison {
             text,
             new_text,
@@ -755,10 +748,6 @@ impl<'a> Comparison<'a> {
             new: &after.props,
             old_meanings,
             new_meanings,
-            duplicated: counts
-                .into_iter()
-                .filter_map(|(key, count)| (count > 1).then_some(key))
-                .collect(),
         })
     }
 
@@ -767,13 +756,11 @@ impl<'a> Comparison<'a> {
     /// duplicate, so its value and read-only state are allowed to appear.
     fn unchanged(&self, i: usize, j: usize, removed: Option<&str>) -> bool {
         let (a, b) = (&self.old[i], &self.new[j]);
-        let same_fields =
-            removed == Some(a.key.as_str()) || (a.value == b.value && a.read_only == b.read_only);
-        let same_meaning = self.duplicated.contains(a.key.as_str())
-            || self.old_meanings[i] == self.new_meanings[j];
+        let survivor = removed == Some(a.key.as_str());
+        let same_fields = a.value == b.value && a.read_only == b.read_only;
+        let same_meaning = self.old_meanings[i] == self.new_meanings[j];
         a.key == b.key
-            && same_fields
-            && same_meaning
+            && (survivor || (same_fields && same_meaning))
             && self.text[a.entry_span.clone()] == self.new_text[b.entry_span.clone()]
     }
 
diff --git a/crates/burrow-core/src/frontmatter/edit_tests.rs b/crates/burrow-core/src/frontmatter/edit_tests.rs
index d60a95f..dadb830 100644
--- a/crates/burrow-core/src/frontmatter/edit_tests.rs
+++ b/crates/burrow-core/src/frontmatter/edit_tests.rs
@@ -1401,6 +1401,14 @@ fn either_occurrence_of_a_key_given_twice_can_be_removed() {
     removed_at(t, 2, "---\ndup: 1\nx: 2\n---\n");
 }
 
+#[test]
+fn removing_a_key_refuses_to_change_a_duplicated_neighbour() {
+    // The blank line would join `dup`'s block scalar once `y` is gone.
+    let t = "---\ndup: |+\n  lit\ny: 4\n\ndup: 1\n---\n";
+    let b = block(t);
+    assert_eq!(remove(t, &b, index(&b, "y")), Err(EditError::Unsafe));
+}
+
 #[test]
 fn any_occurrence_of_a_key_given_three_times_can_be_removed() {
     let t = "---\ndup: 1\ndup: 2\ndup: 3\n---\n";
```

Run `cargo test --workspace`, clippy and fmt: 828 pass.


### Task 5: The properties block, displayed

**Requirements:** PROP-01, PROP-02, PROP-03, PROP-05 (read-only display), PROP-06, ED-05, ED-06, ED-24, THEME-01, and spec §20 "Decided while planning milestone 5". Boards A1 and A2.

**Files:**
- Create: `crates/burrow/src/properties/display.rs` (pure display logic, unit-tested)
- Create: `crates/burrow/src/properties/row.rs` (one row)
- Create: `crates/burrow/src/properties/mod.rs` (`PropertiesBlock`)
- Create: `crates/burrow/src/app/vault/properties.rs` (the vault's stored types, followed with `GFileMonitor`)
- Create: `data/icons/hicolor/scalable/actions/burrow-prop-{checkbox,date,datetime,list,number,tags,text}-symbolic.svg`
- Modify: `crates/burrow/src/main.rs`, `crates/burrow/src/note_header.rs`, `crates/burrow/src/app/vault.rs`, `crates/burrow/src/app/window/mod.rs`, `crates/burrow/src/app/window/pane.rs`, `crates/burrow/src/editor/mod.rs`, `crates/burrow/src/editor/restyle.rs`, `crates/burrow/src/dev/fidelity.rs`, `crates/burrow/src/style.css`, `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`, `tools/sample-vault.sh`, `po/POTFILES`, `po/burrow.pot`

**Interfaces:**

````rust
// crates/burrow/src/properties/display.rs: pure, no GTK
pub struct RowModel { pub index: usize, pub key: String, pub label: String, pub ty: PropType, pub state: RowState }
pub enum RowState { Value(Shown), Mismatch { raw: String, expected: PropType }, ReadOnly { raw: String } }
pub enum Shown { Empty, Text(String), Number(String), Check(bool), Date(String), DateTime(String), Chips(Vec<String>) }
pub fn label(key: &str) -> String;
pub fn rows(block: &Block, types: &dyn Fn(&str) -> Option<PropType>) -> Vec<RowModel>; // special, else stored, else inferred
pub fn twelve_hour_clock(thirteen_hundred: &str) -> bool;
pub fn short_time_format(twelve_hour: bool) -> &'static str;
pub fn date_text(iso: &str, format: &dyn Fn(i32, u32, u32) -> Option<String>) -> String;
pub fn date_time_text(iso: &str, format: &dyn Fn(i32, u32, u32, u32, u32) -> Option<String>) -> String;

// crates/burrow/src/properties/mod.rs
#[derive(Clone)]
pub struct PropertiesBlock(/* … */);
impl PropertiesBlock {
    pub fn new() -> Self;
    pub fn widget(&self) -> &gtk::Widget;
    pub fn show(&self, parsed: &Parsed, types: &dyn Fn(&str) -> Option<PropType>);
    pub fn refresh(&self, types: &dyn Fn(&str) -> Option<PropType>); // the stored types changed
    pub fn set_hidden_for_raw(&self, raw: bool); // ED-06
}

// the vault service
impl Vault { pub fn property_type(&self, key: &str) -> Option<PropType>; }

// the editor: `f` hears valid text only once the cursor has left the block
impl LiveEditor { pub fn connect_front_matter(&self, f: impl Fn(&Parsed) + 'static); }

// the note header
impl NoteHeader { pub fn sync_top_margin(&self); }

// the window
WinMsg::PropertyTypesChanged
impl Pane { pub fn property_types_changed(&self); }
````

**Verification:** container-verified on e3c8f57. `cargo test --workspace` (845 passed), clippy and `cargo fmt --check` clean. Fidelity under Xvfb: r1 142 PASS, spacing 114 PASS, home-server 140 PASS, 0 FAIL each. `--release --bench` on long-5000: no FAIL, PERF-01 keystroke median 6.15 ms. Leak probe: 6 switches, 0 alive. Screenshots `shots/final-light.png`, `final-dark.png`, `final-invalid.png`, `final-invalid-dark.png`, `final-none.png`, `final-raw.png`, `final-raw-off.png`, `fx-locales.png` and `fx-scroll-cmp.png`.

- [x] **Step 1: Write the pure display logic and its tests**

Create `crates/burrow/src/properties/display.rs`:

````rust
//! What each property row shows (PROP-01, PROP-02, PROP-05): pure logic, no
//! GTK, so every rule is unit-tested without a display or a locale.

use burrow_core::frontmatter::{Block, Prop, PropType, Value, fits, infer};

/// One row of the properties block.
#[derive(Clone, Debug, PartialEq)]
pub struct RowModel {
    /// Into `Block::props`.
    pub index: usize,
    pub key: String,
    /// The key with only its first character uppercased (PROP-01).
    pub label: String,
    /// Special (`tags` and `aliases` are always lists), else stored, else
    /// inferred.
    pub ty: PropType,
    pub state: RowState,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowState {
    Value(Shown),
    /// PROP-02: raw text, warning icon, tooltip "Doesn't match the type {type}".
    Mismatch {
        raw: String,
        expected: PropType,
    },
    /// PROP-05: raw text, tooltip pointing to Show Markdown Syntax.
    ReadOnly {
        raw: String,
    },
}

/// A value that fits its type. Dates hold the text as written: the row
/// formats them for the locale (`date_text`, `date_time_text`).
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Empty,
    Text(String),
    Number(String),
    Check(bool),
    Date(String),
    DateTime(String),
    Chips(Vec<String>),
}

/// PROP-01: only the first character is uppercased; the rest stay as stored.
pub fn label(key: &str) -> String {
    let mut chars = key.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The block's rows, in file order. `types` answers with a key's stored type
/// (PROP-03).
pub fn rows(block: &Block, types: &dyn Fn(&str) -> Option<PropType>) -> Vec<RowModel> {
    block
        .props
        .iter()
        .enumerate()
        .map(|(index, prop)| {
            let ty = PropType::special(&prop.key)
                .or_else(|| types(&prop.key))
                .unwrap_or_else(|| infer(&prop.value));
            RowModel {
                index,
                key: prop.key.clone(),
                label: label(&prop.key),
                ty,
                state: state(prop, ty),
            }
        })
        .collect()
}

fn state(prop: &Prop, ty: PropType) -> RowState {
    if prop.read_only.is_some() {
        return RowState::ReadOnly {
            raw: prop.raw.clone(),
        };
    }
    if !fits(&prop.value, ty) {
        return RowState::Mismatch {
            raw: prop.raw.clone(),
            expected: ty,
        };
    }
    RowState::Value(shown(prop, ty))
}

/// A value that fits `ty`, as PROP-02 displays it.
fn shown(prop: &Prop, ty: PropType) -> Shown {
    match (&prop.value, ty) {
        (Value::Empty, _) => Shown::Empty,
        (Value::Bool(b), PropType::Checkbox) => Shown::Check(*b),
        (Value::Number(n), PropType::Number) => Shown::Number(n.clone()),
        (Value::Text(s), PropType::Date) => Shown::Date(s.clone()),
        (Value::Text(s), PropType::DateTime) => Shown::DateTime(s.clone()),
        (Value::List { items, .. }, _) => Shown::Chips(items.clone()),
        // `tags: a, b` reads as two tags, as the index reads it.
        (Value::Text(s), PropType::Tags) => Shown::Chips(
            s.split(|c: char| c == ',' || c.is_whitespace())
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .collect(),
        ),
        // An alias may hold spaces: a single string is one alias.
        (Value::Text(s), PropType::Aliases) => Shown::Chips(vec![s.clone()]),
        (Value::Text(s), _) => Shown::Text(s.clone()),
        // A number or a boolean under the Text type: as written.
        (Value::Number(_) | Value::Bool(_), _) => Shown::Text(prop.raw.clone()),
    }
}

/// Whether the locale's clock is 12-hour, from how it writes 13:00 in its
/// preferred time format. `%p` can't tell: en_GB has am and pm strings and a
/// 24-hour clock.
pub fn twelve_hour_clock(thirteen_hundred: &str) -> bool {
    !thirteen_hundred.contains("13")
}

/// PROP-02's short time, as a `g_date_time_format` format.
pub fn short_time_format(twelve_hour: bool) -> &'static str {
    if twelve_hour { "%-l:%M %p" } else { "%H:%M" }
}

/// `YYYY-MM-DD` through `format` (year, month, day). Text that isn't a date,
/// or that `format` refuses, shows as written.
pub fn date_text(iso: &str, format: &dyn Fn(i32, u32, u32) -> Option<String>) -> String {
    date_parts(iso)
        .and_then(|(y, m, d)| format(y, m, d))
        .unwrap_or_else(|| iso.to_string())
}

/// `YYYY-MM-DDTHH:MM[:SS]` through `format` (year, month, day, hour, minute).
/// Text that isn't a date-time, or that `format` refuses, shows as written.
pub fn date_time_text(
    iso: &str,
    format: &dyn Fn(i32, u32, u32, u32, u32) -> Option<String>,
) -> String {
    let parts = iso.split_once('T').and_then(|(date, time)| {
        let (y, m, d) = date_parts(date)?;
        let mut t = time.split(':');
        let hour = number(t.next()?, 2)?;
        let minute = number(t.next()?, 2)?;
        Some((y, m, d, hour, minute))
    });
    parts
        .and_then(|(y, m, d, h, min)| format(y, m, d, h, min))
        .unwrap_or_else(|| iso.to_string())
}

fn date_parts(iso: &str) -> Option<(i32, u32, u32)> {
    let mut p = iso.split('-');
    let year = number(p.next()?, 4)?;
    let month = number(p.next()?, 2)?;
    let day = number(p.next()?, 2)?;
    p.next().is_none().then_some((year as i32, month, day))
}

/// Exactly `digits` ASCII digits.
fn number(s: &str, digits: usize) -> Option<u32> {
    (s.len() == digits && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use burrow_core::frontmatter::{Parsed, parse};

    fn block(yaml: &str) -> Block {
        match parse(&format!("---\n{yaml}---\nBody\n")) {
            Parsed::Block(b) => b,
            other => panic!("not a block: {other:?}"),
        }
    }

    fn none(_: &str) -> Option<PropType> {
        None
    }

    fn one(yaml: &str, types: &dyn Fn(&str) -> Option<PropType>) -> RowModel {
        rows(&block(yaml), types).remove(0)
    }

    fn value(yaml: &str) -> Shown {
        match one(yaml, &none).state {
            RowState::Value(s) => s,
            other => panic!("not a value: {other:?}"),
        }
    }

    #[test]
    fn labels_uppercase_only_the_first_character() {
        assert_eq!(label("ordered parts"), "Ordered parts");
        assert_eq!(label("dueDate"), "DueDate");
        assert_eq!(label("URL"), "URL");
        assert_eq!(label("été"), "Été");
        assert_eq!(label("ßeta"), "SSeta");
        assert_eq!(label(""), "");
    }

    #[test]
    fn the_stored_key_is_unchanged() {
        let row = one("ordered parts: true\n", &none);
        assert_eq!(row.key, "ordered parts");
        assert_eq!(row.label, "Ordered parts");
    }

    #[test]
    fn rows_keep_file_order_and_their_index() {
        let rows = rows(&block("b: 1\na: 2\n"), &none);
        assert_eq!(rows[0].key, "b");
        assert_eq!(rows[0].index, 0);
        assert_eq!(rows[1].key, "a");
        assert_eq!(rows[1].index, 1);
    }

    #[test]
    fn every_type_is_inferred_and_displayed() {
        assert_eq!(value("a: plain words\n"), Shown::Text("plain words".into()));
        assert_eq!(value("a: 12.5\n"), Shown::Number("12.5".into()));
        assert_eq!(value("a: true\n"), Shown::Check(true));
        assert_eq!(value("a: false\n"), Shown::Check(false));
        assert_eq!(value("a: 2026-11-14\n"), Shown::Date("2026-11-14".into()));
        assert_eq!(
            value("a: 2026-11-14T09:30\n"),
            Shown::DateTime("2026-11-14T09:30".into())
        );
        assert_eq!(
            value("a: [x, y]\n"),
            Shown::Chips(vec!["x".into(), "y".into()])
        );
        assert_eq!(
            value("a:\n  - x\n  - y\n"),
            Shown::Chips(vec!["x".into(), "y".into()])
        );
    }

    #[test]
    fn inferred_types_are_reported() {
        let ty = |yaml| one(yaml, &none).ty;
        assert_eq!(ty("a: words\n"), PropType::Text);
        assert_eq!(ty("a: 3\n"), PropType::Number);
        assert_eq!(ty("a: true\n"), PropType::Checkbox);
        assert_eq!(ty("a: 2026-11-14\n"), PropType::Date);
        assert_eq!(ty("a: 2026-11-14T09:30:15\n"), PropType::DateTime);
        assert_eq!(ty("a: [x]\n"), PropType::List);
        assert_eq!(ty("a:\n"), PropType::Text);
    }

    #[test]
    fn an_empty_value_shows_empty_for_every_type() {
        assert_eq!(value("a:\n"), Shown::Empty);
        assert_eq!(value("tags:\n"), Shown::Empty);
        let row = one("a:\n", &|_| Some(PropType::Date));
        assert_eq!(row.ty, PropType::Date);
        assert_eq!(row.state, RowState::Value(Shown::Empty));
    }

    #[test]
    fn a_stored_type_beats_the_inferred_one() {
        let row = one("a: 12\n", &|_| Some(PropType::Text));
        assert_eq!(row.ty, PropType::Text);
        assert_eq!(row.state, RowState::Value(Shown::Text("12".into())));
        let row = one("a: true\n", &|_| Some(PropType::Text));
        assert_eq!(row.state, RowState::Value(Shown::Text("true".into())));
    }

    #[test]
    fn a_special_key_beats_a_stored_type() {
        let row = one("tags: [a, b]\n", &|_| Some(PropType::Text));
        assert_eq!(row.ty, PropType::Tags);
        assert_eq!(
            row.state,
            RowState::Value(Shown::Chips(vec!["a".into(), "b".into()]))
        );
        let row = one("aliases: [a]\n", &|_| Some(PropType::Date));
        assert_eq!(row.ty, PropType::Aliases);
        assert_eq!(row.state, RowState::Value(Shown::Chips(vec!["a".into()])));
    }

    #[test]
    fn the_clock_follows_how_the_locale_writes_13_00() {
        assert!(!twelve_hour_clock("13:00:00"));
        assert!(twelve_hour_clock("01:00:00 PM"));
        assert_eq!(short_time_format(false), "%H:%M");
        assert_eq!(short_time_format(true), "%-l:%M %p");
    }

    #[test]
    fn special_keys_are_lists_without_a_stored_type() {
        assert_eq!(one("tags: [a]\n", &none).ty, PropType::Tags);
        assert_eq!(one("aliases: [a]\n", &none).ty, PropType::Aliases);
        assert_eq!(
            value("tags: a, b c\n"),
            Shown::Chips(vec!["a".into(), "b".into(), "c".into()])
        );
        assert_eq!(
            value("aliases: Veg patch\n"),
            Shown::Chips(vec!["Veg patch".into()])
        );
    }

    #[test]
    fn a_value_that_does_not_fit_is_a_mismatch_with_its_raw_text() {
        let row = one("due: \"soon\"\n", &|_| Some(PropType::Date));
        assert_eq!(row.ty, PropType::Date);
        assert_eq!(
            row.state,
            RowState::Mismatch {
                raw: "\"soon\"".into(),
                expected: PropType::Date,
            }
        );
        let row = one("n: [1, 2]\n", &|_| Some(PropType::Number));
        assert_eq!(
            row.state,
            RowState::Mismatch {
                raw: "[1, 2]".into(),
                expected: PropType::Number,
            }
        );
        // A special key has a type too.
        let row = one("tags: 5\n", &none);
        assert_eq!(
            row.state,
            RowState::Mismatch {
                raw: "5".into(),
                expected: PropType::Tags,
            }
        );
    }

    #[test]
    fn a_value_burrow_cannot_edit_is_read_only_with_its_raw_text() {
        let row = one("a:\n  nested: 1\n", &none);
        assert!(
            matches!(&row.state, RowState::ReadOnly { raw } if raw.contains("nested: 1")),
            "{row:?}"
        );
        // Read-only comes first: a stored type can't call it a mismatch.
        let row = one("a:\n  nested: 1\n", &|_| Some(PropType::Date));
        assert_eq!(row.ty, PropType::Date);
        assert!(matches!(row.state, RowState::ReadOnly { .. }), "{row:?}");
        // A key given twice: every occurrence.
        let rows = rows(&block("a: 1\na: 2\n"), &none);
        assert!(
            rows.iter()
                .all(|r| matches!(r.state, RowState::ReadOnly { .. }))
        );
    }

    #[test]
    fn dates_go_through_the_formatter() {
        let f = |y, m, d| Some(format!("{d}/{m}/{y}"));
        assert_eq!(date_text("2026-11-04", &f), "4/11/2026");
        let t = |y, m, d, h, min| Some(format!("{d}/{m}/{y} {h}h{min}"));
        assert_eq!(date_time_text("2026-11-04T09:05", &t), "4/11/2026 9h5");
        assert_eq!(date_time_text("2026-11-04T09:05:30", &t), "4/11/2026 9h5");
    }

    #[test]
    fn dates_show_as_written_when_they_cannot_be_formatted() {
        let f = |_, _, _| None;
        assert_eq!(date_text("2026-11-04", &f), "2026-11-04");
        let g = |y, _, _| Some(format!("{y}"));
        assert_eq!(date_text("soon", &g), "soon");
        assert_eq!(date_text("2026-11", &g), "2026-11");
        let t = |_, _, _, _, _| None;
        assert_eq!(date_time_text("2026-11-04T09:05", &t), "2026-11-04T09:05");
        let u = |y, _, _, _, _| Some(format!("{y}"));
        assert_eq!(date_time_text("2026-11-04", &u), "2026-11-04");
    }
}
````

Declare the module in `crates/burrow/src/main.rs`, then create the other two files of the module (Step 2) so the crate compiles:

````diff
diff --git a/crates/burrow/src/main.rs b/crates/burrow/src/main.rs
index 0d93162..25c8edf 100644
--- a/crates/burrow/src/main.rs
+++ b/crates/burrow/src/main.rs
@@ -9,6 +9,7 @@ mod dev;
 mod editor;
 mod i18n;
 mod note_header;
+mod properties;
 mod settings;
 
 use relm4::prelude::*;
````

Run: `cargo test -p burrow properties::display`

Expected: every test in `properties::display::tests` passes.

- [x] **Step 2: Build the row and the block**

Create `crates/burrow/src/properties/row.rs`:

````rust
//! One row of the properties block (PROP-01, PROP-02, board A1): the type's
//! icon, the key, then the value. The value sits in a slot of its own, so an
//! editor per type can take the label's place.

use super::display::{self, RowModel, RowState, Shown};
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::PropType;
use relm4::adw;
use relm4::gtk::{self, glib, pango, prelude::*};

/// Where the value column starts, measured on A1.
const KEY_COLUMN: i32 = 148;

/// PROP-02's icon for a type. Aliases are a list.
fn icon_name(ty: PropType) -> &'static str {
    match ty {
        PropType::Text => "burrow-prop-text-symbolic",
        PropType::List | PropType::Aliases => "burrow-prop-list-symbolic",
        PropType::Number => "burrow-prop-number-symbolic",
        PropType::Checkbox => "burrow-prop-checkbox-symbolic",
        PropType::Date => "burrow-prop-date-symbolic",
        PropType::DateTime => "burrow-prop-datetime-symbolic",
        PropType::Tags => "burrow-prop-tags-symbolic",
    }
}

/// The type's name, as the mismatch tooltip says it.
fn type_name(ty: PropType) -> String {
    match ty {
        PropType::Text => gettext("Text"),
        PropType::List => gettext("List"),
        PropType::Number => gettext("Number"),
        PropType::Checkbox => gettext("Checkbox"),
        PropType::Date => gettext("Date"),
        PropType::DateTime => gettext("Date & Time"),
        PropType::Tags => gettext("Tags"),
        PropType::Aliases => gettext("Aliases"),
    }
}

/// PROP-02: the locale's medium date. UTC only carries the fields: a date in
/// a file has no time zone, so nothing may shift it.
fn medium_date(year: i32, month: u32, day: u32) -> Option<String> {
    let date = glib::DateTime::from_utc(year, month as i32, day as i32, 0, 0, 0.0).ok()?;
    // Translators: a date as GLib's g_date_time_format writes it, "14 Nov 2026".
    let format = gettext("%-e %b %Y");
    date.format(&format).ok().map(String::from)
}

/// Whether this locale writes times on a 12-hour clock.
fn locale_twelve_hour() -> bool {
    glib::DateTime::from_utc(2026, 1, 1, 13, 0, 0.0)
        .and_then(|t| t.format("%X"))
        .is_ok_and(|t| display::twelve_hour_clock(&t))
}

/// PROP-02: the locale's medium date and short time.
fn medium_date_time(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Option<String> {
    let date = glib::DateTime::from_utc(
        year,
        month as i32,
        day as i32,
        hour as i32,
        minute as i32,
        0.0,
    )
    .ok()?;
    let time = date
        .format(display::short_time_format(locale_twelve_hour()))
        .ok()?;
    let day = medium_date(year, month, day)?;
    // Translators: a date and a time, "14 Nov 2026, 09:30".
    Some(gettext_f(
        "{date}, {time}",
        &[("date", &day), ("time", &time)],
    ))
}

/// What a value says, as text.
fn value_text(shown: &Shown) -> String {
    match shown {
        Shown::Empty => String::new(),
        Shown::Text(s) | Shown::Number(s) => s.clone(),
        Shown::Check(true) => gettext("Checked"),
        Shown::Check(false) => gettext("Not checked"),
        Shown::Date(s) => display::date_text(s, &medium_date),
        Shown::DateTime(s) => display::date_time_text(s, &medium_date_time),
        Shown::Chips(items) => items.join(", "),
    }
}

/// A value as plain text, wrapping rather than widening the header.
fn text_label(text: &str) -> gtk::Label {
    relm4::view! {
        label = gtk::Label {
            set_label: text,
            set_xalign: 0.0,
            // Filling the column makes a long value wrap at its full width,
            // not at GTK's guess for a wrapping label's natural width.
            set_hexpand: true,
            set_wrap: true,
            set_wrap_mode: pango::WrapMode::WordChar,
            add_css_class: "property-text",
        }
    }
    label
}

/// PROP-02: lists and tags as chips.
fn chips(items: &[String]) -> adw::WrapBox {
    relm4::view! {
        wrap = adw::WrapBox {
            set_child_spacing: 6,
            set_line_spacing: 6,
            set_hexpand: true,
            add_css_class: "property-chips",
        }
    }
    for item in items {
        relm4::view! {
            chip = gtk::Label {
                set_label: item,
                set_ellipsize: pango::EllipsizeMode::End,
                add_css_class: "property-chip",
            }
        }
        wrap.append(&chip);
    }
    wrap
}

/// PROP-02: a checkbox, insensitive until values can be edited.
fn checkbox(active: bool) -> gtk::CheckButton {
    relm4::view! {
        check = gtk::CheckButton {
            set_active: active,
            set_sensitive: false,
            set_halign: gtk::Align::Start,
            set_valign: gtk::Align::Center,
        }
    }
    check
}

/// The widget for a value that fits its type. An empty checkbox is unchecked.
fn value_widget(ty: PropType, shown: &Shown) -> gtk::Widget {
    match shown {
        Shown::Check(on) => checkbox(*on).upcast(),
        Shown::Empty if ty == PropType::Checkbox => checkbox(false).upcast(),
        Shown::Chips(items) => chips(items).upcast(),
        other => text_label(&value_text(other)).upcast(),
    }
}

/// PROP-02: the warning beside a value that doesn't fit its type.
fn warning_icon() -> gtk::Image {
    relm4::view! {
        icon = gtk::Image {
            set_icon_name: Some("dialog-warning-symbolic"),
            set_valign: gtk::Align::Center,
            add_css_class: "warning",
        }
    }
    icon
}

pub struct PropertyRow {
    root: gtk::Box,
    model: RowModel,
}

impl PropertyRow {
    pub fn new(model: RowModel) -> Self {
        relm4::view! {
            root = gtk::Box::builder().accessible_role(gtk::AccessibleRole::Group).build() {
                add_css_class: "property-row",

                gtk::Box {
                    add_css_class: "property-key",
                    set_size_request: (KEY_COLUMN, -1),
                    // Exactly the column, however long the key is.
                    set_hexpand: false,
                    set_valign: gtk::Align::Start,
                    set_spacing: 8,

                    gtk::Image {
                        set_icon_name: Some(icon_name(model.ty)),
                        set_valign: gtk::Align::Center,
                    },
                    gtk::Label {
                        set_label: &model.label,
                        // A long key ellipsizes: the whole key is here.
                        set_tooltip_text: Some(&model.key),
                        set_xalign: 0.0,
                        set_hexpand: true,
                        set_valign: gtk::Align::Center,
                        set_ellipsize: pango::EllipsizeMode::End,
                        set_max_width_chars: 1,
                    },
                },
                #[name = "slot"]
                gtk::Box {
                    add_css_class: "property-value",
                    set_hexpand: true,
                    set_valign: gtk::Align::Center,
                    set_spacing: 6,
                },
            }
        }
        let (spoken, note) = match &model.state {
            RowState::Value(shown) => {
                slot.append(&value_widget(model.ty, shown));
                (value_text(shown), None)
            }
            RowState::Mismatch { raw, expected } => {
                let note = gettext_f(
                    "Doesn't match the type {type}",
                    &[("type", &type_name(*expected))],
                );
                // Short of the column, so the warning sits beside the text.
                let label = text_label(raw);
                label.set_hexpand(false);
                slot.append(&label);
                slot.append(&warning_icon());
                (raw.clone(), Some(note))
            }
            RowState::ReadOnly { raw } => {
                let label = text_label(raw);
                label.add_css_class("dim-label");
                slot.append(&label);
                let note =
                    gettext("Burrow can't edit this value. Use Show Markdown Syntax to change it.");
                (raw.clone(), Some(note))
            }
        };
        slot.set_tooltip_text(note.as_deref());
        // Each row reads as its key and value, and a warning as its
        // description.
        let name = if spoken.is_empty() {
            model.label.clone()
        } else {
            gettext_f(
                "{key}: {value}",
                &[("key", &model.label), ("value", &spoken)],
            )
        };
        root.update_property(&[
            gtk::accessible::Property::Label(&name),
            gtk::accessible::Property::Description(note.as_deref().unwrap_or("")),
        ]);
        Self { root, model }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn model(&self) -> &RowModel {
        &self.model
    }
}
````

Create `crates/burrow/src/properties/mod.rs`:

````rust
//! The properties block in the note header (PROP-01, ED-24, boards A1, A2):
//! a note's front matter as rows, or a warning when it isn't valid (PROP-06).

pub mod display;
mod row;

use crate::i18n::gettext;
use burrow_core::frontmatter::{Parsed, PropType};
use relm4::gtk::{self, prelude::*};
use row::PropertyRow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct Inner {
    root: gtk::Box,
    list: gtk::Box,
    invalid: gtk::Image,
    rows: RefCell<Vec<PropertyRow>>,
    /// What `show` was last given, to show again when the types change.
    parsed: RefCell<Parsed>,
    /// Show Markdown Syntax is on (ED-06).
    raw: Cell<bool>,
}

/// Cheap to clone; clones share one block.
#[derive(Clone)]
pub struct PropertiesBlock(Rc<Inner>);

impl PropertiesBlock {
    pub fn new() -> Self {
        relm4::view! {
            root = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_visible: false,
                add_css_class: "properties-block",

                gtk::Separator {
                    set_orientation: gtk::Orientation::Horizontal,
                },
                #[name = "list"]
                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    add_css_class: "property-list",
                },
                #[name = "invalid"]
                gtk::Image {
                    set_icon_name: Some("dialog-warning-symbolic"),
                    set_halign: gtk::Align::Start,
                    set_visible: false,
                    add_css_class: "warning",
                    add_css_class: "property-invalid",
                },
            }
        }
        let message = gettext("This front matter isn't valid YAML, so it is shown as text.");
        invalid.set_tooltip_text(Some(&message));
        invalid.update_property(&[
            gtk::accessible::Property::Label(&gettext("Warning")),
            gtk::accessible::Property::Description(&message),
        ]);
        Self(Rc::new(Inner {
            root,
            list,
            invalid,
            rows: RefCell::default(),
            parsed: RefCell::new(Parsed::None),
            raw: Cell::new(false),
        }))
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.0.root.upcast_ref()
    }

    /// Show this note's front matter. A row whose model is unchanged keeps
    /// its widget.
    pub fn show(&self, parsed: &Parsed, types: &dyn Fn(&str) -> Option<PropType>) {
        *self.0.parsed.borrow_mut() = parsed.clone();
        self.update(types);
    }

    /// PROP-03: the vault's stored types changed.
    pub fn refresh(&self, types: &dyn Fn(&str) -> Option<PropType>) {
        self.update(types);
    }

    /// ED-06: Show Markdown Syntax hides the block.
    pub fn set_hidden_for_raw(&self, raw: bool) {
        self.0.raw.set(raw);
        self.update_visibility();
    }

    fn update(&self, types: &dyn Fn(&str) -> Option<PropType>) {
        let (models, invalid) = match &*self.0.parsed.borrow() {
            Parsed::Block(block) => (display::rows(block, types), false),
            Parsed::Invalid { .. } => (Vec::new(), true),
            Parsed::None => (Vec::new(), false),
        };
        self.update_rows(models);
        self.0.invalid.set_visible(invalid);
        self.update_visibility();
    }

    /// Replace only the rows whose model changed.
    fn update_rows(&self, models: Vec<display::RowModel>) {
        let list = &self.0.list;
        // Out of the cell, so no borrow is held across the GTK calls.
        let mut rows = self.0.rows.take();
        let count = models.len();
        let mut previous: Option<gtk::Box> = None;
        for (i, model) in models.into_iter().enumerate() {
            if rows.get(i).is_none_or(|row| *row.model() != model) {
                let row = PropertyRow::new(model);
                list.insert_child_after(row.widget(), previous.as_ref());
                match rows.get_mut(i) {
                    Some(old) => {
                        list.remove(old.widget());
                        *old = row;
                    }
                    None => rows.push(row),
                }
            }
            previous = Some(rows[i].widget().clone());
        }
        for row in rows.drain(count..) {
            list.remove(row.widget());
        }
        *self.0.rows.borrow_mut() = rows;
    }

    fn update_visibility(&self) {
        let content = !self.0.rows.borrow().is_empty() || self.0.invalid.get_visible();
        self.0.root.set_visible(content && !self.0.raw.get());
    }
}
````

Add the block's styles to `crates/burrow/src/style.css`:

````diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index dfc4c70..57d9fc3 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -18,6 +18,25 @@ textview.burrow-editor > text > selection {
   min-height: 0;
 }
 .note-header separator { margin-bottom: 0; }
+
+/* The properties block (PROP-01), measured on board A1: 36 px rows, the icon
+   and key dimmed, the value column at 148 px. */
+.property-list { margin: 7px 0 6px 0; }
+.property-invalid { margin: 10px 0; }
+.property-row { min-height: 36px; font-size: 14px; }
+/* The foreground is translucent in light mode and opaque in dark mode, so
+   the key sets its alpha outright to read the same in both (A1, A2). */
+.property-key { min-height: 36px; color: rgb(from @view_fg_color r g b / 0.6); }
+.property-value { min-height: 36px; }
+.property-text { padding: 8px 0; font-size: 14.5px; }
+.property-chips { padding: 5px 0; }
+.property-chip {
+  min-height: 18px;
+  padding: 4px 10px;
+  font-size: 13.5px;
+  border-radius: 13px;
+  background-color: alpha(@view_fg_color, 0.095);
+}
 .spike-row { padding: 6px 0; }
 .spike-row label.key { color: alpha(@view_fg_color, 0.62); }
````

- [x] **Step 3: Add the type icons**

GTK recolours symbolic icons by their fill, so every shape is a filled path.

Create `data/icons/hicolor/scalable/actions/burrow-prop-checkbox-symbolic.svg`:

````xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" fill-rule="evenodd" d="M3.5 1.5h9a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2zM3.5 3a.5.5 0 0 0-.5.5v9c0 .28.22.5.5.5h9a.5.5 0 0 0 .5-.5v-9a.5.5 0 0 0-.5-.5z"/><path fill="#2e3436" d="M11.03 5.47l1.06 1.06L7 11.62 3.91 8.53l1.06-1.06L7 9.5z"/></svg>
````

Create `data/icons/hicolor/scalable/actions/burrow-prop-date-symbolic.svg`:

````xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" fill-rule="evenodd" d="M3.5 2.5h9a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2zM3.5 4a.5.5 0 0 0-.5.5v1h10v-1a.5.5 0 0 0-.5-.5zM3 7v5.5c0 .28.22.5.5.5h9a.5.5 0 0 0 .5-.5V7z"/><path fill="#2e3436" d="M4.75 1h1.5v2.5h-1.5zM9.75 1h1.5v2.5h-1.5z"/></svg>
````

Create `data/icons/hicolor/scalable/actions/burrow-prop-datetime-symbolic.svg`:

````xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" fill-rule="evenodd" d="M8 1.5a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13zM8 3a5 5 0 1 0 0 10A5 5 0 0 0 8 3z"/><path fill="#2e3436" d="M7.25 4.5h1.5v3.07l2.2 1.27-.75 1.3-2.95-1.7z"/></svg>
````

Create `data/icons/hicolor/scalable/actions/burrow-prop-list-symbolic.svg`:

````xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" d="M6 3.25h8v1.5H6zM6 7.25h8v1.5H6zM6 11.25h8v1.5H6zM3 3a1 1 0 1 1 0 2 1 1 0 0 1 0-2zM3 7a1 1 0 1 1 0 2 1 1 0 0 1 0-2zM3 11a1 1 0 1 1 0 2 1 1 0 0 1 0-2z"/></svg>
````

Create `data/icons/hicolor/scalable/actions/burrow-prop-number-symbolic.svg`:

````xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" d="M3.5 3H5v10H3.5V5L2 6V4.4zM7.5 3H14v5.75H9V11.5h5V13H7.5V7.25h5V4.5h-5z"/></svg>
````

Create `data/icons/hicolor/scalable/actions/burrow-prop-tags-symbolic.svg`:

````xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" fill-rule="evenodd" d="M2.5 1.5h5a1 1 0 0 1 .7.3l6.3 6.3a1.5 1.5 0 0 1 0 2.1l-4.4 4.4a1.5 1.5 0 0 1-2.1 0L1.8 8.2a1 1 0 0 1-.3-.7v-5a1 1 0 0 1 1-1zM3 3v4.3l6 6a.3.3 0 0 0 .1 0l4.3-4.3a.1.1 0 0 0 0-.1L7.3 3zM5.25 4.25a1 1 0 1 1 0 2 1 1 0 0 1 0-2z"/></svg>
````

Create `data/icons/hicolor/scalable/actions/burrow-prop-text-symbolic.svg`:

````xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" d="M2 3.25h12v1.5H2zM2 7.25h12v1.5H2zM2 11.25h8v1.5H2z"/></svg>
````

- [x] **Step 4: Load and follow the vault's stored types**

The vault watcher ignores dot-folders (VLT-01), so a `GFileMonitor` on `.obsidian/types.json` and on `.burrow/types.json` follows the file. Both are watched because the Obsidian file wins as soon as it appears.

Create `crates/burrow/src/app/vault/properties.rs`:

````rust
//! The vault's stored property types (PROP-03). The vault watcher skips
//! dot-folders (VLT-01), so a `GFileMonitor` on each place the file can be
//! follows it: both candidates, because `.obsidian/types.json` wins as soon
//! as it appears. GIO watches a file that doesn't exist yet too, and the
//! monitors run on the main loop.

use super::{Inner, Vault};
use crate::app::window::WinMsg;
use burrow_core::frontmatter::PropType;
use burrow_core::frontmatter::types::{TypesFile, load, types_path};
use relm4::gtk::gio::{self, prelude::*};
use std::path::Path;
use std::rc::Rc;

/// §20: "Use Obsidian Property Types" counts as on until Preferences exists.
const USE_OBSIDIAN: bool = true;

/// A malformed file reads as empty, and is left alone.
pub(super) fn read_types(root: &Path) -> TypesFile {
    load(&types_path(root, USE_OBSIDIAN)).unwrap_or_default()
}

impl Vault {
    /// PROP-03: the type stored for this key.
    pub fn property_type(&self, key: &str) -> Option<PropType> {
        self.0.borrow().types.get(key)
    }

    /// Follow the types file while the vault is open.
    pub(super) fn watch_types(&self) {
        let root = self.root();
        let mut monitors = Vec::new();
        for dir in [".obsidian", ".burrow"] {
            let file = gio::File::for_path(root.join(dir).join("types.json"));
            let monitor =
                match file.monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
                    Ok(m) => m,
                    Err(e) => {
                        eprintln!("burrow: can't watch {dir}/types.json: {e}");
                        continue;
                    }
                };
            let weak = Rc::downgrade(&self.0);
            monitor.connect_changed(move |_, _, _, event| {
                if matches!(
                    event,
                    gio::FileMonitorEvent::AttributeChanged | gio::FileMonitorEvent::PreUnmount
                ) {
                    return;
                }
                if let Some(inner) = weak.upgrade() {
                    Vault(inner).reload_types();
                }
            });
            monitors.push(monitor);
        }
        self.0.borrow_mut().type_monitors = monitors;
    }

    /// Windows hear about it only when a type really changed.
    fn reload_types(&self) {
        let types = read_types(&self.root());
        if !replace_types(&mut self.0.borrow_mut(), types) {
            return;
        }
        self.send_all(|| WinMsg::PropertyTypesChanged);
    }
}

fn replace_types(inner: &mut Inner, types: TypesFile) -> bool {
    if inner.types == types {
        return false;
    }
    inner.types = types;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_missing_file_reads_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_types(dir.path()), TypesFile::default());
    }

    #[test]
    fn a_malformed_file_reads_as_empty_and_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".burrow")).unwrap();
        let path = dir.path().join(".burrow/types.json");
        fs::write(&path, "{not json").unwrap();
        assert_eq!(read_types(dir.path()), TypesFile::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{not json");
    }

    #[test]
    fn obsidian_types_win_when_they_exist() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".burrow")).unwrap();
        fs::write(
            dir.path().join(".burrow/types.json"),
            r#"{"types": {"due": "text"}}"#,
        )
        .unwrap();
        assert_eq!(read_types(dir.path()).get("due"), Some(PropType::Text));
        fs::create_dir(dir.path().join(".obsidian")).unwrap();
        fs::write(
            dir.path().join(".obsidian/types.json"),
            r#"{"types": {"due": "date"}}"#,
        )
        .unwrap();
        assert_eq!(read_types(dir.path()).get("due"), Some(PropType::Date));
    }
}
````

Wire it into the vault and the window:

````diff
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index 16a3d17..bf761b3 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -35,6 +35,7 @@ use std::rc::Rc;
 use std::time::{Duration, Instant};
 
 mod moving;
+mod properties;
 mod trashing;
 pub use moving::{
     MoveError, MoveOutcome, failure_text, missed_text, move_busy, skipped_text, undo_failure_text,
@@ -251,6 +252,10 @@ struct Inner {
     sidebars: BTreeMap<WinId, Sidebar>,
     /// Dropping it stops the watch (VLT-08).
     watcher: Option<VaultWatcher>,
+    /// The vault's stored property types (PROP-03).
+    types: burrow_core::frontmatter::types::TypesFile,
+    /// Follow the types file, in the dot-folders the watcher skips.
+    type_monitors: Vec<gio::FileMonitor>,
     /// The vault index (VLT-07): building until the worker is done.
     index: IndexState,
     /// How the workers reach the main loop; set by `start_indexing`.
@@ -346,6 +351,7 @@ impl Vault {
     pub fn open(root: PathBuf, settings: gio::Settings) -> io::Result<Vault> {
         let entries = vault::scan(&root)?;
         let tree = TreeStore::new(&entries);
+        let types = properties::read_types(&root);
         Ok(Vault(Rc::new(RefCell::new(Inner {
             settings: state::load_settings(&root),
             state: state::load_state(&root),
@@ -362,6 +368,8 @@ impl Vault {
             confirming: false,
             sidebars: BTreeMap::new(),
             watcher: None,
+            types,
+            type_monitors: Vec::new(),
             index: IndexState::default(),
             index_tx: None,
             index_started: Instant::now(),
@@ -1165,6 +1173,7 @@ impl Vault {
             Ok(w) => self.0.borrow_mut().watcher = Some(w),
             Err(e) => eprintln!("burrow: can't watch {}: {e}", root.display()),
         }
+        self.watch_types();
         let weak = Rc::downgrade(&self.0);
         relm4::spawn_local(async move {
             while let Some(batch) = rx.recv().await {
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index 2fcf145..0d627fb 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -108,6 +108,8 @@ pub enum WinMsg {
     ToggleSidebar,
     /// Ctrl+M (ED-06), for this window only.
     SetRaw(bool),
+    /// PROP-03: the vault's stored property types changed.
+    PropertyTypesChanged,
     /// Rename Note… and F2: the title field takes focus.
     RenameNote,
     /// `win.rename-folder`, and F2 on a folder row (NAV-03): the folder's
@@ -875,6 +877,11 @@ impl Component for NoteWindow {
                     self.backlinks.sender().send(backlinks::Msg::Refresh).ok();
                 }
             }
+            WinMsg::PropertyTypesChanged => {
+                if let Some(p) = self.shown.borrow().as_ref() {
+                    p.property_types_changed();
+                }
+            }
             WinMsg::IndexChanged(paths) => {
                 self.backlinks
                     .sender()
````

Run: `cargo test -p burrow app::vault::properties`

Expected: the three tests pass.

- [x] **Step 5: Keep front matter open while it is typed in, and report its changes**

The editor reads the front matter's text at every re-parse and parses it only when those bytes changed. Open front matter (invalid, or valid with the cursor still inside it) loses its hidden range and markers, so ED-05 doesn't apply. Validity is judged only at a re-parse, and the pane hears about valid text once the cursor has left the block. A reload with the note header in view keeps its distance from the start of the text. Record the ruling in spec §20.

````diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index 9e0e274..efbb934 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -12,6 +12,7 @@ mod restyle;
 pub mod tags;
 pub mod view;
 
+use burrow_core::frontmatter::{self, Parsed};
 use burrow_core::fs::{LineEnding, normalize_line_endings};
 use burrow_core::markdown::{
     BlockKind, Caret, Cursor, Deco, Edit, ElementKind, LineSpan, Model, PillKind, Pos, Range,
@@ -76,6 +77,23 @@ struct State {
     full_restyle: bool,
     /// How long the last `load` took, in µs (PERF-03).
     load_us: u128,
+    /// The front matter's text at the last re-parse, through its closing
+    /// fence, and what it parsed to: parsed again only when it changes, so
+    /// typing in the body costs nothing (PERF-01).
+    front_text: Option<String>,
+    front_parsed: Option<Rc<Parsed>>,
+    /// The front matter's range at the last re-parse, hidden or not.
+    front_range: Option<Range>,
+    /// The front matter shows as text and ED-05 doesn't guard it: it isn't
+    /// valid (PROP-06), or the user is typing in it. Valid front matter stays
+    /// open until the cursor leaves the block (§20).
+    front_open: bool,
+    /// The pane hasn't heard about the latest front matter: valid text that
+    /// is still being typed waits until the cursor leaves.
+    front_held: bool,
+    /// An undo or redo ran since the last re-parse: a block it brought back
+    /// wasn't typed.
+    undid: bool,
     /// Each line's text hash at the last re-parse (debug builds check that
     /// lines outside a recorded edit didn't change).
     #[cfg(debug_assertions)]
@@ -135,6 +153,8 @@ struct Inner {
     press_at: Cell<Option<(f64, f64)>>,
     /// ED-16: the wikilink autocomplete popover.
     complete: complete::Completion,
+    /// PROP-01: called when the front matter's text changes.
+    on_front_matter: RefCell<Option<FrontMatterHandler>>,
 }
 
 impl Inner {
@@ -158,6 +178,9 @@ impl Drop for Inner {
     }
 }
 
+/// Hears what the note's front matter says now (PROP-01).
+type FrontMatterHandler = Rc<dyn Fn(&Parsed)>;
+
 /// A non-owning handle on an editor, for callbacks that outlive it.
 #[derive(Clone)]
 pub struct WeakEditor(Weak<Inner>);
@@ -215,6 +238,7 @@ impl LiveEditor {
             press: RefCell::default(),
             press_at: Cell::new(None),
             complete,
+            on_front_matter: RefCell::new(None),
         });
         *inner.me.borrow_mut() = Rc::downgrade(&inner);
         inner.install_completion();
@@ -428,7 +452,9 @@ impl LiveEditor {
                 let w = Rc::downgrade(&inner);
                 inner.buffer.connect_local(name, after, move |_| {
                     if let Some(i) = w.upgrade() {
-                        i.state.borrow_mut().undoing = !after;
+                        let mut st = i.state.borrow_mut();
+                        st.undoing = !after;
+                        st.undid = true;
                     }
                     None
                 });
@@ -517,6 +543,12 @@ impl LiveEditor {
         WeakEditor(Rc::downgrade(&self.inner))
     }
 
+    /// PROP-01: `f` runs whenever the front matter's text has changed, after
+    /// the re-parse that found it.
+    pub fn connect_front_matter(&self, f: impl Fn(&Parsed) + 'static) {
+        *self.inner.on_front_matter.borrow_mut() = Some(Rc::new(f));
+    }
+
     /// FILE-01: from now on typed and pasted line breaks become `nl` (`"\n"`
     /// or `"\r\n"`), as one undo step with the text they come with. Call it
     /// after `load`, with the note's own ending.
@@ -558,7 +590,11 @@ impl LiveEditor {
         // Loading is verbatim (ED-01): no conversion, whatever `set_newline`
         // said for the text before. The caller sets it again afterwards.
         self.inner.ending.set(None);
-        self.inner.state.borrow_mut().full_restyle = true;
+        {
+            let mut st = self.inner.state.borrow_mut();
+            st.full_restyle = true;
+            st.front_open = false;
+        }
         // §6.1 G8: replacing tagged text is pathologically slow in GTK (17 s
         // for a fully styled 1 MB note, measured for the plan); clearing the
         // tags first takes a fraction of that.
@@ -639,8 +675,22 @@ impl LiveEditor {
         // `visible_lines` takes no x position, so it is safe on hidden text
         // (§6.1 G2).
         let top = self.inner.view.visible_lines().0;
+        // With the note header in view, the top line is the body's first,
+        // and scrolling to it would push the header away (ED-24). The view
+        // keeps its distance from the text's start instead.
+        let margin = f64::from(self.inner.view.top_margin());
+        let above_text = self
+            .inner
+            .view
+            .vadjustment()
+            .map(|a| a.value() - margin)
+            .filter(|offset| *offset < 0.0);
         self.inner.ending.set(None);
-        self.inner.state.borrow_mut().full_restyle = true;
+        {
+            let mut st = self.inner.state.borrow_mut();
+            st.full_restyle = true;
+            st.front_open = false;
+        }
         // §6.1 G8: replacing tagged text is slow, so clear the tags first.
         b.remove_all_tags(&b.start_iter(), &b.end_iter());
         if undoable {
@@ -662,7 +712,21 @@ impl LiveEditor {
         // §6.1 G3: `iter_at` clamps the old position to the new text.
         self.place_cursor(cursor);
         self.inner.leave_front_matter();
-        if top > 0 {
+        if let (Some(offset), Some(adj)) = (above_text, self.inner.view.vadjustment()) {
+            // The header's new height is in the margin by now.
+            let value = (f64::from(self.inner.view.top_margin()) + offset).max(0.0);
+            // GTK hasn't measured the new text (§6.1 G9): the view sets the
+            // real upper bound at its next allocation.
+            adj.set_upper(adj.upper().max(value + adj.page_size()));
+            adj.set_value(value);
+            // §6.1 G9: measuring the new lines moves the view again, so the
+            // position is put back once GTK's validation idles have run.
+            let adj = adj.clone();
+            glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
+                adj.set_value(value);
+                glib::ControlFlow::Break
+            });
+        } else if top > 0 {
             // §6.1 G10: scrolls once the lines are measured.
             self.inner.view.scroll_to_pos(Pos::new(top, 0), 0.0);
         } else if let Some(adj) = self.inner.view.vadjustment() {
@@ -703,6 +767,7 @@ impl LiveEditor {
             let mut st = self.inner.state.borrow_mut();
             st.raw = raw;
             st.full_restyle = true;
+            st.front_open = false;
         }
         self.inner.reparse_now();
         self.inner.leave_front_matter();
@@ -1040,6 +1105,12 @@ impl LiveEditor {
     }
 }
 
+/// Whether the cursor is in the front matter `block`. A block that ends the
+/// note has no body to leave for, so its very end still counts.
+fn cursor_in_block(block: Range, cursor: Pos, at_buffer_end: bool) -> bool {
+    cursor < block.end || (cursor == block.end && at_buffer_end)
+}
+
 fn to_pos(it: &gtk::TextIter) -> Pos {
     Pos::new(it.line(), it.line_index())
 }
@@ -1732,12 +1803,16 @@ impl Inner {
     /// again from the buffer's leading lines, which is cheap.
     fn hidden_front_matter(&self) -> Option<Range> {
         let st = self.state.borrow();
-        if st.raw || st.undoing {
+        // §20: an open block is judged again only at a re-parse, never in
+        // the middle of the edit that is changing it.
+        if st.raw || st.undoing || st.front_open {
             return None;
         }
         if !st.scheduled {
             return st.model.front_matter;
         }
+        // A block being typed from nothing: the re-parse decides.
+        st.model.front_matter?;
         if let (Some(fm), Some(edit)) = (st.model.front_matter, st.pending_edit)
             && Pos::new(edit.first, 0) >= fm.end
         {
@@ -1756,6 +1831,68 @@ impl Inner {
         burrow_core::markdown::front_matter_in_lines(lines)
     }
 
+    /// Read the front matter from the buffer, and parse it if its text
+    /// changed. Open front matter (PROP-06, §20) leaves `model` without its
+    /// hidden range or markers, so ED-05's hiding and guard don't apply to
+    /// it. Returns whether the pane should hear what it says now.
+    pub(super) fn read_front_matter(&self, model: &mut Model) -> bool {
+        let range = model.front_matter;
+        let b = &self.buffer;
+        let text = range.map(|r| b.text(&b.start_iter(), &self.iter(r.end), true).to_string());
+        let cursor = b.iter_at_mark(&b.get_insert());
+        let inside = range.is_some_and(|r| cursor_in_block(r, to_pos(&cursor), cursor.is_end()));
+        let mut st = self.state.borrow_mut();
+        let changed = st.front_text != text;
+        // Typed, not loaded or brought back by an undo.
+        let appeared = st.front_text.is_none() && text.is_some() && !st.full_restyle && !st.undid;
+        if changed {
+            st.front_parsed = text.as_deref().map(|t| Rc::new(frontmatter::parse(t)));
+            st.front_text = text;
+        }
+        st.undid = false;
+        let invalid = matches!(st.front_parsed.as_deref(), Some(Parsed::Invalid { .. }));
+        let open = range.is_some() && (invalid || (inside && (st.front_open || appeared)));
+        // Every line of the block changes between hidden and shown.
+        st.full_restyle |= open != st.front_open;
+        st.front_open = open;
+        st.front_range = range;
+        if open {
+            model.front_matter = None;
+            for el in &mut model.elements {
+                if el.kind == ElementKind::FrontMatter {
+                    el.markers.clear();
+                }
+            }
+        }
+        st.front_held |= changed;
+        let tell = st.front_held && (!open || invalid);
+        if tell {
+            st.front_held = false;
+        }
+        tell
+    }
+
+    /// §20: the cursor has left open front matter that is valid now, so
+    /// ED-05 applies to it again.
+    fn left_open_front_matter(&self, st: &State) -> bool {
+        let valid = !matches!(st.front_parsed.as_deref(), Some(Parsed::Invalid { .. }));
+        let cursor = self.buffer.iter_at_mark(&self.buffer.get_insert());
+        st.front_open
+            && valid
+            && st
+                .front_range
+                .is_some_and(|r| !cursor_in_block(r, to_pos(&cursor), cursor.is_end()))
+    }
+
+    /// Tell the pane what the front matter says now.
+    pub(super) fn emit_front_matter(&self) {
+        let handler = self.on_front_matter.borrow().clone();
+        let parsed = self.state.borrow().front_parsed.clone();
+        if let Some(f) = handler {
+            f(parsed.as_deref().unwrap_or(&Parsed::None));
+        }
+    }
+
     /// ED-05: a deletion may not reach into hidden front matter, unless it
     /// takes all of it.
     fn deletion_allowed(&self, s: &gtk::TextIter, e: &gtk::TextIter) -> bool {
@@ -1904,6 +2041,13 @@ impl Inner {
                 st.deferred = true;
                 return;
             }
+            if self.left_open_front_matter(&st) {
+                drop(st);
+                if let Some(me) = self.me.borrow().upgrade() {
+                    Self::schedule(&me);
+                }
+                return;
+            }
             active_elements(&st.model, self.cursor())
         };
         let changed: Vec<usize> = {
diff --git a/crates/burrow/src/editor/restyle.rs b/crates/burrow/src/editor/restyle.rs
index 5a88b24..3c1623b 100644
--- a/crates/burrow/src/editor/restyle.rs
+++ b/crates/burrow/src/editor/restyle.rs
@@ -333,7 +333,8 @@ impl Inner {
     pub(super) fn reparse_now(&self) -> Timing {
         let t0 = Instant::now();
         let text = self.text();
-        let model = parse(&text);
+        let mut model = parse(&text);
+        let front_changed = self.read_front_matter(&mut model);
         let t1 = Instant::now();
         let lines = self.buffer.line_count();
         let sigs = line_signatures(&model, lines);
@@ -492,6 +493,9 @@ impl Inner {
             style_us: t1.elapsed().as_micros(),
         };
         self.state.borrow_mut().timing = timing;
+        if front_changed {
+            self.emit_front_matter();
+        }
         timing
     }
 
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 5e34967..2c9a9f6 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -1820,6 +1820,10 @@ with rabbit ears, in `design/icon/`).
 - **Removing one occurrence of a key given twice is allowed.** It is how the
   user resolves the duplicate from the row menu; the other occurrence then
   becomes editable.
+- **Front matter being typed in stays visible and unguarded while the cursor
+  is inside it.** ED-05's hiding applies only once the cursor has left the
+  block, and validity is never judged again in the middle of an action, so a
+  keystroke that makes the block valid can't send the next one into the body.
 
 ## 21. Revision history
````

- [x] **Step 6: Feed the block from the pane, and reserve its room at once**

The pane shows the block when it is built, before the first paint (§6.1 G17). `NoteHeader::sync_top_margin` sets the margin in the same step as a height change.

````diff
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index 497286c..cbf5aea 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -11,7 +11,7 @@
 
 use super::notice::{DiskNotice, NoticeAction, NoticeKind};
 use crate::app::probe;
-use crate::app::vault::Vault;
+use crate::app::vault::{Vault, WeakVault};
 use crate::app::{follow, suggest};
 use crate::editor::LiveEditor;
 use crate::editor::complete::Source;
@@ -19,7 +19,9 @@ use crate::editor::images::Located;
 use crate::editor::links::{Follow, LinkState};
 use crate::i18n::gettext;
 use crate::note_header::{NoteHeader, TitleEvent};
+use crate::properties::PropertiesBlock;
 use burrow_core::doc::{DiskStep, NoteDoc, Opened, ReadOnly, SaveStep, open_note};
+use burrow_core::frontmatter::{self, PropType};
 use burrow_core::fs::{ContentHash, LineEnding, content_hash, write_note};
 use burrow_core::links::ImageTarget;
 use burrow_core::markdown::Pos;
@@ -166,6 +168,10 @@ pub struct Pane {
     doc: Rc<RefCell<NoteDoc>>,
     body: Body,
     header: NoteHeader,
+    /// The note's front matter, in the header (PROP-01).
+    properties: PropertiesBlock,
+    /// Answers the block's questions about stored types (PROP-03).
+    vault: WeakVault,
     banner: adw::Banner,
     /// The changed-on-disk and deleted banner (VLT-08).
     notice: DiskNotice,
@@ -306,6 +312,11 @@ fn install_completion(
     });
 }
 
+/// PROP-03: the type stored for a key, while the vault is there.
+fn stored_type(vault: &WeakVault, key: &str) -> Option<PropType> {
+    vault.upgrade()?.property_type(key)
+}
+
 /// The pane's start, for the developer trace (`BURROW_TRACE_OPEN=1`).
 fn trace_open() -> bool {
     std::env::var_os("BURROW_TRACE_OPEN").is_some()
@@ -384,6 +395,23 @@ impl Pane {
         let header = NoteHeader::new(&scroller, &view);
         header.set_title(&stem(rel), vault.is_auto_titled(rel));
         header.connect_title(on_title);
+        let properties = PropertiesBlock::new();
+        header.append_row(properties.widget());
+        properties.set_hidden_for_raw(raw.get());
+        if let Body::Live(editor) = &body {
+            // Shown now, not at the load: the block is in the first frame,
+            // so the body's top margin never jumps (ED-24, §6.1 G17).
+            let weak = vault.downgrade();
+            properties.show(&frontmatter::parse(&opened.text), &|key| {
+                stored_type(&weak, key)
+            });
+            let (block, margin) = (properties.clone(), header.clone());
+            let w = weak.clone();
+            editor.connect_front_matter(move |parsed| {
+                block.show(parsed, &|key| stored_type(&w, key));
+                margin.sync_top_margin();
+            });
+        }
         if probe::requested().is_some() {
             // The leak probe (BURROW_LEAK_PROBE): weak handles on what must die.
             let (b, v, s, h) = (
@@ -423,6 +451,8 @@ impl Pane {
             doc,
             body,
             header,
+            properties,
+            vault: vault.downgrade(),
             banner,
             notice,
             root,
@@ -526,6 +556,13 @@ impl Pane {
         }
     }
 
+    /// PROP-03: the vault's stored property types changed.
+    pub fn property_types_changed(&self) {
+        let vault = self.vault.clone();
+        self.properties.refresh(&|key| stored_type(&vault, key));
+        self.header.sync_top_margin();
+    }
+
     /// The note's name: its file name without `.md`.
     pub fn name(&self) -> String {
         stem(&self.rel)
@@ -599,11 +636,13 @@ impl Pane {
     /// ED-06 for this window.
     pub fn set_raw(&self, raw: bool) {
         self.raw.set(raw);
+        self.properties.set_hidden_for_raw(raw);
         if self.loaded.get()
             && let Body::Live(e) = &self.body
         {
             e.set_raw(raw);
         }
+        self.header.sync_top_margin();
     }
 
     /// Whether leaving needs the user to decide: a write failed (FILE-04), or
diff --git a/crates/burrow/src/note_header.rs b/crates/burrow/src/note_header.rs
index 3cf5847..9d8150b 100644
--- a/crates/burrow/src/note_header.rs
+++ b/crates/burrow/src/note_header.rs
@@ -187,6 +187,10 @@ pub struct NoteHeader {
     header: HeaderBox,
     title: gtk::Entry,
     state: Rc<TitleState>,
+    view: gtk::TextView,
+    adjustment: gtk::Adjustment,
+    /// The top margin the view has, or is about to get.
+    reserved: Rc<Cell<i32>>,
 }
 
 impl NoteHeader {
@@ -356,6 +360,34 @@ impl NoteHeader {
             header,
             title,
             state,
+            view,
+            adjustment: adj,
+            reserved,
+        }
+    }
+
+    /// The header's height changed outside an allocation (the properties
+    /// block): reserve its room now, so the frame that shows the new height
+    /// never paints text under the header (ED-24). A scrolled view keeps its
+    /// text where it is. Before the view has a width, the allocation does this.
+    pub fn sync_top_margin(&self) {
+        let v = &self.view;
+        let Some(width) = header_width(v.width(), v.left_margin(), v.right_margin()) else {
+            return;
+        };
+        let (_, height, _, _) = self.header.measure(gtk::Orientation::Vertical, width);
+        let want = HEADER_TOP + height + HEADER_GAP;
+        let was = v.top_margin();
+        self.reserved.set(want);
+        if was == want {
+            return;
+        }
+        v.set_top_margin(want);
+        let (adj, delta) = (&self.adjustment, f64::from(want - was));
+        if adj.value() > 0.0 {
+            // The view sets the real upper bound at its next allocation.
+            adj.set_upper(adj.upper() + delta.max(0.0));
+            adj.set_value(adj.value() + delta);
         }
     }
````

- [x] **Step 7: Add the fidelity checks and the sample notes**

````diff
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index 26c8630..8c16234 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -76,6 +76,8 @@ pub fn run(ed: &LiveEditor, original: &str, strict: bool) -> Report {
     ed.load(original);
     undo_front_matter_edit(ed, original, &mut r);
     ed.load(original);
+    invalid_front_matter(ed, &mut r);
+    ed.load(original);
     deferred_reveal(ed, &mut r);
     ed.load(original);
     checkbox_toggle(ed, &mut r);
@@ -992,6 +994,115 @@ fn front_matter_guard_pending(ed: &LiveEditor, original: &str, r: &mut Report) {
     );
 }
 
+/// Type `text` at the cursor, as one user action.
+fn type_text(ed: &LiveEditor, text: &str) {
+    let b = ed.buffer();
+    b.begin_user_action();
+    b.insert_at_cursor(text);
+    b.end_user_action();
+}
+
+/// PROP-06, §20: front matter that isn't valid YAML stays visible, and the
+/// user can fix it by typing. It stays open while the cursor is inside it,
+/// and ED-05 hides it once the cursor has left.
+fn invalid_front_matter(ed: &LiveEditor, r: &mut Report) {
+    ed.load("---\nkey: [open\n---\nBody\n");
+    r.check(
+        "invalid front matter isn't hidden",
+        ed.with_model(|m| m.front_matter).is_none()
+            && (0..3).all(|l| ed.hidden_or_styled_chars(l) == 0),
+        || "a line of the block carries a hiding tag".into(),
+    );
+    let inside = Pos::new(1, 6);
+    ed.place_cursor(inside);
+    r.check(
+        "the cursor can rest in invalid front matter",
+        ed.cursor_pos() == inside,
+        || format!("placed at {inside:?}, now at {:?}", ed.cursor_pos()),
+    );
+
+    // The closing bracket makes it valid; the next character stays beside it.
+    ed.load("---\nkey: [open\nb: 1\n---\nBody\n");
+    ed.place_cursor(Pos::new(1, 10));
+    type_text(ed, "]");
+    settle();
+    type_text(ed, "x");
+    settle();
+    r.check(
+        "typing on after the block turns valid stays in the block",
+        ed.text() == "---\nkey: [open]x\nb: 1\n---\nBody\n" && ed.cursor_pos() == Pos::new(1, 12),
+        || format!("text {:?}, cursor {:?}", ed.text(), ed.cursor_pos()),
+    );
+
+    // Replacing a selection deletes first, which alone makes the block valid.
+    ed.load("---\nkey: [a\n---\nBody\n");
+    let b = ed.buffer().clone();
+    b.select_range(
+        &ed.view().iter_at(Pos::new(1, 5)),
+        &ed.view().iter_at(Pos::new(1, 6)),
+    );
+    b.begin_user_action();
+    b.delete_selection(true, true);
+    b.insert_at_cursor("x");
+    b.end_user_action();
+    settle();
+    r.check(
+        "replacing a selection in invalid front matter stays in the block",
+        ed.text() == "---\nkey: xa\n---\nBody\n" && ed.cursor_pos() == Pos::new(1, 6),
+        || format!("text {:?}, cursor {:?}", ed.text(), ed.cursor_pos()),
+    );
+
+    // Backspace makes it valid, and the next Backspace still works.
+    ed.load("---\nkey: [ab\n---\nBody\n");
+    ed.place_cursor(inside);
+    ed.view().emit_backspace();
+    ed.view().emit_backspace();
+    settle();
+    r.check(
+        "Backspace keeps working as the block turns valid",
+        ed.text() == "---\nkey:ab\n---\nBody\n" && ed.cursor_pos() == Pos::new(1, 4),
+        || format!("text {:?}, cursor {:?}", ed.text(), ed.cursor_pos()),
+    );
+
+    // Valid, with the cursor inside: open. Leaving hides it.
+    ed.load("---\nkey: [a\n---\nBody\n");
+    ed.place_cursor(inside);
+    ed.view().emit_backspace();
+    settle();
+    r.check(
+        "valid front matter stays open while the cursor is inside it",
+        ed.with_model(|m| m.front_matter).is_none() && ed.cursor_pos() == Pos::new(1, 5),
+        || format!("cursor {:?}", ed.cursor_pos()),
+    );
+    ed.place_cursor(Pos::new(3, 2));
+    settle();
+    r.check(
+        "front matter that became valid is hidden once the cursor leaves",
+        ed.with_model(|m| m.front_matter).is_some()
+            && ed.hidden_or_styled_chars(1) > 0
+            && ed.cursor_pos() == Pos::new(3, 2),
+        || format!("cursor {:?}", ed.cursor_pos()),
+    );
+
+    // A block typed from nothing is open until the cursor leaves it too.
+    ed.load("---\nkey: v\n\nBody\n");
+    ed.place_cursor(Pos::new(2, 0));
+    type_text(ed, "---");
+    settle();
+    r.check(
+        "a block being typed stays open while the cursor is inside it",
+        ed.with_model(|m| m.front_matter).is_none() && ed.cursor_pos() == Pos::new(2, 3),
+        || format!("cursor {:?}", ed.cursor_pos()),
+    );
+    ed.place_cursor(Pos::new(3, 1));
+    settle();
+    r.check(
+        "a typed block is hidden once the cursor leaves",
+        ed.with_model(|m| m.front_matter).is_some(),
+        || "the model has no front matter".into(),
+    );
+}
+
 /// ED-05: undo and redo pass the guard. Edit the YAML in raw mode, switch
 /// raw off, then undo: the buffer must return to the original.
 fn undo_front_matter_edit(ed: &LiveEditor, original: &str, r: &mut Report) {
diff --git a/tools/sample-vault.sh b/tools/sample-vault.sh
index 2149db7..fd29bfa 100755
--- a/tools/sample-vault.sh
+++ b/tools/sample-vault.sh
@@ -186,6 +186,55 @@ A note embed (shows the missing placeholder in v1):
 ![[Home]]
 EOF
 
+# Every property type, a value that doesn't fit its stored type, values Burrow
+# can't edit, and comments that must survive edits (PROP-01 to PROP-06).
+mkdir -p .burrow
+cat > .burrow/types.json <<'EOF'
+{"types": {"reviewed": "date", "owner": "text"}}
+EOF
+
+cat > Properties.md <<'EOF'
+---
+# Comments in front matter stay where they are.
+status: In progress
+tags: [homelab, linux]
+aliases:
+  - Property tour
+  - Every type
+rating: 4.5
+due: 2026-11-14
+meeting: 2026-11-14T09:30
+ordered parts: true
+shipped: false
+parts: [SSD, RAM, "Power supply"] # a trailing comment
+reviewed: next week
+owner: 42
+notes:
+empty list: []
+address:
+  street: 1 Hall Cupboard
+  city: Burrowville
+summary: |
+  Two lines
+  of text
+a long value: This value is long enough that it has to wrap onto a second line instead of widening the note header past its column.
+---
+# Properties
+
+Every property type, as the block shows it. **Reviewed** doesn't match its
+stored type, and **Address** and **Summary** are read-only.
+EOF
+
+cat > "Broken properties.md" <<'EOF'
+---
+status: [in progress
+tags: homelab
+---
+# Broken properties
+
+This front matter isn't valid YAML, so it stays visible as text.
+EOF
+
 if command -v git > /dev/null; then
     git init -q
     git add -A
````

- [x] **Step 8: Update the translation catalogue**

````diff
diff --git a/po/POTFILES b/po/POTFILES
index 2bfff7d..127e348 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -16,3 +16,5 @@ crates/burrow/src/app/folder_popover.rs
 crates/burrow/src/app/move_dialog.rs
 crates/burrow/src/app/context_menu.rs
 crates/burrow/src/app/vault/trashing.rs
+crates/burrow/src/properties/mod.rs
+crates/burrow/src/properties/row.rs
````

Run: `tools/i18n/update-pot.sh`

Expected: `po/burrow.pot: 132 entries (including the header)`.

- [x] **Step 9: Verify**

Run the host checks:

````sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
````

Expected: 845 tests pass, and clippy and fmt report nothing.

Run the container checks:

````sh
export BURROW_XVFB_CONTAINER=burrow-m5-draft
cargo run -q -p burrow-core --example fixtures -- target/fixtures
cp docs/spike/home-server.md target/fixtures/
for f in r1 spacing home-server; do tools/xvfb/run.sh --fidelity target/fixtures/$f.md | grep -c '^FAIL'; done
tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md | grep -E '^FAIL|PERF-01 keystroke:'
tools/sample-vault.sh target/sample-vault
tools/xvfb/app.sh final "wait 2; size 1100,1000; wait 1; click 98,455; wait 2; wshot final-light; act show-syntax; wait 2; wshot final-raw; act show-syntax; wait 2; wshot final-raw-off; click 124,341; wait 2; wshot final-invalid; click 83,379; wait 2; wshot final-none" target/sample-vault
BURROW_APP_ENV="ADW_DEBUG_COLOR_SCHEME=prefer-dark" tools/xvfb/app.sh finald "wait 2; size 1100,1000; wait 1; click 98,455; wait 2; wshot final-dark; click 124,341; wait 2; wshot final-invalid-dark" target/sample-vault
BURROW_APP_ENV="BURROW_LEAK_PROBE=6" tools/xvfb/app.sh leak "wait 14" target/sample-vault; grep 'LEAK PROBE' shots/leak.log
tools/xvfb/down.sh
````

`tools/sample-vault.sh` needs a folder that doesn't exist yet.

Expected:
- Each fidelity count is `0`, and the bench prints no `FAIL` line.
- The leak probe line ends in `PASS`.
- `final-light.png` and `final-dark.png` match A1 and A2: the icon and key dimmed, the value column 148 px from the block's left edge, 36 px rows, chips, and a hairline above and below the block. `Reviewed` shows a warning icon, `Address` and `Summary` are dimmed, and the long value wraps inside the column.
- `final-invalid.png` and `final-invalid-dark.png` show a warning icon in the header and the raw front matter in the editor.
- `final-none.png` shows only the title's hairline. `final-raw.png` shows raw YAML with no block.

- [x] **Step 10: Commit**

````sh
git add -A
git commit -m "feat(app): the properties block, displayed (PROP-01, PROP-02, PROP-03, PROP-06)"
````

### Task 6: Editing values, rename and remove

**Requirements:** PROP-01, PROP-02, PROP-05, ED-24, FILE-02, FILE-03, spec §20.

**Files:**
- Create: `crates/burrow/src/properties/editors.rs`, `crates/burrow/src/properties/rename.rs`
- Modify: `crates/burrow/src/properties/mod.rs`, `properties/row.rs`, `properties/display.rs`, `crates/burrow/src/app/context_menu.rs`, `app/sidebar.rs`, `app/window/pane.rs`, `app/window/mod.rs`, `crates/burrow/src/style.css`, `crates/burrow-core/src/frontmatter/mod.rs`, `frontmatter/parse.rs`, `frontmatter/edit.rs`, `frontmatter/edit_tests.rs`, `frontmatter/tests.rs`, `po/POTFILES`, `po/burrow.pot`, `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`

**Interfaces:**
````rust
// crates/burrow/src/properties/mod.rs
pub enum PropEdit {
    Set { index: usize, key: String, value: NewValue },
    Rename { index: usize, key: String, new_key: String },
    Remove { index: usize, key: String },
}
pub enum Refusal { Stale, Core(EditError) }
pub fn splice_for(text: &str, edit: &PropEdit) -> Result<Option<Splice>, Refusal>;
pub fn refusal_text(refusal: &Refusal, edit: &PropEdit) -> String;
impl PropertiesBlock {
    pub fn connect_edit(&self, f: impl Fn(PropEdit) + 'static);
    pub fn connect_notice(&self, f: impl Fn(String) + 'static);
    pub fn commit_pending(&self);
    pub fn set_editable(&self, editable: bool);
    pub fn set_title_widget(&self, title: &impl IsA<gtk::Widget>);
    pub fn mark_refused(&self, index: usize);
    pub fn downgrade(&self) -> WeakBlock;
}
// crates/burrow/src/properties/editors.rs
pub struct ValueStop; // a value with no editor, as a keyboard stop (§20)
// crates/burrow/src/properties/display.rs
pub fn shown_key(key: &str) -> String; // NUL shown as U+FFFD
// crates/burrow/src/app/context_menu.rs
pub const MENU_ARROW_INSET: i32;
pub fn menu_anchor(x: i32, y: i32, height: i32) -> gtk::gdk::Rectangle;
pub fn popup_menu(parent: &gtk::Widget, at: Option<gtk::gdk::Rectangle>, menu: &gio::Menu,
    closed: impl Fn(&gtk::PopoverMenu) + Clone + 'static) -> gtk::PopoverMenu;
// crates/burrow/src/app/window/pane.rs
impl Pane {
    pub fn open(vault, rel, raw, on_edit, on_title, on_notice, on_toast: impl Fn(String) + 'static) -> io::Result<Pane>;
    pub fn save(&mut self, vault: &Vault) -> SaveOutcome; // commits a field being typed first
    pub fn autosave(&mut self, vault: &Vault) -> SaveOutcome; // the timer: leaves the field alone
}
// crates/burrow-core/src/frontmatter/mod.rs
pub fn is_number(text: &str) -> bool;
````

**Contract changes in core and the model:**
- `RowState::Mismatch` gains `editable: bool`.
- `edit::rename_key` accepts read-only values, except `DuplicateKey` and `ComplexKey`.
- A scalar or list item whose decoded value holds NUL or a line break is `ReadOnly::MultiLine`, and a key holding one is `ComplexKey`.
- `<<` is refused as a key with `BadInput`.
- The row menu's actions (`prop.rename`, `prop.remove`) take `(iay)`: the row's index and its key's bytes.

**Verification:** container-verified. The code is 02a2e2f plus fix round 1 (e971d45). The `tools/xvfb/app.sh` runs and screenshots are listed in Step 7.

- [x] **Step 1: Core changes (write the tests first)**

The core changes:
- read-only values can be renamed
- values holding NUL or line breaks are refused
- `<<` is refused as a key
- the number check is exposed.

Apply this diff. Its new tests fail before the code changes and pass after.

````diff
diff --git a/crates/burrow-core/src/frontmatter/edit.rs b/crates/burrow-core/src/frontmatter/edit.rs
index 081fa5e..9d781ee 100644
--- a/crates/burrow-core/src/frontmatter/edit.rs
+++ b/crates/burrow-core/src/frontmatter/edit.rs
@@ -6,7 +6,9 @@
 //! with [`EditError::Unsafe`], so nothing reaches the note.
 
 use super::parse::Meanings;
-use super::{BOM, Block, ListStyle, NUMBER_RE, Parsed, Prop, Value, newline, parse, plain_scalar};
+use super::{
+    BOM, Block, ListStyle, NUMBER_RE, Parsed, Prop, ReadOnly, Value, newline, parse, plain_scalar,
+};
 use std::ops::Range;
 
 /// YAML's limit on the length of an implicit key, in characters.
@@ -54,21 +56,33 @@ pub fn set_value(
     if already_says(&prop.value, value) {
         return Ok(None);
     }
-    check_value(value, Some(&prop.value))?;
+    check_value(value)?;
     let splice = value_splice(text, block.newline, prop, value);
     verify(text, Some(block), &splice, Expect::Value { index, value })?;
     Ok(Some(splice))
 }
 
 /// Renames property `index`, changing only its key's bytes. `Ok(None)` when
-/// it already has that key.
+/// it already has that key. A read-only value keeps its bytes, so it can be
+/// renamed too (PROP-01's row menu), but a key given twice or a complex key
+/// can't: which entry a name means isn't clear.
 pub fn rename_key(
     text: &str,
     block: &Block,
     index: usize,
     new_key: &str,
 ) -> Result<Option<Splice>, EditError> {
-    let prop = editable(text, block, index)?;
+    current(text, block)?;
+    let prop = block
+        .props
+        .get(index)
+        .filter(|p| {
+            !matches!(
+                p.read_only,
+                Some(ReadOnly::DuplicateKey | ReadOnly::ComplexKey)
+            )
+        })
+        .ok_or(EditError::NotEditable)?;
     if prop.key == new_key {
         return Ok(None);
     }
@@ -128,7 +142,7 @@ pub fn add(text: &str, parsed: &Parsed, key: &str, value: &NewValue) -> Result<S
         Parsed::None => None,
     };
     let written = written_key(key)?;
-    check_value(value, None)?;
+    check_value(value)?;
     if block.is_some_and(|b| b.props.iter().any(|p| p.key == key)) {
         return Err(EditError::KeyTaken);
     }
@@ -186,18 +200,13 @@ fn single_line(s: &str) -> bool {
     !s.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'])
 }
 
-/// Whether `value` can be written. A list item that `old` already holds can
-/// stay, because it keeps its own bytes.
-fn check_value(value: &NewValue, old: Option<&Value>) -> Result<(), EditError> {
-    let held: &[String] = match old {
-        Some(Value::List { items, .. }) => items,
-        _ => &[],
-    };
+/// Whether `value` can be written.
+fn check_value(value: &NewValue) -> Result<(), EditError> {
     let usable = match value {
         NewValue::Empty | NewValue::Bool(_) => true,
         NewValue::Number(n) => NUMBER_RE.is_match(n),
         NewValue::Text(s) => single_line(s),
-        NewValue::List(items) => items.iter().all(|s| single_line(s) || held.contains(s)),
+        NewValue::List(items) => items.iter().all(|s| single_line(s)),
     };
     usable.then_some(()).ok_or(EditError::BadInput)
 }
@@ -316,7 +325,8 @@ fn quoted(s: &str) -> String {
 
 /// `key` as it will be written, or why it can't be one.
 fn written_key(key: &str) -> Result<String, EditError> {
-    if key.trim().is_empty() || !single_line(key) {
+    // `<<` is a merge for YAML 1.1 readers, not a name.
+    if key.trim().is_empty() || !single_line(key) || key == "<<" {
         return Err(EditError::BadInput);
     }
     let written = scalar(key, Context::Key);
@@ -811,7 +821,7 @@ impl<'a> Comparison<'a> {
                     && b.key == key
                     && a.value == b.value
                     && a.raw == b.raw
-                    && b.read_only.is_none()
+                    && a.read_only == b.read_only
                     && self.inside_entry(a, b, range)
             }
             Expect::Removed { index } => {
diff --git a/crates/burrow-core/src/frontmatter/edit_tests.rs b/crates/burrow-core/src/frontmatter/edit_tests.rs
index dadb830..c641744 100644
--- a/crates/burrow-core/src/frontmatter/edit_tests.rs
+++ b/crates/burrow-core/src/frontmatter/edit_tests.rs
@@ -1088,8 +1088,77 @@ fn read_only_values_are_refused() {
             Err(EditError::NotEditable),
             "{yaml:?}"
         );
+    }
+}
+
+#[test]
+fn a_read_only_value_keeps_its_bytes_when_its_key_is_renamed() {
+    renamed(
+        "---\nk:\n  a: 1\nz: 2\n---\n",
+        "k",
+        "n",
+        "---\nn:\n  a: 1\nz: 2\n---\n",
+    );
+    renamed(
+        "---\nk: |\n  a\n  b\n---\n",
+        "k",
+        "n",
+        "---\nn: |\n  a\n  b\n---\n",
+    );
+    renamed("---\nk: &x 1\n---\n", "k", "n", "---\nn: &x 1\n---\n");
+    renamed(
+        "---\nk:\n  - a\n  # c\n  - b\n---\n",
+        "k",
+        "n",
+        "---\nn:\n  - a\n  # c\n  - b\n---\n",
+    );
+}
+
+#[test]
+fn renaming_a_key_leaves_what_depends_on_its_anchor_alone() {
+    renamed(
+        "---\nk: &x 1\nz: *x\n---\n",
+        "k",
+        "n",
+        "---\nn: &x 1\nz: *x\n---\n",
+    );
+    renamed(
+        "---\nb: &b\n  x: 1\nm:\n  <<: *b\n---\n",
+        "b",
+        "base",
+        "---\nbase: &b\n  x: 1\nm:\n  <<: *b\n---\n",
+    );
+    renamed(
+        "---\nb: &b\n  x: 1\nm:\n  <<: *b\n---\n",
+        "m",
+        "merged",
+        "---\nb: &b\n  x: 1\nmerged:\n  <<: *b\n---\n",
+    );
+}
+
+#[test]
+fn the_merge_key_is_not_a_name() {
+    for t in ["---\nm: {x: 1}\nx: 2\n---\n", "---\na: 1\n---\n"] {
+        let b = block(t);
+        assert_eq!(
+            rename_key(t, &b, 0, "<<"),
+            Err(EditError::BadInput),
+            "{t:?}"
+        );
+        assert_eq!(
+            add(t, &parse(t), "<<", &NewValue::Empty),
+            Err(EditError::BadInput),
+            "{t:?}"
+        );
+    }
+}
+
+#[test]
+fn a_key_given_twice_or_a_complex_key_is_not_renamed() {
+    for yaml in ["k: 1\nk: 2\n", "? k\n: 1\n"] {
+        let t = format!("---\n{yaml}---\n");
         assert_eq!(
-            rename_key(&t, &b, 0, "z"),
+            rename_key(&t, &block(&t), 0, "z"),
             Err(EditError::NotEditable),
             "{yaml:?}"
         );
@@ -1694,31 +1763,15 @@ fn adding_after_an_explicit_key_starts_at_the_maps_indentation() {
 }
 
 #[test]
-fn a_value_with_an_escaped_line_break_can_stay() {
-    no_edit("---\nk: \"a\\nb\"\n---\n", "k", &text("a\nb"));
-    no_edit("---\nk:\n  - \"a\\nb\"\n---\n", "k", &list(&["a\nb"]));
-}
-
-#[test]
-fn a_list_holding_an_escaped_line_break_can_take_a_new_item() {
-    set(
+fn a_value_with_an_escaped_line_break_is_not_edited() {
+    for t in [
+        "---\nk: \"a\\nb\"\n---\n",
         "---\nk:\n  - \"a\\nb\"\n---\n",
-        "k",
-        &list(&["a\nb", "c"]),
-        "---\nk:\n  - \"a\\nb\"\n  - c\n---\n",
-    );
-    set(
         "---\nk: [\"a\\nb\"]\n---\n",
-        "k",
-        &list(&["c", "a\nb"]),
-        "---\nk: [c, \"a\\nb\"]\n---\n",
-    );
-    refused(
-        "---\nk:\n  - \"a\\nb\"\n---\n",
-        "k",
-        &list(&["a\nb", "c\nd"]),
-        EditError::BadInput,
-    );
+    ] {
+        refused(t, "k", &text("c"), EditError::NotEditable);
+        refused(t, "k", &list(&["a\nb", "c"]), EditError::NotEditable);
+    }
 }
 
 #[test]
diff --git a/crates/burrow-core/src/frontmatter/mod.rs b/crates/burrow-core/src/frontmatter/mod.rs
index 60b2b66..ad30c5c 100644
--- a/crates/burrow-core/src/frontmatter/mod.rs
+++ b/crates/burrow-core/src/frontmatter/mod.rs
@@ -23,6 +23,11 @@ static NUMBER_RE: LazyLock<Regex> = LazyLock::new(|| {
     .unwrap()
 });
 
+/// Whether `text` is a YAML number, as PROP-02's Number type accepts it.
+pub fn is_number(text: &str) -> bool {
+    NUMBER_RE.is_match(text)
+}
+
 /// PROP-02's types, plus the two special stored kinds of PROP-03.
 #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
 pub enum PropType {
diff --git a/crates/burrow-core/src/frontmatter/parse.rs b/crates/burrow-core/src/frontmatter/parse.rs
index bab7e79..6ea0724 100644
--- a/crates/burrow-core/src/frontmatter/parse.rs
+++ b/crates/burrow-core/src/frontmatter/parse.rs
@@ -509,7 +509,7 @@ impl<'a> Walk<'a> {
                 tagged,
             } => {
                 let unnamed = text.is_empty() && *style == ScalarStyle::Plain;
-                let simple = !tagged && !unnamed && same_line && plain_line;
+                let simple = !tagged && !unnamed && same_line && plain_line && fits_one_line(text);
                 (text.to_string(), true, simple)
             }
             _ => (raw_key.to_string(), false, false),
@@ -606,20 +606,32 @@ impl<'a> Walk<'a> {
 
     /// Whether a scalar is one Burrow can rewrite.
     fn check_scalar(&self, node: &Node<'a>, span: &Range<usize>) -> Result<(), ReadOnly> {
-        let Kind::Scalar { style, tagged, .. } = &node.kind else {
+        let Kind::Scalar {
+            text,
+            style,
+            tagged,
+            ..
+        } = &node.kind
+        else {
             return Ok(());
         };
         if *tagged {
             return Err(ReadOnly::AnchorOrAlias);
         }
         let block = matches!(style, ScalarStyle::Literal | ScalarStyle::Folded);
-        if block || self.text[span.clone()].contains(['\n', '\r']) {
+        if block || self.text[span.clone()].contains(['\n', '\r']) || !fits_one_line(text) {
             return Err(ReadOnly::MultiLine);
         }
         Ok(())
     }
 }
 
+/// Whether a decoded scalar can be shown and edited on one line. An escape
+/// can put NUL, which ends a string in GTK, or a line break in a quoted value.
+fn fits_one_line(text: &str) -> bool {
+    !text.contains(['\0', '\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'])
+}
+
 struct Entry {
     prop: Prop,
     scalar_key: bool,
diff --git a/crates/burrow-core/src/frontmatter/tests.rs b/crates/burrow-core/src/frontmatter/tests.rs
index 4053072..39a7459 100644
--- a/crates/burrow-core/src/frontmatter/tests.rs
+++ b/crates/burrow-core/src/frontmatter/tests.rs
@@ -158,15 +158,15 @@ fn lone_cr() {
 
 #[test]
 fn plain_and_quoted_scalars() {
-    let t = note("a: plain words\nb: 'it''s'\nc: \"say \\\"hi\\\"\\n\\u00e9\"\nd: ''\n");
+    let t = note("a: plain words\nb: 'it''s'\nc: \"say \\\"hi\\\"\\t\\u00e9\"\nd: ''\n");
     let b = block(&t);
     spans(&t, &b.props[0], "a", "plain words", "a: plain words\n");
     assert_eq!(b.props[0].value, text("plain words"));
     spans(&t, &b.props[1], "b", "'it''s'", "b: 'it''s'\n");
     assert_eq!(b.props[1].value, text("it's"));
-    let c = "\"say \\\"hi\\\"\\n\\u00e9\"";
+    let c = "\"say \\\"hi\\\"\\t\\u00e9\"";
     spans(&t, &b.props[2], "c", c, &format!("c: {c}\n"));
-    assert_eq!(b.props[2].value, text("say \"hi\"\né"));
+    assert_eq!(b.props[2].value, text("say \"hi\"\té"));
     spans(&t, &b.props[3], "d", "''", "d: ''\n");
     assert_eq!(b.props[3].value, text(""));
 }
@@ -798,3 +798,66 @@ fn odd_characters_never_break_a_span() {
         check_invariants(&note(yaml));
     }
 }
+
+#[test]
+fn numbers_are_yaml_numbers() {
+    for n in [
+        "0", "-3", "+4", "1.5", ".5", "1e3", "0x1F", "0o17", ".inf", "-.INF", ".nan",
+    ] {
+        assert!(is_number(n), "{n}");
+    }
+    for n in ["", " 1", "1 ", "1,5", "abc", "1e", "-", "0x", "1.2.3", "٣"] {
+        assert!(!is_number(n), "{n}");
+    }
+}
+
+#[test]
+fn a_scalar_holding_nul_or_a_line_break_is_read_only() {
+    for value in [
+        r#""a\0b""#,
+        r#""a\nb""#,
+        r#""a\rb""#,
+        r#""a\x85b""#,
+        r#""a\u2028b""#,
+        r#""a\u2029b""#,
+    ] {
+        let text = note(&format!("k: {value}\n"));
+        let b = block(&text);
+        assert_eq!(b.props[0].read_only, Some(ReadOnly::MultiLine), "{value}");
+        assert_eq!(b.props[0].value, Value::Empty, "{value}");
+        // The escape as written, which any widget can show.
+        assert_eq!(b.props[0].raw, value);
+    }
+}
+
+#[test]
+fn a_list_item_holding_nul_or_a_line_break_makes_the_list_read_only() {
+    for yaml in ["k: [a, \"b\\0c\"]\n", "k:\n  - a\n  - \"b\\nc\"\n"] {
+        let text = note(yaml);
+        assert_eq!(
+            block(&text).props[0].read_only,
+            Some(ReadOnly::MultiLine),
+            "{yaml:?}"
+        );
+    }
+}
+
+#[test]
+fn a_key_holding_nul_or_a_line_break_is_complex() {
+    for yaml in ["\"a\\0b\": 1\n", "\"a\\nb\": 1\n"] {
+        let text = note(yaml);
+        assert_eq!(
+            block(&text).props[0].read_only,
+            Some(ReadOnly::ComplexKey),
+            "{yaml:?}"
+        );
+    }
+}
+
+#[test]
+fn other_escapes_stay_editable() {
+    let text = note("k: \"a\\tb\\\"c\"\n");
+    let b = block(&text);
+    assert_eq!(b.props[0].read_only, None);
+    assert_eq!(b.props[0].value, Value::Text("a\tb\"c".into()));
+}
````

Run `cargo test -p burrow-core frontmatter`. Expected: every test passes.

- [x] **Step 2: Share the pointer menu**

Apply this diff. It moves `menu_anchor` and the popup out of the sidebar (§6.1 G18, G19).

````diff
diff --git a/crates/burrow/src/app/context_menu.rs b/crates/burrow/src/app/context_menu.rs
index abcf46d..26149b5 100644
--- a/crates/burrow/src/app/context_menu.rs
+++ b/crates/burrow/src/app/context_menu.rs
@@ -9,10 +9,62 @@
 //! bind keys (the keys are the tree's own, NAV-03).
 
 use crate::i18n::gettext;
-use relm4::gtk::gio;
 use relm4::gtk::prelude::*;
+use relm4::gtk::{self, gio, glib};
 use std::path::Path;
 
+/// How far in from the menu's left edge its arrow sits (D1, D2, D5).
+pub const MENU_ARROW_INSET: i32 = 32;
+
+/// Where a menu opened at the pointer points: `height` tall from `y`, and
+/// centred on `x`. A popover aligned to the start lines its edge up with the
+/// rectangle's and puts its arrow at the rectangle's middle, so a thin
+/// rectangle would leave the arrow hanging off the menu's rounded corner.
+pub fn menu_anchor(x: i32, y: i32, height: i32) -> gtk::gdk::Rectangle {
+    gtk::gdk::Rectangle::new(x - MENU_ARROW_INSET, y, MENU_ARROW_INSET * 2, height)
+}
+
+/// Pop `menu` up over `parent`, pointing at `at` (a rectangle in `parent`'s
+/// coordinates) or, with none, at the whole widget. `closed` runs once the
+/// menu has closed and its item has acted, just before it is unparented.
+pub fn popup_menu(
+    parent: &gtk::Widget,
+    at: Option<gtk::gdk::Rectangle>,
+    menu: &gio::Menu,
+    closed: impl Fn(&gtk::PopoverMenu) + Clone + 'static,
+) -> gtk::PopoverMenu {
+    let popover = gtk::PopoverMenu::from_model(Some(menu));
+    popover.set_has_arrow(true);
+    popover.set_halign(gtk::Align::Start);
+    popover.set_parent(parent);
+    if let Some(at) = at {
+        popover.set_pointing_to(Some(&at));
+    }
+    popover.connect_closed(move |p| {
+        // From an idle, not here: the menu closes before the clicked item's
+        // action has run, and an unparented popover no longer finds the
+        // window's actions (§6.1 G18).
+        let (p, closed) = (p.clone(), closed.clone());
+        glib::idle_add_local_once(move || {
+            closed(&p);
+            if p.parent().is_some() {
+                p.unparent();
+            }
+        });
+    });
+    popover.popup();
+    // The first layout can leave the menu short of its natural height, with
+    // the last item cut off (§6.1 G19).
+    let p = popover.clone();
+    glib::idle_add_local_once(move || {
+        if p.parent().is_some() && p.is_visible() {
+            p.queue_resize();
+            p.present();
+        }
+    });
+    popover
+}
+
 /// One item: `label` runs `action` on `target`. `accel` is the key shown at
 /// the right, in GTK's accelerator syntax.
 fn item(label: &str, action: &str, target: &Path, accel: Option<&str>) -> gio::MenuItem {
diff --git a/crates/burrow/src/app/sidebar.rs b/crates/burrow/src/app/sidebar.rs
index 8ee7413..fc9a0c0 100644
--- a/crates/burrow/src/app/sidebar.rs
+++ b/crates/burrow/src/app/sidebar.rs
@@ -7,7 +7,7 @@
 //! - [`Sidebar`] is one window's view of it: a `gtk::ListView` over its own
 //!   `gtk::TreeListModel`, so expansion and selection are per window.
 
-use super::context_menu;
+use super::context_menu::{self, menu_anchor, popup_menu};
 use crate::i18n::gettext;
 use burrow_core::vault::{self, Entry, EntryKind};
 use relm4::gtk::glib::subclass::prelude::*;
@@ -816,17 +816,6 @@ fn plain_tree_focus(list: &gtk::ListView) -> bool {
     false
 }
 
-/// How far in from the menu's left edge its arrow sits (D1, D2, D5).
-const MENU_ARROW_INSET: i32 = 32;
-
-/// Where a menu opened at the pointer points: `height` tall from `y`, and
-/// centred on `x`. A popover aligned to the start lines its edge up with the
-/// rectangle's and puts its arrow at the rectangle's middle, so a thin
-/// rectangle would leave the arrow hanging off the menu's rounded corner.
-fn menu_anchor(x: i32, y: i32, height: i32) -> gtk::gdk::Rectangle {
-    gtk::gdk::Rectangle::new(x - MENU_ARROW_INSET, y, MENU_ARROW_INSET * 2, height)
-}
-
 /// Pop `menu` up over `parent`, pointing at `at` (a rectangle in `parent`'s
 /// coordinates) or, with none, at the whole widget. `item` is the row it
 /// belongs to, so the menu goes if the row's widget is recycled or removed
@@ -840,50 +829,25 @@ fn show_context_menu(
 ) {
     // One popover at a time.
     dismiss(anchored);
-    let popover = gtk::PopoverMenu::from_model(Some(&menu));
-    popover.set_has_arrow(true);
-    popover.set_halign(gtk::Align::Start);
-    popover.set_parent(parent);
-    if let Some(at) = at {
-        popover.set_pointing_to(Some(&at));
-    }
+    // The row keeps its claim on the popover until the menu has closed, so a
+    // row that goes in between (Move to Trash removes it) still dismisses it
+    // (`Anchored`, `dismiss`).
+    let claim = anchored.clone();
+    let popover = popup_menu(parent, at, &menu, move |p| {
+        let ours = claim
+            .borrow()
+            .as_ref()
+            .is_some_and(|a| a.popover == *p.upcast_ref::<gtk::Popover>());
+        if ours {
+            claim.take();
+        }
+    });
     if let Some(item) = item {
         *anchored.borrow_mut() = Some(Anchored {
             item: item.clone(),
-            popover: popover.clone().upcast(),
+            popover: popover.upcast(),
         });
     }
-    let anchored = anchored.clone();
-    popover.connect_closed(move |p| {
-        // From an idle, not here: the menu closes before the clicked item's
-        // action has run, and an unparented popover no longer finds the
-        // window's actions (§6.1 G18). The row keeps its claim on the
-        // popover until then, so a row that goes in between (Move to Trash
-        // removes it) still dismisses it (`Anchored`, `dismiss`).
-        let (p, anchored) = (p.clone(), anchored.clone());
-        glib::idle_add_local_once(move || {
-            let ours = anchored
-                .borrow()
-                .as_ref()
-                .is_some_and(|a| a.popover == *p.upcast_ref::<gtk::Popover>());
-            if ours {
-                anchored.take();
-            }
-            if p.parent().is_some() {
-                p.unparent();
-            }
-        });
-    });
-    popover.popup();
-    // The first layout can leave the menu short of its natural height, with
-    // the last item cut off (§6.1 G19).
-    let p = popover.clone();
-    glib::idle_add_local_once(move || {
-        if p.parent().is_some() && p.is_visible() {
-            p.queue_resize();
-            p.present();
-        }
-    });
 }
 
 impl Sidebar {
@@ -1652,7 +1616,7 @@ mod tests {
         let at = menu_anchor(100, 0, 36);
         // The arrow goes to the rectangle's middle, the menu's edge to its left.
         assert_eq!(at.x() + at.width() / 2, 100);
-        assert_eq!(100 - at.x(), MENU_ARROW_INSET);
+        assert_eq!(100 - at.x(), context_menu::MENU_ARROW_INSET);
         assert_eq!((at.y(), at.height()), (0, 36));
     }
 
````

- [x] **Step 3: The editors and the keyboard stop**

Create `crates/burrow/src/properties/editors.rs`:

````rust
//! The value editors of a property row (PROP-02): an inline entry for text,
//! numbers and values that don't fit their type, and a checkbox. Rows of the
//! other types stay display-only until their own editors exist.
//!
//! An entry commits on Enter and when focus leaves it, and Esc restores the
//! value (§20). A commit is a [`PropEdit`] the block turns into one undo step.

use super::display::{RowModel, RowState, Shown};
use super::{Host, PropEdit};
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::edit::NewValue;
use burrow_core::frontmatter::{Parsed, PropType, Value, is_number, parse};
use relm4::gtk::{self, gdk, gio, glib, pango, prelude::*, subclass::prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// What an entry accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Text,
    /// Only YAML numbers (PROP-02).
    Number,
    /// A value that doesn't fit its type, edited as the file writes it.
    Raw,
}

/// Which editor a row's value gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorKind {
    Field(Mode, String),
    Check(bool),
    /// Display-only: read-only values, and types whose editors come later.
    None,
}

/// The editor for `model`'s value.
pub fn editor_kind(model: &RowModel) -> EditorKind {
    match &model.state {
        RowState::Value(Shown::Text(s)) => EditorKind::Field(Mode::Text, s.clone()),
        RowState::Value(Shown::Number(s)) => EditorKind::Field(Mode::Number, s.clone()),
        RowState::Value(Shown::Check(on)) => EditorKind::Check(*on),
        RowState::Value(Shown::Empty) => match model.ty {
            PropType::Text => EditorKind::Field(Mode::Text, String::new()),
            PropType::Number => EditorKind::Field(Mode::Number, String::new()),
            PropType::Checkbox => EditorKind::Check(false),
            _ => EditorKind::None,
        },
        RowState::Mismatch {
            raw,
            editable: true,
            ..
        } => EditorKind::Field(Mode::Raw, raw.clone()),
        _ => EditorKind::None,
    }
}

/// YAML and GTK both break lines at these.
fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// A paste on one line: each run of line breaks becomes one space.
pub fn flatten(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_break = false;
    for c in text.chars() {
        if !is_line_break(c) {
            out.push(c);
        } else if !in_break {
            out.push(' ');
        }
        in_break = is_line_break(c);
    }
    out
}

/// What `text` means in an entry of this mode. `None` for an invalid number.
pub fn value_for(mode: Mode, text: &str) -> Option<NewValue> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(NewValue::Empty);
    }
    match mode {
        Mode::Text => Some(NewValue::Text(text.to_string())),
        Mode::Number => is_number(trimmed).then(|| NewValue::Number(trimmed.to_string())),
        Mode::Raw => Some(raw_value(trimmed)),
    }
}

/// What `text` means written after a key, as the file would read it: the row
/// shows a mismatch as the file writes it, quotes and all. Text YAML reads as
/// something else (a comment, a broken list) is taken as plain text.
fn raw_value(text: &str) -> NewValue {
    if let Parsed::Block(block) = parse(&format!("---\nk: {text}\n---\n"))
        && let [prop] = block.props.as_slice()
        && prop.read_only.is_none()
        && prop.raw == text
    {
        return match &prop.value {
            Value::Empty => NewValue::Empty,
            Value::Bool(b) => NewValue::Bool(*b),
            Value::Number(n) => NewValue::Number(n.clone()),
            Value::Text(s) => NewValue::Text(s.clone()),
            Value::List { items, .. } => NewValue::List(items.clone()),
        };
    }
    NewValue::Text(text.to_string())
}

/// The text an entry shows once `text` has been committed.
fn committed_text(mode: Mode, text: &str) -> &str {
    match mode {
        Mode::Text if !text.trim().is_empty() => text,
        _ => text.trim(),
    }
}

/// What made a field commit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Commit {
    /// Enter: the user stays in the field to put a problem right.
    Enter,
    /// Focus left, or the note is being left: the field can't wait.
    Leave,
}

struct FieldState {
    root: gtk::Overlay,
    entry: gtk::Entry,
    shown: gtk::Label,
    /// The value the note holds; Esc and a refusal go back to it.
    base: RefCell<String>,
    mode: Cell<Mode>,
    /// The user has changed the text since the program last set it. Only
    /// then can the field commit, so a row nobody touched is never written
    /// (FILE-03), whatever GTK made of its value.
    touched: Cell<bool>,
    /// The program is setting the text.
    programmatic: Cell<bool>,
    index: usize,
    key: String,
    /// The key as the row shows it, for messages.
    label: String,
    host: Host,
}

impl FieldState {
    fn dirty(&self) -> bool {
        self.touched.get() && *self.entry.text() != **self.base.borrow()
    }

    fn set_invalid(&self, reason: Option<&str>) {
        let state = match reason {
            Some(_) => {
                self.entry.add_css_class("error");
                gtk::AccessibleInvalidState::True
            }
            None => {
                self.entry.remove_css_class("error");
                gtk::AccessibleInvalidState::False
            }
        };
        self.entry
            .update_state(&[gtk::accessible::State::Invalid(state)]);
        self.entry
            .update_property(&[gtk::accessible::Property::Description(reason.unwrap_or(""))]);
    }

    fn show_text(&self, text: &str) {
        self.programmatic.set(true);
        self.entry.set_text(text);
        self.entry.set_position(-1);
        self.programmatic.set(false);
        self.touched.set(false);
    }

    fn restore(&self) {
        let base = self.base.borrow().clone();
        self.show_text(&base);
        self.set_invalid(None);
    }

    fn commit(&self, how: Commit) {
        if !self.dirty() {
            self.set_invalid(None);
            return;
        }
        let mode = self.mode.get();
        let text = self.entry.text().to_string();
        let Some(value) = value_for(mode, &text) else {
            match how {
                Commit::Enter => self.set_invalid(Some(&gettext("This isn't a number"))),
                Commit::Leave => {
                    self.host.notice(gettext_f(
                        "“{value}” isn't a number, so {key} keeps its value",
                        &[("value", &text), ("key", &self.label)],
                    ));
                    self.restore();
                }
            }
            return;
        };
        let written = committed_text(mode, &text);
        if written != text {
            self.show_text(written);
            // Still the user's text, and still to be committed.
            self.touched.set(true);
        }
        self.host.edit(PropEdit::Set {
            index: self.index,
            key: self.key.clone(),
            value,
        });
        // A commit that went in has moved the base here. A refusal has said
        // why in a toast, and the note keeps its value.
        if how == Commit::Leave && self.dirty() {
            self.restore();
        }
    }
}

/// An inline entry drawn like the value's label at rest. The label stays
/// underneath: it wraps a long value and holds the row's height, and the
/// entry shows on top of it while it has focus.
#[derive(Clone)]
pub struct TextField(Rc<FieldState>);

impl TextField {
    /// `menu` is the row menu, added to the entry's own context menu.
    pub fn new(model: &RowModel, mode: Mode, value: &str, menu: &gio::Menu, host: Host) -> Self {
        relm4::view! {
            root = gtk::Overlay {
                add_css_class: "property-field",
                set_hexpand: true,

                #[wrap(Some)]
                #[name = "shown"]
                set_child = &gtk::Label::builder()
                    .accessible_role(gtk::AccessibleRole::Presentation)
                    .build() {
                    set_label: value,
                    set_xalign: 0.0,
                    set_hexpand: true,
                    set_wrap: true,
                    set_wrap_mode: pango::WrapMode::WordChar,
                    add_css_class: "property-text",
                },
                #[name = "entry"]
                add_overlay = &gtk::Entry {
                    set_has_frame: false,
                    set_text: value,
                    // The label sizes the field; the entry only fills it.
                    set_width_chars: 1,
                    set_valign: gtk::Align::Start,
                    set_extra_menu: Some(menu),
                    add_css_class: "property-entry",
                },
            }
        }
        entry.update_property(&[gtk::accessible::Property::Label(&model.label)]);
        let field = Self(Rc::new(FieldState {
            root,
            entry,
            shown,
            base: RefCell::new(value.to_string()),
            mode: Cell::new(mode),
            touched: Cell::new(false),
            programmatic: Cell::new(false),
            index: model.index,
            key: model.key.clone(),
            label: model.label.clone(),
            host,
        }));
        field.connect();
        field
    }

    fn connect(&self) {
        let st = &self.0;
        // Weak: these controllers belong to the field's own widgets.
        let weak = Rc::downgrade(st);
        st.entry.connect_changed(move |e| {
            let Some(st) = weak.upgrade() else { return };
            if !st.programmatic.get() {
                st.touched.set(true);
            }
            st.shown.set_label(&e.text());
            if value_for(st.mode.get(), &e.text()).is_some() {
                st.set_invalid(None);
            }
        });
        // A paste keeps to one line. GtkEntry delegates to a GtkText, which
        // is where the signal runs.
        if let Some(delegate) = st.entry.delegate() {
            let weak = Rc::downgrade(st);
            delegate.connect_insert_text(move |ed, text, pos| {
                let by_program = weak.upgrade().is_none_or(|st| st.programmatic.get());
                if !by_program && text.contains(is_line_break) {
                    ed.stop_signal_emission_by_name("insert-text");
                    ed.insert_text(&flatten(text), pos);
                }
            });
        }
        let weak = Rc::downgrade(st);
        st.entry.connect_activate(move |_| {
            if let Some(st) = weak.upgrade() {
                st.commit(Commit::Enter);
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(st);
        keys.connect_key_pressed(move |_, key, _, mods| {
            let Some(st) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            // Caps Lock and Num Lock don't count as modifiers.
            let plain = !mods.intersects(gtk::accelerator_get_default_mod_mask());
            if key != gdk::Key::Escape || !plain || !st.dirty() {
                return glib::Propagation::Proceed;
            }
            st.restore();
            glib::Propagation::Stop
        });
        st.entry.add_controller(keys);
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(st);
        focus.connect_enter(move |_| {
            if let Some(st) = weak.upgrade() {
                st.root.add_css_class("editing");
            }
        });
        let weak = Rc::downgrade(st);
        focus.connect_leave(move |_| {
            let Some(st) = weak.upgrade() else { return };
            st.root.remove_css_class("editing");
            // §6.1 G13: an unfocused GtkText draws its selection as a grey box.
            let pos = st.entry.position();
            st.entry.select_region(pos, pos);
            commit_after_focus_change(Rc::downgrade(&st));
        });
        st.entry.add_controller(focus);
        // A long value's later lines are the label's: a click there edits too.
        let click = gtk::GestureClick::new();
        let entry = st.entry.downgrade();
        click.connect_pressed(move |_, _, _, _| {
            if let Some(e) = entry.upgrade() {
                e.grab_focus_without_selecting();
            }
        });
        st.root.add_controller(click);
    }

    pub fn widget(&self) -> &gtk::Overlay {
        &self.0.root
    }

    /// The note's value changed. Text the user is still typing stays.
    pub fn set_value(&self, mode: Mode, value: &str) {
        let st = &self.0;
        let typing = st.dirty();
        *st.base.borrow_mut() = value.to_string();
        st.mode.set(mode);
        if !typing && *st.entry.text() != *value {
            st.show_text(value);
        }
        if *st.entry.text() == *value {
            st.touched.set(false);
        }
        if !st.dirty() {
            st.set_invalid(None);
        }
    }

    pub fn commit(&self, how: Commit) {
        self.0.commit(how);
    }

    pub fn grab(&self) {
        self.0.entry.grab_focus_without_selecting();
    }

    pub fn refused(&self) {
        self.0
            .set_invalid(Some(&gettext("This value can't be written")));
    }
}

/// Focus is moving now, and a commit can rebuild this row: it waits until the
/// change is over, ahead of any input that follows.
fn commit_after_focus_change(field: Weak<FieldState>) {
    glib::idle_add_local_full(glib::Priority::HIGH, move || {
        if let Some(st) = field.upgrade() {
            st.commit(Commit::Leave);
        }
        glib::ControlFlow::Break
    });
}

struct CheckState {
    check: gtk::CheckButton,
    on: Cell<bool>,
    /// The check is being set to the note's value, not clicked.
    programmatic: Cell<bool>,
}

/// A checkbox: a click or Space commits at once.
#[derive(Clone)]
pub struct CheckField(Rc<CheckState>);

impl CheckField {
    pub fn new(model: &RowModel, on: bool, host: Host) -> Self {
        relm4::view! {
            check = gtk::CheckButton {
                set_active: on,
                set_halign: gtk::Align::Start,
                set_valign: gtk::Align::Center,
            }
        }
        check.update_property(&[gtk::accessible::Property::Label(&model.label)]);
        let field = Self(Rc::new(CheckState {
            check,
            on: Cell::new(on),
            programmatic: Cell::new(false),
        }));
        let weak = Rc::downgrade(&field.0);
        let (index, key) = (model.index, model.key.clone());
        field.0.check.connect_toggled(move |c| {
            let Some(st) = weak.upgrade() else { return };
            if st.programmatic.get() {
                return;
            }
            host.edit(PropEdit::Set {
                index,
                key: key.clone(),
                value: NewValue::Bool(c.is_active()),
            });
            // A refused edit has said why: the box shows what the note holds.
            if c.is_active() != st.on.get() {
                st.show(st.on.get());
            }
        });
        field
    }

    pub fn widget(&self) -> &gtk::CheckButton {
        &self.0.check
    }

    pub fn set_value(&self, on: bool) {
        self.0.on.set(on);
        self.0.show(on);
    }

    pub fn grab(&self) {
        self.0.check.grab_focus();
    }
}

impl CheckState {
    fn show(&self, on: bool) {
        self.programmatic.set(true);
        self.check.set_active(on);
        self.programmatic.set(false);
    }
}

mod stop {
    use super::*;

    /// A value with no editor, as a keyboard stop.
    #[derive(Default)]
    pub struct ValueStop;

    #[glib::object_subclass]
    impl ObjectSubclass for ValueStop {
        const NAME: &'static str = "BurrowValueStop";
        type Type = super::ValueStop;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<gtk::BinLayout>();
        }
    }

    impl ObjectImpl for ValueStop {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for ValueStop {
        // Focus lands here, never on what the value is drawn with.
        fn focus(&self, _direction: gtk::DirectionType) -> bool {
            let obj = self.obj();
            !obj.is_focus() && obj.grab_focus()
        }
    }
}

glib::wrapper! {
    /// PROP-01, §20: Tab stops on a value that can't be edited here, which
    /// reads as its key, value and reason, and takes the row menu's keys.
    pub struct ValueStop(ObjectSubclass<stop::ValueStop>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl ValueStop {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Self {
        let stop: Self = glib::Object::builder()
            .property("accessible-role", gtk::AccessibleRole::Group)
            .property("focusable", true)
            .build();
        stop.add_css_class("property-stop");
        child.set_parent(&stop);
        stop
    }
}

/// A row's editor, or the keyboard stop of a value without one.
#[derive(Clone)]
pub enum Editor {
    Field(TextField),
    Check(CheckField),
    Stop(ValueStop),
}

impl Editor {
    pub fn commit(&self, how: Commit) {
        if let Editor::Field(f) = self {
            f.commit(how);
        }
    }

    pub fn grab(&self) {
        match self {
            Editor::Field(f) => f.grab(),
            Editor::Check(c) => c.grab(),
            Editor::Stop(s) => {
                s.grab_focus();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paste_is_flattened_to_one_line() {
        assert_eq!(flatten("one\ntwo"), "one two");
        assert_eq!(flatten("one\r\n\r\ntwo\n"), "one two ");
        assert_eq!(flatten("a\u{2028}b\u{2029}c\u{85}d"), "a b c d");
        assert_eq!(flatten("plain"), "plain");
    }

    #[test]
    fn text_is_taken_as_typed() {
        assert_eq!(
            value_for(Mode::Text, " a b "),
            Some(NewValue::Text(" a b ".into()))
        );
        assert_eq!(
            value_for(Mode::Text, "42"),
            Some(NewValue::Text("42".into()))
        );
        assert_eq!(value_for(Mode::Text, ""), Some(NewValue::Empty));
        assert_eq!(value_for(Mode::Text, "   "), Some(NewValue::Empty));
    }

    #[test]
    fn only_numbers_commit_in_a_number_field() {
        for good in ["3", "-1.5", "1e3", "0x1F", ".inf"] {
            assert_eq!(
                value_for(Mode::Number, good),
                Some(NewValue::Number(good.into())),
                "{good}"
            );
        }
        assert_eq!(
            value_for(Mode::Number, " 7 "),
            Some(NewValue::Number("7".into()))
        );
        assert_eq!(value_for(Mode::Number, ""), Some(NewValue::Empty));
        for bad in ["abc", "1,5", "1e", "-", "12 apples"] {
            assert_eq!(value_for(Mode::Number, bad), None, "{bad}");
        }
    }

    #[test]
    fn raw_text_is_read_as_the_file_would() {
        assert_eq!(value_for(Mode::Raw, "true"), Some(NewValue::Bool(true)));
        assert_eq!(value_for(Mode::Raw, "false"), Some(NewValue::Bool(false)));
        assert_eq!(
            value_for(Mode::Raw, "12"),
            Some(NewValue::Number("12".into()))
        );
        assert_eq!(
            value_for(Mode::Raw, " soon "),
            Some(NewValue::Text("soon".into()))
        );
        assert_eq!(value_for(Mode::Raw, ""), Some(NewValue::Empty));
        // Quotes are the file's, not part of the value.
        assert_eq!(
            value_for(Mode::Raw, "\"later on\""),
            Some(NewValue::Text("later on".into()))
        );
        assert_eq!(
            value_for(Mode::Raw, "'it''s'"),
            Some(NewValue::Text("it's".into()))
        );
        assert_eq!(
            value_for(Mode::Raw, "[a, b]"),
            Some(NewValue::List(vec!["a".into(), "b".into()]))
        );
        // What YAML would read differently stays the text that was typed.
        assert_eq!(
            value_for(Mode::Raw, "soon # maybe"),
            Some(NewValue::Text("soon # maybe".into()))
        );
        assert_eq!(
            value_for(Mode::Raw, "a: b"),
            Some(NewValue::Text("a: b".into()))
        );
        assert_eq!(
            value_for(Mode::Raw, "[broken"),
            Some(NewValue::Text("[broken".into()))
        );
    }

    #[test]
    fn a_committed_field_shows_what_was_written() {
        assert_eq!(committed_text(Mode::Number, " 7 "), "7");
        assert_eq!(committed_text(Mode::Raw, " soon "), "soon");
        assert_eq!(committed_text(Mode::Text, " a "), " a ");
        assert_eq!(committed_text(Mode::Text, "   "), "");
    }

    fn model(ty: PropType, state: RowState) -> RowModel {
        RowModel {
            index: 0,
            key: "k".into(),
            label: "K".into(),
            ty,
            state,
        }
    }

    #[test]
    fn each_row_gets_the_editor_of_its_type() {
        let kind = |ty, shown| editor_kind(&model(ty, RowState::Value(shown)));
        assert_eq!(
            kind(PropType::Text, Shown::Text("a".into())),
            EditorKind::Field(Mode::Text, "a".into())
        );
        assert_eq!(
            kind(PropType::Number, Shown::Number("1".into())),
            EditorKind::Field(Mode::Number, "1".into())
        );
        assert_eq!(
            kind(PropType::Checkbox, Shown::Check(true)),
            EditorKind::Check(true)
        );
        // Empty rows are empty fields of their type.
        assert_eq!(
            kind(PropType::Text, Shown::Empty),
            EditorKind::Field(Mode::Text, String::new())
        );
        assert_eq!(
            kind(PropType::Number, Shown::Empty),
            EditorKind::Field(Mode::Number, String::new())
        );
        assert_eq!(
            kind(PropType::Checkbox, Shown::Empty),
            EditorKind::Check(false)
        );
        // Lists and dates get their editors in later tasks.
        assert_eq!(kind(PropType::Date, Shown::Empty), EditorKind::None);
        assert_eq!(
            kind(PropType::Date, Shown::Date("2026-11-14".into())),
            EditorKind::None
        );
        assert_eq!(
            kind(PropType::List, Shown::Chips(vec!["a".into()])),
            EditorKind::None
        );
    }

    #[test]
    fn a_mismatch_is_raw_text_unless_it_is_a_list() {
        let mismatch = |editable| {
            model(
                PropType::Number,
                RowState::Mismatch {
                    raw: "soon".into(),
                    expected: PropType::Number,
                    editable,
                },
            )
        };
        assert_eq!(
            editor_kind(&mismatch(true)),
            EditorKind::Field(Mode::Raw, "soon".into())
        );
        assert_eq!(editor_kind(&mismatch(false)), EditorKind::None);
    }

    #[test]
    fn read_only_values_get_no_editor() {
        let m = model(PropType::Text, RowState::ReadOnly { raw: "x".into() });
        assert_eq!(editor_kind(&m), EditorKind::None);
    }
}
````

- [x] **Step 4: The rename popover**

Create `crates/burrow/src/properties/rename.rs`:

````rust
//! Rename Property… (PROP-01): a popover on the row, like the folder name
//! popover (NAV-02), with a name entry, a button and errors inline. The name
//! changes in this note only (§20).

use crate::i18n::gettext;
use relm4::gtk::{self, glib, prelude::*};
use relm4::view;
use std::rc::Rc;

/// What's wrong with a typed name, for the line under the entry.
pub fn key_problem(name: &str, others: &[String]) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        Some(gettext("Enter a name"))
    } else if name.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        Some(gettext("A property name can't have line breaks"))
    } else if name == "<<" {
        Some(gettext("This name can't be used for a property"))
    } else if others.iter().any(|k| k == name) {
        Some(gettext("This name is already taken"))
    } else {
        None
    }
}

/// What the popover needs.
pub struct Init {
    pub key: String,
    /// The note's other keys, for the taken check.
    pub others: Vec<String>,
    /// Called with the trimmed name when the button or Enter confirms it.
    pub commit: Box<dyn Fn(&str)>,
    /// Called once the popover has closed, however it closed.
    pub closed: Box<dyn Fn(&gtk::Popover)>,
}

/// The popover, not yet parented.
pub fn build(init: Init) -> gtk::Popover {
    view! {
        popover = gtk::Popover {
            add_css_class: "property-rename",
            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_spacing: 6,

                gtk::Box {
                    set_spacing: 6,

                    #[name = "entry"]
                    gtk::Entry {
                        set_width_chars: 22,
                        set_text: &init.key,
                    },
                    #[name = "button"]
                    gtk::Button {
                        set_label: &gettext("Rename"),
                        add_css_class: "suggested-action",
                    },
                },
                #[name = "error"]
                gtk::Label {
                    add_css_class: "error",
                    set_xalign: 0.0,
                    set_wrap: true,
                    set_max_width_chars: 28,
                    set_visible: false,
                },
            },
        }
    }
    entry.update_property(&[gtk::accessible::Property::Label(&gettext("Property name"))]);
    entry.update_relation(&[gtk::accessible::Relation::ErrorMessage(&[
        error.upcast_ref()
    ])]);

    let others = init.others;
    // Weak throughout: the entry's own signal handlers hold these closures.
    let (weak_entry, weak_button, weak_error) =
        (entry.downgrade(), button.downgrade(), error.downgrade());
    // Show what's wrong with the entry now; true if it can be confirmed.
    let refresh = Rc::new(move || {
        let (Some(entry), Some(button), Some(error)) = (
            weak_entry.upgrade(),
            weak_button.upgrade(),
            weak_error.upgrade(),
        ) else {
            return false;
        };
        let problem = key_problem(&entry.text(), &others);
        button.set_sensitive(problem.is_none());
        error.set_label(problem.as_deref().unwrap_or(""));
        error.set_visible(problem.is_some());
        let state = if problem.is_some() {
            entry.add_css_class("error");
            gtk::AccessibleInvalidState::True
        } else {
            entry.remove_css_class("error");
            gtk::AccessibleInvalidState::False
        };
        entry.update_state(&[gtk::accessible::State::Invalid(state)]);
        problem.is_none()
    });
    refresh();
    let r = refresh.clone();
    entry.connect_changed(move |_| {
        r();
    });
    let commit = init.commit;
    let go = Rc::new({
        let (popover, entry) = (popover.downgrade(), entry.downgrade());
        move || {
            let Some(entry) = entry.upgrade().filter(|_| refresh()) else {
                return;
            };
            commit(entry.text().trim());
            if let Some(p) = popover.upgrade() {
                p.popdown();
            }
        }
    });
    let g = go.clone();
    button.connect_clicked(move |_| g());
    entry.connect_activate(move |_| go());
    let closed = init.closed;
    popover.connect_closed(move |p| {
        closed(p);
        // Unparenting inside "closed" can upset GTK's own teardown.
        let p = p.clone();
        glib::idle_add_local_full(glib::Priority::HIGH, move || {
            if p.parent().is_some() {
                p.unparent();
            }
            glib::ControlFlow::Break
        });
    });
    // The entry takes focus as the popover opens.
    let e = entry.downgrade();
    popover.connect_map(move |_| {
        if let Some(e) = e.upgrade() {
            e.grab_focus();
        }
    });
    popover
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_must_be_usable_and_free() {
        let others = vec!["status".to_string(), "Due".to_string()];
        assert_eq!(key_problem("owner", &others), None);
        assert_eq!(key_problem("  owner  ", &others), None);
        assert_eq!(key_problem("", &others).as_deref(), Some("Enter a name"));
        assert_eq!(key_problem("   ", &others).as_deref(), Some("Enter a name"));
        assert_eq!(
            key_problem("two\nlines", &others).as_deref(),
            Some("A property name can't have line breaks")
        );
        assert_eq!(
            key_problem("status", &others).as_deref(),
            Some("This name is already taken")
        );
        assert_eq!(
            key_problem("<<", &others).as_deref(),
            Some("This name can't be used for a property")
        );
        // Keys are exact: YAML tells these apart.
        assert_eq!(key_problem("due", &others), None);
    }
}
````

- [x] **Step 5: The block and its rows**

Replace `crates/burrow/src/properties/mod.rs` with:

````rust
//! The properties block in the note header (PROP-01, ED-24, boards A1, A2):
//! a note's front matter as rows, or a warning when it isn't valid (PROP-06).

pub mod display;
mod editors;
mod rename;
mod row;

use crate::app::context_menu::{menu_anchor, popup_menu};
use crate::i18n::gettext;
use burrow_core::frontmatter::edit::{self, EditError, NewValue, Splice};
use burrow_core::frontmatter::{Parsed, PropType, parse};
use editors::{Commit, Editor};
use relm4::gtk::{self, gio, glib, graphene, prelude::*};
use row::PropertyRow;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// What a row asks for. The block turns it into a splice against the note's
/// *current* text.
#[derive(Clone, Debug, PartialEq)]
pub enum PropEdit {
    Set {
        index: usize,
        key: String,
        value: NewValue,
    },
    Rename {
        index: usize,
        key: String,
        new_key: String,
    },
    Remove {
        index: usize,
        key: String,
    },
}

impl PropEdit {
    fn target(&self) -> (usize, &str) {
        match self {
            PropEdit::Set { index, key, .. }
            | PropEdit::Rename { index, key, .. }
            | PropEdit::Remove { index, key } => (*index, key),
        }
    }
}

/// Why an edit didn't go in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The note no longer has this property at this place.
    Stale,
    Core(EditError),
}

/// The splice for `edit` against `text`, the note as it is now. `Ok(None)`
/// when the note already says this (FILE-03).
pub fn splice_for(text: &str, edit: &PropEdit) -> Result<Option<Splice>, Refusal> {
    let Parsed::Block(block) = parse(text) else {
        return Err(Refusal::Stale);
    };
    let (index, key) = edit.target();
    if block.props.get(index).is_none_or(|p| p.key != key) {
        return Err(Refusal::Stale);
    }
    match edit {
        PropEdit::Set { value, .. } => edit::set_value(text, &block, index, value),
        PropEdit::Rename { new_key, .. } => edit::rename_key(text, &block, index, new_key),
        PropEdit::Remove { .. } => edit::remove(text, &block, index).map(Some),
    }
    .map_err(Refusal::Core)
}

/// What the toast says about a refused edit (§15, §20).
pub fn refusal_text(refusal: &Refusal, edit: &PropEdit) -> String {
    let rename = matches!(edit, PropEdit::Rename { .. });
    match refusal {
        Refusal::Stale => gettext("This property has changed, so the edit wasn't made"),
        Refusal::Core(EditError::KeyTaken) => gettext("This name is already taken"),
        Refusal::Core(EditError::BadInput) if rename => {
            gettext("This name can't be used for a property")
        }
        Refusal::Core(EditError::BadInput) => gettext("This value can't be written"),
        Refusal::Core(EditError::NotEditable) if rename => {
            gettext("Burrow can't rename this property. Use Show Markdown Syntax to change it.")
        }
        Refusal::Core(EditError::NotEditable) => {
            gettext("Burrow can't edit this value. Use Show Markdown Syntax to change it.")
        }
        Refusal::Core(EditError::Unsafe) => {
            gettext("Burrow couldn't make this edit safely, so the note wasn't changed")
        }
    }
}

type EditHandler = Rc<dyn Fn(PropEdit)>;
/// What a row menu item does to the row with this index and key.
type RowAction = fn(&PropertiesBlock, usize, String);
type NoticeHandler = Rc<dyn Fn(String)>;

struct Inner {
    root: gtk::Box,
    list: gtk::Box,
    invalid: gtk::Image,
    rows: RefCell<Vec<PropertyRow>>,
    /// What `show` was last given, to show again when the types change.
    parsed: RefCell<Parsed>,
    /// Show Markdown Syntax is on (ED-06).
    raw: Cell<bool>,
    /// False on a note Burrow won't change: values have no editors.
    editable: Cell<bool>,
    on_edit: RefCell<Option<EditHandler>>,
    on_notice: RefCell<Option<NoticeHandler>>,
    /// Takes focus when the last row with an editor goes (the note's title).
    title: RefCell<Option<glib::WeakRef<gtk::Widget>>>,
    /// The row menu or rename popover that's open.
    popover: RefCell<Option<gtk::Popover>>,
    /// Where keyboard focus was when the row menu opened: a popover on its
    /// own hands focus to its parent, and this block can't hold it.
    focus_before: RefCell<Option<glib::WeakRef<gtk::Widget>>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        // A popover can't outlive the widget it is parented to.
        if let Some(p) = self.popover.take()
            && p.parent().is_some()
        {
            p.unparent();
        }
    }
}

impl Inner {
    fn dismiss(&self) {
        let open = self.popover.take();
        if let Some(p) = open {
            p.popdown();
            if p.parent().is_some() {
                p.unparent();
            }
        }
    }

    fn forget_popover(&self, popover: &gtk::Popover) {
        let ours = self.popover.borrow().as_ref() == Some(popover);
        if ours {
            self.popover.take();
        }
    }

    /// Back to where focus was, unless another popover has it now. An entry
    /// keeps its cursor. False if there is nowhere to go back to.
    fn restore_focus(&self) -> bool {
        if self.popover.borrow().is_some() {
            return true;
        }
        let before = self.focus_before.take().and_then(|w| w.upgrade());
        let Some(w) = before.filter(|w| w.root().is_some()) else {
            return false;
        };
        match w.downcast_ref::<gtk::Text>() {
            Some(text) => {
                text.grab_focus_without_selecting();
            }
            None => {
                w.grab_focus();
            }
        }
        true
    }

    /// Focus the editor at `index`, the next one after it, the one before
    /// it, or the title.
    fn focus_near(&self, index: usize) {
        let target: Option<Editor> = {
            let rows = self.rows.borrow();
            let at = index.min(rows.len());
            let (before, after) = rows.split_at(at);
            after
                .iter()
                .chain(before.iter().rev())
                .find_map(|r| r.editor().cloned())
        };
        match target {
            Some(editor) => editor.grab(),
            None => {
                let title = self.title.borrow().as_ref().and_then(|t| t.upgrade());
                // Without selecting: one keystroke would replace the title.
                match title.as_ref().map(|t| (t, t.downcast_ref::<gtk::Entry>())) {
                    Some((_, Some(entry))) => {
                        entry.grab_focus_without_selecting();
                        entry.set_position(-1);
                    }
                    Some((title, None)) => {
                        title.grab_focus();
                    }
                    None => {}
                }
            }
        }
    }
}

/// What a row reaches the block through. Weak: the block owns its rows.
#[derive(Clone)]
pub(crate) struct Host(Weak<Inner>);

impl Host {
    fn edit(&self, edit: PropEdit) {
        let handler = self
            .0
            .upgrade()
            .and_then(|inner| inner.on_edit.borrow().clone());
        if let Some(f) = handler {
            f(edit);
        }
    }

    fn notice(&self, text: String) {
        let handler = self
            .0
            .upgrade()
            .and_then(|inner| inner.on_notice.borrow().clone());
        if let Some(f) = handler {
            f(text);
        }
    }

    /// PROP-01: `menu` over `row`, at the pointer or, from the keyboard, at
    /// the row's start.
    fn open_menu(&self, menu: gio::Menu, row: &gtk::Widget, at: Option<(f64, f64)>) {
        let Some(inner) = self.0.upgrade() else {
            return;
        };
        let root: &gtk::Widget = inner.root.upcast_ref();
        let anchor = match at {
            Some((x, y)) => row
                .compute_point(root, &graphene::Point::new(x as f32, y as f32))
                .map(|p| menu_anchor(p.x() as i32, p.y() as i32, 1)),
            None => row
                .compute_bounds(root)
                .map(|b| menu_anchor(b.x() as i32 + MENU_KEY_X, b.y() as i32, b.height() as i32)),
        };
        inner.dismiss();
        let focused = root.root().and_then(|r| r.focus());
        *inner.focus_before.borrow_mut() = focused.map(|w| w.downgrade());
        let host = self.clone();
        let popover = popup_menu(root, anchor, &menu, move |p| {
            if let Some(inner) = host.0.upgrade() {
                inner.forget_popover(p.upcast_ref());
                inner.restore_focus();
            }
        });
        *inner.popover.borrow_mut() = Some(popover.upcast());
    }
}

/// Where the rename popover points along the row: the start of the value
/// column.
const RENAME_ANCHOR_X: i32 = 148;

/// How far along the row a menu opened from the keyboard points.
const MENU_KEY_X: i32 = 48;

/// Cheap to clone; clones share one block.
#[derive(Clone)]
pub struct PropertiesBlock(Rc<Inner>);

/// A handle that doesn't keep the block alive, for the block's own handlers.
#[derive(Clone)]
pub struct WeakBlock(Weak<Inner>);

impl WeakBlock {
    pub fn upgrade(&self) -> Option<PropertiesBlock> {
        self.0.upgrade().map(PropertiesBlock)
    }
}

impl PropertiesBlock {
    pub fn new() -> Self {
        relm4::view! {
            root = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_visible: false,
                add_css_class: "properties-block",

                gtk::Separator {
                    set_orientation: gtk::Orientation::Horizontal,
                },
                #[name = "list"]
                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    add_css_class: "property-list",
                },
                #[name = "invalid"]
                gtk::Image {
                    set_icon_name: Some("dialog-warning-symbolic"),
                    set_halign: gtk::Align::Start,
                    set_visible: false,
                    add_css_class: "warning",
                    add_css_class: "property-invalid",
                },
            }
        }
        let message = gettext("This front matter isn't valid YAML, so it is shown as text.");
        invalid.set_tooltip_text(Some(&message));
        invalid.update_property(&[
            gtk::accessible::Property::Label(&gettext("Warning")),
            gtk::accessible::Property::Description(&message),
        ]);
        let block = Self(Rc::new(Inner {
            root,
            list,
            invalid,
            rows: RefCell::default(),
            parsed: RefCell::new(Parsed::None),
            raw: Cell::new(false),
            editable: Cell::new(true),
            on_edit: RefCell::default(),
            on_notice: RefCell::default(),
            title: RefCell::default(),
            popover: RefCell::default(),
            focus_before: RefCell::default(),
        }));
        block.install_actions();
        block
    }

    /// `prop.rename` and `prop.remove`, for the row menu. Their target is
    /// the row's index and key.
    fn install_actions(&self) {
        let group = gio::SimpleActionGroup::new();
        let target = glib::VariantTy::new("(iay)").expect("a valid variant type");
        let actions: [(&str, RowAction); 2] = [
            ("rename", PropertiesBlock::start_rename),
            ("remove", PropertiesBlock::remove_row),
        ];
        for (name, run) in actions {
            let action = gio::SimpleAction::new(name, Some(target));
            let weak = self.downgrade();
            action.connect_activate(move |_, arg| {
                let row = arg.and_then(|v| v.get::<(i32, Vec<u8>)>());
                let row = row.and_then(|(i, key)| Some((i, String::from_utf8(key).ok()?)));
                if let (Some(block), Some((index, key))) = (weak.upgrade(), row) {
                    run(&block, index as usize, key);
                }
            });
            group.add_action(&action);
        }
        self.0.root.insert_action_group("prop", Some(&group));
    }

    pub fn downgrade(&self) -> WeakBlock {
        WeakBlock(Rc::downgrade(&self.0))
    }

    /// Where the rows' edits go (one handler).
    pub fn connect_edit(&self, f: impl Fn(PropEdit) + 'static) {
        *self.0.on_edit.borrow_mut() = Some(Rc::new(f));
    }

    /// Where the rows' messages for a toast go (one handler).
    pub fn connect_notice(&self, f: impl Fn(String) + 'static) {
        *self.0.on_notice.borrow_mut() = Some(Rc::new(f));
    }

    /// The widget that takes focus when no row is left to (the note's title).
    pub fn set_title_widget(&self, title: &impl IsA<gtk::Widget>) {
        *self.0.title.borrow_mut() = Some(title.upcast_ref::<gtk::Widget>().downgrade());
    }

    /// Commit a field that's being edited. Called before the note is left,
    /// saved on quit, or switched away from.
    pub fn commit_pending(&self) {
        // Cloned out: a commit comes back here through `show`.
        let editors: Vec<Editor> = (self.0.rows.borrow().iter())
            .filter_map(|r| r.editor().cloned())
            .collect();
        for editor in editors {
            editor.commit(Commit::Leave);
        }
    }

    /// Read-only notes and notes the editor can't change show values without
    /// editors.
    pub fn set_editable(&self, editable: bool) {
        if self.0.editable.replace(editable) == editable {
            return;
        }
        // Every row is built again, with or without its editor.
        let rows = self.0.rows.take();
        let models = rows.iter().map(|r| r.model().clone()).collect();
        for row in &rows {
            self.0.list.remove(row.widget());
        }
        self.update_rows(models);
    }

    /// The edit of row `index` couldn't be written: its field shows that and
    /// keeps the text.
    pub fn mark_refused(&self, index: usize) {
        let editor = self
            .0
            .rows
            .borrow()
            .get(index)
            .and_then(|r| r.editor().cloned());
        if let Some(Editor::Field(field)) = editor {
            field.refused();
        }
    }

    /// Rename Property… (PROP-01): the popover on the row.
    fn start_rename(&self, index: usize, key: String) {
        let inner = &self.0;
        let (others, row) = {
            let rows = inner.rows.borrow();
            let Some(row) = rows.get(index).filter(|r| r.model().key == key) else {
                return;
            };
            let others = (rows.iter().enumerate())
                .filter(|(i, _)| *i != index)
                .map(|(_, r)| r.model().key.clone())
                .collect();
            (others, row.widget().clone())
        };
        inner.dismiss();
        let weak = self.downgrade();
        let old = key.clone();
        let commit = move |new_key: &str| {
            let Some(block) = weak.upgrade() else { return };
            if new_key != old {
                block.edit_and_focus(
                    PropEdit::Rename {
                        index,
                        key: old.clone(),
                        new_key: new_key.to_string(),
                    },
                    index,
                );
            }
        };
        let weak = self.downgrade();
        let popover = rename::build(rename::Init {
            key: display::shown_key(&key),
            others,
            commit: Box::new(commit),
            closed: Box::new(move |p| {
                if let Some(block) = weak.upgrade() {
                    block.0.forget_popover(p);
                    // Opened from a field's own context menu, focus was there.
                    if !block.0.restore_focus() {
                        block.0.focus_near(index);
                    }
                }
            }),
        });
        popover.set_parent(&inner.root);
        if let Some(b) = row.compute_bounds(&inner.root) {
            popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(
                b.x() as i32 + RENAME_ANCHOR_X,
                b.y() as i32,
                1,
                b.height() as i32,
            )));
        }
        *inner.popover.borrow_mut() = Some(popover.clone());
        popover.popup();
    }

    /// Remove Property (PROP-01): at once, one undo step, no dialog.
    fn remove_row(&self, index: usize, key: String) {
        self.edit_and_focus(PropEdit::Remove { index, key }, index);
    }

    /// Send `edit`, then put focus on the row now at `index`, once the menu
    /// or popover that asked has given it back.
    fn edit_and_focus(&self, edit: PropEdit, index: usize) {
        let handler = self.0.on_edit.borrow().clone();
        if let Some(f) = handler {
            f(edit);
        }
        let weak = self.downgrade();
        glib::idle_add_local_once(move || {
            if let Some(block) = weak.upgrade() {
                block.0.focus_near(index);
            }
        });
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.0.root.upcast_ref()
    }

    /// Show this note's front matter. A row whose model is unchanged keeps
    /// its widget.
    pub fn show(&self, parsed: &Parsed, types: &dyn Fn(&str) -> Option<PropType>) {
        *self.0.parsed.borrow_mut() = parsed.clone();
        self.update(types);
    }

    /// PROP-03: the vault's stored types changed.
    pub fn refresh(&self, types: &dyn Fn(&str) -> Option<PropType>) {
        self.update(types);
    }

    /// ED-06: Show Markdown Syntax hides the block.
    pub fn set_hidden_for_raw(&self, raw: bool) {
        self.0.raw.set(raw);
        self.update_visibility();
    }

    fn update(&self, types: &dyn Fn(&str) -> Option<PropType>) {
        let (models, invalid) = match &*self.0.parsed.borrow() {
            Parsed::Block(block) => (display::rows(block, types), false),
            Parsed::Invalid { .. } => (Vec::new(), true),
            Parsed::None => (Vec::new(), false),
        };
        self.update_rows(models);
        self.0.invalid.set_visible(invalid);
        self.update_visibility();
    }

    /// Replace only the rows that can't take their new model in place. A
    /// row that held the focus hands it on.
    fn update_rows(&self, models: Vec<display::RowModel>) {
        let list = &self.0.list;
        let host = Host(Rc::downgrade(&self.0));
        let host = self.0.editable.get().then_some(host);
        // Out of the cell, so no borrow is held across the GTK calls.
        let mut rows = self.0.rows.take();
        let count = models.len();
        let mut previous: Option<gtk::Box> = None;
        let mut refocus = None;
        for (i, model) in models.into_iter().enumerate() {
            if !rows.get_mut(i).is_some_and(|row| row.update(&model)) {
                let row = PropertyRow::new(model, host.as_ref());
                list.insert_child_after(row.widget(), previous.as_ref());
                match rows.get_mut(i) {
                    Some(old) => {
                        if old.has_focus() {
                            refocus = Some(i);
                        }
                        list.remove(old.widget());
                        *old = row;
                    }
                    None => rows.push(row),
                }
            }
            previous = Some(rows[i].widget().clone());
        }
        for row in rows.drain(count..) {
            if row.has_focus() {
                refocus = Some(count);
            }
            list.remove(row.widget());
        }
        *self.0.rows.borrow_mut() = rows;
        if let Some(index) = refocus {
            self.0.focus_near(index);
        }
    }

    fn update_visibility(&self) {
        let content = !self.0.rows.borrow().is_empty() || self.0.invalid.get_visible();
        self.0.root.set_visible(content && !self.0.raw.get());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(index: usize, key: &str, value: &str) -> PropEdit {
        PropEdit::Set {
            index,
            key: key.into(),
            value: NewValue::Text(value.into()),
        }
    }

    fn applied(text: &str, e: &PropEdit) -> String {
        edit::apply(text, &splice_for(text, e).unwrap().unwrap())
    }

    #[test]
    fn an_edit_changes_only_its_own_value() {
        let t = "---\na: 1 # why\nb: old # keep\n---\nBody\n";
        assert_eq!(
            applied(t, &set(1, "b", "new")),
            "---\na: 1 # why\nb: new # keep\n---\nBody\n"
        );
    }

    #[test]
    fn a_stale_key_is_refused() {
        let t = "---\na: 1\nb: 2\n---\n";
        assert_eq!(splice_for(t, &set(0, "b", "x")), Err(Refusal::Stale));
        assert_eq!(splice_for(t, &set(5, "a", "x")), Err(Refusal::Stale));
        let gone = PropEdit::Remove {
            index: 0,
            key: "z".into(),
        };
        assert_eq!(splice_for(t, &gone), Err(Refusal::Stale));
    }

    #[test]
    fn a_note_without_a_block_refuses_every_edit() {
        for t in ["Just text\n", "---\na: [\n---\n"] {
            assert_eq!(
                splice_for(t, &set(0, "a", "x")),
                Err(Refusal::Stale),
                "{t:?}"
            );
        }
    }

    #[test]
    fn saying_the_same_thing_is_no_edit() {
        let t = "---\na: old\n---\n";
        assert_eq!(splice_for(t, &set(0, "a", "old")), Ok(None));
    }

    #[test]
    fn core_refusals_come_through() {
        let t = "---\na:\n  b: 1\nc: 2\n---\n";
        assert_eq!(
            splice_for(t, &set(0, "a", "x")),
            Err(Refusal::Core(EditError::NotEditable))
        );
        let taken = PropEdit::Rename {
            index: 1,
            key: "c".into(),
            new_key: "a".into(),
        };
        assert_eq!(
            splice_for(t, &taken),
            Err(Refusal::Core(EditError::KeyTaken))
        );
    }

    #[test]
    fn rename_and_remove_work_on_read_only_rows() {
        let t = "---\na:\n  b: 1\nc: 2\n---\n";
        let rename = PropEdit::Rename {
            index: 0,
            key: "a".into(),
            new_key: "z".into(),
        };
        assert_eq!(applied(t, &rename), "---\nz:\n  b: 1\nc: 2\n---\n");
        let remove = PropEdit::Remove {
            index: 0,
            key: "a".into(),
        };
        assert_eq!(applied(t, &remove), "---\nc: 2\n---\n");
    }
}
````

Replace `crates/burrow/src/properties/row.rs` with:

````rust
//! One row of the properties block (PROP-01, PROP-02, board A1): the type's
//! icon, the key, then the value. The value sits in a slot of its own, where
//! an editor per type takes the label's place.

use super::Host;
use super::display::{self, RowModel, RowState, Shown};
use super::editors::{CheckField, Editor, EditorKind, TextField, ValueStop, editor_kind};
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::PropType;
use relm4::adw;
use relm4::gtk::{self, gdk, gio, glib, pango, prelude::*};

/// Where the value column starts, measured on A1.
const KEY_COLUMN: i32 = 148;

/// PROP-02's icon for a type. Aliases are a list.
fn icon_name(ty: PropType) -> &'static str {
    match ty {
        PropType::Text => "burrow-prop-text-symbolic",
        PropType::List | PropType::Aliases => "burrow-prop-list-symbolic",
        PropType::Number => "burrow-prop-number-symbolic",
        PropType::Checkbox => "burrow-prop-checkbox-symbolic",
        PropType::Date => "burrow-prop-date-symbolic",
        PropType::DateTime => "burrow-prop-datetime-symbolic",
        PropType::Tags => "burrow-prop-tags-symbolic",
    }
}

/// The type's name, as the mismatch tooltip says it.
fn type_name(ty: PropType) -> String {
    match ty {
        PropType::Text => gettext("Text"),
        PropType::List => gettext("List"),
        PropType::Number => gettext("Number"),
        PropType::Checkbox => gettext("Checkbox"),
        PropType::Date => gettext("Date"),
        PropType::DateTime => gettext("Date & Time"),
        PropType::Tags => gettext("Tags"),
        PropType::Aliases => gettext("Aliases"),
    }
}

/// PROP-02: the locale's medium date. UTC only carries the fields: a date in
/// a file has no time zone, so nothing may shift it.
fn medium_date(year: i32, month: u32, day: u32) -> Option<String> {
    let date = glib::DateTime::from_utc(year, month as i32, day as i32, 0, 0, 0.0).ok()?;
    // Translators: a date as GLib's g_date_time_format writes it, "14 Nov 2026".
    let format = gettext("%-e %b %Y");
    date.format(&format).ok().map(String::from)
}

/// Whether this locale writes times on a 12-hour clock.
fn locale_twelve_hour() -> bool {
    glib::DateTime::from_utc(2026, 1, 1, 13, 0, 0.0)
        .and_then(|t| t.format("%X"))
        .is_ok_and(|t| display::twelve_hour_clock(&t))
}

/// PROP-02: the locale's medium date and short time.
fn medium_date_time(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Option<String> {
    let date = glib::DateTime::from_utc(
        year,
        month as i32,
        day as i32,
        hour as i32,
        minute as i32,
        0.0,
    )
    .ok()?;
    let time = date
        .format(display::short_time_format(locale_twelve_hour()))
        .ok()?;
    let day = medium_date(year, month, day)?;
    // Translators: a date and a time, "14 Nov 2026, 09:30".
    Some(gettext_f(
        "{date}, {time}",
        &[("date", &day), ("time", &time)],
    ))
}

/// What a value says, as text.
fn value_text(shown: &Shown) -> String {
    match shown {
        Shown::Empty => String::new(),
        Shown::Text(s) | Shown::Number(s) => s.clone(),
        Shown::Check(true) => gettext("Checked"),
        Shown::Check(false) => gettext("Not checked"),
        Shown::Date(s) => display::date_text(s, &medium_date),
        Shown::DateTime(s) => display::date_time_text(s, &medium_date_time),
        Shown::Chips(items) => items.join(", "),
    }
}

/// A value as plain text, wrapping rather than widening the header.
fn text_label(text: &str) -> gtk::Label {
    relm4::view! {
        label = gtk::Label {
            set_label: text,
            set_xalign: 0.0,
            // Filling the column makes a long value wrap at its full width,
            // not at GTK's guess for a wrapping label's natural width.
            set_hexpand: true,
            set_wrap: true,
            set_wrap_mode: pango::WrapMode::WordChar,
            add_css_class: "property-text",
        }
    }
    label
}

/// PROP-02: lists and tags as chips.
fn chips(items: &[String]) -> adw::WrapBox {
    relm4::view! {
        wrap = adw::WrapBox {
            set_child_spacing: 6,
            set_line_spacing: 6,
            set_hexpand: true,
            add_css_class: "property-chips",
        }
    }
    for item in items {
        relm4::view! {
            chip = gtk::Label {
                set_label: item,
                set_ellipsize: pango::EllipsizeMode::End,
                add_css_class: "property-chip",
            }
        }
        wrap.append(&chip);
    }
    wrap
}

/// PROP-02: a checkbox on a note that can't be edited.
fn checkbox(active: bool) -> gtk::CheckButton {
    relm4::view! {
        check = gtk::CheckButton {
            set_active: active,
            set_sensitive: false,
            set_halign: gtk::Align::Start,
            set_valign: gtk::Align::Center,
        }
    }
    check
}

/// The widget for a value that fits its type. An empty checkbox is unchecked.
fn value_widget(ty: PropType, shown: &Shown) -> gtk::Widget {
    match shown {
        Shown::Check(on) => checkbox(*on).upcast(),
        Shown::Empty if ty == PropType::Checkbox => checkbox(false).upcast(),
        Shown::Chips(items) => chips(items).upcast(),
        other => text_label(&value_text(other)).upcast(),
    }
}

/// PROP-02: the warning beside a value that doesn't fit its type.
fn warning_icon() -> gtk::Image {
    relm4::view! {
        icon = gtk::Image {
            set_icon_name: Some("dialog-warning-symbolic"),
            set_valign: gtk::Align::Center,
            add_css_class: "warning",
        }
    }
    icon
}

/// What a row says about its value: the text a screen reader hears, and the
/// tooltip and description for a value with something to explain.
fn describe(model: &RowModel) -> (String, Option<String>) {
    match &model.state {
        RowState::Value(shown) => (value_text(shown), None),
        RowState::Mismatch { raw, expected, .. } => (
            raw.clone(),
            Some(gettext_f(
                "Doesn't match the type {type}",
                &[("type", &type_name(*expected))],
            )),
        ),
        RowState::ReadOnly { raw } => (
            raw.clone(),
            Some(gettext(
                "Burrow can't edit this value. Use Show Markdown Syntax to change it.",
            )),
        ),
    }
}

/// PROP-01: the row menu. Each item carries the row's index and key, the key
/// as bytes because a string variant can't hold an escaped NUL.
fn row_menu(index: usize, key: &str) -> gio::Menu {
    let target = (index as i32, key.as_bytes().to_vec()).to_variant();
    let menu = gio::Menu::new();
    for (label, action) in [
        (gettext("Rename Property…"), "prop.rename"),
        (gettext("Remove Property"), "prop.remove"),
    ] {
        let item = gio::MenuItem::new(Some(&label), None);
        item.set_action_and_target_value(Some(action), Some(&target));
        menu.append_item(&item);
    }
    menu
}

pub struct PropertyRow {
    root: gtk::Box,
    icon: gtk::Image,
    slot: gtk::Box,
    warning: gtk::Image,
    editor: Option<Editor>,
    model: RowModel,
}

impl PropertyRow {
    /// `host` is `None` on a note that can't be edited: values are shown
    /// without editors, and the row has no menu.
    pub fn new(model: RowModel, host: Option<&Host>) -> Self {
        relm4::view! {
            root = gtk::Box::builder().accessible_role(gtk::AccessibleRole::Group).build() {
                add_css_class: "property-row",

                gtk::Box {
                    add_css_class: "property-key",
                    set_size_request: (KEY_COLUMN, -1),
                    // Exactly the column, however long the key is.
                    set_hexpand: false,
                    set_valign: gtk::Align::Start,
                    set_spacing: 8,

                    #[name = "icon"]
                    gtk::Image {
                        set_icon_name: Some(icon_name(model.ty)),
                        set_valign: gtk::Align::Center,
                    },
                    gtk::Label {
                        set_label: &model.label,
                        // A long key ellipsizes: the whole key is here.
                        set_tooltip_text: Some(&display::shown_key(&model.key)),
                        set_xalign: 0.0,
                        set_hexpand: true,
                        set_valign: gtk::Align::Center,
                        set_ellipsize: pango::EllipsizeMode::End,
                        set_max_width_chars: 1,
                    },
                },
                #[name = "slot"]
                gtk::Box {
                    add_css_class: "property-value",
                    set_hexpand: true,
                    set_valign: gtk::Align::Center,
                    set_spacing: 6,
                },
            }
        }
        let warning = warning_icon();
        let mut editor = host.and_then(|host| match editor_kind(&model) {
            EditorKind::Field(mode, value) => {
                let menu = row_menu(model.index, &model.key);
                let field = TextField::new(&model, mode, &value, &menu, host.clone());
                slot.append(field.widget());
                Some(Editor::Field(field))
            }
            EditorKind::Check(on) => {
                let check = CheckField::new(&model, on, host.clone());
                slot.append(check.widget());
                Some(Editor::Check(check))
            }
            EditorKind::None => None,
        });
        if editor.is_none() {
            let shown: gtk::Widget = match &model.state {
                RowState::Value(shown) => value_widget(model.ty, shown),
                RowState::Mismatch { raw, .. } => {
                    // Short of the column, so the warning sits beside the text.
                    let label = text_label(raw);
                    label.set_hexpand(false);
                    label.upcast()
                }
                RowState::ReadOnly { raw } => {
                    let label = text_label(raw);
                    label.add_css_class("dim-label");
                    label.upcast()
                }
            };
            if host.is_some() {
                let stop = ValueStop::new(&shown);
                stop.set_hexpand(shown.hexpands());
                slot.append(&stop);
                editor = Some(Editor::Stop(stop));
            } else {
                slot.append(&shown);
            }
        }
        slot.append(&warning);
        if let Some(host) = host {
            connect_menu(&root, &model, host);
        }
        let row = Self {
            root,
            icon,
            slot,
            warning,
            editor,
            model,
        };
        row.show_state();
        row
    }

    /// The warning, the tooltip and what the row reads as, from the model.
    fn show_state(&self) {
        let model = &self.model;
        let mismatch = matches!(model.state, RowState::Mismatch { .. });
        self.warning.set_visible(mismatch);
        // Short of the column, so the warning sits beside the text.
        if let Some(Editor::Field(field)) = &self.editor {
            field.widget().set_hexpand(!mismatch);
        }
        let (spoken, note) = describe(model);
        self.slot.set_tooltip_text(note.as_deref());
        // Each row reads as its key and value, and a warning as its
        // description.
        let name = if spoken.is_empty() {
            model.label.clone()
        } else {
            gettext_f(
                "{key}: {value}",
                &[("key", &model.label), ("value", &spoken)],
            )
        };
        let description = note.as_deref().unwrap_or("");
        self.root.update_property(&[
            gtk::accessible::Property::Label(&name),
            gtk::accessible::Property::Description(description),
        ]);
        if let Some(Editor::Stop(stop)) = &self.editor {
            stop.update_property(&[
                gtk::accessible::Property::Label(&name),
                gtk::accessible::Property::Description(description),
            ]);
        }
    }

    /// Take `model` without replacing the widgets, so a field being edited
    /// keeps its focus and cursor. False if the row must be rebuilt.
    pub fn update(&mut self, model: &RowModel) -> bool {
        if self.model == *model {
            return true;
        }
        if self.model.key != model.key || self.model.index != model.index {
            return false;
        }
        match (&self.editor, editor_kind(model)) {
            (Some(Editor::Field(field)), EditorKind::Field(mode, value)) => {
                field.set_value(mode, &value);
            }
            (Some(Editor::Check(check)), EditorKind::Check(on)) => check.set_value(on),
            _ => return false,
        }
        self.icon.set_icon_name(Some(icon_name(model.ty)));
        self.model = model.clone();
        self.show_state();
        true
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn model(&self) -> &RowModel {
        &self.model
    }

    pub fn editor(&self) -> Option<&Editor> {
        self.editor.as_ref()
    }

    /// Whether keyboard focus is in this row.
    pub fn has_focus(&self) -> bool {
        self.root
            .state_flags()
            .contains(gtk::StateFlags::FOCUS_WITHIN)
    }
}

/// PROP-01: right-click, the Menu key or Shift+F10 opens the row's menu. A
/// text field has GTK's own context menu, with the row's items added to it
/// (§20), so both are left to the field there.
fn connect_menu(root: &gtk::Box, model: &RowModel, host: &Host) {
    let (index, key) = (model.index, model.key.clone());
    let click = gtk::GestureClick::new();
    click.set_button(gdk::BUTTON_SECONDARY);
    let (h, k) = (host.clone(), key.clone());
    click.connect_pressed(move |gesture, _, x, y| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        if let Some(row) = gesture.widget() {
            h.open_menu(row_menu(index, &k), &row, Some((x, y)));
        }
    });
    root.add_controller(click);
    let keys = gtk::EventControllerKey::new();
    let host = host.clone();
    keys.connect_key_pressed(move |ctl, pressed, _, mods| {
        // Caps Lock and Num Lock don't count as modifiers.
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        let menu_key = pressed == gdk::Key::Menu
            || (pressed == gdk::Key::F10 && mods == gdk::ModifierType::SHIFT_MASK);
        if !menu_key {
            return glib::Propagation::Proceed;
        }
        if let Some(row) = ctl.widget() {
            host.open_menu(row_menu(index, &key), &row, None);
        }
        glib::Propagation::Stop
    });
    root.add_controller(keys);
}
````

Apply this diff to `display.rs` and `style.css`:

````diff
diff --git a/crates/burrow/src/properties/display.rs b/crates/burrow/src/properties/display.rs
index ac63634..c498131 100644
--- a/crates/burrow/src/properties/display.rs
+++ b/crates/burrow/src/properties/display.rs
@@ -24,6 +24,9 @@ pub enum RowState {
     Mismatch {
         raw: String,
         expected: PropType,
+        /// A scalar can be edited as raw text. A list can't: what is typed
+        /// would replace the list with one string.
+        editable: bool,
     },
     /// PROP-05: raw text, tooltip pointing to Show Markdown Syntax.
     ReadOnly {
@@ -46,6 +49,7 @@ pub enum Shown {
 
 /// PROP-01: only the first character is uppercased; the rest stay as stored.
 pub fn label(key: &str) -> String {
+    let key = shown_key(key);
     let mut chars = key.chars();
     match chars.next() {
         Some(first) => first.to_uppercase().chain(chars).collect(),
@@ -53,6 +57,11 @@ pub fn label(key: &str) -> String {
     }
 }
 
+/// A key as a widget can hold it: an escaped NUL would end the string in GTK.
+pub fn shown_key(key: &str) -> String {
+    key.replace('\0', "\u{fffd}")
+}
+
 /// The block's rows, in file order. `types` answers with a key's stored type
 /// (PROP-03).
 pub fn rows(block: &Block, types: &dyn Fn(&str) -> Option<PropType>) -> Vec<RowModel> {
@@ -85,6 +94,7 @@ fn state(prop: &Prop, ty: PropType) -> RowState {
         return RowState::Mismatch {
             raw: prop.raw.clone(),
             expected: ty,
+            editable: !matches!(prop.value, Value::List { .. }),
         };
     }
     RowState::Value(shown(prop, ty))
@@ -204,6 +214,12 @@ mod tests {
         assert_eq!(label(""), "");
     }
 
+    #[test]
+    fn a_key_holding_nul_can_be_shown() {
+        assert_eq!(shown_key("a\0b"), "a\u{fffd}b");
+        assert_eq!(label("a\0b"), "A\u{fffd}b");
+    }
+
     #[test]
     fn the_stored_key_is_unchanged() {
         let row = one("ordered parts: true\n", &none);
@@ -315,6 +331,7 @@ mod tests {
             RowState::Mismatch {
                 raw: "\"soon\"".into(),
                 expected: PropType::Date,
+                editable: true,
             }
         );
         let row = one("n: [1, 2]\n", &|_| Some(PropType::Number));
@@ -323,6 +340,7 @@ mod tests {
             RowState::Mismatch {
                 raw: "[1, 2]".into(),
                 expected: PropType::Number,
+                editable: false,
             }
         );
         // A special key has a type too.
@@ -332,6 +350,7 @@ mod tests {
             RowState::Mismatch {
                 raw: "5".into(),
                 expected: PropType::Tags,
+                editable: true,
             }
         );
     }
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index 57d9fc3..61b2f7a 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -29,6 +29,38 @@ textview.burrow-editor > text > selection {
 .property-key { min-height: 36px; color: rgb(from @view_fg_color r g b / 0.6); }
 .property-value { min-height: 36px; }
 .property-text { padding: 8px 0; font-size: 14.5px; }
+/* A value's entry lies over its label (PROP-02). At rest only the label shows,
+   so a row reads as A1. Hover and focus draw the frame outside the text with a
+   shadow and an outline, which take no room, so nothing moves. */
+.property-field > label.property-text { min-height: 20px; }
+.property-field.editing > label.property-text { opacity: 0; }
+entry.property-entry {
+  min-height: 20px;
+  margin-top: 8px;
+  padding: 0;
+  border-radius: 4px;
+  background: none;
+  font-size: 14.5px;
+}
+entry.property-entry > text { min-height: 20px; }
+entry.property-entry:not(:focus-within) > text { color: transparent; }
+entry.property-entry:hover {
+  background-color: alpha(currentColor, 0.07);
+  box-shadow: 0 0 0 4px alpha(currentColor, 0.07);
+}
+entry.property-entry:focus-within {
+  background-color: alpha(currentColor, 0.07);
+  box-shadow: 0 0 0 4px alpha(currentColor, 0.07);
+  outline: 2px solid alpha(@accent_color, 0.5);
+  outline-offset: 3px;
+}
+entry.property-entry.error:focus-within { outline-color: alpha(@error_color, 0.5); }
+/* A value that can't be edited here is still a keyboard stop (§20). */
+.property-stop { border-radius: 4px; }
+.property-stop:focus-visible {
+  outline: 2px solid alpha(@accent_color, 0.5);
+  outline-offset: 2px;
+}
 .property-chips { padding: 5px 0; }
 .property-chip {
   min-height: 18px;
@@ -152,7 +184,8 @@ button.flat > label.vault-action { font-weight: normal; }
 }
 
 /* The folder name popover (NAV-02): the error line under the entry. */
-popover.folder-name label.error {
+popover.folder-name label.error,
+popover.property-rename label.error {
   color: @error_color;
   font-size: 12px;
 }
````

- [x] **Step 6: The pane, the window, the decision log and the pot**

Apply this diff:

````diff
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index 0d627fb..34fa01f 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -934,7 +934,7 @@ impl Component for NoteWindow {
             WinMsg::Forward => self.step_history(false, &sender),
             WinMsg::ToggleSidebar => self.set_sidebar_shown(!self.sidebar_shown, root),
             WinMsg::Edited => self.restart_autosave(&sender),
-            WinMsg::Autosave => self.save_current(),
+            WinMsg::Autosave => self.save_shown(Pane::autosave),
             WinMsg::RetrySave => {
                 // The toast is being dismissed by its own button: drop it
                 // here, so a second failure always shows a fresh one.
@@ -1306,6 +1306,11 @@ impl NoteWindow {
     /// FILE-02: save the shown note now, and show or clear the failed-save
     /// toast (FILE-04).
     fn save_current(&mut self) {
+        self.save_shown(Pane::save);
+    }
+
+    /// Save the shown note with `save`, and settle the failed-save toast.
+    fn save_shown(&mut self, save: fn(&mut Pane, &Vault) -> SaveOutcome) {
         // The timer is spent or no longer needed.
         if let Some(id) = self.autosave.take() {
             id.remove();
@@ -1314,7 +1319,7 @@ impl NoteWindow {
             .shown
             .borrow_mut()
             .as_mut()
-            .map(|p| (p.name(), p.save(&self.vault)));
+            .map(|p| (p.name(), save(p, &self.vault)));
         match outcome {
             Some((name, SaveOutcome::Failed)) => self.show_save_failed(&name),
             Some((_, SaveOutcome::Saved | SaveOutcome::Clean)) => self.clear_save_toast(),
@@ -2296,6 +2301,7 @@ impl NoteWindow {
         let s3 = s.clone();
         let serial = self.serial.wrapping_add(1);
         let s4 = s.clone();
+        let s5 = s.clone();
         let pane = match Pane::open(
             &self.vault,
             &rel,
@@ -2309,6 +2315,9 @@ impl NoteWindow {
             move |a| {
                 s3.send(WinMsg::Notice(serial, a)).ok();
             },
+            move |text| {
+                s5.send(WinMsg::Toast(text)).ok();
+            },
         ) {
             Ok(p) => p,
             Err(e) => {
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index cbf5aea..d1860cb 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -19,8 +19,9 @@ use crate::editor::images::Located;
 use crate::editor::links::{Follow, LinkState};
 use crate::i18n::gettext;
 use crate::note_header::{NoteHeader, TitleEvent};
-use crate::properties::PropertiesBlock;
+use crate::properties::{self, PropEdit, PropertiesBlock, Refusal};
 use burrow_core::doc::{DiskStep, NoteDoc, Opened, ReadOnly, SaveStep, open_note};
+use burrow_core::frontmatter::edit::EditError;
 use burrow_core::frontmatter::{self, PropType};
 use burrow_core::fs::{ContentHash, LineEnding, content_hash, write_note};
 use burrow_core::links::ImageTarget;
@@ -317,6 +318,21 @@ fn stored_type(vault: &WeakVault, key: &str) -> Option<PropType> {
     vault.upgrade()?.property_type(key)
 }
 
+/// PROP-05, §20: put a row's edit into the buffer as one undo step, computed
+/// against the text as it is now. An edit that changes nothing is no step at
+/// all (FILE-03).
+fn apply_property_edit(editor: &LiveEditor, edit: &PropEdit) -> Result<(), Refusal> {
+    let text = editor.text();
+    let Some(splice) = properties::splice_for(&text, edit)? else {
+        return Ok(());
+    };
+    if editor.apply_edits(&text, &[(splice.range, splice.text)]) {
+        Ok(())
+    } else {
+        Err(Refusal::Stale)
+    }
+}
+
 /// The pane's start, for the developer trace (`BURROW_TRACE_OPEN=1`).
 fn trace_open() -> bool {
     std::env::var_os("BURROW_TRACE_OPEN").is_some()
@@ -337,7 +353,8 @@ impl Pane {
     /// `Err` if the file can't be read; the caller keeps what it had.
     /// `on_edit` runs after every edit the user makes (the autosave timer);
     /// `on_title` gets what the title field asks for (NOTE-01); `on_notice`
-    /// gets the disk banner's buttons (VLT-08).
+    /// gets the disk banner's buttons (VLT-08); `on_toast` shows a message
+    /// about a property edit.
     pub fn open(
         vault: &Vault,
         rel: &Path,
@@ -345,6 +362,7 @@ impl Pane {
         on_edit: impl Fn() + 'static,
         on_title: impl Fn(TitleEvent) + 'static,
         on_notice: impl Fn(NoticeAction) + 'static,
+        on_toast: impl Fn(String) + 'static,
     ) -> io::Result<Pane> {
         let t0 = Instant::now();
         let full = vault.root().join(rel);
@@ -411,6 +429,27 @@ impl Pane {
                 block.show(parsed, &|key| stored_type(&w, key));
                 margin.sync_top_margin();
             });
+            properties.set_title_widget(header.title());
+            properties.set_editable(opened.read_only.is_none());
+            let on_toast: Rc<dyn Fn(String)> = Rc::new(on_toast);
+            let toast = on_toast.clone();
+            properties.connect_notice(move |text| toast(text));
+            // Weak: the editor's handler above holds the block.
+            let (ed, block, l) = (editor.downgrade(), properties.downgrade(), loaded.clone());
+            properties.connect_edit(move |edit| {
+                let Some(ed) = ed.upgrade().filter(|_| l.get()) else {
+                    return;
+                };
+                if let Err(refusal) = apply_property_edit(&ed, &edit) {
+                    on_toast(properties::refusal_text(&refusal, &edit));
+                    if let (Refusal::Core(EditError::BadInput), PropEdit::Set { index, .. }) =
+                        (refusal, &edit)
+                        && let Some(block) = block.upgrade()
+                    {
+                        block.mark_refused(*index);
+                    }
+                }
+            });
         }
         if probe::requested().is_some() {
             // The leak probe (BURROW_LEAK_PROBE): weak handles on what must die.
@@ -713,6 +752,7 @@ impl Pane {
                 // The file may have become, or stopped being, one Burrow
                 // won't edit.
                 e.view().set_editable(opened.read_only.is_none());
+                self.properties.set_editable(opened.read_only.is_none());
             }
             Body::Plain(v) => v.buffer().set_text(&opened.text),
         }
@@ -743,11 +783,18 @@ impl Pane {
             }
         };
         // A discarded pane holds text the user gave up: it has no edits.
-        let step = if self.discarded {
+        let mut step = if self.discarded {
             DiskStep::Reload
         } else {
             self.doc.borrow().on_disk(Some(opened.hash))
         };
+        // A value still being typed is an unsaved edit: it goes into the
+        // buffer, and the conflict banner decides (FILE-02), rather than a
+        // reload taking the field's row away.
+        if matches!(step, DiskStep::Reload) && !self.discarded {
+            self.properties.commit_pending();
+            step = self.doc.borrow().on_disk(Some(opened.hash));
+        }
         match step {
             DiskStep::Ignore => {
                 // The file is what this pane last saved or read: a change
@@ -787,6 +834,8 @@ impl Pane {
     /// the replaced text back, as a new edit). False if the file couldn't be
     /// read (gone: the deleted banner replaces this one).
     pub fn reload_undoable(&mut self) -> bool {
+        // A value still being typed goes into the step Ctrl+Z brings back.
+        self.properties.commit_pending();
         match open_note(&self.full) {
             Ok(opened) => {
                 self.reload_with(opened, Reload::Undoable);
@@ -815,8 +864,19 @@ impl Pane {
 
     /// FILE-02: save if the note changed. Checks the file against the last
     /// version this pane read or wrote immediately before writing, and never
-    /// writes an unchanged note (FILE-03).
+    /// writes an unchanged note (FILE-03). A property value still being
+    /// typed is committed first (§20): this is the save before a note is
+    /// left, a window closes or the app quits.
     pub fn save(&mut self, vault: &Vault) -> SaveOutcome {
+        if !self.discarded {
+            self.properties.commit_pending();
+        }
+        self.autosave(vault)
+    }
+
+    /// FILE-02's timer: saves the buffer. A property value being typed stays
+    /// in its field, because only Enter or leaving the field commits it (§20).
+    pub fn autosave(&mut self, vault: &Vault) -> SaveOutcome {
         if self.discarded {
             return SaveOutcome::Clean;
         }
@@ -873,6 +933,7 @@ impl Pane {
         if !self.loaded.get() {
             return SaveOutcome::Clean;
         }
+        self.properties.commit_pending();
         if let Some(held) = self.hold(vault) {
             return held;
         }
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 2c9a9f6..3f5e81d 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -1824,6 +1824,42 @@ with rabbit ears, in `design/icon/`).
   is inside it.** ED-05's hiding applies only once the cursor has left the
   block, and validity is never judged again in the middle of an action, so a
   keystroke that makes the block valid can't send the next one into the body.
+- **Refused property edits say why in a toast, and the note isn't touched**
+  (PROP-05, §15):
+  - The note changed under the row: "This property has changed, so the edit
+    wasn't made".
+  - A value Burrow can't edit: "Burrow can't edit this value. Use Show Markdown
+    Syntax to change it."
+  - A key it can't rename: "Burrow can't rename this property. Use Show
+    Markdown Syntax to change it."
+  - An edit that fails the safety check: "Burrow couldn't make this edit
+    safely, so the note wasn't changed".
+  - An invalid number when focus leaves: "“{value}” isn't a number, so {key}
+    keeps its value".
+- **A read-only value's key can be renamed** (PROP-01), because only the key's
+  bytes change. A key given twice and a complex key can't be: which entry the
+  name means isn't clear.
+- **A value that doesn't fit its type is edited as the file writes it,** so
+  quotes are read as YAML's, and `true` or `12` become a boolean or a number. A
+  list that doesn't fit stays display-only: typing over it would replace the
+  list with one string.
+- **The autosave timer doesn't commit a value being typed.** Only Enter, focus
+  leaving, or leaving the note does, so a pause while typing adds no undo step.
+- **A value being typed when the file changes outside Burrow counts as an
+  unsaved edit.** It goes into the buffer and FILE-02's conflict banner decides.
+- **A value holding an escaped NUL or line break is read-only** (PROP-05,
+  FILE-03). It shows as written and is edited in Show Markdown Syntax. A list
+  holding such an item is read-only too, and a key holding one is a complex key.
+- **A field commits only after the user has changed its text,** so leaving a
+  note never writes a row nobody touched (FILE-03).
+- **`<<` can't be a property name.** YAML 1.1 readers take it as a merge.
+- **Right-clicking in a text field keeps GTK's Cut, Copy and Paste** (PROP-01).
+  Rename Property… and Remove Property are a section of the same menu.
+  Right-clicking a row's icon, key or empty part opens the row menu.
+- **Read-only and display-only values are keyboard stops** (PROP-01, ED-24).
+  This replaces skipping them. Tab lands on the value, which reads its key,
+  value and why it can't be edited, and the Menu key and Shift+F10 open the row
+  menu there.
 
 ## 21. Revision history
 
diff --git a/po/POTFILES b/po/POTFILES
index 127e348..522549c 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -18,3 +18,5 @@ crates/burrow/src/app/context_menu.rs
 crates/burrow/src/app/vault/trashing.rs
 crates/burrow/src/properties/mod.rs
 crates/burrow/src/properties/row.rs
+crates/burrow/src/properties/rename.rs
+crates/burrow/src/properties/editors.rs
````

Then regenerate the pot:

````sh
tools/i18n/update-pot.sh
````

Expected: `po/burrow.pot: 144 entries (including the header)`.

- [x] **Step 7: Verify**

````sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
export BURROW_XVFB_CONTAINER=burrow-m5-draft
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md
BURROW_APP_ENV="BURROW_LEAK_PROBE=6" tools/xvfb/app.sh leak "wait 14" target/sample-vault; grep 'LEAK PROBE' shots/leak.log
tools/xvfb/down.sh
````

Expected:
- 869 tests pass, and clippy and fmt are clean.
- Fidelity on r1: 142 PASS, 0 FAIL.
- The leak probe says `alive: 0` for every object, and PASS.

**The vault.** Drive the real app on a vault holding `Props.md`, `Remove.md`, `Only.md`, `Other.md` and a non-UTF-8 `Bad.md`. After each action, compare the note's file with its original using `sh diff`, or `sh cmp`.

**Value edits:**

| Action | The file must show | Screenshot must show |
|---|---|---|
| Edit a text value that has a comment after it, then click the body | Only the value changes, and the comment stays | `c1-left`: no frame at rest, nothing moved |
| Type `abc` in a number field and press Enter | Unchanged | `c2-invalid`: the field in its error style |
| Type `nope` in a number field and click the body | Unchanged | `c4-toast`: the toast, and the old value back |
| Esc while editing | Unchanged | `c5-esc`: the old value, focus kept |
| Caps Lock on, type `x`, Esc, click the body | Unchanged | none |
| Click a checkbox | `true` becomes `false` | `c6-check` |
| Ctrl+Z three times in the body | Identical to the original | `c8-undo3`: the rows show the old values |

**Untouched values** (run in a debug build and in a release build, `BURROW_PROFILE=release`). Open and leave a note holding these, then quit with Ctrl+Q:
- `"a\0b"`, `"a\nb"` and `"a\tb"`
- a list item `"y\0z"`
- a key `"k\0ey"`.

The file must stay identical, checked with `cmp`. `c1-open` must show those values dimmed and raw, with only `\t` editable.

**Focus:**

| Action | The file must show | Screenshot must show |
|---|---|---|
| Tab from the title | Unchanged | `t2-tab5`: each value in order, including date, list and read-only values (the ring is on Due), then the body |
| Ctrl+Shift+Tab from the body, then Shift+Tab | Unchanged | `m-rb`: back up to the title |
| Menu key on a read-only value, then Esc | Unchanged | `f7-stopmenu`: the row menu; `f8-back`: focus back on the value |

**Menus, rename and remove:**

| Action | The file must show | Screenshot must show |
|---|---|---|
| Right-click in a field, then on a row's icon | Unchanged | `f1-field`: GTK's menu plus Rename Property… and Remove Property; `f2-icon`: the row menu |
| Remove Property from a field's menu, then Ctrl+Z in the body | The line goes, then comes back | `g4-removed` |
| Remove the middle, first, last and only property | Only that line goes, and the whole block with the last one | `rm-after`, `r3-last`, `r3-only`: focus on the next row, then on the title |
| Remove the only property, then type `Z` | `Z` is added at the end of the title, which wasn't selected | `f12-only` |
| Rename with an empty or a taken name | Unchanged | `n-empty`, `p5-taken`: the inline error |
| Rename | Only the key changes | `n-done` |

**Leaving and outside changes:**

| Action | The file must show | Screenshot must show |
|---|---|---|
| Switch notes with a field uncommitted | The value is saved | `s1-back` |
| Quit with Ctrl+Q and a field uncommitted | The value is saved | none |
| Wait 3 s with a field uncommitted | Not written | none |
| Change the file outside Burrow with a field uncommitted | The outside text stays on disk | `s4-banner`: the conflict banner, and the field keeps its text |
| Open the non-UTF-8 note | Unchanged | `m-r2`: no editors and no row menu |

- [x] **Step 8: Commit**

````sh
git add -A crates docs po
git commit -m "feat(app): edit, rename and remove properties (PROP-01, PROP-02, PROP-05, FILE-03, ED-24)"
````

- [x] **Step 9: Controller: Esc in the title works with Caps Lock on (commit `9173a4f`)**

Found while fixing Task 6's Caps Lock finding; the sidebar already masks. Apply:

```diff
9173a4f fix(app): Esc in the title works with Caps Lock on (NOTE-01)

diff --git a/crates/burrow/src/note_header.rs b/crates/burrow/src/note_header.rs
index 9d8150b..44a1fb2 100644
--- a/crates/burrow/src/note_header.rs
+++ b/crates/burrow/src/note_header.rs
@@ -301,7 +301,9 @@ impl NoteHeader {
         keys.set_propagation_phase(gtk::PropagationPhase::Capture);
         let (st, t, body) = (state.clone(), title.downgrade(), view.downgrade());
         keys.connect_key_pressed(move |_, key, _, mods| {
-            if key != gtk::gdk::Key::Escape || !mods.is_empty() {
+            if key != gtk::gdk::Key::Escape
+                || mods.intersects(gtk::accelerator_get_default_mod_mask())
+            {
                 return glib::Propagation::Proceed;
             }
             if let Some(t) = t.upgrade() {
```


### Task 7: List chips with suggestions, and links in values

**Requirements:** PROP-02 (List: chips with an entry for adding; Tags render as chips), PROP-05 (lists keep their style; new lists are block style), LINK-01, LINK-02, ED-07, ED-10, THEME-01, and spec §20 "Decided while planning milestone 5" (list chips suggest values from the vault; a wikilink in a property value is a clickable link, and a click beside it edits the value as text). Board **A1** (the Tags row), **B3** (the popover family).

**Files:**
- Create: `crates/burrow/src/properties/chips.rs` (the chip editor and its pure rules), `crates/burrow/src/properties/suggest.rs` (ranking and the suggestion popover), `crates/burrow/src/properties/links.rs` (`LinkText`, a label whose wikilinks are links)
- Modify: `crates/burrow/src/properties/mod.rs`, `properties/display.rs`, `properties/editors.rs`, `properties/row.rs`, `crates/burrow/src/app/window/pane.rs`, `crates/burrow/src/editor/complete.rs` (`highlight` becomes `pub(crate)`), `crates/burrow/src/style.css`, `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§20), `po/POTFILES`, `po/burrow.pot`, `tools/sample-vault.sh`

**Interfaces:**
````rust
// crates/burrow/src/properties/mod.rs
pub enum PropEdit { …, SetList { index: usize, key: String, ty: PropType, base: Vec<String>, items: Vec<String> }, … }
// splice_for refuses SetList as Refusal::Stale when display::list_items(current, ty) != base
pub type ValuesFn = Box<dyn Fn(&str) -> Option<Vec<(String, usize)>>>;
pub struct Lookup {
    pub resolves: Box<dyn Fn(&str) -> bool>, // true until the index is built
    pub values: ValuesFn,                     // Index::tags() for `tags`, else property_values; None before the index
    pub follow: Box<dyn Fn(Follow)>,          // crate::editor::links::Follow
}
impl PropertiesBlock {
    pub fn set_lookup(&self, lookup: Lookup);
    pub fn links_changed(&self); // LINK-05, VLT-07, THEME-01: restyle links in values
}
// crates/burrow/src/properties/display.rs
pub struct ValueLink { pub shown: Range<usize>, pub target: String, pub heading: Option<String>, pub alias: Option<String> }
pub struct Linked { pub text: String, pub links: Vec<ValueLink> }
pub fn linked(value: &str) -> Linked;
pub fn list_items(value: &Value, ty: PropType) -> Option<Vec<String>>;
// crates/burrow/src/properties/chips.rs
pub fn clean_item(text: &str, tags: bool) -> Option<String>;
pub fn same_item(tags: bool, a: &str, b: &str) -> bool;
pub fn chip_text(item: &str, tags: bool) -> &str;
pub fn split_typed(text: &str, tags: bool) -> (Vec<String>, String);
pub fn typed_items(text: &str, tags: bool) -> Vec<String>;
pub struct Added { pub items: Vec<String>, pub duplicate: Option<usize> }
pub fn add_items(items: &[String], typed: &[String], tags: bool) -> Added;
pub struct ChipField; // new(model, items, menu, host), set_items, commit, grab, restyle, refused
// crates/burrow/src/properties/suggest.rs
pub const MAX_SUGGESTIONS: usize = 6;
pub struct Suggestion { pub value: String, pub positions: Vec<usize> }
pub fn rank(candidates: &[(String, usize)], query: &str, tags: bool, taken: &[String], limit: usize) -> Vec<Suggestion>;
pub fn stepped(current: Option<usize>, by: i32, count: usize) -> Option<usize>;
pub enum Take { Enter, Tab }
pub fn chosen(how: Take, selected: Option<usize>, count: usize) -> Option<usize>;
// crates/burrow/src/properties/links.rs
pub struct LinkText; // set_value, set_plain, restyle, has_links, first_link, link_at, connect_follow
// crates/burrow/src/properties/editors.rs
pub enum EditorKind { Field(Mode, String), Check(bool), Chips(Vec<String>), None }
pub enum Editor { Field(TextField), Check(CheckField), Chips(ChipField), Stop(ValueStop) }
// crates/burrow/src/properties/row.rs
impl PropertyRow { pub fn new(model: RowModel, host: &Host, editable: bool) -> Self; pub fn restyler(&self) -> Restyle; }
// crates/burrow/src/app/window/pane.rs
impl Pane { pub fn connect_follow(&self, f: impl Fn(Follow) + 'static); } // now also property links
````

**Verification:** container-verified on 929fce7 plus fix round 1 (14ec0de). `cargo test --workspace` 888 passed; clippy and `cargo fmt --check` clean; fidelity r1 142 PASS, 0 FAIL; leak probe (run on 929fce7) 20 switches over every note of the sample vault, 0 alive, PASS; pot 149 entries. Real-app runs `t7b` to `t7z3`, `t7a11y` and the fix-round runs `f1a` to `f1c` on a sample vault, each compared with `sh diff` (Step 7); screenshots `t7b-props`, `t7c-beside`, `t7c-followed`, `t7d-suggest`, `t7d-added`, `t7g-*`, `t7h-xclick`, `t7i-*`, `t7j-dup`, `t7j-missing`, `t7k-*`, `t7-light-*`, `t7-dark-*`, `f1a-nosel`, `f1b-dup`, `f1b-down`, `f1b-taken`, looked at next to A1, A2 and B3.

**Decisions (logged in §20 in the same commits; the starred ones are Ben's rulings):**
- The chip row is one Tab stop, the entry (GNOME tag-entry model). Left at the entry's start or Backspace in the empty entry moves to the last chip; Left/Right move between chips and back to the entry; Backspace/Delete removes the focused chip; Esc returns to the entry; Enter (Ctrl+Enter: new window) on a chip that is a link follows it. Tab from a chip goes to the entry first.
- \*Nothing is preselected in the suggestions. Enter adds the typed text unless the user arrowed to a suggestion; Tab takes the arrowed one, else the top one. Focus leaving the row, or leaving the note (`commit_pending`), adds what was typed.
- \*In `tags` a space ends a tag like a comma; other lists split only on commas and line breaks. Nothing splits inside `[[…]]`.
- \*A refused add keeps the typed text and marks the entry as an error. \*A duplicate is a refused add: the text stays, the existing chip is tinted for 700 ms, and a screen reader hears "“{item}” is already in the list". Tags compare without `#` and case-insensitively; other lists exactly.
- A list edit carries the list the row showed (`PropEdit::SetList`), and is refused as stale if the note's list changed meanwhile.
- The chip entry leaves every key to an input method while it composes (M4's rule).
- A chip's remove button shows on hover and on keyboard focus and widens the chip while it shows. A click on a chip beside its link selects it; chips aren't edited in place. Chips describe their keys to screen readers.
- Only wikilinks (not embeds or Markdown links) are links in values. A link shows its alias or its target as written, `#heading` included, as the body shows it. A linked text field at rest gives the click to the link: right-click opens the row menu, and a click beside the link edits with the cursor at the end.
- Suggestions are fetched once per visit to the row, rank by fuzzy score, then use count, then the index's order, and for `tags` include nested-tag parents.

- [x] **Step 1: Pure rules, test first**

The link spans and `list_items` in `display.rs` (the imports at the top, the items just above `twelve_hour_clock`, `shown` reading lists through `list_items`, and the tests at the end of its `tests` module):

````diff
diff --git a/crates/burrow/src/properties/display.rs b/crates/burrow/src/properties/display.rs
index c498131..75518d2 100644
--- a/crates/burrow/src/properties/display.rs
+++ b/crates/burrow/src/properties/display.rs
@@ -1,8 +1,10 @@
 //! What each property row shows (PROP-01, PROP-02, PROP-05): pure logic, no
 //! GTK, so every rule is unit-tested without a display or a locale.
 
 use burrow_core::frontmatter::{Block, Prop, PropType, Value, fits, infer};
+use burrow_core::links::scan::{SpanKind, scan};
+use std::ops::Range;
 
 /// One row of the properties block.
 #[derive(Clone, Debug, PartialEq)]
 pub struct RowModel {
@@ -107,21 +109,88 @@ fn shown(prop: &Prop, ty: PropType) -> Shown {
         (Value::Bool(b), PropType::Checkbox) => Shown::Check(*b),
         (Value::Number(n), PropType::Number) => Shown::Number(n.clone()),
         (Value::Text(s), PropType::Date) => Shown::Date(s.clone()),
         (Value::Text(s), PropType::DateTime) => Shown::DateTime(s.clone()),
-        (Value::List { items, .. }, _) => Shown::Chips(items.clone()),
+        (Value::List { .. }, _)
+        | (Value::Text(_), PropType::Tags)
+        | (Value::Text(_), PropType::Aliases) => {
+            Shown::Chips(list_items(&prop.value, ty).unwrap_or_default())
+        }
+        (Value::Text(s), _) => Shown::Text(s.clone()),
+        // A number or a boolean under the Text type: as written.
+        (Value::Number(_) | Value::Bool(_), _) => Shown::Text(prop.raw.clone()),
+    }
+}
+
+/// A wikilink in a value (§20): where it shows, and where it points.
+#[derive(Clone, Debug, PartialEq, Eq)]
+pub struct ValueLink {
+    /// The link's bytes in [`Linked::text`].
+    pub shown: Range<usize>,
+    pub target: String,
+    /// After `#`: a heading, or a block reference starting `^`.
+    pub heading: Option<String>,
+    pub alias: Option<String>,
+}
+
+/// A value as it shows with its wikilinks as links: each `[[target]]` shows
+/// its inner text and each `[[target|alias]]` its alias. Embeds stay text.
+#[derive(Clone, Debug, Default, PartialEq, Eq)]
+pub struct Linked {
+    pub text: String,
+    pub links: Vec<ValueLink>,
+}
+
+/// `value` with its wikilinks found by the vault's own scanner (§8).
+pub fn linked(value: &str) -> Linked {
+    let mut out = Linked::default();
+    let mut at = 0;
+    for span in scan(value, &[]) {
+        if span.kind != (SpanKind::Wiki { embed: false }) || span.range.start < at {
+            continue;
+        }
+        let part = |r: &Range<usize>| value[r.clone()].trim().to_string();
+        let alias = span.alias.as_ref().map(part).filter(|a| !a.is_empty());
+        let inner_end = span
+            .alias
+            .as_ref()
+            .map_or(span.range.end - 2, |a| a.start - 1);
+        let inner = value[span.range.start + 2..inner_end].trim();
+        let label = alias.clone().unwrap_or_else(|| inner.to_string());
+        if label.is_empty() {
+            continue;
+        }
+        out.text.push_str(&value[at..span.range.start]);
+        let start = out.text.len();
+        out.text.push_str(&label);
+        out.links.push(ValueLink {
+            shown: start..out.text.len(),
+            target: part(&span.target),
+            heading: span.suffix.as_ref().map(part),
+            alias,
+        });
+        at = span.range.end;
+    }
+    out.text.push_str(&value[at..]);
+    out
+}
+
+/// The items a list row shows as chips for `value` under `ty`, or `None`
+/// if it isn't shown as a list. An empty value is an empty list.
+pub fn list_items(value: &Value, ty: PropType) -> Option<Vec<String>> {
+    match (value, ty) {
+        (Value::Empty, _) => Some(Vec::new()),
+        (Value::List { items, .. }, _) => Some(items.clone()),
         // `tags: a, b` reads as two tags, as the index reads it.
-        (Value::Text(s), PropType::Tags) => Shown::Chips(
+        (Value::Text(s), PropType::Tags) => Some(
             s.split(|c: char| c == ',' || c.is_whitespace())
                 .filter(|t| !t.is_empty())
                 .map(str::to_string)
                 .collect(),
         ),
         // An alias may hold spaces: a single string is one alias.
-        (Value::Text(s), PropType::Aliases) => Shown::Chips(vec![s.clone()]),
-        (Value::Text(s), _) => Shown::Text(s.clone()),
-        // A number or a boolean under the Text type: as written.
-        (Value::Number(_) | Value::Bool(_), _) => Shown::Text(prop.raw.clone()),
+        (Value::Text(s), PropType::Aliases) => Some(vec![s.clone()]),
+        _ => None,
     }
 }
 
 /// Whether the locale's clock is 12-hour, from how it writes 13:00 in its
@@ -394,5 +463,62 @@ mod tests {
         assert_eq!(date_time_text("2026-11-04T09:05", &t), "2026-11-04T09:05");
         let u = |y, _, _, _, _| Some(format!("{y}"));
         assert_eq!(date_time_text("2026-11-04", &u), "2026-11-04");
     }
+
+    fn link(
+        shown: Range<usize>,
+        target: &str,
+        heading: Option<&str>,
+        alias: Option<&str>,
+    ) -> ValueLink {
+        ValueLink {
+            shown,
+            target: target.into(),
+            heading: heading.map(Into::into),
+            alias: alias.map(Into::into),
+        }
+    }
+
+    #[test]
+    fn a_value_without_links_shows_as_written() {
+        assert_eq!(
+            linked("plain [text] here"),
+            Linked {
+                text: "plain [text] here".into(),
+                links: vec![]
+            }
+        );
+    }
+
+    #[test]
+    fn a_wikilink_shows_its_inner_text_or_its_alias() {
+        let l = linked("[[Weekly review]]");
+        assert_eq!(l.text, "Weekly review");
+        assert_eq!(l.links, vec![link(0..13, "Weekly review", None, None)]);
+        let l = linked("See [[Garden plan|the patch]] and [[Home#Backups]].");
+        assert_eq!(l.text, "See the patch and Home#Backups.");
+        assert_eq!(
+            l.links,
+            vec![
+                link(4..13, "Garden plan", None, Some("the patch")),
+                link(18..30, "Home", Some("Backups"), None),
+            ]
+        );
+    }
+
+    #[test]
+    fn embeds_and_empty_links_stay_text() {
+        assert_eq!(linked("![[image.png]]").links, vec![]);
+        assert_eq!(linked("![[image.png]]").text, "![[image.png]]");
+        assert_eq!(linked("[[]]").text, "[[]]");
+        assert_eq!(linked("[[a|]]").text, "a");
+        assert_eq!(linked("[[unclosed").links, vec![]);
+    }
+
+    #[test]
+    fn a_heading_only_link_points_into_the_note() {
+        let l = linked("[[#Top]]");
+        assert_eq!(l.text, "#Top");
+        assert_eq!(l.links, vec![link(0..4, "", Some("Top"), None)]);
+    }
 }
````

Create `crates/burrow/src/properties/suggest.rs` (whole file; its tests cover ranking, filtering, stepping from no selection, and what Enter and Tab take):

````rust
//! Suggestions for a list's chip entry (PROP-02, §20): values the vault
//! already uses for the key, ranked with the fuzzy matcher the link
//! autocomplete uses (ED-16), and shown in a popover of the same family
//! (board B3). Focus stays in the entry: it sends the keys here.

use super::chips::same_item;
use crate::editor::complete::highlight;
use crate::i18n::gettext;
use burrow_core::fuzzy::fuzzy_match;
use relm4::gtk::{self, pango, prelude::*};
use relm4::view;
use std::cell::RefCell;

/// How many suggestions the list shows.
pub const MAX_SUGGESTIONS: usize = 6;

/// One suggested value. `positions` (character indices) are highlighted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub value: String,
    pub positions: Vec<usize>,
}

/// The best of `candidates` (value and how many notes use it) for `query`,
/// leaving out what the list holds already (`taken`). With nothing typed
/// the most used come first; otherwise the best match, then the most used.
/// A tag's `#` isn't part of what is matched.
pub fn rank(
    candidates: &[(String, usize)],
    query: &str,
    tags: bool,
    taken: &[String],
    limit: usize,
) -> Vec<Suggestion> {
    let query = query.trim();
    let query = if tags {
        query.trim_start_matches('#')
    } else {
        query
    };
    let mut found: Vec<(i32, usize, usize, Suggestion)> = candidates
        .iter()
        .enumerate()
        .filter(|(_, (value, _))| !value.is_empty())
        .filter(|(_, (value, _))| !taken.iter().any(|t| same_item(tags, t, value)))
        .filter_map(|(order, (value, count))| {
            let m = fuzzy_match(query, value)?;
            let s = Suggestion {
                value: value.clone(),
                positions: m.positions,
            };
            Some((m.score, *count, order, s))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    found.into_iter().take(limit).map(|f| f.3).collect()
}

/// Where Up or Down (`by`) moves the selection among `count` rows. Nothing
/// is selected at first (§20): Down selects the top row, and Up from the top
/// row selects nothing again.
pub fn stepped(current: Option<usize>, by: i32, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let to = match current {
        None if by > 0 => by as i64 - 1,
        None => return None,
        Some(i) => i as i64 + by as i64,
    };
    (to >= 0).then(|| (to as usize).min(count - 1))
}

/// How a suggestion is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// Enter: only a row the user arrowed to; otherwise the typed text.
    Enter,
    /// Tab: the row the user arrowed to, else the top one.
    Tab,
}

/// The row a key takes, if any (§20).
pub fn chosen(how: Take, selected: Option<usize>, count: usize) -> Option<usize> {
    match how {
        Take::Enter => selected,
        Take::Tab => selected.or((count > 0).then_some(0)),
    }
    .filter(|&i| i < count)
}

/// The popover under a chip entry. It never takes focus.
pub struct SuggestList {
    pub popover: gtk::Popover,
    list: gtk::ListBox,
    shown: RefCell<Vec<Suggestion>>,
}

impl SuggestList {
    pub fn new() -> Self {
        view! {
            popover = gtk::Popover {
                // The entry keeps the focus and the keys (ED-16's model).
                set_autohide: false,
                set_has_arrow: false,
                set_focusable: false,
                set_position: gtk::PositionType::Bottom,
                set_halign: gtk::Align::Start,
                set_offset: (-10, 4),
                add_css_class: "wikilink-complete",
                add_css_class: "chip-suggest",

                #[wrap(Some)]
                #[name = "list"]
                set_child = &gtk::ListBox {
                    // Single, not Browse: nothing is selected until the user
                    // arrows (§20), and Browse can't select nothing.
                    set_selection_mode: gtk::SelectionMode::Single,
                    set_focusable: false,
                    set_width_request: 220,
                    add_css_class: "navigation-sidebar",
                    update_property: &[gtk::accessible::Property::Label(&gettext("Suggestions"))],
                },
            }
        }
        Self {
            popover,
            list,
            shown: RefCell::default(),
        }
    }

    pub fn list(&self) -> &gtk::ListBox {
        &self.list
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_visible()
    }

    /// Show `items` with the first selected, or close when there are none.
    pub fn show(&self, items: Vec<Suggestion>) {
        if items.is_empty() {
            self.close();
            return;
        }
        if *self.shown.borrow() != items {
            self.list.remove_all();
            for s in &items {
                self.list.append(&row_for(s));
            }
            *self.shown.borrow_mut() = items;
            self.list.unselect_all();
        }
        if !self.popover.is_visible() {
            self.popover.popup();
        }
    }

    pub fn close(&self) {
        if self.popover.is_visible() {
            self.popover.popdown();
        }
        self.shown.borrow_mut().clear();
        self.list.remove_all();
    }

    fn selected_index(&self) -> Option<usize> {
        usize::try_from(self.list.selected_row()?.index()).ok()
    }

    /// Move the selection by `by` rows (`stepped`).
    pub fn step(&self, by: i32) {
        let count = self.shown.borrow().len();
        match stepped(self.selected_index(), by, count) {
            Some(to) => self
                .list
                .select_row(self.list.row_at_index(to as i32).as_ref()),
            None => self.list.unselect_all(),
        }
    }

    /// The value `how` takes (`chosen`).
    pub fn take(&self, how: Take) -> Option<String> {
        let shown = self.shown.borrow();
        let at = chosen(how, self.selected_index(), shown.len())?;
        shown.get(at).map(|s| s.value.clone())
    }

    /// The value at row `index`.
    pub fn value_at(&self, index: i32) -> Option<String> {
        let at = usize::try_from(index).ok()?;
        self.shown.borrow().get(at).map(|s| s.value.clone())
    }
}

/// A row: the value with its matched characters in the accent colour and
/// bold, as B3 shows them.
fn row_for(s: &Suggestion) -> gtk::ListBoxRow {
    view! {
        row = gtk::ListBoxRow {
            set_focusable: false,
            update_property: &[gtk::accessible::Property::Label(&s.value)],

            #[wrap(Some)]
            set_child = &gtk::Label {
                set_xalign: 0.0,
                set_ellipsize: pango::EllipsizeMode::End,
                set_max_width_chars: 40,
                set_label: &s.value,
                set_attributes: Some(&highlight(&s.value, &s.positions)),
            },
        }
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(list: &[Suggestion]) -> Vec<&str> {
        list.iter().map(|s| s.value.as_str()).collect()
    }

    fn c(pairs: &[(&str, usize)]) -> Vec<(String, usize)> {
        pairs.iter().map(|(v, n)| (v.to_string(), *n)).collect()
    }

    #[test]
    fn with_nothing_typed_the_most_used_come_first() {
        let cands = c(&[("alpha", 1), ("beta", 5), ("gamma", 3), ("delta", 5)]);
        let got = rank(&cands, "", false, &[], 10);
        assert_eq!(values(&got), ["beta", "delta", "gamma", "alpha"]);
        assert!(got.iter().all(|s| s.positions.is_empty()));
    }

    #[test]
    fn typed_text_ranks_by_match_then_use() {
        let cands = c(&[("Network notes", 1), ("Home server", 9), ("Netflix", 4)]);
        let got = rank(&cands, "net", false, &[], 10);
        assert_eq!(values(&got)[..2], ["Netflix", "Network notes"]);
        assert_eq!(got[0].positions, vec![0, 1, 2]);
        assert_eq!(
            values(&rank(&cands, "zzz", false, &[], 10)),
            [] as [&str; 0]
        );
    }

    #[test]
    fn values_in_the_list_are_left_out() {
        let cands = c(&[("homelab", 3), ("linux", 2), ("travel", 1)]);
        let taken = vec!["linux".to_string()];
        assert_eq!(
            values(&rank(&cands, "", false, &taken, 10)),
            ["homelab", "travel"]
        );
        // Tags compare without `#` and without case.
        let taken = vec!["#HomeLab".to_string()];
        assert_eq!(
            values(&rank(&cands, "", true, &taken, 10)),
            ["linux", "travel"]
        );
        // Other keys compare exactly.
        assert_eq!(rank(&cands, "", false, &taken, 10).len(), 3);
    }

    #[test]
    fn a_typed_hash_is_not_matched_for_tags() {
        let cands = c(&[("homelab", 3), ("hash", 1)]);
        assert_eq!(values(&rank(&cands, "#home", true, &[], 10)), ["homelab"]);
    }

    #[test]
    fn nothing_is_selected_until_the_user_arrows() {
        assert_eq!(stepped(None, 1, 3), Some(0));
        assert_eq!(stepped(None, -1, 3), None);
        assert_eq!(stepped(Some(0), 1, 3), Some(1));
        assert_eq!(stepped(Some(2), 1, 3), Some(2));
        assert_eq!(stepped(Some(0), -1, 3), None);
        assert_eq!(stepped(Some(1), -1, 3), Some(0));
        assert_eq!(stepped(None, 1, 0), None);
    }

    #[test]
    fn enter_takes_only_a_chosen_row_and_tab_the_top_one() {
        assert_eq!(chosen(Take::Enter, None, 3), None);
        assert_eq!(chosen(Take::Enter, Some(1), 3), Some(1));
        assert_eq!(chosen(Take::Tab, None, 3), Some(0));
        assert_eq!(chosen(Take::Tab, Some(2), 3), Some(2));
        assert_eq!(chosen(Take::Tab, None, 0), None);
    }

    #[test]
    fn the_list_is_capped() {
        let cands: Vec<(String, usize)> = (0..20).map(|i| (format!("v{i}"), i)).collect();
        let got = rank(&cands, "", false, &[], MAX_SUGGESTIONS);
        assert_eq!(got.len(), MAX_SUGGESTIONS);
        assert_eq!(got[0].value, "v19");
    }
}
````

Make the autocomplete's highlighter shareable in `crates/burrow/src/editor/complete.rs`:

````diff
diff --git a/crates/burrow/src/editor/complete.rs b/crates/burrow/src/editor/complete.rs
index 9a07769..84e4b3c 100644
--- a/crates/burrow/src/editor/complete.rs
+++ b/crates/burrow/src/editor/complete.rs
@@ -625,9 +625,9 @@ fn row_for(entry: &Entry) -> gtk::ListBoxRow {
 }
 
 /// Bold accent-coloured Pango attributes over the characters at `positions`
 /// (and the combining marks after them).
-fn highlight(text: &str, positions: &[usize]) -> pango::AttrList {
+pub(crate) fn highlight(text: &str, positions: &[usize]) -> pango::AttrList {
     let list = pango::AttrList::new();
     let accent = palette::current().accent_text;
     let to16 = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
     for (start, end) in highlight_ranges(text, positions) {
````

- [x] **Step 2: `LinkText`, a label whose wikilinks are links**

Create `crates/burrow/src/properties/links.rs` (whole file). It hit-tests clicks against the label's Pango layout (never a text view's iter-at-location, §6.1 G1/G2), colours links with the palette's `accent_text` and `unresolved` (THEME-01), and draws R1's dashed underline under an unresolved link:

````rust
//! A property value's text with its wikilinks as links (§20, LINK-01,
//! ED-07): styled resolved or unresolved in the editor's palette colours
//! (THEME-01), with R1's dashed underline under an unresolved one, and
//! clickable. A click is hit-tested against the label's own Pango layout.

use super::display::{Linked, ValueLink, linked};
use crate::editor::palette::{self, Palette};
use relm4::gtk::{self, gdk, glib, graphene, pango, prelude::*, subclass::prelude::*};
use std::cell::RefCell;

/// R1's dashed underline, as the editor draws it (`editor/view.rs`): 1 px
/// dashes, 3 px long with 2 px gaps, 2 px above the line's bottom.
const DASH: f32 = 3.0;
const DASH_GAP: f32 = 2.0;
const UNDERLINE_RISE: f32 = 2.0;

/// A press and release this far apart (px) is a drag, not a click.
const CLICK_SLOP: f64 = 6.0;

/// A press on a link that a release will follow: the link, the button,
/// whether Ctrl was held, and where.
type Press = (ValueLink, u32, bool, f64, f64);

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct LinkText {
        pub label: RefCell<Option<gtk::Label>>,
        /// The links shown, and whether each one's target is a note.
        pub links: RefCell<Vec<(ValueLink, bool)>>,
        pub pressed: RefCell<Option<Press>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LinkText {
        const NAME: &'static str = "BurrowLinkText";
        type Type = super::LinkText;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<gtk::BinLayout>();
        }
    }

    impl ObjectImpl for LinkText {
        fn constructed(&self) {
            self.parent_constructed();
            // The row says what the value is; the label is only drawing.
            let label = gtk::Label::builder()
                .accessible_role(gtk::AccessibleRole::Presentation)
                .xalign(0.0)
                .build();
            label.set_parent(&*self.obj());
            *self.label.borrow_mut() = Some(label);
        }

        fn dispose(&self) {
            self.label.take();
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for LinkText {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.parent_snapshot(snapshot);
            let links = self.links.borrow();
            if links.iter().all(|(_, resolved)| *resolved) {
                return;
            }
            let Some(label) = self.label.borrow().clone() else {
                return;
            };
            let obj = self.obj();
            let (ox, oy) = label.layout_offsets();
            let Some(origin) =
                label.compute_point(&*obj, &graphene::Point::new(ox as f32, oy as f32))
            else {
                return;
            };
            let colour = palette::current().unresolved;
            let layout = label.layout();
            for (link, _) in links.iter().filter(|(_, resolved)| !*resolved) {
                for (x1, x2, bottom) in segments(&layout, &link.shown) {
                    let y = origin.y() + bottom - UNDERLINE_RISE;
                    let mut x = origin.x() + x1;
                    let end = origin.x() + x2;
                    while x < end {
                        let w = DASH.min(end - x);
                        snapshot.append_color(&colour, &graphene::Rect::new(x, y, w, 1.0));
                        x += DASH + DASH_GAP;
                    }
                }
            }
        }
    }
}

glib::wrapper! {
    /// A label whose wikilinks are links.
    pub struct LinkText(ObjectSubclass<imp::LinkText>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for LinkText {
    fn default() -> Self {
        Self::new()
    }
}

/// Where `range` (bytes of the layout's text) is drawn, one piece per
/// display line: from x, to x, and the line's bottom, in px from the
/// layout's origin.
fn segments(layout: &pango::Layout, range: &std::ops::Range<usize>) -> Vec<(f32, f32, f32)> {
    let scale = pango::SCALE as f32;
    let (start, end) = (range.start as i32, range.end as i32);
    let mut out = Vec::new();
    let mut it = layout.iter();
    loop {
        if let Some(line) = it.line_readonly() {
            let (a, b) = (line.start_index(), line.start_index() + line.length());
            if a < end && start < b {
                let (_, logical) = it.line_extents();
                let bottom = (logical.y() + logical.height()) as f32 / scale;
                for pair in line.x_ranges(start.max(a), end.min(b)).chunks(2) {
                    if let [x1, x2] = pair {
                        out.push((*x1 as f32 / scale, *x2 as f32 / scale, bottom));
                    }
                }
            }
        }
        if !it.next_line() {
            break;
        }
    }
    out
}

/// The links' colours: the accent as a text colour, and an unresolved link
/// dimmed (ED-07).
fn attributes(links: &[(ValueLink, bool)], p: &Palette) -> pango::AttrList {
    let list = pango::AttrList::new();
    let to16 = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    for (link, resolved) in links {
        let c = if *resolved {
            p.accent_text
        } else {
            p.unresolved
        };
        let (start, end) = (link.shown.start as u32, link.shown.end as u32);
        let mut fg =
            pango::AttrColor::new_foreground(to16(c.red()), to16(c.green()), to16(c.blue()));
        fg.set_start_index(start);
        fg.set_end_index(end);
        list.insert(fg);
        let mut alpha = pango::AttrInt::new_foreground_alpha(to16(c.alpha()));
        alpha.set_start_index(start);
        alpha.set_end_index(end);
        list.insert(alpha);
    }
    list
}

impl LinkText {
    pub fn new() -> Self {
        glib::Object::new()
    }

    pub fn label(&self) -> gtk::Label {
        self.imp()
            .label
            .borrow()
            .clone()
            .expect("built in constructed")
    }

    /// Show `value` with its wikilinks as links. `resolves` says whether a
    /// target names a note.
    pub fn set_value(&self, value: &str, resolves: &dyn Fn(&str) -> bool) {
        let Linked { text, links } = linked(value);
        let links = links
            .into_iter()
            .map(|l| {
                let ok = l.target.is_empty() || resolves(&l.target);
                (l, ok)
            })
            .collect();
        self.show(&text, links);
    }

    /// Show `text` as it is, without links.
    pub fn set_plain(&self, text: &str) {
        self.show(text, Vec::new());
    }

    fn show(&self, text: &str, links: Vec<(ValueLink, bool)>) {
        let label = self.label();
        let same = *self.imp().links.borrow() == links && label.label() == text;
        if !same {
            label.set_attributes(Some(&attributes(&links, &palette::current())));
            label.set_label(text);
            *self.imp().links.borrow_mut() = links;
        }
        self.queue_draw();
    }

    /// LINK-05, THEME-01: what links resolve against, or the palette,
    /// changed.
    pub fn restyle(&self, resolves: &dyn Fn(&str) -> bool) {
        let links: Vec<(ValueLink, bool)> = (self.imp().links.borrow().iter())
            .map(|(l, _)| (l.clone(), l.target.is_empty() || resolves(&l.target)))
            .collect();
        self.label()
            .set_attributes(Some(&attributes(&links, &palette::current())));
        *self.imp().links.borrow_mut() = links;
        self.queue_draw();
    }

    /// The first link shown, for following from the keyboard.
    pub fn first_link(&self) -> Option<ValueLink> {
        self.imp().links.borrow().first().map(|(l, _)| l.clone())
    }

    pub fn has_links(&self) -> bool {
        !self.imp().links.borrow().is_empty()
    }

    /// The link drawn at `x`, `y` (this widget's coordinates).
    pub fn link_at(&self, x: f64, y: f64) -> Option<ValueLink> {
        let imp = self.imp();
        if imp.links.borrow().is_empty() {
            return None;
        }
        let label = self.label();
        let p = self.compute_point(&label, &graphene::Point::new(x as f32, y as f32))?;
        let (ox, oy) = label.layout_offsets();
        let scale = pango::SCALE as f32;
        let (inside, index, _) = label.layout().xy_to_index(
            ((p.x() - ox as f32) * scale) as i32,
            ((p.y() - oy as f32) * scale) as i32,
        );
        let index = usize::try_from(index).ok().filter(|_| inside)?;
        imp.links
            .borrow()
            .iter()
            .find(|(l, _)| l.shown.contains(&index))
            .map(|(l, _)| l.clone())
    }

    /// ED-10: a click on a link follows it. `follow` gets the link and
    /// whether it opens in a new window (Ctrl+click and middle click,
    /// WIN-01). A press beside a link goes on to the widgets underneath.
    pub fn connect_follow(&self, follow: impl Fn(&ValueLink, bool) + 'static) {
        let click = gtk::GestureClick::new();
        click.set_button(0);
        // Ahead of the field's own click, which starts editing.
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        click.connect_pressed(|g, _, x, y| {
            let Some(me) = g.widget().and_downcast::<LinkText>() else {
                return;
            };
            let button = g.current_button();
            let link = me.link_at(x, y);
            match link {
                Some(link) if button == gdk::BUTTON_PRIMARY || button == gdk::BUTTON_MIDDLE => {
                    g.set_state(gtk::EventSequenceState::Claimed);
                    let ctrl = g
                        .current_event_state()
                        .contains(gdk::ModifierType::CONTROL_MASK);
                    *me.imp().pressed.borrow_mut() = Some((link, button, ctrl, x, y));
                }
                _ => {
                    me.imp().pressed.take();
                }
            }
        });
        click.connect_released(move |g, _, x, y| {
            let Some(me) = g.widget().and_downcast::<LinkText>() else {
                return;
            };
            let Some((link, button, ctrl, px, py)) = me.imp().pressed.take() else {
                return;
            };
            let still = (x - px).hypot(y - py) <= CLICK_SLOP;
            if still && me.link_at(x, y).as_ref() == Some(&link) {
                follow(&link, ctrl || button == gdk::BUTTON_MIDDLE);
            }
        });
        click.connect_cancel(|g, _| {
            if let Some(me) = g.widget().and_downcast::<LinkText>() {
                me.imp().pressed.take();
            }
        });
        self.add_controller(click);
        // The pointer shows a link can be clicked.
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(|m, x, y| {
            if let Some(me) = m.widget().and_downcast::<LinkText>() {
                let over = me.link_at(x, y).is_some();
                me.set_cursor_from_name(over.then_some("pointer"));
            }
        });
        motion.connect_leave(|m| {
            if let Some(w) = m.widget() {
                w.set_cursor_from_name(None);
            }
        });
        self.add_controller(motion);
    }
}
````

- [x] **Step 3: The chip editor**

Create `crates/burrow/src/properties/chips.rs` (whole file; its tests cover splitting typed text, spaces in tags, `#` stripping, the duplicate check and the first item of an empty list):

````rust
//! The chip editor of a List, Tags or Aliases value (PROP-02, board A1):
//! each item is a chip, and an entry after the last chip adds items, with
//! suggestions from the vault (§20). Every add or remove is one
//! `PropEdit::Set` with the whole new list, so one undo step; the core keeps
//! the list's flow or block style (PROP-05).
//!
//! The keyboard model is GtkEntry's own neighbourhood, as in GNOME's tag
//! and recipient entries: the row is one Tab stop, the entry. Left at the
//! entry's start, or Backspace in the empty entry, moves to the last chip;
//! Left and Right move between chips and back to the entry; Backspace or
//! Delete on a chip removes it. Tab and Shift+Tab leave the row.

use super::display::{RowModel, ValueLink};
use super::editors::{Commit, flatten};
use super::links::LinkText;
use super::suggest::{MAX_SUGGESTIONS, SuggestList, Take, rank};
use super::{Host, PropEdit};
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::PropType;
use relm4::adw;
use relm4::gtk::{self, gdk, gio, glib, pango, prelude::*, subclass::prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// How long a chip is marked when the same item is typed again.
const FLASH: Duration = Duration::from_millis(700);

/// The entry's width in characters at rest after chips, and while typing
/// or in an empty list.
const ENTRY_REST: i32 = 3;
const ENTRY_WIDE: i32 = 12;

/// An item as it is stored: trimmed, and a tag without its `#` (PROP-02).
/// `None` if nothing is left.
pub fn clean_item(text: &str, tags: bool) -> Option<String> {
    let text = text.trim();
    let text = if tags {
        text.trim_start_matches('#').trim()
    } else {
        text
    };
    (!text.is_empty()).then(|| text.to_string())
}

/// Whether two items are the same: tags compare without `#` and without
/// case, as the tag index does (LINK-04); other items exactly.
pub fn same_item(tags: bool, a: &str, b: &str) -> bool {
    if tags {
        let fold = |s: &str| s.trim().trim_start_matches('#').to_lowercase();
        fold(a) == fold(b)
    } else {
        a.trim() == b.trim()
    }
}

/// What a chip shows: a tag without its `#` (A1).
pub fn chip_text(item: &str, tags: bool) -> &str {
    if tags {
        item.trim_start_matches('#')
    } else {
        item
    }
}

/// What ends an item: a comma or a line break, and in `tags` any space too,
/// since a tag can't hold one (§20).
fn is_separator(c: char, tags: bool) -> bool {
    matches!(c, ',' | '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
        || (tags && c.is_whitespace())
}

/// Typed text cut at separators that aren't inside a `[[…]]`: the finished
/// pieces, and the text after the last cut (still being typed).
pub fn split_typed(text: &str, tags: bool) -> (Vec<String>, String) {
    let mut done = Vec::new();
    let mut piece = String::new();
    let mut depth = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '[' if chars.peek() == Some(&'[') => {
                chars.next();
                depth += 1;
                piece.push_str("[[");
            }
            ']' if depth > 0 && chars.peek() == Some(&']') => {
                chars.next();
                depth -= 1;
                piece.push_str("]]");
            }
            c if depth == 0 && is_separator(c, tags) => {
                done.push(std::mem::take(&mut piece));
            }
            c => piece.push(c),
        }
    }
    (done, piece)
}

/// The items typed text adds, cut at separators.
pub fn typed_items(text: &str, tags: bool) -> Vec<String> {
    let (mut pieces, rest) = split_typed(text, tags);
    pieces.push(rest);
    pieces
        .iter()
        .filter_map(|p| clean_item(&flatten(p), tags))
        .collect()
}

/// The list after adding `typed` to `items`. An item that is there already
/// is left out quietly: `duplicate` is the first such item's index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub items: Vec<String>,
    pub duplicate: Option<usize>,
}

pub fn add_items(items: &[String], typed: &[String], tags: bool) -> Added {
    let mut out = items.to_vec();
    let mut duplicate = None;
    for t in typed {
        match out.iter().position(|i| same_item(tags, i, t)) {
            Some(at) => {
                if duplicate.is_none() && at < items.len() {
                    duplicate = Some(at);
                }
            }
            None => out.push(t.clone()),
        }
    }
    Added {
        items: out,
        duplicate,
    }
}

mod chip {
    use super::*;

    #[derive(Default)]
    pub struct Chip {
        pub text: RefCell<Option<LinkText>>,
        pub remove: RefCell<Option<gtk::Button>>,
        pub hovered: Cell<bool>,
        pub focused: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Chip {
        const NAME: &'static str = "BurrowChip";
        type Type = super::Chip;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<gtk::BoxLayout>();
        }
    }

    impl ObjectImpl for Chip {
        fn dispose(&self) {
            self.text.take();
            self.remove.take();
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Chip {
        // Not a Tab stop: the row's one stop is its entry. The arrow keys
        // and Backspace reach the chips (see the module comment).
        fn focus(&self, _direction: gtk::DirectionType) -> bool {
            false
        }
    }
}

glib::wrapper! {
    /// One item of a list, with its remove button.
    pub struct Chip(ObjectSubclass<chip::Chip>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Chip {
    fn new(shown: &str, resolves: &dyn Fn(&str) -> bool) -> Self {
        let chip: Self = glib::Object::builder()
            .property("accessible-role", gtk::AccessibleRole::ListItem)
            .property("focusable", true)
            .build();
        chip.add_css_class("property-chip");
        let text = LinkText::new();
        let label = text.label();
        label.set_ellipsize(pango::EllipsizeMode::End);
        text.set_value(shown, resolves);
        text.set_parent(&chip);
        // Outside `view!`: xgettext skips a macro called by its path (§15).
        let remove_label = gettext_f("Remove “{item}”", &[("item", &label.label())]);
        relm4::view! {
            remove = gtk::Button {
                set_icon_name: "window-close-symbolic",
                set_focusable: false,
                set_visible: false,
                set_valign: gtk::Align::Center,
                add_css_class: "flat",
                add_css_class: "circular",
                add_css_class: "chip-remove",
                update_property: &[gtk::accessible::Property::Label(&remove_label)],
            }
        }
        remove.set_parent(&chip);
        // What the chip's keys do, since a list item doesn't say (M4).
        let keys = if text.has_links() {
            gettext("Link. Press Enter to open it, or Delete to remove it.")
        } else {
            gettext("Press Delete to remove it.")
        };
        chip.update_property(&[
            gtk::accessible::Property::Label(&label.label()),
            gtk::accessible::Property::Description(&keys),
        ]);
        *chip.imp().text.borrow_mut() = Some(text);
        *chip.imp().remove.borrow_mut() = Some(remove);
        // The remove button shows on hover and on keyboard focus.
        let motion = gtk::EventControllerMotion::new();
        motion.connect_enter(|m, _, _| {
            if let Some(c) = m.widget().and_downcast::<Chip>() {
                c.imp().hovered.set(true);
                c.sync_remove();
            }
        });
        motion.connect_leave(|m| {
            if let Some(c) = m.widget().and_downcast::<Chip>() {
                c.imp().hovered.set(false);
                c.sync_remove();
            }
        });
        chip.add_controller(motion);
        let focus = gtk::EventControllerFocus::new();
        for (focused, signal) in [(true, "enter"), (false, "leave")] {
            focus.connect_local(signal, false, move |args| {
                let f = args[0].get::<gtk::EventControllerFocus>().ok()?;
                if let Some(c) = f.widget().and_downcast::<Chip>() {
                    c.imp().focused.set(focused);
                    c.sync_remove();
                }
                None
            });
        }
        chip.add_controller(focus);
        // A click beside a link selects the chip.
        let click = gtk::GestureClick::new();
        click.connect_pressed(|g, _, x, y| {
            let Some(c) = g.widget().and_downcast::<Chip>() else {
                return;
            };
            // The remove button takes its own clicks.
            let button = c.remove_button();
            let on_button = c
                .pick(x, y, gtk::PickFlags::DEFAULT)
                .is_some_and(|w| w == button || w.is_ancestor(&button));
            if on_button {
                return;
            }
            // Not on to the row, whose click starts typing in the entry.
            g.set_state(gtk::EventSequenceState::Claimed);
            c.grab_focus();
        });
        chip.add_controller(click);
        chip
    }

    fn sync_remove(&self) {
        let show = self.imp().hovered.get() || self.imp().focused.get();
        if let Some(b) = self.imp().remove.borrow().as_ref() {
            b.set_visible(show);
        }
    }

    fn text(&self) -> LinkText {
        self.imp().text.borrow().clone().expect("built in new")
    }

    fn remove_button(&self) -> gtk::Button {
        self.imp().remove.borrow().clone().expect("built in new")
    }

    /// Mark the chip for a moment: the item typed is this one.
    fn flash(&self) {
        self.add_css_class("flash");
        let weak = self.downgrade();
        glib::timeout_add_local_once(FLASH, move || {
            if let Some(c) = weak.upgrade() {
                c.remove_css_class("flash");
            }
        });
    }
}

/// A key's values across the vault, with how many notes use each.
type Values = Vec<(String, usize)>;

struct ChipState {
    root: gtk::Box,
    wrap: adw::WrapBox,
    entry: gtk::Entry,
    suggest: SuggestList,
    chips: RefCell<Vec<Chip>>,
    /// The items the note holds, as written.
    items: RefCell<Vec<String>>,
    tags: bool,
    /// The vault's values for the key, asked once per visit to the row:
    /// the index walks every note to answer.
    values: RefCell<Option<Rc<Values>>>,
    /// The user has typed since the program last set the text.
    touched: Cell<bool>,
    /// An input method is composing text in the entry.
    preedit: Cell<bool>,
    ty: PropType,
    programmatic: Cell<bool>,
    index: usize,
    key: String,
    host: Host,
}

impl Drop for ChipState {
    fn drop(&mut self) {
        // A popover can't outlive the widget it is parented to.
        if self.suggest.popover.parent().is_some() {
            self.suggest.popover.unparent();
        }
    }
}

impl ChipState {
    fn set_text(&self, text: &str) {
        self.programmatic.set(true);
        self.entry.set_text(text);
        self.entry.set_position(-1);
        self.programmatic.set(false);
        self.touched.set(false);
    }

    /// Send the list as `items` (one undo step), against the list the row
    /// shows (M1: a list that changed meanwhile refuses the edit as stale).
    /// True if the note now holds `items`: the edit goes into the buffer and
    /// is parsed back into this row before `edit` returns.
    fn send(&self, items: Vec<String>) -> bool {
        let base = self.items.borrow().clone();
        if base == items {
            return true;
        }
        self.host.edit(PropEdit::SetList {
            index: self.index,
            key: self.key.clone(),
            ty: self.ty,
            base,
            items: items.clone(),
        });
        *self.items.borrow() == items
    }

    /// The add couldn't go in: the entry keeps the text and says so.
    fn refused(&self) {
        self.entry.add_css_class("error");
        self.entry.update_state(&[gtk::accessible::State::Invalid(
            gtk::AccessibleInvalidState::True,
        )]);
    }

    fn clear_refused(&self) {
        self.entry.remove_css_class("error");
        self.entry.update_state(&[gtk::accessible::State::Invalid(
            gtk::AccessibleInvalidState::False,
        )]);
    }

    /// Add what is typed. True if it went in, and the entry is cleared.
    /// An item that is there already refuses the add (§20): the text stays,
    /// the existing chip is highlighted and a screen reader hears why.
    fn add(&self, typed: &[String]) -> bool {
        let added = add_items(&self.items.borrow(), typed, self.tags);
        if let Some(at) = added.duplicate {
            let chip = self.chips.borrow().get(at).cloned();
            if let Some(chip) = chip {
                chip.flash();
                let item = chip.text().label().label();
                self.entry.announce(
                    &gettext_f("“{item}” is already in the list", &[("item", &item)]),
                    gtk::AccessibleAnnouncementPriority::Medium,
                );
            }
            return false;
        }
        if !self.send(added.items) {
            // Refused: a toast has said why.
            self.refused();
            return false;
        }
        self.suggest.close();
        self.set_text("");
        true
    }

    fn remove(&self, at: usize) {
        let mut items = self.items.borrow().clone();
        if at < items.len() {
            items.remove(at);
            self.send(items);
        }
    }

    /// Enter, a choice, or focus leaving: add what is typed.
    fn commit(&self, how: Commit) {
        if how == Commit::Leave {
            self.suggest.close();
        }
        if !self.touched.get() {
            return;
        }
        let typed = typed_items(&self.entry.text(), self.tags);
        if typed.is_empty() {
            if how == Commit::Leave {
                self.set_text("");
            }
            return;
        }
        self.add(&typed);
    }

    /// The suggestions for what is typed. None before the index is ready.
    fn update_suggestions(&self) {
        let cached = self.values.borrow().clone();
        let values = match cached {
            Some(v) => v,
            None => {
                let Some(v) = self.host.values(&self.key) else {
                    self.suggest.close();
                    return;
                };
                let v = Rc::new(v);
                *self.values.borrow_mut() = Some(v.clone());
                v
            }
        };
        let found = rank(
            &values,
            &self.entry.text(),
            self.tags,
            &self.items.borrow(),
            MAX_SUGGESTIONS,
        );
        if !found.is_empty() {
            self.point_suggestions();
        }
        self.suggest.show(found);
    }

    fn point_suggestions(&self) {
        if let Some(b) = self.entry.compute_bounds(&self.root) {
            self.suggest
                .popover
                .set_pointing_to(Some(&gdk::Rectangle::new(
                    b.x() as i32,
                    b.y() as i32,
                    1,
                    b.height() as i32,
                )));
        }
    }

    fn take_suggestion(&self, value: Option<String>) {
        if let Some(value) = value {
            // A suggestion taken replaces what was typed, even if refused.
            self.set_text(&value);
            self.touched.set(true);
            self.add(&[value]);
        }
    }

    fn focus_chip(&self, at: usize) {
        let chip = self.chips.borrow().get(at).cloned();
        if let Some(c) = chip {
            c.grab_focus();
        }
    }

    fn chip_index(&self, chip: &Chip) -> Option<usize> {
        self.chips.borrow().iter().position(|c| c == chip)
    }

    fn sync_width(&self) {
        let wide = self.items.borrow().is_empty() || focus_within(&self.root);
        self.entry
            .set_width_chars(if wide { ENTRY_WIDE } else { ENTRY_REST });
    }

    /// The chips for `items`, before the entry. A chip with focus hands it
    /// to the entry.
    fn build_chips(self: &Rc<Self>) {
        let had_focus = self.chips.borrow().iter().any(|c| c.is_focus());
        for chip in self.chips.take() {
            self.wrap.remove(&chip);
        }
        let host = self.host.clone();
        let resolves = |t: &str| host.resolves(t);
        let items = self.items.borrow().clone();
        let mut chips = Vec::with_capacity(items.len());
        for item in &items {
            let chip = Chip::new(chip_text(item, self.tags), &resolves);
            self.wrap.insert_child_after(&chip, chips.last());
            self.connect_chip(&chip);
            chips.push(chip);
        }
        *self.chips.borrow_mut() = chips;
        self.sync_width();
        if had_focus {
            self.entry.grab_focus_without_selecting();
        }
    }

    fn connect_chip(self: &Rc<Self>, chip: &Chip) {
        let weak = Rc::downgrade(self);
        chip.remove_button().connect_clicked(move |b| {
            let Some(st) = weak.upgrade() else { return };
            let chip = b.parent().and_downcast::<Chip>();
            if let Some(at) = chip.and_then(|c| st.chip_index(&c)) {
                st.remove(at);
            }
        });
        let host = self.host.clone();
        chip.text().connect_follow(move |link, new_window| {
            host.follow(link, new_window);
        });
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |ctl, key, _, mods| {
            let (Some(st), Some(chip)) = (weak.upgrade(), ctl.widget().and_downcast::<Chip>())
            else {
                return glib::Propagation::Proceed;
            };
            // Caps Lock and Num Lock don't count as modifiers.
            let mods = mods & gtk::accelerator_get_default_mod_mask();
            if !mods.is_empty() && mods != gdk::ModifierType::CONTROL_MASK {
                return glib::Propagation::Proceed;
            }
            let Some(at) = st.chip_index(&chip) else {
                return glib::Propagation::Proceed;
            };
            let ctrl = mods == gdk::ModifierType::CONTROL_MASK;
            match key {
                gdk::Key::BackSpace | gdk::Key::Delete | gdk::Key::KP_Delete if !ctrl => {
                    st.entry.grab_focus_without_selecting();
                    st.remove(at);
                }
                gdk::Key::Left | gdk::Key::KP_Left if !ctrl => {
                    st.focus_chip(at.saturating_sub(1));
                }
                gdk::Key::Right | gdk::Key::KP_Right if !ctrl => {
                    if at + 1 < st.chips.borrow().len() {
                        st.focus_chip(at + 1);
                    } else {
                        st.entry.grab_focus_without_selecting();
                    }
                }
                gdk::Key::Escape if !ctrl => {
                    st.entry.grab_focus_without_selecting();
                }
                // ED-10's keyboard follow, for a chip that is a link.
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    let link: Option<ValueLink> = chip.text().first_link();
                    match link {
                        Some(link) => st.host.follow(&link, ctrl),
                        None => return glib::Propagation::Proceed,
                    }
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        chip.add_controller(keys);
    }

    /// The entry's keys, ahead of the entry: the suggestion list's, and the
    /// moves onto the chips.
    fn key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        // An input method composing text owns the keys until it commits:
        // the preedit isn't in the entry's text, so it would look empty
        // (M4's rule, `editor/complete.rs`).
        if !mods.is_empty() || self.preedit.get() {
            return false;
        }
        let empty = self.entry.text().is_empty();
        if self.suggest.is_open() {
            match key {
                gdk::Key::Up | gdk::Key::KP_Up => self.suggest.step(-1),
                gdk::Key::Down | gdk::Key::KP_Down => self.suggest.step(1),
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => {
                    // §20: Enter takes a suggestion only if the user arrowed
                    // to it; otherwise it adds the text as typed.
                    match self.suggest.take(Take::Enter) {
                        Some(v) => self.take_suggestion(Some(v)),
                        None => {
                            self.suggest.close();
                            self.commit(Commit::Enter);
                        }
                    }
                }
                gdk::Key::Tab => self.take_suggestion(self.suggest.take(Take::Tab)),
                gdk::Key::Escape => self.suggest.close(),
                _ => return false,
            }
            return true;
        }
        let at_start = self.entry.position() == 0 && self.entry.selection_bounds().is_none();
        let last = self.chips.borrow().len().checked_sub(1);
        match (key, last) {
            (gdk::Key::Down | gdk::Key::KP_Down, _) => {
                self.update_suggestions();
                true
            }
            (gdk::Key::BackSpace, Some(last)) if empty => {
                self.focus_chip(last);
                true
            }
            (gdk::Key::Left | gdk::Key::KP_Left, Some(last)) if at_start => {
                self.focus_chip(last);
                true
            }
            (gdk::Key::Escape, _) if !empty && self.touched.get() => {
                self.set_text("");
                true
            }
            _ => false,
        }
    }
}

/// A list's chips and the entry that adds to them.
#[derive(Clone)]
pub struct ChipField(Rc<ChipState>);

impl ChipField {
    /// `menu` is the row menu, added to the entry's own context menu.
    pub fn new(model: &RowModel, items: &[String], menu: &gio::Menu, host: Host) -> Self {
        relm4::view! {
            root = gtk::Box {
                add_css_class: "property-chip-field",
                set_hexpand: true,

                #[name = "wrap"]
                adw::WrapBox::builder().accessible_role(gtk::AccessibleRole::List).build() {
                    set_child_spacing: 6,
                    set_line_spacing: 6,
                    set_hexpand: true,
                    add_css_class: "property-chips",

                    #[name = "entry"]
                    gtk::Entry {
                        set_has_frame: false,
                        set_width_chars: ENTRY_REST,
                        set_valign: gtk::Align::Center,
                        set_extra_menu: Some(menu),
                        add_css_class: "chip-entry",
                    },
                },
            }
        }
        entry.update_property(&[gtk::accessible::Property::Label(&model.label)]);
        let suggest = SuggestList::new();
        suggest.popover.set_parent(&root);
        let field = Self(Rc::new(ChipState {
            root,
            wrap,
            entry,
            suggest,
            chips: RefCell::default(),
            items: RefCell::new(items.to_vec()),
            values: RefCell::default(),
            tags: model.ty == PropType::Tags,
            touched: Cell::new(false),
            preedit: Cell::new(false),
            ty: model.ty,
            programmatic: Cell::new(false),
            index: model.index,
            key: model.key.clone(),
            host,
        }));
        field.0.build_chips();
        field.connect();
        field
    }

    fn connect(&self) {
        let st = &self.0;
        let weak = Rc::downgrade(st);
        st.entry.connect_changed(move |_| {
            let Some(st) = weak.upgrade() else { return };
            if !st.programmatic.get() {
                st.touched.set(true);
                st.clear_refused();
                // Typing opens the suggestions (§20).
                st.update_suggestions();
            }
        });
        // A comma or a line break ends an item (a space too in `tags`),
        // unless it is inside a `[[…]]`. GtkEntry delegates to a GtkText,
        // which is where the signals run.
        if let Some(delegate) = st.entry.delegate() {
            let weak = Rc::downgrade(st);
            delegate.connect_insert_text(move |ed, text, pos| {
                let Some(st) = weak.upgrade() else { return };
                let tags = st.tags;
                if st.programmatic.get() || !text.contains(|c| is_separator(c, tags)) {
                    return;
                }
                let now = st.entry.text().to_string();
                let at = now
                    .char_indices()
                    .nth(*pos as usize)
                    .map_or(now.len(), |(i, _)| i);
                let full = format!("{}{text}{}", &now[..at], &now[at..]);
                let (done, rest) = split_typed(&full, tags);
                ed.stop_signal_emission_by_name("insert-text");
                if done.is_empty() {
                    // Inside a link: one line, as a text field takes it.
                    ed.insert_text(&flatten(text), pos);
                    return;
                }
                let typed: Vec<String> = (done.iter())
                    .filter_map(|p| clean_item(&flatten(p), tags))
                    .collect();
                if !typed.is_empty() && !st.add(&typed) {
                    // Refused (§20): the typed text stays. A single typed
                    // separator isn't inserted; a paste goes in as text.
                    if text.chars().count() > 1 {
                        ed.insert_text(&flatten(text), pos);
                    }
                    return;
                }
                let rest = flatten(&rest);
                let rest = rest.trim_start();
                st.set_text(rest);
                st.touched.set(!rest.is_empty());
                if !rest.is_empty() {
                    st.update_suggestions();
                }
            });
            // GtkText reports an input method's composition.
            if let Ok(text) = delegate.downcast::<gtk::Text>() {
                let weak = Rc::downgrade(st);
                text.connect_preedit_changed(move |_, preedit| {
                    if let Some(st) = weak.upgrade() {
                        st.preedit.set(!preedit.is_empty());
                    }
                });
            }
        }
        let weak = Rc::downgrade(st);
        st.entry.connect_activate(move |_| {
            if let Some(st) = weak.upgrade() {
                st.commit(Commit::Enter);
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(st);
        keys.connect_key_pressed(move |_, key, _, mods| match weak.upgrade() {
            Some(st) if st.key(key, mods) => glib::Propagation::Stop,
            _ => glib::Propagation::Proceed,
        });
        st.entry.add_controller(keys);
        // A click on a suggestion takes it.
        let weak = Rc::downgrade(st);
        st.suggest.list().connect_row_activated(move |_, row| {
            if let Some(st) = weak.upgrade() {
                st.take_suggestion(st.suggest.value_at(row.index()));
                st.entry.grab_focus_without_selecting();
            }
        });
        // Focus stays in the entry, so the choice is announced (ED-16).
        let weak = Rc::downgrade(st);
        st.suggest.list().connect_row_selected(move |_, row| {
            let (Some(st), Some(row)) = (weak.upgrade(), row) else {
                return;
            };
            if let Some(v) = st.suggest.value_at(row.index()) {
                st.suggest
                    .popover
                    .announce(&v, gtk::AccessibleAnnouncementPriority::Medium);
            }
        });
        // Accessibility: the entry says it has a list open, and which.
        st.entry
            .update_relation(&[gtk::accessible::Relation::Controls(&[st
                .suggest
                .list()
                .upcast_ref()])]);
        st.entry
            .update_state(&[gtk::accessible::State::Expanded(Some(false))]);
        for (signal, open) in [("map", true), ("unmap", false)] {
            let entry = st.entry.downgrade();
            st.suggest.popover.connect_local(signal, false, move |_| {
                if let Some(e) = entry.upgrade() {
                    e.update_state(&[gtk::accessible::State::Expanded(Some(open))]);
                }
                None
            });
        }
        // Focus leaving the row adds what was typed; moving between the
        // chips and the entry doesn't.
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(st);
        focus.connect_enter(move |_| {
            if let Some(st) = weak.upgrade() {
                st.root.add_css_class("editing");
                st.sync_width();
            }
        });
        let weak = Rc::downgrade(st);
        focus.connect_leave(move |_| {
            let Some(st) = weak.upgrade() else { return };
            st.root.remove_css_class("editing");
            st.suggest.close();
            st.values.take();
            // §6.1 G13: an unfocused GtkText draws its selection as a grey box.
            let pos = st.entry.position();
            st.entry.select_region(pos, pos);
            commit_after_focus_change(Rc::downgrade(&st));
        });
        st.root.add_controller(focus);
        // A click on the empty part of the value column starts typing.
        let click = gtk::GestureClick::new();
        let entry = st.entry.downgrade();
        click.connect_pressed(move |_, _, _, _| {
            if let Some(e) = entry.upgrade()
                && !focus_within(&e)
            {
                e.grab_focus_without_selecting();
            }
        });
        st.wrap.add_controller(click);
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.0.root
    }

    /// The note's list changed: the chips follow. Text being typed stays.
    pub fn set_items(&self, items: &[String]) {
        if *self.0.items.borrow() == items {
            return;
        }
        *self.0.items.borrow_mut() = items.to_vec();
        self.0.build_chips();
    }

    pub fn commit(&self, how: Commit) {
        self.0.commit(how);
    }

    pub fn grab(&self) {
        self.0.entry.grab_focus_without_selecting();
    }

    /// LINK-05, THEME-01: restyle the chips' links.
    pub fn restyle(&self) {
        let host = self.0.host.clone();
        // Cloned out: no borrow is held across GTK calls or the lookup.
        let chips = self.0.chips.borrow().clone();
        for chip in chips {
            chip.text().restyle(&|t| host.resolves(t));
        }
    }

    /// The add couldn't be written: the entry says so and keeps the text.
    pub fn refused(&self) {
        self.0.refused();
    }
}

fn focus_within(w: &impl IsA<gtk::Widget>) -> bool {
    w.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN)
}

/// Focus is moving now, and a commit changes the row: it waits until the
/// change is over, ahead of any input that follows.
fn commit_after_focus_change(field: Weak<ChipState>) {
    glib::idle_add_local_full(glib::Priority::HIGH, move || {
        if let Some(st) = field.upgrade()
            && !focus_within(&st.root)
        {
            st.sync_width();
            st.commit(Commit::Leave);
        }
        glib::ControlFlow::Break
    });
}

/// Chips for a list on a note that can't be edited: links still open.
pub fn display_chips(items: &[String], tags: bool, host: &Host) -> adw::WrapBox {
    relm4::view! {
        wrap = adw::WrapBox {
            set_child_spacing: 6,
            set_line_spacing: 6,
            set_hexpand: true,
            add_css_class: "property-chips",
        }
    }
    let resolves = |t: &str| host.resolves(t);
    for item in items {
        let text = LinkText::new();
        text.label().set_ellipsize(pango::EllipsizeMode::End);
        text.set_value(chip_text(item, tags), &resolves);
        text.add_css_class("property-chip");
        let h = host.clone();
        text.connect_follow(move |link, new_window| h.follow(link, new_window));
        wrap.append(&text);
    }
    wrap
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn typed_text_is_cut_at_commas_and_line_breaks() {
        assert_eq!(typed_items("a, b,,c ", false), s(&["a", "b", "c"]));
        assert_eq!(
            typed_items("one\ntwo\r\nthree", false),
            s(&["one", "two", "three"])
        );
        assert_eq!(typed_items("  ", false), s(&[]));
        assert_eq!(typed_items("Power supply", false), s(&["Power supply"]));
    }

    #[test]
    fn a_comma_inside_a_link_is_part_of_it() {
        assert_eq!(
            typed_items("[[Salt, pepper]], x", false),
            s(&["[[Salt, pepper]]", "x"])
        );
        assert_eq!(
            split_typed("[[a, b", false),
            (Vec::new(), "[[a, b".to_string())
        );
        assert_eq!(split_typed("a,b", false), (s(&["a"]), "b".to_string()));
        assert_eq!(split_typed("a,", false), (s(&["a"]), String::new()));
    }

    #[test]
    fn a_space_ends_a_tag_but_not_another_item() {
        assert_eq!(typed_items("foo bar", true), s(&["foo", "bar"]));
        assert_eq!(typed_items("a b, c", true), s(&["a", "b", "c"]));
        assert_eq!(typed_items("foo bar", false), s(&["foo bar"]));
        assert_eq!(typed_items("[[My note]] x", true), s(&["[[My note]]", "x"]));
        assert_eq!(split_typed("foo ", true), (s(&["foo"]), String::new()));
        assert_eq!(split_typed("foo ", false), (Vec::new(), "foo ".to_string()));
    }

    #[test]
    fn a_tag_is_stored_without_its_hash() {
        assert_eq!(clean_item("#homelab", true), Some("homelab".into()));
        assert_eq!(clean_item(" ##x ", true), Some("x".into()));
        assert_eq!(clean_item("#", true), None);
        // Other lists keep a `#`.
        assert_eq!(clean_item("#1", false), Some("#1".into()));
        assert_eq!(typed_items("#a, #b", true), s(&["a", "b"]));
    }

    #[test]
    fn tags_show_without_their_hash() {
        assert_eq!(chip_text("#homelab", true), "homelab");
        assert_eq!(chip_text("#homelab", false), "#homelab");
    }

    #[test]
    fn duplicates_are_refused_and_reported() {
        let items = s(&["homelab", "Linux"]);
        assert_eq!(
            add_items(&items, &s(&["linux"]), true),
            Added {
                items: items.clone(),
                duplicate: Some(1)
            }
        );
        assert_eq!(
            add_items(&items, &s(&["linux"]), false),
            Added {
                items: s(&["homelab", "Linux", "linux"]),
                duplicate: None
            }
        );
        // New items are added once, in order, and a duplicate among them is
        // dropped too.
        assert_eq!(
            add_items(&items, &s(&["x", "homelab", "x", "y"]), true),
            Added {
                items: s(&["homelab", "Linux", "x", "y"]),
                duplicate: Some(0)
            }
        );
        assert!(same_item(true, "#A", "a"));
        assert!(!same_item(false, "A", "a"));
    }

    #[test]
    fn the_first_item_goes_into_an_empty_list() {
        assert_eq!(
            add_items(&[], &s(&["first"]), false),
            Added {
                items: s(&["first"]),
                duplicate: None
            }
        );
    }
}
````

- [x] **Step 4: The editors, the rows and the block**

`editors.rs`: `EditorKind::Chips`, `Editor::Chips`, and the text field's label becomes a `LinkText` (at rest a link takes the click; beside it, or by Tab, the entry edits the raw text):

````diff
diff --git a/crates/burrow/src/properties/editors.rs b/crates/burrow/src/properties/editors.rs
index 271f926..2a2dafd 100644
--- a/crates/burrow/src/properties/editors.rs
+++ b/crates/burrow/src/properties/editors.rs
@@ -1,12 +1,15 @@
 //! The value editors of a property row (PROP-02): an inline entry for text,
-//! numbers and values that don't fit their type, and a checkbox. Rows of the
-//! other types stay display-only until their own editors exist.
+//! numbers and values that don't fit their type, a checkbox, and chips for
+//! lists (`chips.rs`). Rows of the other types stay display-only until their
+//! own editors exist.
 //!
 //! An entry commits on Enter and when focus leaves it, and Esc restores the
 //! value (§20). A commit is a [`PropEdit`] the block turns into one undo step.
 
+use super::chips::ChipField;
 use super::display::{RowModel, RowState, Shown};
+use super::links::LinkText;
 use super::{Host, PropEdit};
 use crate::i18n::{gettext, gettext_f};
 use burrow_core::frontmatter::edit::NewValue;
 use burrow_core::frontmatter::{Parsed, PropType, Value, is_number, parse};
@@ -28,8 +31,10 @@ pub enum Mode {
 #[derive(Clone, Debug, PartialEq, Eq)]
 pub enum EditorKind {
     Field(Mode, String),
     Check(bool),
+    /// A list's items, as written.
+    Chips(Vec<String>),
     /// Display-only: read-only values, and types whose editors come later.
     None,
 }
 
@@ -38,12 +43,14 @@ pub fn editor_kind(model: &RowModel) -> EditorKind {
     match &model.state {
         RowState::Value(Shown::Text(s)) => EditorKind::Field(Mode::Text, s.clone()),
         RowState::Value(Shown::Number(s)) => EditorKind::Field(Mode::Number, s.clone()),
         RowState::Value(Shown::Check(on)) => EditorKind::Check(*on),
+        RowState::Value(Shown::Chips(items)) => EditorKind::Chips(items.clone()),
         RowState::Value(Shown::Empty) => match model.ty {
             PropType::Text => EditorKind::Field(Mode::Text, String::new()),
             PropType::Number => EditorKind::Field(Mode::Number, String::new()),
             PropType::Checkbox => EditorKind::Check(false),
+            PropType::List | PropType::Tags | PropType::Aliases => EditorKind::Chips(Vec::new()),
             _ => EditorKind::None,
         },
         RowState::Mismatch {
             raw,
@@ -126,9 +133,10 @@ pub enum Commit {
 
 struct FieldState {
     root: gtk::Overlay,
     entry: gtk::Entry,
-    shown: gtk::Label,
+    /// The value at rest, with its wikilinks as links (§20).
+    shown: LinkText,
     /// The value the note holds; Esc and a refusal go back to it.
     base: RefCell<String>,
     mode: Cell<Mode>,
     /// The user has changed the text since the program last set it. Only
@@ -148,8 +156,33 @@ impl FieldState {
     fn dirty(&self) -> bool {
         self.touched.get() && *self.entry.text() != **self.base.borrow()
     }
 
+    fn editing(&self) -> bool {
+        self.root.has_css_class("editing")
+    }
+
+    /// The label under the entry: what is typed while editing, and at rest
+    /// the value with its links, which a click can follow. Beside a link, a
+    /// click goes through to the entry and edits the raw text.
+    fn show_label(&self) {
+        let text = self.entry.text();
+        if self.editing() || self.mode.get() != Mode::Text {
+            self.shown.set_plain(&text);
+        } else {
+            let host = self.host.clone();
+            self.shown.set_value(&text, &|t| host.resolves(t));
+        }
+        let linked = self.shown.has_links() && !self.editing();
+        if linked {
+            self.root.add_css_class("linked");
+        } else {
+            self.root.remove_css_class("linked");
+        }
+        // A link at rest takes the click; the entry takes it otherwise.
+        self.entry.set_can_target(!linked);
+    }
+
     fn set_invalid(&self, reason: Option<&str>) {
         let state = match reason {
             Some(_) => {
                 self.entry.add_css_class("error");
@@ -234,16 +267,10 @@ impl TextField {
                 set_hexpand: true,
 
                 #[wrap(Some)]
                 #[name = "shown"]
-                set_child = &gtk::Label::builder()
-                    .accessible_role(gtk::AccessibleRole::Presentation)
-                    .build() {
-                    set_label: value,
-                    set_xalign: 0.0,
+                set_child = &LinkText {
                     set_hexpand: true,
-                    set_wrap: true,
-                    set_wrap_mode: pango::WrapMode::WordChar,
                     add_css_class: "property-text",
                 },
                 #[name = "entry"]
                 add_overlay = &gtk::Entry {
@@ -257,8 +284,11 @@ impl TextField {
                 },
             }
         }
         entry.update_property(&[gtk::accessible::Property::Label(&model.label)]);
+        let label = shown.label();
+        label.set_wrap(true);
+        label.set_wrap_mode(pango::WrapMode::WordChar);
         let field = Self(Rc::new(FieldState {
             root,
             entry,
             shown,
@@ -271,21 +301,25 @@ impl TextField {
             label: model.label.clone(),
             host,
         }));
         field.connect();
+        field.0.show_label();
         field
     }
 
     fn connect(&self) {
         let st = &self.0;
+        let host = st.host.clone();
+        st.shown
+            .connect_follow(move |link, new_window| host.follow(link, new_window));
         // Weak: these controllers belong to the field's own widgets.
         let weak = Rc::downgrade(st);
         st.entry.connect_changed(move |e| {
             let Some(st) = weak.upgrade() else { return };
             if !st.programmatic.get() {
                 st.touched.set(true);
             }
-            st.shown.set_label(&e.text());
+            st.show_label();
             if value_for(st.mode.get(), &e.text()).is_some() {
                 st.set_invalid(None);
             }
         });
@@ -327,14 +361,16 @@ impl TextField {
         let weak = Rc::downgrade(st);
         focus.connect_enter(move |_| {
             if let Some(st) = weak.upgrade() {
                 st.root.add_css_class("editing");
+                st.show_label();
             }
         });
         let weak = Rc::downgrade(st);
         focus.connect_leave(move |_| {
             let Some(st) = weak.upgrade() else { return };
             st.root.remove_css_class("editing");
+            st.show_label();
             // §6.1 G13: an unfocused GtkText draws its selection as a grey box.
             let pos = st.entry.position();
             st.entry.select_region(pos, pos);
             commit_after_focus_change(Rc::downgrade(&st));
@@ -379,8 +415,16 @@ impl TextField {
     pub fn grab(&self) {
         self.0.entry.grab_focus_without_selecting();
     }
 
+    /// LINK-05, THEME-01: restyle the value's links.
+    pub fn restyle(&self) {
+        if !self.0.editing() && self.0.shown.has_links() {
+            let host = self.0.host.clone();
+            self.0.shown.restyle(&|t| host.resolves(t));
+        }
+    }
+
     pub fn refused(&self) {
         self.0
             .set_invalid(Some(&gettext("This value can't be written")));
     }
@@ -524,22 +568,26 @@ impl ValueStop {
 #[derive(Clone)]
 pub enum Editor {
     Field(TextField),
     Check(CheckField),
+    Chips(ChipField),
     Stop(ValueStop),
 }
 
 impl Editor {
     pub fn commit(&self, how: Commit) {
-        if let Editor::Field(f) = self {
-            f.commit(how);
+        match self {
+            Editor::Field(f) => f.commit(how),
+            Editor::Chips(c) => c.commit(how),
+            _ => {}
         }
     }
 
     pub fn grab(&self) {
         match self {
             Editor::Field(f) => f.grab(),
             Editor::Check(c) => c.grab(),
+            Editor::Chips(c) => c.grab(),
             Editor::Stop(s) => {
                 s.grab_focus();
             }
         }
@@ -677,16 +725,20 @@ mod tests {
         assert_eq!(
             kind(PropType::Checkbox, Shown::Empty),
             EditorKind::Check(false)
         );
-        // Lists and dates get their editors in later tasks.
-        assert_eq!(kind(PropType::Date, Shown::Empty), EditorKind::None);
+        // Lists are chips, and an empty list is a list with no chips.
         assert_eq!(
-            kind(PropType::Date, Shown::Date("2026-11-14".into())),
-            EditorKind::None
+            kind(PropType::List, Shown::Chips(vec!["a".into()])),
+            EditorKind::Chips(vec!["a".into()])
         );
+        for ty in [PropType::List, PropType::Tags, PropType::Aliases] {
+            assert_eq!(kind(ty, Shown::Empty), EditorKind::Chips(Vec::new()));
+        }
+        // Dates get their editors in a later task.
+        assert_eq!(kind(PropType::Date, Shown::Empty), EditorKind::None);
         assert_eq!(
-            kind(PropType::List, Shown::Chips(vec!["a".into()])),
+            kind(PropType::Date, Shown::Date("2026-11-14".into())),
             EditorKind::None
         );
     }
 
````

`row.rs`: rows always get the host (links open on read-only notes too), the chip editor, linked display values, and `Restyle`:

````diff
diff --git a/crates/burrow/src/properties/row.rs b/crates/burrow/src/properties/row.rs
index da22495..40b5447 100644
--- a/crates/burrow/src/properties/row.rs
+++ b/crates/burrow/src/properties/row.rs
@@ -2,13 +2,14 @@
 //! icon, the key, then the value. The value sits in a slot of its own, where
 //! an editor per type takes the label's place.
 
 use super::Host;
+use super::chips::{ChipField, display_chips};
 use super::display::{self, RowModel, RowState, Shown};
 use super::editors::{CheckField, Editor, EditorKind, TextField, ValueStop, editor_kind};
+use super::links::LinkText;
 use crate::i18n::{gettext, gettext_f};
 use burrow_core::frontmatter::PropType;
-use relm4::adw;
 use relm4::gtk::{self, gdk, gio, glib, pango, prelude::*};
 
 /// Where the value column starts, measured on A1.
 const KEY_COLUMN: i32 = 148;
@@ -107,29 +108,23 @@ fn text_label(text: &str) -> gtk::Label {
     }
     label
 }
 
-/// PROP-02: lists and tags as chips.
-fn chips(items: &[String]) -> adw::WrapBox {
+/// A text value on a note that can't be edited: its links still open.
+fn linked_label(text: &str, host: &Host) -> LinkText {
     relm4::view! {
-        wrap = adw::WrapBox {
-            set_child_spacing: 6,
-            set_line_spacing: 6,
+        shown = LinkText {
             set_hexpand: true,
-            add_css_class: "property-chips",
-        }
-    }
-    for item in items {
-        relm4::view! {
-            chip = gtk::Label {
-                set_label: item,
-                set_ellipsize: pango::EllipsizeMode::End,
-                add_css_class: "property-chip",
-            }
+            add_css_class: "property-text",
         }
-        wrap.append(&chip);
     }
-    wrap
+    let label = shown.label();
+    label.set_wrap(true);
+    label.set_wrap_mode(pango::WrapMode::WordChar);
+    shown.set_value(text, &|t| host.resolves(t));
+    let h = host.clone();
+    shown.connect_follow(move |link, new_window| h.follow(link, new_window));
+    shown
 }
 
 /// PROP-02: a checkbox on a note that can't be edited.
 fn checkbox(active: bool) -> gtk::CheckButton {
@@ -143,15 +138,29 @@ fn checkbox(active: bool) -> gtk::CheckButton {
     }
     check
 }
 
-/// The widget for a value that fits its type. An empty checkbox is unchecked.
-fn value_widget(ty: PropType, shown: &Shown) -> gtk::Widget {
+/// The widget for a value that fits its type, and the links in it. An
+/// empty checkbox is unchecked.
+fn value_widget(ty: PropType, shown: &Shown, host: &Host) -> (gtk::Widget, Vec<LinkText>) {
     match shown {
-        Shown::Check(on) => checkbox(*on).upcast(),
-        Shown::Empty if ty == PropType::Checkbox => checkbox(false).upcast(),
-        Shown::Chips(items) => chips(items).upcast(),
-        other => text_label(&value_text(other)).upcast(),
+        Shown::Check(on) => (checkbox(*on).upcast(), Vec::new()),
+        Shown::Empty if ty == PropType::Checkbox => (checkbox(false).upcast(), Vec::new()),
+        Shown::Chips(items) => {
+            let wrap = display_chips(items, ty == PropType::Tags, host);
+            let mut texts = Vec::new();
+            let mut child = wrap.first_child();
+            while let Some(c) = child {
+                child = c.next_sibling();
+                texts.extend(c.downcast::<LinkText>().ok());
+            }
+            (wrap.upcast(), texts)
+        }
+        Shown::Text(s) => {
+            let shown = linked_label(s, host);
+            (shown.clone().upcast(), vec![shown])
+        }
+        other => (text_label(&value_text(other)).upcast(), Vec::new()),
     }
 }
 
 /// PROP-02: the warning beside a value that doesn't fit its type.
@@ -208,15 +217,37 @@ pub struct PropertyRow {
     icon: gtk::Image,
     slot: gtk::Box,
     warning: gtk::Image,
     editor: Option<Editor>,
+    /// Links in a value shown without an editor.
+    texts: Vec<LinkText>,
     model: RowModel,
 }
 
+/// What restyles a row's links (LINK-05, THEME-01), held without a borrow
+/// of the block's rows.
+pub struct Restyle {
+    editor: Option<Editor>,
+    texts: Vec<LinkText>,
+}
+
+impl Restyle {
+    pub fn restyle(&self, host: &Host) {
+        match &self.editor {
+            Some(Editor::Field(f)) => f.restyle(),
+            Some(Editor::Chips(c)) => c.restyle(),
+            _ => {}
+        }
+        for t in &self.texts {
+            t.restyle(&|target| host.resolves(target));
+        }
+    }
+}
+
 impl PropertyRow {
-    /// `host` is `None` on a note that can't be edited: values are shown
-    /// without editors, and the row has no menu.
-    pub fn new(model: RowModel, host: Option<&Host>) -> Self {
+    /// On a note that can't be edited (`editable` false) values are shown
+    /// without editors, and the row has no menu. Links open either way.
+    pub fn new(model: RowModel, host: &Host, editable: bool) -> Self {
         relm4::view! {
             root = gtk::Box::builder().accessible_role(gtk::AccessibleRole::Group).build() {
                 add_css_class: "property-row",
 
@@ -253,25 +284,37 @@ impl PropertyRow {
                 },
             }
         }
         let warning = warning_icon();
-        let mut editor = host.and_then(|host| match editor_kind(&model) {
+        let edit_host = editable.then_some(host);
+        let mut editor = edit_host.and_then(|host| match editor_kind(&model) {
             EditorKind::Field(mode, value) => {
                 let menu = row_menu(model.index, &model.key);
                 let field = TextField::new(&model, mode, &value, &menu, host.clone());
                 slot.append(field.widget());
                 Some(Editor::Field(field))
             }
+            EditorKind::Chips(items) => {
+                let menu = row_menu(model.index, &model.key);
+                let chips = ChipField::new(&model, &items, &menu, host.clone());
+                slot.append(chips.widget());
+                Some(Editor::Chips(chips))
+            }
             EditorKind::Check(on) => {
                 let check = CheckField::new(&model, on, host.clone());
                 slot.append(check.widget());
                 Some(Editor::Check(check))
             }
             EditorKind::None => None,
         });
+        let mut texts = Vec::new();
         if editor.is_none() {
             let shown: gtk::Widget = match &model.state {
-                RowState::Value(shown) => value_widget(model.ty, shown),
+                RowState::Value(shown) => {
+                    let (widget, links) = value_widget(model.ty, shown, host);
+                    texts = links;
+                    widget
+                }
                 RowState::Mismatch { raw, .. } => {
                     // Short of the column, so the warning sits beside the text.
                     let label = text_label(raw);
                     label.set_hexpand(false);
@@ -282,9 +325,9 @@ impl PropertyRow {
                     label.add_css_class("dim-label");
                     label.upcast()
                 }
             };
-            if host.is_some() {
+            if editable {
                 let stop = ValueStop::new(&shown);
                 stop.set_hexpand(shown.hexpands());
                 slot.append(&stop);
                 editor = Some(Editor::Stop(stop));
@@ -292,17 +335,18 @@ impl PropertyRow {
                 slot.append(&shown);
             }
         }
         slot.append(&warning);
-        if let Some(host) = host {
+        if editable {
             connect_menu(&root, &model, host);
         }
         let row = Self {
             root,
             icon,
             slot,
             warning,
             editor,
+            texts,
             model,
         };
         row.show_state();
         row
@@ -355,8 +399,9 @@ impl PropertyRow {
             (Some(Editor::Field(field)), EditorKind::Field(mode, value)) => {
                 field.set_value(mode, &value);
             }
             (Some(Editor::Check(check)), EditorKind::Check(on)) => check.set_value(on),
+            (Some(Editor::Chips(chips)), EditorKind::Chips(items)) => chips.set_items(&items),
             _ => return false,
         }
         self.icon.set_icon_name(Some(icon_name(model.ty)));
         self.model = model.clone();
@@ -375,8 +420,15 @@ impl PropertyRow {
     pub fn editor(&self) -> Option<&Editor> {
         self.editor.as_ref()
     }
 
+    pub fn restyler(&self) -> Restyle {
+        Restyle {
+            editor: self.editor.clone(),
+            texts: self.texts.clone(),
+        }
+    }
+
     /// Whether keyboard focus is in this row.
     pub fn has_focus(&self) -> bool {
         self.root
             .state_flags()
````

`mod.rs`: the new modules, `PropEdit::SetList` and its stale check, `Lookup`, the host's `resolves`/`values`/`follow`, `set_lookup`, `links_changed`, `mark_refused` for chips, and the style-manager handlers (disconnected in `Drop`):

````diff
diff --git a/crates/burrow/src/properties/mod.rs b/crates/burrow/src/properties/mod.rs
index 0b73dcd..b43eb5d 100644
--- a/crates/burrow/src/properties/mod.rs
+++ b/crates/burrow/src/properties/mod.rs
@@ -1,17 +1,24 @@
 //! The properties block in the note header (PROP-01, ED-24, boards A1, A2):
 //! a note's front matter as rows, or a warning when it isn't valid (PROP-06).
 
+mod chips;
 pub mod display;
 mod editors;
+mod links;
 mod rename;
 mod row;
+mod suggest;
 
 use crate::app::context_menu::{menu_anchor, popup_menu};
+use crate::editor::links::Follow;
 use crate::i18n::gettext;
 use burrow_core::frontmatter::edit::{self, EditError, NewValue, Splice};
 use burrow_core::frontmatter::{Parsed, PropType, parse};
+use burrow_core::markdown::{LinkKind, LinkRef, Pos, Range};
+use display::ValueLink;
 use editors::{Commit, Editor};
+use relm4::adw;
 use relm4::gtk::{self, gio, glib, graphene, prelude::*};
 use row::PropertyRow;
 use std::cell::{Cell, RefCell};
 use std::rc::{Rc, Weak};
@@ -24,8 +31,19 @@ pub enum PropEdit {
         index: usize,
         key: String,
         value: NewValue,
     },
+    /// A list row's new items. `base` is the list the row showed when the
+    /// user acted: if the note's list is different now, the edit is stale
+    /// and refused rather than undoing the other change.
+    SetList {
+        index: usize,
+        key: String,
+        /// The row's type, which says how a scalar reads as a list.
+        ty: PropType,
+        base: Vec<String>,
+        items: Vec<String>,
+    },
     Rename {
         index: usize,
         key: String,
         new_key: String,
@@ -39,8 +57,9 @@ pub enum PropEdit {
 impl PropEdit {
     fn target(&self) -> (usize, &str) {
         match self {
             PropEdit::Set { index, key, .. }
+            | PropEdit::SetList { index, key, .. }
             | PropEdit::Rename { index, key, .. }
             | PropEdit::Remove { index, key } => (*index, key),
         }
     }
@@ -60,13 +79,21 @@ pub fn splice_for(text: &str, edit: &PropEdit) -> Result<Option<Splice>, Refusal
     let Parsed::Block(block) = parse(text) else {
         return Err(Refusal::Stale);
     };
     let (index, key) = edit.target();
-    if block.props.get(index).is_none_or(|p| p.key != key) {
+    let Some(prop) = block.props.get(index).filter(|p| p.key == key) else {
         return Err(Refusal::Stale);
-    }
+    };
     match edit {
         PropEdit::Set { value, .. } => edit::set_value(text, &block, index, value),
+        PropEdit::SetList {
+            ty, base, items, ..
+        } => {
+            if display::list_items(&prop.value, *ty).as_ref() != Some(base) {
+                return Err(Refusal::Stale);
+            }
+            edit::set_value(text, &block, index, &NewValue::List(items.clone()))
+        }
         PropEdit::Rename { new_key, .. } => edit::rename_key(text, &block, index, new_key),
         PropEdit::Remove { .. } => edit::remove(text, &block, index).map(Some),
     }
     .map_err(Refusal::Core)
@@ -93,8 +120,25 @@ pub fn refusal_text(refusal: &Refusal, edit: &PropEdit) -> String {
         }
     }
 }
 
+/// A key's values across the vault, with how many notes use each.
+pub type ValuesFn = Box<dyn Fn(&str) -> Option<Vec<(String, usize)>>>;
+
+/// What the block asks the vault and the window (§20): which wikilinks
+/// resolve, which values to suggest, and where a followed link goes.
+pub struct Lookup {
+    /// Does this wikilink target name a note? `true` until the index is
+    /// built (VLT-07), as in the editor.
+    pub resolves: Box<dyn Fn(&str) -> bool>,
+    /// The values the vault uses for a key, with how many notes use each:
+    /// `Index::tags()` for `tags`, `Index::property_values` for the rest.
+    /// `None` until the index is built: no suggestions then.
+    pub values: ValuesFn,
+    /// ED-10: the user followed a link in a value.
+    pub follow: Box<dyn Fn(Follow)>,
+}
+
 type EditHandler = Rc<dyn Fn(PropEdit)>;
 /// What a row menu item does to the row with this index and key.
 type RowAction = fn(&PropertiesBlock, usize, String);
 type NoticeHandler = Rc<dyn Fn(String)>;
@@ -111,8 +155,11 @@ struct Inner {
     /// False on a note Burrow won't change: values have no editors.
     editable: Cell<bool>,
     on_edit: RefCell<Option<EditHandler>>,
     on_notice: RefCell<Option<NoticeHandler>>,
+    lookup: RefCell<Option<Rc<Lookup>>>,
+    /// THEME-01: the style manager handlers that restyle the links.
+    style_handlers: RefCell<Vec<glib::SignalHandlerId>>,
     /// Takes focus when the last row with an editor goes (the note's title).
     title: RefCell<Option<glib::WeakRef<gtk::Widget>>>,
     /// The row menu or rename popover that's open.
     popover: RefCell<Option<gtk::Popover>>,
@@ -122,8 +169,12 @@ struct Inner {
 }
 
 impl Drop for Inner {
     fn drop(&mut self) {
+        let sm = adw::StyleManager::default();
+        for h in self.style_handlers.take() {
+            sm.disconnect(h);
+        }
         // A popover can't outlive the widget it is parented to.
         if let Some(p) = self.popover.take()
             && p.parent().is_some()
         {
@@ -217,8 +268,38 @@ impl Host {
             f(edit);
         }
     }
 
+    fn lookup(&self) -> Option<Rc<Lookup>> {
+        self.0.upgrade()?.lookup.borrow().clone()
+    }
+
+    /// Does a wikilink to `target` resolve? Yes while nothing can say.
+    pub(crate) fn resolves(&self, target: &str) -> bool {
+        self.lookup().is_none_or(|l| (l.resolves)(target))
+    }
+
+    /// The vault's values for `key`; `None` before the index is ready.
+    pub(crate) fn values(&self, key: &str) -> Option<Vec<(String, usize)>> {
+        self.lookup().and_then(|l| (l.values)(key))
+    }
+
+    /// ED-10: follow a link in a value, as a click in the body does.
+    pub(crate) fn follow(&self, link: &ValueLink, new_window: bool) {
+        let Some(lookup) = self.lookup() else { return };
+        let at = Pos::new(0, 0);
+        (lookup.follow)(Follow {
+            link: LinkRef {
+                kind: LinkKind::Wiki,
+                range: Range { start: at, end: at },
+                target: link.target.clone(),
+                heading: link.heading.clone(),
+                alias: link.alias.clone(),
+            },
+            new_window,
+        });
+    }
+
     fn notice(&self, text: String) {
         let handler = self
             .0
             .upgrade()
@@ -319,16 +400,46 @@ impl PropertiesBlock {
             raw: Cell::new(false),
             editable: Cell::new(true),
             on_edit: RefCell::default(),
             on_notice: RefCell::default(),
+            lookup: RefCell::default(),
+            style_handlers: RefCell::default(),
             title: RefCell::default(),
             popover: RefCell::default(),
             focus_before: RefCell::default(),
         }));
         block.install_actions();
+        // THEME-01: the links' colours follow the style and the accent.
+        let sm = adw::StyleManager::default();
+        for prop in ["dark", "accent-color"] {
+            let weak = block.downgrade();
+            let h = sm.connect_notify_local(Some(prop), move |_, _| {
+                if let Some(b) = weak.upgrade() {
+                    b.links_changed();
+                }
+            });
+            block.0.style_handlers.borrow_mut().push(h);
+        }
         block
     }
 
+    /// What the block asks the vault and the window (§20).
+    pub fn set_lookup(&self, lookup: Lookup) {
+        *self.0.lookup.borrow_mut() = Some(Rc::new(lookup));
+        self.links_changed();
+    }
+
+    /// LINK-05, VLT-07: what links resolve against changed, or the index
+    /// became ready: restyle the links in values.
+    pub fn links_changed(&self) {
+        // Cloned out: restyling asks the lookup, which may reach the vault.
+        let rows: Vec<row::Restyle> = self.0.rows.borrow().iter().map(|r| r.restyler()).collect();
+        let host = Host(Rc::downgrade(&self.0));
+        for r in rows {
+            r.restyle(&host);
+        }
+    }
+
     /// `prop.rename` and `prop.remove`, for the row menu. Their target is
     /// the row's index and key.
     fn install_actions(&self) {
         let group = gio::SimpleActionGroup::new();
@@ -406,10 +517,12 @@ impl PropertiesBlock {
             .rows
             .borrow()
             .get(index)
             .and_then(|r| r.editor().cloned());
-        if let Some(Editor::Field(field)) = editor {
-            field.refused();
+        match editor {
+            Some(Editor::Field(field)) => field.refused(),
+            Some(Editor::Chips(chips)) => chips.refused(),
+            _ => {}
         }
     }
 
     /// Rename Property… (PROP-01): the popover on the row.
@@ -527,17 +640,17 @@ impl PropertiesBlock {
     /// row that held the focus hands it on.
     fn update_rows(&self, models: Vec<display::RowModel>) {
         let list = &self.0.list;
         let host = Host(Rc::downgrade(&self.0));
-        let host = self.0.editable.get().then_some(host);
+        let editable = self.0.editable.get();
         // Out of the cell, so no borrow is held across the GTK calls.
         let mut rows = self.0.rows.take();
         let count = models.len();
         let mut previous: Option<gtk::Box> = None;
         let mut refocus = None;
         for (i, model) in models.into_iter().enumerate() {
             if !rows.get_mut(i).is_some_and(|row| row.update(&model)) {
-                let row = PropertyRow::new(model, host.as_ref());
+                let row = PropertyRow::new(model, &host, editable);
                 list.insert_child_after(row.widget(), previous.as_ref());
                 match rows.get_mut(i) {
                     Some(old) => {
                         if old.has_focus() {
@@ -640,8 +753,45 @@ mod tests {
             Err(Refusal::Core(EditError::KeyTaken))
         );
     }
 
+    fn set_list(
+        t: &str,
+        key: &str,
+        base: &[&str],
+        items: &[&str],
+    ) -> Result<Option<Splice>, Refusal> {
+        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect();
+        splice_for(
+            t,
+            &PropEdit::SetList {
+                index: 0,
+                key: key.into(),
+                ty: PropType::special(key).unwrap_or(PropType::List),
+                base: v(base),
+                items: v(items),
+            },
+        )
+    }
+
+    #[test]
+    fn a_list_edit_against_a_list_that_changed_is_stale() {
+        let t = "---\ntags: [a, b]\n---\n";
+        let s = set_list(t, "tags", &["a", "b"], &["a", "b", "c"])
+            .unwrap()
+            .unwrap();
+        assert_eq!(edit::apply(t, &s), "---\ntags: [a, b, c]\n---\n");
+        assert_eq!(
+            set_list(t, "tags", &["a"], &["a", "c"]),
+            Err(Refusal::Stale)
+        );
+        // A scalar `tags` reads as its split items, and an empty value as [].
+        let t = "---\ntags: a, b\nl:\n---\n";
+        assert!(set_list(t, "tags", &["a", "b"], &["a"]).unwrap().is_some());
+        let t = "---\nl:\n---\n";
+        assert!(set_list(t, "l", &[], &["x"]).unwrap().is_some());
+    }
+
     #[test]
     fn rename_and_remove_work_on_read_only_rows() {
         let t = "---\na:\n  b: 1\nc: 2\n---\n";
         let rename = PropEdit::Rename {
````

- [x] **Step 5: The pane and the style**

`pane.rs`: the lookup from the vault's index (the same `resolve_wiki` the editor's resolver uses, `Index::tags()` for `tags`, `Index::property_values` otherwise), `connect_follow` feeding both the body and the block, and `links_changed` restyling the block on `IndexReady` and `CatalogChanged`:

````diff
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index d1860cb..7ddaf69 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -18,9 +18,9 @@ use crate::editor::complete::Source;
 use crate::editor::images::Located;
 use crate::editor::links::{Follow, LinkState};
 use crate::i18n::gettext;
 use crate::note_header::{NoteHeader, TitleEvent};
-use crate::properties::{self, PropEdit, PropertiesBlock, Refusal};
+use crate::properties::{self, Lookup, PropEdit, PropertiesBlock, Refusal};
 use burrow_core::doc::{DiskStep, NoteDoc, Opened, ReadOnly, SaveStep, open_note};
 use burrow_core::frontmatter::edit::EditError;
 use burrow_core::frontmatter::{self, PropType};
 use burrow_core::fs::{ContentHash, LineEnding, content_hash, write_note};
@@ -196,10 +196,15 @@ pub struct Pane {
     hooks: Rc<RefCell<LoadHooks>>,
     /// Where a note made from the autocomplete goes (NOTE-02): the window
     /// knows (it has the sidebar).
     note_folder: NoteFolder,
+    /// Where a link followed in a property value goes (ED-10): the window's
+    /// handler, once `connect_follow` gives it.
+    follow: FollowSlot,
 }
 
+type FollowSlot = Rc<RefCell<Option<Rc<dyn Fn(Follow)>>>>;
+
 impl Drop for Pane {
     fn drop(&mut self) {
         self.hooks.borrow_mut().disconnect();
     }
@@ -312,8 +317,47 @@ fn install_completion(
         }),
     });
 }
 
+/// §20: the properties block asks the vault's index which wikilinks in
+/// values resolve (as the editor's resolver does) and which values to
+/// suggest for a list, and hands followed links to the window. The vault is
+/// held weakly (see `install_resolvers`).
+fn install_property_lookup(
+    block: &PropertiesBlock,
+    vault: &Vault,
+    from: &Rc<RefCell<PathBuf>>,
+    follow: &FollowSlot,
+) {
+    let (w1, n1) = (vault.downgrade(), from.clone());
+    let w2 = vault.downgrade();
+    let slot = follow.clone();
+    block.set_lookup(Lookup {
+        resolves: Box::new(move |target| {
+            let Some(vault) = w1.upgrade() else {
+                return true;
+            };
+            let from = n1.borrow().clone();
+            vault
+                .with_index(|ix| ix.catalog().resolve_wiki(&from, target.trim()).is_some())
+                .unwrap_or(true)
+        }),
+        values: Box::new(move |key| {
+            let vault = w2.upgrade()?;
+            vault.with_index(|ix| match PropType::special(key) {
+                Some(PropType::Tags) => ix.tags(),
+                _ => ix.property_values(key),
+            })
+        }),
+        follow: Box::new(move |f| {
+            let handler = slot.borrow().clone();
+            if let Some(h) = handler {
+                h(f);
+            }
+        }),
+    });
+}
+
 /// PROP-03: the type stored for a key, while the vault is there.
 fn stored_type(vault: &WeakVault, key: &str) -> Option<PropType> {
     vault.upgrade()?.property_type(key)
 }
@@ -371,8 +415,9 @@ impl Pane {
         let loaded = Rc::new(Cell::new(false));
         let raw = Rc::new(Cell::new(raw));
         let link_from = Rc::new(RefCell::new(rel.to_path_buf()));
         let note_folder = NoteFolder::default();
+        let follow = FollowSlot::default();
 
         // The text area. A fresh editor, empty until the first paint.
         let (body, view): (Body, gtk::TextView) = match opened.read_only {
             Some(ReadOnly::TooLarge) => {
@@ -428,8 +473,9 @@ impl Pane {
             editor.connect_front_matter(move |parsed| {
                 block.show(parsed, &|key| stored_type(&w, key));
                 margin.sync_top_margin();
             });
+            install_property_lookup(&properties, vault, &link_from, &follow);
             properties.set_title_widget(header.title());
             properties.set_editable(opened.read_only.is_none());
             let on_toast: Rc<dyn Fn(String)> = Rc::new(on_toast);
             let toast = on_toast.clone();
@@ -502,8 +548,9 @@ impl Pane {
             discarded: false,
             retitle: None,
             hooks: Rc::new(RefCell::new(LoadHooks::default())),
             note_folder,
+            follow,
         };
         pane.defer_load(opened, t0);
         Ok(pane)
     }
@@ -565,12 +612,15 @@ impl Pane {
     pub fn rel(&self) -> &Path {
         &self.rel
     }
 
-    /// ED-10: `f` runs when the user follows a link in the note.
+    /// ED-10: `f` runs when the user follows a link in the note, in its
+    /// text or in a property value (§20).
     pub fn connect_follow(&self, f: impl Fn(Follow) + 'static) {
+        let f: Rc<dyn Fn(Follow)> = Rc::new(f);
+        *self.follow.borrow_mut() = Some(f.clone());
         if let Body::Live(e) = &self.body {
-            e.connect_follow(f);
+            e.connect_follow(move |link| f(link));
         }
     }
 
     /// NOTE-02: `f` says where a note made from the autocomplete goes.
@@ -583,8 +633,9 @@ impl Pane {
     pub fn links_changed(&self) {
         if let Body::Live(e) = &self.body {
             e.links_changed();
         }
+        self.properties.links_changed();
     }
 
     /// LINK-01, LINK-03: scroll to a heading or a position, now, or once the
     /// note has loaded.
````

`style.css`:

````diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index 61b2f7a..d5bf5f1 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -31,10 +31,10 @@ textview.burrow-editor > text > selection {
 .property-text { padding: 8px 0; font-size: 14.5px; }
 /* A value's entry lies over its label (PROP-02). At rest only the label shows,
    so a row reads as A1. Hover and focus draw the frame outside the text with a
    shadow and an outline, which take no room, so nothing moves. */
-.property-field > label.property-text { min-height: 20px; }
-.property-field.editing > label.property-text { opacity: 0; }
+.property-field > .property-text { min-height: 20px; }
+.property-field.editing > .property-text { opacity: 0; }
 entry.property-entry {
   min-height: 20px;
   margin-top: 8px;
   padding: 0;
@@ -43,8 +43,11 @@ entry.property-entry {
   font-size: 14.5px;
 }
 entry.property-entry > text { min-height: 20px; }
 entry.property-entry:not(:focus-within) > text { color: transparent; }
+/* A value with a link lets the click through to the link (§20), so the
+   field's hover is drawn from the field. */
+.property-field.linked:hover > entry.property-entry,
 entry.property-entry:hover {
   background-color: alpha(currentColor, 0.07);
   box-shadow: 0 0 0 4px alpha(currentColor, 0.07);
 }
@@ -67,8 +70,39 @@ entry.property-entry.error:focus-within { outline-color: alpha(@error_color, 0.5
   padding: 4px 10px;
   font-size: 13.5px;
   border-radius: 13px;
   background-color: alpha(@view_fg_color, 0.095);
+  transition: background-color 200ms;
+}
+/* The chip editor (PROP-02): a chip with keyboard focus is outlined, and
+   one typed again is tinted for a moment. Its remove button shows on hover
+   and on focus, in the chip's right padding. */
+.property-chip:focus-visible {
+  outline: 2px solid alpha(@accent_color, 0.5);
+  outline-offset: 1px;
+}
+.property-chip.flash { background-color: alpha(@accent_bg_color, 0.35); }
+.property-chip button.chip-remove {
+  min-width: 18px;
+  min-height: 18px;
+  padding: 0;
+  margin: 0 -6px 0 2px;
+  -gtk-icon-size: 12px;
+}
+entry.chip-entry {
+  min-height: 26px;
+  padding: 0 6px;
+  border-radius: 13px;
+  background: none;
+  font-size: 14.5px;
+}
+entry.chip-entry:hover,
+entry.chip-entry:focus-within {
+  background-color: alpha(currentColor, 0.07);
+}
+entry.chip-entry:focus-within {
+  outline: 2px solid alpha(@accent_color, 0.5);
+  outline-offset: 1px;
 }
 .spike-row { padding: 6px 0; }
 .spike-row label.key { color: alpha(@view_fg_color, 0.62); }
 
````

- [x] **Step 6: Decision log, pot and sample vault**

Spec §20 (appended to "Decided while planning milestone 5"), `po/POTFILES` and the sample vault's `Properties.md`:

````diff
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 3f5e81d..942aca6 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -1859,8 +1859,42 @@ with rabbit ears, in `design/icon/`).
 - **Read-only and display-only values are keyboard stops** (PROP-01, ED-24).
   This replaces skipping them. Tab lands on the value, which reads its key,
   value and why it can't be edited, and the Menu key and Shift+F10 open the row
   menu there.
+- **A list's chips are one keyboard stop, the entry after them** (PROP-02),
+  as in GNOME's tag entries. Left at the entry's start, or Backspace in the
+  empty entry, moves onto the last chip; Left and Right move between chips;
+  Backspace or Delete removes the chip with focus; Enter on a chip that is a
+  link follows it. Tab and Shift+Tab from the entry leave the row; from a
+  chip, Tab goes to the entry first. A click on a chip beside its link
+  selects it; chips aren't edited in place.
+- **Nothing is preselected in a list's suggestions** (Ben). Enter adds the
+  text as typed unless the user arrowed to a suggestion; Tab takes the
+  arrowed one, else the top one. A new tag that partly matches an existing
+  one never silently becomes it. Focus leaving the row adds what was typed.
+- **In `tags`, a space ends a tag like a comma** (Ben): tags can't hold
+  spaces. Other lists split only on a comma or a line break (and Enter).
+  Neither splits inside a `[[…]]`.
+- **A refused add keeps the typed text in the entry** (Ben), marked as an
+  error. **An item already in the list is a refused add** (Ben): the text
+  stays, the existing chip is highlighted for a moment, and a screen reader
+  hears "“{item}” is already in the list". Tags compare without `#` and
+  without case, as the tag index does; other items compare exactly.
+- **A list edit is made against the list the row showed.** If the note's
+  list changed meanwhile (an outside reload or an undo not yet shown), the
+  edit is refused as stale, so it can't undo the other change.
+- **A chip's remove button shows on hover and on keyboard focus,** and the chip
+  widens by the button while it shows.
+- **Only wikilinks are links in a property value** (§20 above). A Markdown link
+  and an embed stay text. A link shows its alias, or its target as written
+  (with any `#heading`), as the editor shows it.
+- **A text value with a link, at rest, gives the click to the link** (PROP-01).
+  So right-clicking it opens the row menu, not GTK's Cut, Copy and Paste
+  (there is nothing selected to cut), and a click beside the link edits the
+  raw text with the cursor at its end, not where clicked. Once editing, the
+  field's right-click is GTK's menu as for other fields.
+- **Suggestions for `tags` include the parents of nested tags** (`project`
+  for `project/burrow`), as Obsidian's do.
 
 ## 21. Revision history
 
 - **Rev 1** (2026-11-08): first complete draft.
diff --git a/po/POTFILES b/po/POTFILES
index 522549c..73214a2 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -19,4 +19,6 @@ crates/burrow/src/app/vault/trashing.rs
 crates/burrow/src/properties/mod.rs
 crates/burrow/src/properties/row.rs
 crates/burrow/src/properties/rename.rs
 crates/burrow/src/properties/editors.rs
+crates/burrow/src/properties/chips.rs
+crates/burrow/src/properties/suggest.rs
diff --git a/tools/sample-vault.sh b/tools/sample-vault.sh
index fd29bfa..065c979 100755
--- a/tools/sample-vault.sh
+++ b/tools/sample-vault.sh
@@ -217,13 +217,18 @@ address:
 summary: |
   Two lines
   of text
 a long value: This value is long enough that it has to wrap onto a second line instead of widening the note header past its column.
+related: "[[Weekly review]]"
+see:
+  - "[[Missing note]]"
+  - "[[Garden plan|the garden]]"
 ---
 # Properties
 
 Every property type, as the block shows it. **Reviewed** doesn't match its
-stored type, and **Address** and **Summary** are read-only.
+stored type, and **Address** and **Summary** are read-only. **Related** and
+**See** hold links: [[Missing note]] doesn't exist yet.
 EOF
 
 cat > "Broken properties.md" <<'EOF'
 ---
````

Then regenerate the pot:

````sh
tools/i18n/update-pot.sh
````

Expected: `po/burrow.pot: 149 entries (including the header)`, with the new msgids `Remove “{item}”`, `“{item}” is already in the list`, `Suggestions`, `Link. Press Enter to open it, or Delete to remove it.` and `Press Delete to remove it.`.

- [x] **Step 7: Verify**

````sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
export BURROW_XVFB_CONTAINER=burrow-m5-draft
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md | grep -c '^FAIL'   # 0
tools/sample-vault.sh target/sv7
BURROW_APP_ENV="BURROW_LEAK_PROBE=20" tools/xvfb/app.sh t7leak20 "wait 40" target/sv7; grep 'LEAK PROBE' shots/t7leak20.log
````

Expected: 888 tests pass; clippy and fmt clean; fidelity r1 142 PASS, 0 FAIL; the leak probe reports `alive: 0` for every object and PASS.

**Real-app runs.** Every run starts with `size 1000,1000; wait 1; click 98,455; wait 2` (opens `Properties`) and ends with `wait 3; sh diff /src/target/sv7/Properties.md Properties.md`, through `tools/xvfb/app.sh NAME "ACTIONS" target/sv7`. Rows on a 1000×1000 window: Tags y=199, Aliases 235, Parts 451, Empty list 595, Related 805, See 840; "Missing note" chip x=530, "the garden" x=632.

| Run | Actions | `sh diff` must show | Screenshot must show |
|---|---|---|---|
| t7b | `wshot t7b-props` | nothing | Tags chips as A1; Related "Weekly review" in the accent; See "Missing note" dimmed with a dashed underline and "the garden" (alias) |
| t7c | `click 700,805` (beside the link), `wshot t7c-beside`; `key Escape; key Tab; click 530,805` | nothing | `t7c-beside`: the field editing `[[Weekly review]]`; `t7c-followed`: Weekly review open |
| f1a | `click 800,199; type ga; shot f1a-nosel; key Return; type out; key Tab; type foo bar ` | `tags: [homelab, linux, ga, outdoors, foo, …]` (xdotool drops the trailing space, so `bar` runs into the next run's text) | `f1a-nosel`: **ga**rden suggested with no row selected; Enter added `ga` as typed; Tab took the top row, outdoors; the space ended `foo` |
| f1b | `click 800,199; type linux,` (shot); `key Return; key ctrl+a BackSpace; type o; key Down` (shot); `key Return` (shot) | `tags: [homelab, linux, outdoors]` | `f1b-dup`: `linux` kept in the entry; `f1b-down`: outdoors selected after Down; `f1b-taken`: outdoors added and the entry cleared |
| f1c | t7z3's actions, then Empty list `type first; key Return`, then `ctrlclick 632,840` | as t7z3 (SetList), then `empty list: [first]` | Garden plan in a second window |
| t7d2 | `click 800,199; type ga; key Down; key Return; type #new,; key shift+Tab` | `tags: [homelab, linux, garden, new]` | Shift+Tab skips the chips: Status's field has focus |
| t7g | `click 800,199; key BackSpace` (shot), `key Left` (shot), `key Right Right; type x; key Escape; key BackSpace; key Delete` (shot) | `tags: [homelab]` | linux focused with its ×, then homelab, then linux gone and the entry focused |
| t7h | `move 518,199; click 558,199` (the × on homelab) | `tags: [linux]` | |
| t7i | Aliases `type v` (shot), `key Escape` (shot), `key Escape; type Tour; key Return`; Parts `type RAM,` (shot); Empty list `type first; key Return` | `  - Tour` added to the block list; `empty list: [first]`; Parts unchanged | "Veg patch" suggested (another key); after Esc the list gone and `v` kept; then `first` as a chip |
| t7j | Parts `type RAM,; wshot t7j-dup`; `ctrlclick 632,840`; `win 1; click 530,840; list; sh ls` | nothing | RAM tinted; Garden plan in a second window; `Missing note.md` created and open in window 1 |
| t7k | `ctrlclick 530,840; win 1` (shot); `mclick 530,805`; `win 1; click 700,805; key Tab` (shot); `key shift+F10` (shot); `key Escape; key Left; key Return` | nothing | Missing note's chip now resolved (solid accent, no dashes) after `CatalogChanged`; Weekly review in a new window; focus in See's entry; GTK's menu with Rename Property… and Remove Property; window 1 shows Garden plan |
| t7z3 | Parts `type cable; key Return; key Left Left Left Left; key BackSpace`, diff, `click 700,960; key ctrl+z`, diff, `key ctrl+z` | first `[RAM, "Power supply", cable] # a trailing comment`, then `[SSD, RAM, "Power supply", cable] # …`, then nothing | |
| t7z2 | Tags `type pending; click 83,379` (Home) | `tags: [homelab, linux, pending]` | |
| t7-light / t7-dark (`BURROW_APP_ENV=ADW_DEBUG_COLOR_SCHEME=prefer-dark`) | `move 518,199; wshot …-rest; click 800,199; type o; shot …-suggest` | nothing | A1 / A2 layout; × on hovered homelab; "outdoors" suggested |

**AT-SPI (`t7a11y`):** with the Tags entry focused and `o` typed, `sh DBUS_SESSION_BUS_ADDRESS=$(cat /tmp/app-t7a11y/bus) python3 /src/shots/a11y-chips.py` lists the chips as `list item` named by their text, the entry as `text box` "Tags", and the popover's `list` "Suggestions" with a `list item` "outdoors".

- [x] **Step 8: Commit**

````sh
git add -A crates docs po tools
git commit -m "feat(app): list chips with suggestions, and links in property values (PROP-02, PROP-05, LINK-01)"
# The fix round was a second commit on the same files:
# fix(app): chip suggestions start unselected, refused adds keep their text, spaces end tags (PROP-02, PROP-05, ED-16)
````

### Task 8: The date and date-time pickers

**Files:**
- Create: `crates/burrow/src/properties/dates.rs` (pure date rules, no GTK, 16 unit tests), `crates/burrow/src/properties/date.rs` (`DateField`, the picker popover)
- Modify: `properties/editors.rs`, `properties/row.rs`, `properties/mod.rs`, `style.css`, `tools/sample-vault.sh`, `po/POTFILES`, `po/burrow.pot`, spec §20

**Interfaces:**
- `pub struct DateField` (`date.rs`): `new(&RowModel, with_time: bool, value: &str, Host)`, `widget() -> &gtk::MenuButton`, `with_time()`, `set_value(&str)`, `commit(Commit)`, `grab()`.
- `EditorKind::Date { time: bool, value: String }` and `Editor::Date(DateField)`.
- `date::medium_date` and `date::medium_date_time` (moved from `row.rs`, now `pub(super)`).
- `dates::{Day, month_grid, picked, timed, value_day, parse_date_time, parse_time, week_start, DEFAULT_TIME, GRID_DAYS}`.

**Verification:** container-verified (shots `v8-24h`, `v10-dark-time`, `v10-light-open`, `v6-mismatch`, `v7-menu`; file bytes read with `sh grep`/`cat` after each run). Base: commit 14ec0de on m5-draft; the result is the single commit "feat(app): date and date-time pickers (PROP-02, PROP-05)".

The steps below reproduce the commit exactly: the two new files whole, then each modified file as a unified diff against 14ec0de (apply with `git apply`).

- [x] **Step 1: Create `crates/burrow/src/properties/dates.rs`** (whole file; tests included)

```rust
//! The date picker's rules (PROP-02, PROP-05): calendar days, the month
//! grid, how values are read and written, and the time entry's forms. Pure
//! logic, no GTK, so every rule is unit-tested without a display or a locale.

/// A calendar day. Ordered by date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

/// What a Date & Time value gets when a day is picked and it had no time
/// (§20): the start of a working day.
pub const DEFAULT_TIME: (u32, u32) = (9, 0);

/// The grid always has six weeks, so the popover never changes size.
pub const GRID_DAYS: usize = 42;

pub fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

impl Day {
    /// A real calendar day, years 1 to 9999 (what `YYYY` can write).
    pub fn new(year: i32, month: u32, day: u32) -> Option<Day> {
        ((1..=9999).contains(&year) && (1..=days_in_month(year, month)).contains(&day))
            .then_some(Day { year, month, day })
    }

    /// Exactly `YYYY-MM-DD`, as PROP-02 infers a date.
    pub fn parse(s: &str) -> Option<Day> {
        let mut p = s.split('-');
        let year = digits(p.next()?, 4)?;
        let month = digits(p.next()?, 2)?;
        let day = digits(p.next()?, 2)?;
        if p.next().is_some() {
            return None;
        }
        Day::new(year as i32, month, day)
    }

    /// PROP-05: `YYYY-MM-DD`.
    pub fn iso(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Days since 0001-01-01 (proleptic Gregorian), which was a Monday.
    fn ordinal(&self) -> i64 {
        let y = i64::from(self.year) - 1;
        let before_year = y * 365 + y / 4 - y / 100 + y / 400;
        let before_month: i64 = (1..self.month)
            .map(|m| i64::from(days_in_month(self.year, m)))
            .sum();
        before_year + before_month + i64::from(self.day) - 1
    }

    fn from_ordinal(n: i64) -> Day {
        // 400 years are always 146 097 days.
        let (cycles, mut rest) = (n.div_euclid(146_097), n.rem_euclid(146_097));
        let mut year = (cycles * 400 + 1) as i32;
        loop {
            let len = if is_leap(year) { 366 } else { 365 };
            if rest < len {
                break;
            }
            rest -= len;
            year += 1;
        }
        let mut month = 1;
        loop {
            let len = i64::from(days_in_month(year, month));
            if rest < len {
                break;
            }
            rest -= len;
            month += 1;
        }
        Day {
            year,
            month,
            day: rest as u32 + 1,
        }
    }

    /// 0 for Monday to 6 for Sunday.
    pub fn weekday(&self) -> u32 {
        self.ordinal().rem_euclid(7) as u32
    }

    /// `n` days later (earlier if negative), kept within years 1 to 9999.
    pub fn add_days(&self, n: i64) -> Day {
        let last = Day {
            year: 9999,
            month: 12,
            day: 31,
        };
        Day::from_ordinal((self.ordinal() + n).clamp(0, last.ordinal()))
    }

    /// The same day `n` months later (earlier if negative), or the month's
    /// last day if it is shorter: 31 January plus a month is 28 February.
    pub fn add_months(&self, n: i32) -> Day {
        let months = (self.year * 12 + self.month as i32 - 1 + n).clamp(12, 9999 * 12 + 11);
        let (year, month) = (months / 12, (months % 12) as u32 + 1);
        Day {
            year,
            month,
            day: self.day.min(days_in_month(year, month)),
        }
    }

    pub fn first_of_month(&self) -> Day {
        Day { day: 1, ..*self }
    }

    pub fn same_month(&self, other: &Day) -> bool {
        self.year == other.year && self.month == other.month
    }
}

/// The six weeks shown for `month`: the week holding its first day starts
/// the grid, on `first_weekday` (0 Monday to 6 Sunday). Days of the months
/// either side fill the first and last weeks.
pub fn month_grid(month: Day, first_weekday: u32) -> Vec<Day> {
    let first = month.first_of_month();
    let lead = (first.weekday() + 7 - first_weekday % 7) % 7;
    let start = first.add_days(-i64::from(lead));
    (0..GRID_DAYS as i64).map(|i| start.add_days(i)).collect()
}

/// The locale's first day of the week, 0 Monday to 6 Sunday, from glibc's
/// `_NL_TIME_FIRST_WEEKDAY` (1 is the day `_NL_TIME_WEEK_1STDAY` names) and
/// `_NL_TIME_WEEK_1STDAY` (19971130, a Sunday, or 19971201, a Monday), as
/// GtkCalendar reads them. `None` when they make no sense.
pub fn week_start(first_weekday: u8, week_1stday: u32) -> Option<u32> {
    let origin = match week_1stday {
        19971130 => 6,
        19971201 => 0,
        _ => return None,
    };
    (1..=7)
        .contains(&first_weekday)
        .then(|| (origin + u32::from(first_weekday) - 1) % 7)
}

/// A time of day as a value writes it. `second` is kept as written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    pub hour: u32,
    pub minute: u32,
    pub second: Option<u32>,
}

/// `YYYY-MM-DDTHH:MM[:SS]`, as PROP-02 infers a date-time.
pub fn parse_date_time(s: &str) -> Option<(Day, Time)> {
    let (date, time) = s.split_once('T')?;
    let day = Day::parse(date)?;
    let mut t = time.split(':');
    let hour = digits(t.next()?, 2).filter(|h| *h <= 23)?;
    let minute = digits(t.next()?, 2).filter(|m| *m <= 59)?;
    let second = match t.next() {
        None => None,
        Some(s) => Some(digits(s, 2).filter(|s| *s <= 59)?),
    };
    t.next().is_none().then_some((
        day,
        Time {
            hour,
            minute,
            second,
        },
    ))
}

/// The day a value names: a date, or a date-time's date.
pub fn value_day(value: &str) -> Option<Day> {
    Day::parse(value).or_else(|| parse_date_time(value).map(|(d, _)| d))
}

/// What a row holds once `day` is picked (PROP-05). A Date writes
/// `YYYY-MM-DD`. A Date & Time keeps the time it had exactly, seconds and
/// all, or gets [`DEFAULT_TIME`].
pub fn picked(old: &str, day: Day, with_time: bool) -> String {
    if !with_time {
        return day.iso();
    }
    match old
        .split_once('T')
        .filter(|_| parse_date_time(old).is_some())
    {
        Some((_, time)) => format!("{}T{time}", day.iso()),
        None => {
            let (h, m) = DEFAULT_TIME;
            format!("{}T{h:02}:{m:02}", day.iso())
        }
    }
}

/// PROP-05: a date-time with a time the user set, `YYYY-MM-DDTHH:MM`.
pub fn timed(day: Day, hour: u32, minute: u32) -> String {
    format!("{}T{hour:02}:{minute:02}", day.iso())
}

/// What the time entry accepts (PROP-02): `HH:MM` or `H:MM` on a 24-hour
/// clock, and `h:mm` followed by am or pm, in either case, with or without a
/// space and dots. `am` and `pm` are the locale's own words as well.
pub fn parse_time(text: &str, am: &str, pm: &str) -> Option<(u32, u32)> {
    let text = text.trim().to_lowercase();
    let suffix = |words: &[&str]| -> Option<String> {
        words
            .iter()
            .map(|w| w.trim().to_lowercase())
            .filter(|w| !w.is_empty())
            .find_map(|w| {
                text.strip_suffix(w.as_str())
                    .map(|t| t.trim_end().to_string())
            })
    };
    let (clock, afternoon) = match suffix(&[pm, "pm", "p.m.", "p.m"]) {
        Some(t) => (t, Some(true)),
        None => match suffix(&[am, "am", "a.m.", "a.m"]) {
            Some(t) => (t, Some(false)),
            None => (text.clone(), None),
        },
    };
    let (h, m) = clock.split_once(':')?;
    if !(1..=2).contains(&h.len()) {
        return None;
    }
    let hour = digits(h, h.len())?;
    let minute = digits(m, 2).filter(|m| *m <= 59)?;
    let hour = match afternoon {
        None => hour.le(&23).then_some(hour)?,
        Some(pm) => {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour % 12 + if pm { 12 } else { 0 }
        }
    };
    Some((hour, minute))
}

/// Exactly `n` ASCII digits.
fn digits(s: &str, n: usize) -> Option<u32> {
    (s.len() == n && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(year: i32, month: u32, day: u32) -> Day {
        Day::new(year, month, day).unwrap()
    }

    #[test]
    fn leap_years_follow_the_gregorian_rule() {
        assert!(is_leap(2024));
        assert!(!is_leap(2026));
        assert!(!is_leap(1900));
        assert!(is_leap(2000));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2026, 11), 30);
        assert!(Day::new(2026, 2, 29).is_none());
        assert!(Day::new(2024, 2, 29).is_some());
        assert!(Day::new(2026, 13, 1).is_none());
        assert!(Day::new(0, 1, 1).is_none());
    }

    #[test]
    fn weekdays_are_right() {
        // B2: 1 November 2026 is a Sunday, the 14th a Saturday.
        assert_eq!(d(2026, 11, 1).weekday(), 6);
        assert_eq!(d(2026, 11, 14).weekday(), 5);
        assert_eq!(d(1, 1, 1).weekday(), 0);
        assert_eq!(d(2000, 1, 1).weekday(), 5);
        assert_eq!(d(2024, 2, 29).weekday(), 3);
        assert_eq!(d(9999, 12, 31).weekday(), 4);
    }

    #[test]
    fn days_and_months_add_across_boundaries() {
        assert_eq!(d(2026, 11, 30).add_days(1), d(2026, 12, 1));
        assert_eq!(d(2026, 12, 31).add_days(1), d(2027, 1, 1));
        assert_eq!(d(2024, 3, 1).add_days(-1), d(2024, 2, 29));
        assert_eq!(d(2026, 11, 14).add_days(-7), d(2026, 11, 7));
        assert_eq!(d(2026, 11, 14).add_days(365), d(2027, 11, 14));
        assert_eq!(d(2026, 1, 31).add_months(1), d(2026, 2, 28));
        assert_eq!(d(2024, 1, 31).add_months(1), d(2024, 2, 29));
        assert_eq!(d(2026, 12, 15).add_months(1), d(2027, 1, 15));
        assert_eq!(d(2026, 1, 15).add_months(-1), d(2025, 12, 15));
        assert_eq!(d(2026, 3, 31).add_months(-13), d(2025, 2, 28));
        // The ends of what YYYY can write hold.
        assert_eq!(d(1, 1, 1).add_days(-1), d(1, 1, 1));
        assert_eq!(d(9999, 12, 31).add_days(1), d(9999, 12, 31));
        assert_eq!(d(1, 1, 5).add_months(-1), d(1, 1, 5));
        assert_eq!(d(9999, 12, 5).add_months(1), d(9999, 12, 5));
    }

    #[test]
    fn ordinals_round_trip() {
        for day in [d(1, 1, 1), d(1600, 2, 29), d(2026, 11, 14), d(9999, 12, 31)] {
            assert_eq!(Day::from_ordinal(day.ordinal()), day);
        }
    }

    #[test]
    fn the_grid_matches_b2() {
        let grid = month_grid(d(2026, 11, 14), 0);
        assert_eq!(grid.len(), 42);
        assert_eq!(grid[0], d(2026, 10, 26));
        assert_eq!(grid[6], d(2026, 11, 1));
        assert_eq!(grid[35], d(2026, 11, 30));
        assert_eq!(grid[41], d(2026, 12, 6));
    }

    #[test]
    fn the_grid_starts_on_the_first_weekday() {
        // Sunday first: November 2026 starts the grid on its own first day.
        let grid = month_grid(d(2026, 11, 1), 6);
        assert_eq!(grid[0], d(2026, 11, 1));
        assert_eq!(grid[41], d(2026, 12, 12));
        // Saturday first.
        assert_eq!(month_grid(d(2026, 11, 1), 5)[0], d(2026, 10, 31));
    }

    #[test]
    fn months_starting_on_each_weekday() {
        // 2026: Jun starts Mon, Sep Tue, Apr Wed, Jan Thu, May Fri, Aug Sat, Feb Sun.
        for (month, weekday) in [(6, 0), (9, 1), (4, 2), (1, 3), (5, 4), (8, 5), (2, 6)] {
            let first = d(2026, month, 1);
            assert_eq!(first.weekday(), weekday, "{month}");
            for fw in 0..7 {
                let grid = month_grid(first, fw);
                let at = grid.iter().position(|g| *g == first).unwrap();
                assert!(at < 7, "{month} {fw}");
                assert_eq!(grid[0].weekday(), fw, "{month} {fw}");
                // Every day of the month is in the grid, in order.
                let last = d(2026, month, days_in_month(2026, month));
                let end = grid.iter().position(|g| *g == last).unwrap();
                assert_eq!(end - at + 1, days_in_month(2026, month) as usize);
            }
        }
    }

    #[test]
    fn february_fills_its_grid_in_common_and_leap_years() {
        // February 2027 starts on a Monday and has 28 days: four whole weeks,
        // then two of March.
        let grid = month_grid(d(2027, 2, 1), 0);
        assert_eq!(grid[0], d(2027, 2, 1));
        assert_eq!(grid[28], d(2027, 3, 1));
        let grid = month_grid(d(2024, 2, 10), 0);
        assert_eq!(grid[0], d(2024, 1, 29));
        assert!(grid.contains(&d(2024, 2, 29)));
        assert_eq!(grid[32], d(2024, 3, 1));
    }

    #[test]
    fn the_first_weekday_comes_from_glibc() {
        // en_US and C: first weekday 1 from Sunday.
        assert_eq!(week_start(1, 19971130), Some(6));
        // en_GB, de_DE: 2 from Sunday, Monday.
        assert_eq!(week_start(2, 19971130), Some(0));
        // ar_EG: 7 from Sunday, Saturday.
        assert_eq!(week_start(7, 19971130), Some(5));
        // A Monday origin.
        assert_eq!(week_start(1, 19971201), Some(0));
        assert_eq!(week_start(7, 19971201), Some(6));
        assert_eq!(week_start(0, 19971130), None);
        assert_eq!(week_start(1, 0), None);
    }

    #[test]
    fn dates_parse_and_write_exactly() {
        assert_eq!(Day::parse("2026-11-14"), Some(d(2026, 11, 14)));
        assert_eq!(Day::parse("2024-02-29"), Some(d(2024, 2, 29)));
        for bad in [
            "2026-02-29",
            "2026-1-14",
            "2026-11-14T09:30",
            "26-11-14",
            "2026-11-14 ",
            "",
            "soon",
        ] {
            assert_eq!(Day::parse(bad), None, "{bad}");
        }
        assert_eq!(d(2026, 1, 5).iso(), "2026-01-05");
        assert_eq!(d(7, 1, 5).iso(), "0007-01-05");
    }

    #[test]
    fn date_times_parse_with_and_without_seconds() {
        let t = |hour, minute, second| Time {
            hour,
            minute,
            second,
        };
        assert_eq!(
            parse_date_time("2026-11-14T09:30"),
            Some((d(2026, 11, 14), t(9, 30, None)))
        );
        assert_eq!(
            parse_date_time("2026-11-14T23:59:05"),
            Some((d(2026, 11, 14), t(23, 59, Some(5))))
        );
        for bad in [
            "2026-11-14",
            "2026-11-14T24:00",
            "2026-11-14T9:30",
            "2026-11-14T09:60",
            "2026-11-14T09:30:60",
            "2026-11-14T09:30:05:01",
            "2026-11-14 09:30",
        ] {
            assert_eq!(parse_date_time(bad), None, "{bad}");
        }
        assert_eq!(value_day("2026-11-14T09:30"), Some(d(2026, 11, 14)));
        assert_eq!(value_day("2026-11-14"), Some(d(2026, 11, 14)));
        assert_eq!(value_day(""), None);
    }

    #[test]
    fn picking_a_day_writes_the_value() {
        let day = d(2026, 12, 3);
        assert_eq!(picked("2026-11-14", day, false), "2026-12-03");
        assert_eq!(picked("", day, false), "2026-12-03");
        // A date-time keeps its time, seconds and all.
        assert_eq!(picked("2026-11-14T18:05", day, true), "2026-12-03T18:05");
        assert_eq!(
            picked("2026-11-14T18:05:42", day, true),
            "2026-12-03T18:05:42"
        );
        // Or gets the default time.
        assert_eq!(picked("", day, true), "2026-12-03T09:00");
        assert_eq!(picked("2026-11-14", day, true), "2026-12-03T09:00");
    }

    #[test]
    fn a_set_time_is_written_without_seconds() {
        assert_eq!(timed(d(2026, 11, 14), 7, 5), "2026-11-14T07:05");
    }

    #[test]
    fn the_time_entry_reads_a_24_hour_clock() {
        for (text, want) in [
            ("09:30", (9, 30)),
            ("9:30", (9, 30)),
            (" 23:59 ", (23, 59)),
            ("0:00", (0, 0)),
            ("00:05", (0, 5)),
        ] {
            assert_eq!(parse_time(text, "", ""), Some(want), "{text}");
        }
        for bad in [
            "24:00", "9:60", "930", "9:3", "123:00", "", "nine", ":30", "9:30:00",
        ] {
            assert_eq!(parse_time(bad, "", ""), None, "{bad}");
        }
    }

    #[test]
    fn the_time_entry_reads_a_12_hour_clock() {
        for (text, want) in [
            ("9:30 AM", (9, 30)),
            ("9:30 PM", (21, 30)),
            ("9:30pm", (21, 30)),
            ("12:00 am", (0, 0)),
            ("12:15 PM", (12, 15)),
            ("11:59 p.m.", (23, 59)),
            ("1:05 a.m.", (1, 5)),
            // The 24-hour forms still work.
            ("21:30", (21, 30)),
        ] {
            assert_eq!(parse_time(text, "AM", "PM"), Some(want), "{text}");
        }
        for bad in ["13:00 pm", "0:30 am", "9:30 xm", "pm"] {
            assert_eq!(parse_time(bad, "AM", "PM"), None, "{bad}");
        }
        // The locale's own words.
        assert_eq!(parse_time("9:30 nachm.", "vorm.", "nachm."), Some((21, 30)));
    }

    #[test]
    fn a_malformed_old_time_gets_the_default_and_months_clamp() {
        assert_eq!(
            picked("2026-11-14T99:99", d(2026, 11, 20), true),
            "2026-11-20T09:00"
        );
        assert_eq!(picked("soon", d(2026, 11, 20), true), "2026-11-20T09:00");
        // Jan 31, a month on twice: the 28th, not back to the 31st.
        assert_eq!(d(2026, 1, 31).add_months(1).add_months(1), d(2026, 3, 28));
    }
}
```

- [x] **Step 2: Create `crates/burrow/src/properties/date.rs`** (whole file)

```rust
//! The Date and Date & Time editors (PROP-02, board B2): the value at rest
//! is a button that opens the date picker under it, a month of days with
//! Clear and Today, and for a date-time a time entry too.
//!
//! The picker is a grid of buttons, not a `GtkCalendar`: B2's header puts the
//! month and year between one pair of arrows where GtkCalendar has a pair for
//! each, and GtkCalendar's days can't be focused or named one by one, which
//! PROP-02's keyboard and screen reader rules need (§20).

use super::dates::{self, Day};
use super::display::{self, RowModel};
use super::editors::Commit;
use super::{Host, PropEdit};
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::edit::NewValue;
use relm4::gtk::{self, gdk, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// PROP-02: the locale's medium date. UTC only carries the fields: a date in
/// a file has no time zone, so nothing may shift it.
pub(super) fn medium_date(year: i32, month: u32, day: u32) -> Option<String> {
    // Translators: a date as GLib's g_date_time_format writes it, "14 Nov 2026".
    format_day(year, month, day, &gettext("%-e %b %Y"))
}

fn format_day(year: i32, month: u32, day: u32, format: &str) -> Option<String> {
    let date = glib::DateTime::from_utc(year, month as i32, day as i32, 0, 0, 0.0).ok()?;
    date.format(format).ok().map(String::from)
}

/// `day` through a `g_date_time_format` format.
fn day_text(day: Day, format: &str) -> String {
    format_day(day.year, day.month, day.day, format).unwrap_or_else(|| day.iso())
}

/// Whether this locale writes times on a 12-hour clock.
pub(super) fn locale_twelve_hour() -> bool {
    glib::DateTime::from_utc(2026, 1, 1, 13, 0, 0.0)
        .and_then(|t| t.format("%X"))
        .is_ok_and(|t| display::twelve_hour_clock(&t))
}

/// PROP-02's short time, on the locale's clock.
fn short_time(hour: u32, minute: u32) -> Option<String> {
    let t = glib::DateTime::from_utc(2026, 1, 1, hour as i32, minute as i32, 0.0).ok()?;
    let text = t
        .format(display::short_time_format(locale_twelve_hour()))
        .ok()?;
    Some(text.trim().to_string())
}

/// PROP-02: the locale's medium date and short time.
pub(super) fn medium_date_time(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
) -> Option<String> {
    let time = short_time(hour, minute)?;
    let day = medium_date(year, month, day)?;
    // Translators: a date and a time, "14 Nov 2026, 09:30".
    Some(gettext_f(
        "{date}, {time}",
        &[("date", &day), ("time", &time)],
    ))
}

/// What the time entry shows for `value`: its time on the locale's clock,
/// or nothing.
fn time_text(value: &str) -> String {
    dates::parse_date_time(value)
        .and_then(|(_, t)| short_time(t.hour, t.minute))
        .unwrap_or_default()
}

/// The locale's words for morning and afternoon, which the time entry reads.
fn am_pm() -> (String, String) {
    let word = |hour| {
        glib::DateTime::from_utc(2026, 1, 1, hour, 0, 0.0)
            .and_then(|t| t.format("%p"))
            .map(String::from)
            .unwrap_or_default()
    };
    (word(1), word(13))
}

/// Today on the user's clock.
fn today() -> Day {
    glib::DateTime::now_local()
        .ok()
        .and_then(|t| Day::new(t.year(), t.month() as u32, t.day_of_month() as u32))
        .unwrap_or(Day {
            year: 2026,
            month: 1,
            day: 1,
        })
}

/// The locale's first day of the week, 0 Monday to 6 Sunday: as the locale
/// says, or Monday, as ISO 8601 has it, when it can't say (§20).
fn first_weekday() -> u32 {
    locale_week_start().unwrap_or(0)
}

/// The C and POSIX locales have no week of their own.
fn is_c_locale(name: &str) -> bool {
    name == "C" || name == "POSIX" || name.starts_with("C.")
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn locale_week_start() -> Option<u32> {
    use std::ffi::{CStr, c_char, c_int};
    // glibc's <locale.h> and <langinfo.h>: LC_TIME, _NL_ITEM (LC_TIME, 102)
    // and _NL_ITEM (LC_TIME, 104).
    const LC_TIME: c_int = 2;
    const NL_TIME_WEEK_1STDAY: c_int = 0x20066;
    const NL_TIME_FIRST_WEEKDAY: c_int = 0x20068;
    unsafe extern "C" {
        fn setlocale(category: c_int, locale: *const c_char) -> *const c_char;
        fn nl_langinfo(item: c_int) -> *const c_char;
    }
    // SAFETY: both only read the current locale, on the main thread, where
    // GTK set it, and each result is read at once. setlocale with a null
    // locale names the current one. nl_langinfo returns a pointer into the
    // locale's data: for _NL_TIME_WEEK_1STDAY the pointer's value is the
    // number itself, as GtkCalendar reads it; for _NL_TIME_FIRST_WEEKDAY it
    // points at a byte.
    let (c_locale, origin, first) = unsafe {
        let name = setlocale(LC_TIME, std::ptr::null());
        let c_locale = name.is_null() || is_c_locale(&CStr::from_ptr(name).to_string_lossy());
        let origin = nl_langinfo(NL_TIME_WEEK_1STDAY) as usize as u32;
        let first = nl_langinfo(NL_TIME_FIRST_WEEKDAY);
        (
            c_locale,
            origin,
            if first.is_null() { 0 } else { *first as u8 },
        )
    };
    if c_locale {
        return None;
    }
    dates::week_start(first, origin)
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn locale_week_start() -> Option<u32> {
    None
}

/// What a screen reader hears for a day: the whole date.
fn full_date(day: Day) -> String {
    // Translators: a day in the date picker as a screen reader reads it, as
    // GLib's g_date_time_format writes it: "Saturday 14 November 2026".
    day_text(day, &gettext("%A %-e %B %Y"))
}

/// The picker's header: "November 2026".
fn month_title(day: Day) -> String {
    // Translators: the date picker's month and year, as GLib's
    // g_date_time_format writes them: "November 2026".
    day_text(day, &gettext("%B %Y"))
}

/// What a day's state adds to its name (PROP-02).
fn day_description(selected: bool, today: bool) -> String {
    match (selected, today) {
        (true, true) => gettext("Selected, today"),
        (true, false) => gettext("Selected"),
        (false, true) => gettext("Today"),
        (false, false) => String::new(),
    }
}

/// Where the picker's start edge sits, from the value column (B2).
const POPOVER_X: i32 = -14;
/// How far in from that edge its arrow points (B2).
const POPOVER_ARROW: i32 = 19;
/// The value's pill inside its 36 px row: `style.css`'s margin and height.
const PILL_MARGIN: i32 = 3;
const PILL_HEIGHT: i32 = 30;

/// The popover and what it shows. Built the first time it opens.
struct Picker {
    popover: gtk::Popover,
    title: gtk::Label,
    grid: gtk::Grid,
    days: Vec<gtk::Button>,
    /// The day each button shows.
    shown: RefCell<Vec<Day>>,
    time: gtk::Entry,
    /// The day keyboard focus is on, or would be: the grid shows its month.
    focus: Cell<Day>,
    /// The day the value names.
    selected: Cell<Option<Day>>,
    first_weekday: u32,
    /// A commit closed the popover (or it has closed): nothing is left to commit.
    done: Cell<bool>,
    /// Esc was pressed: the popover is closing without committing the time.
    /// Cleared again once the key has been handled, so an Esc that only
    /// closed the entry's own menu doesn't count.
    esc: Cell<bool>,
    /// A press on a day, Clear or Today moved focus out of the time entry:
    /// the click makes the one edit, with the typed time in it.
    acting: Cell<bool>,
    /// The user has changed the time since it was set.
    time_touched: Cell<bool>,
    programmatic: Cell<bool>,
}

impl Picker {
    /// Show `focus`'s month.
    fn refresh(&self) {
        let focus = self.focus.get();
        let (today, selected) = (today(), self.selected.get());
        let title = month_title(focus);
        self.title.set_label(&title);
        self.grid
            .update_property(&[gtk::accessible::Property::Label(&title)]);
        let grid = dates::month_grid(focus, self.first_weekday);
        for (button, day) in self.days.iter().zip(&grid) {
            if let Some(label) = button.child().and_downcast::<gtk::Label>() {
                label.set_label(&day_text(*day, "%-e"));
            }
            let states = [
                ("other-month", !day.same_month(&focus)),
                ("today", *day == today),
                ("selected", Some(*day) == selected),
            ];
            for (class, on) in states {
                if on {
                    button.add_css_class(class);
                } else {
                    button.remove_css_class(class);
                }
            }
            // One keyboard stop for the grid: the arrow keys move in it.
            button.set_focusable(*day == focus);
            button.update_property(&[
                gtk::accessible::Property::Label(&full_date(*day)),
                gtk::accessible::Property::Description(&day_description(
                    Some(*day) == selected,
                    *day == today,
                )),
            ]);
        }
        *self.shown.borrow_mut() = grid;
    }

    fn focused_button(&self) -> Option<gtk::Button> {
        let focus = self.focus.get();
        let at = self.shown.borrow().iter().position(|d| *d == focus)?;
        self.days.get(at).cloned()
    }

    /// Move keyboard focus to `day`, showing its month.
    fn move_to(&self, day: Day) {
        self.focus.set(day);
        self.refresh();
        if let Some(b) = self.focused_button() {
            b.grab_focus();
        }
    }

    fn set_time_text(&self, text: &str) {
        self.programmatic.set(true);
        self.time.set_text(text);
        self.programmatic.set(false);
        self.time_touched.set(false);
        self.set_time_invalid(false);
    }

    fn set_time_invalid(&self, invalid: bool) {
        let state = if invalid {
            self.time.add_css_class("error");
            gtk::AccessibleInvalidState::True
        } else {
            self.time.remove_css_class("error");
            gtk::AccessibleInvalidState::False
        };
        self.time
            .update_state(&[gtk::accessible::State::Invalid(state)]);
        let why = if invalid {
            gettext("This isn't a time")
        } else {
            String::new()
        };
        self.time
            .update_property(&[gtk::accessible::Property::Description(&why)]);
    }

    /// The typed time: `None` if untouched, `Some(None)` if it isn't a time.
    fn typed_time(&self) -> Option<Option<(u32, u32)>> {
        if !self.time_touched.get() {
            return None;
        }
        let (am, pm) = am_pm();
        Some(dates::parse_time(&self.time.text(), &am, &pm))
    }
}

struct DateState {
    button: gtk::MenuButton,
    label: gtk::Label,
    /// The value the note holds, as written.
    value: RefCell<String>,
    /// Date & Time rather than Date.
    with_time: bool,
    index: usize,
    key: String,
    /// The key as the row shows it.
    name: String,
    host: Host,
    picker: RefCell<Option<Rc<Picker>>>,
}

impl DateState {
    fn picker(&self) -> Option<Rc<Picker>> {
        self.picker.borrow().clone()
    }

    fn show_value(&self) {
        let value = self.value.borrow().clone();
        let text = if self.with_time {
            display::date_time_text(&value, &medium_date_time)
        } else {
            display::date_text(&value, &medium_date)
        };
        self.label.set_label(&text);
        // An empty value fills the column, so there is something to click.
        let empty = text.is_empty();
        self.button.set_hexpand(empty);
        self.button.set_halign(if empty {
            gtk::Align::Fill
        } else {
            gtk::Align::Start
        });
        let name = if text.is_empty() {
            self.name.clone()
        } else {
            gettext_f("{key}: {value}", &[("key", &self.name), ("value", &text)])
        };
        // The type is the description: without one, GTK makes one from the
        // open picker's days ("Selected Today"). The toggle inside the menu
        // button is what takes focus, so it gets both too.
        let kind = if self.with_time {
            gettext("Date & Time")
        } else {
            gettext("Date")
        };
        let inner = self.button.first_child();
        let widgets = std::iter::once(self.button.upcast_ref::<gtk::Widget>()).chain(&inner);
        for w in widgets {
            w.update_property(&[
                gtk::accessible::Property::Label(&name),
                gtk::accessible::Property::Description(&kind),
            ]);
        }
    }

    /// Close the picker, then write `value`: one undo step.
    fn send(&self, value: NewValue) {
        if let Some(p) = self.picker() {
            p.done.set(true);
            p.time_touched.set(false);
        }
        self.button.popdown();
        self.host.edit(PropEdit::Set {
            index: self.index,
            key: self.key.clone(),
            value,
        });
    }

    /// PROP-02: picking a day commits at once and closes. A time typed and
    /// not yet committed goes with it.
    /// A time that isn't one keeps the popover open, the entry marked, and
    /// writes nothing. A typed time equal to the value's own is no change,
    /// so seconds survive.
    fn pick(&self, day: Day) {
        let typed = match self.picker().and_then(|p| p.typed_time()) {
            Some(None) if self.with_time => {
                if let Some(p) = self.picker() {
                    p.set_time_invalid(true);
                }
                return;
            }
            Some(Some(time)) if self.with_time && !self.same_time(time) => Some(time),
            _ => None,
        };
        let value = match typed {
            Some((h, m)) => dates::timed(day, h, m),
            None => dates::picked(&self.value.borrow(), day, self.with_time),
        };
        self.send(NewValue::Text(value));
    }

    /// Whether the value already has this hour and minute.
    fn same_time(&self, (hour, minute): (u32, u32)) -> bool {
        dates::parse_date_time(&self.value.borrow())
            .is_some_and(|(_, t)| (t.hour, t.minute) == (hour, minute))
    }

    /// Commit a typed time on the value's day, or today's. False if what was
    /// typed isn't a time: the entry is marked and nothing is written.
    fn commit_time(&self, close: bool) -> bool {
        let Some(p) = self.picker() else { return true };
        match p.typed_time() {
            None => true,
            Some(None) => {
                p.set_time_invalid(true);
                false
            }
            // Retyping the time the value has changes nothing.
            Some(Some(time)) if self.same_time(time) => {
                p.time_touched.set(false);
                if close {
                    p.done.set(true);
                    self.button.popdown();
                }
                true
            }
            Some(Some((h, m))) => {
                // An empty value gets today's date with the time (§20).
                let day = p.selected.get().unwrap_or_else(today);
                let value = NewValue::Text(dates::timed(day, h, m));
                if close {
                    self.send(value);
                } else {
                    p.time_touched.set(false);
                    self.host.edit(PropEdit::Set {
                        index: self.index,
                        key: self.key.clone(),
                        value,
                    });
                }
                true
            }
        }
    }

    /// The picker as the value says, about to open.
    fn open(&self, p: &Picker) {
        let value = self.value.borrow().clone();
        let selected = dates::value_day(&value);
        p.selected.set(selected);
        p.focus.set(selected.unwrap_or_else(today));
        p.done.set(false);
        p.esc.set(false);
        p.acting.set(false);
        p.grid.remove_css_class("keyboard");
        p.set_time_text(&time_text(&value));
        p.refresh();
    }
}

/// A Date or Date & Time value: a button showing the value as A1 does, which
/// opens the picker (B2). Click, Enter or Space open it.
#[derive(Clone)]
pub struct DateField(Rc<DateState>);

impl DateField {
    pub fn new(model: &RowModel, with_time: bool, value: &str, host: Host) -> Self {
        relm4::view! {
            button = gtk::MenuButton {
                set_has_frame: false,
                set_valign: gtk::Align::Center,
                add_css_class: "property-date",

                #[wrap(Some)]
                #[name = "label"]
                set_child = &gtk::Label {
                    set_xalign: 0.0,
                    add_css_class: "property-text",
                },
            }
        }
        let field = Self(Rc::new(DateState {
            button,
            label,
            value: RefCell::new(value.to_string()),
            with_time,
            index: model.index,
            key: model.key.clone(),
            name: model.label.clone(),
            host,
            picker: RefCell::default(),
        }));
        field.0.show_value();
        let weak = Rc::downgrade(&field.0);
        field.0.button.set_create_popup_func(move |_| {
            let Some(st) = weak.upgrade() else { return };
            let picker = st.picker().unwrap_or_else(|| {
                let p = build_picker(&st);
                *st.picker.borrow_mut() = Some(p.clone());
                p
            });
            st.open(&picker);
        });
        field
    }

    pub fn widget(&self) -> &gtk::MenuButton {
        &self.0.button
    }

    /// Date & Time rather than Date.
    pub fn with_time(&self) -> bool {
        self.0.with_time
    }

    /// The note's value changed.
    pub fn set_value(&self, value: &str) {
        let st = &self.0;
        if *st.value.borrow() == value {
            return;
        }
        *st.value.borrow_mut() = value.to_string();
        st.show_value();
        // A commit that leaves the picker open (the time, on focus leaving)
        // shows its day.
        if let Some(p) = st.picker().filter(|p| p.popover.is_visible()) {
            let selected = dates::value_day(value);
            p.selected.set(selected);
            if let Some(day) = selected {
                p.focus.set(day);
            }
            p.refresh();
            if !p.time_touched.get() {
                p.set_time_text(&time_text(value));
            }
        }
    }

    /// The note is being left: a typed time goes in, and the picker closes.
    pub fn commit(&self, _how: Commit) {
        let st = &self.0;
        if let Some(p) = st.picker().filter(|p| p.popover.is_visible()) {
            st.commit_time(false);
            p.done.set(true);
            p.popover.popdown();
        }
    }

    pub fn grab(&self) {
        self.0.button.grab_focus();
    }
}

/// The picker, as B2 draws it. The static parts are declared; the days are
/// made in a loop.
fn build_picker(st: &Rc<DateState>) -> Rc<Picker> {
    // Outside `view!`, where xgettext finds them.
    let (previous, next_month) = (gettext("Previous Month"), gettext("Next Month"));
    let (time_name, clear_name, today_name) = (gettext("Time"), gettext("Clear"), gettext("Today"));
    relm4::view! {
        popover = gtk::Popover {
            add_css_class: "date-picker",

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,

                gtk::CenterBox {
                    add_css_class: "date-header",

                    #[wrap(Some)]
                    #[name = "prev"]
                    set_start_widget = &gtk::Button {
                        set_icon_name: "go-previous-symbolic",
                        set_tooltip_text: Some(&previous),
                        add_css_class: "flat",
                        add_css_class: "circular",
                    },
                    #[wrap(Some)]
                    #[name = "title"]
                    set_center_widget = &gtk::Label {
                        add_css_class: "date-title",
                    },
                    #[wrap(Some)]
                    #[name = "next"]
                    set_end_widget = &gtk::Button {
                        set_icon_name: "go-next-symbolic",
                        set_tooltip_text: Some(&next_month),
                        add_css_class: "flat",
                        add_css_class: "circular",
                    },
                },
                #[name = "grid"]
                gtk::Grid {
                    set_column_homogeneous: true,
                    add_css_class: "date-grid",
                },
                gtk::Box {
                    set_visible: st.with_time,
                    set_spacing: 12,
                    add_css_class: "date-time",

                    #[name = "time_label"]
                    gtk::Label {
                        set_label: &time_name,
                        add_css_class: "dim-label",
                    },
                    #[name = "time"]
                    gtk::Entry {
                        set_hexpand: true,
                        set_width_chars: 8,
                    },
                },
                gtk::Box {
                    add_css_class: "date-actions",

                    #[name = "clear"]
                    gtk::Button {
                        set_label: &clear_name,
                        set_hexpand: true,
                        set_halign: gtk::Align::Start,
                        add_css_class: "flat",
                    },
                    #[name = "today_button"]
                    gtk::Button {
                        set_label: &today_name,
                        set_halign: gtk::Align::End,
                    },
                },
            }
        }
    }
    time.update_relation(&[gtk::accessible::Relation::LabelledBy(&[
        time_label.upcast_ref()
    ])]);
    // The weekday names: GLib's, counted from a Monday.
    let first_weekday = first_weekday();
    let monday = Day::new(2026, 11, 2).expect("a real day");
    for col in 0..7 {
        let day = monday.add_days(i64::from((first_weekday + col) % 7));
        relm4::view! {
            weekday = gtk::Label {
                set_label: &day_text(day, "%a"),
                add_css_class: "date-weekday",
            }
        }
        grid.attach(&weekday, col as i32, 0, 1, 1);
    }
    let mut days = Vec::with_capacity(dates::GRID_DAYS);
    for i in 0..dates::GRID_DAYS {
        relm4::view! {
            button = gtk::Button {
                set_halign: gtk::Align::Center,
                set_valign: gtk::Align::Center,
                add_css_class: "date-day",
                #[wrap(Some)]
                set_child = &gtk::Label {},
            }
        }
        grid.attach(&button, (i % 7) as i32, (i / 7) as i32 + 1, 1, 1);
        days.push(button);
    }
    let picker = Rc::new(Picker {
        popover: popover.clone(),
        title,
        grid,
        days,
        shown: RefCell::default(),
        time,
        focus: Cell::new(today()),
        selected: Cell::new(None),
        first_weekday,
        done: Cell::new(false),
        esc: Cell::new(false),
        acting: Cell::new(false),
        time_touched: Cell::new(false),
        programmatic: Cell::new(false),
    });
    connect_picker(st, &picker, [&prev, &next, &clear, &today_button]);
    // The press that takes focus from the time entry is the start of the
    // one edit: the entry's own commit mustn't run first.
    for button in picker.days.iter().chain([&clear, &today_button]) {
        let press = gtk::GestureClick::new();
        press.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&picker);
        press.connect_pressed(move |_, _, _, _| {
            if let Some(p) = weak.upgrade() {
                p.acting.set(true);
            }
        });
        button.add_controller(press);
    }
    st.button.set_popover(Some(&popover));
    // B2: the picker's start edge sits just before the value's pill, with
    // its arrow under the pill's first characters.
    popover.set_halign(gtk::Align::Start);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(
        POPOVER_X,
        PILL_MARGIN,
        2 * POPOVER_ARROW,
        PILL_HEIGHT,
    )));
    picker
}

fn connect_picker(st: &Rc<DateState>, p: &Rc<Picker>, buttons: [&gtk::Button; 4]) {
    let [prev, next, clear, today_button] = buttons;
    // Weak both ways: the popover belongs to the button the state holds.
    for (i, button) in p.days.iter().enumerate() {
        let (st, picker) = (Rc::downgrade(st), Rc::downgrade(p));
        button.connect_clicked(move |_| {
            let (Some(st), Some(p)) = (st.upgrade(), picker.upgrade()) else {
                return;
            };
            let day = p.shown.borrow().get(i).copied();
            if let Some(day) = day {
                st.pick(day);
            }
        });
    }
    for (button, by) in [(prev, -1), (next, 1)] {
        let picker = Rc::downgrade(p);
        button.connect_clicked(move |_| {
            if let Some(p) = picker.upgrade() {
                p.focus.set(p.focus.get().add_months(by));
                p.refresh();
            }
        });
    }
    let weak = Rc::downgrade(st);
    clear.connect_clicked(move |_| {
        if let Some(st) = weak.upgrade() {
            st.send(NewValue::Empty);
        }
    });
    let weak = Rc::downgrade(st);
    today_button.connect_clicked(move |_| {
        if let Some(st) = weak.upgrade() {
            st.pick(today());
        }
    });
    // The arrow keys move the day, PageUp and PageDown the month.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let picker = Rc::downgrade(p);
    keys.connect_key_pressed(move |ctl, key, _, mods| {
        let Some(p) = picker.upgrade() else {
            return glib::Propagation::Proceed;
        };
        // Caps Lock and Num Lock don't count as modifiers.
        if mods.intersects(gtk::accelerator_get_default_mod_mask()) {
            return glib::Propagation::Proceed;
        }
        let rtl = ctl
            .widget()
            .is_some_and(|w| w.direction() == gtk::TextDirection::Rtl);
        let side = if rtl { -1 } else { 1 };
        let focus = p.focus.get();
        let to = match key {
            gdk::Key::Left | gdk::Key::KP_Left => focus.add_days(-side),
            gdk::Key::Right | gdk::Key::KP_Right => focus.add_days(side),
            gdk::Key::Up | gdk::Key::KP_Up => focus.add_days(-7),
            gdk::Key::Down | gdk::Key::KP_Down => focus.add_days(7),
            gdk::Key::Page_Up | gdk::Key::KP_Page_Up => focus.add_months(-1),
            gdk::Key::Page_Down | gdk::Key::KP_Page_Down => focus.add_months(1),
            _ => return glib::Propagation::Proceed,
        };
        p.move_to(to);
        glib::Propagation::Stop
    });
    p.grid.add_controller(keys);
    // Esc closes without a change, the typed time included. Any key marks
    // the grid as used from the keyboard, so its focused day is ringed: a
    // popover's days don't get `:focus-visible` under Xvfb, and the ring
    // mustn't show when the picker is only clicked (B2).
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let picker = Rc::downgrade(p);
    keys.connect_key_pressed(move |_, key, _, mods| {
        let Some(p) = picker.upgrade() else {
            return glib::Propagation::Proceed;
        };
        p.grid.add_css_class("keyboard");
        let plain = !mods.intersects(gtk::accelerator_get_default_mod_mask());
        if key == gdk::Key::Escape && plain {
            p.esc.set(true);
            let weak = Rc::downgrade(&p);
            glib::idle_add_local_once(move || {
                if let Some(p) = weak.upgrade() {
                    p.esc.set(false);
                }
            });
        }
        glib::Propagation::Proceed
    });
    p.popover.add_controller(keys);
    // Opening puts focus on the selected day, or today.
    let picker = Rc::downgrade(p);
    p.popover.connect_map(move |_| {
        if let Some(b) = picker.upgrade().and_then(|p| p.focused_button()) {
            b.grab_focus();
        }
    });
    // The time commits on Enter (and closes), and when focus leaves it.
    let picker = Rc::downgrade(p);
    p.time.connect_changed(move |_| {
        if let Some(p) = picker.upgrade()
            && !p.programmatic.get()
        {
            p.time_touched.set(true);
            p.set_time_invalid(false);
        }
    });
    let weak = Rc::downgrade(st);
    p.time.connect_activate(move |_| {
        if let Some(st) = weak.upgrade() {
            st.commit_time(true);
        }
    });
    let focus = gtk::EventControllerFocus::new();
    let weak = Rc::downgrade(st);
    focus.connect_leave(move |_| {
        let weak = weak.clone();
        // After the focus change, as a text field commits.
        glib::idle_add_local_full(glib::Priority::HIGH, move || {
            if let Some(st) = weak.upgrade()
                && let Some(p) = st.picker()
            {
                let acting = p.acting.replace(false);
                if !acting && !p.done.get() && !p.esc.get() {
                    st.commit_time(false);
                }
            }
            glib::ControlFlow::Break
        });
    });
    p.time.add_controller(focus);
    // Closing by a click outside commits a typed time; Esc doesn't.
    let weak = Rc::downgrade(st);
    p.popover.connect_closed(move |_| {
        let Some(st) = weak.upgrade() else { return };
        if st.picker().is_some_and(|p| !p.done.get() && !p.esc.get()) {
            st.commit_time(false);
        }
        if let Some(p) = st.picker() {
            p.done.set(true);
        }
    });
}
```

- [x] **Step 3: Apply the modifications** (`mod.rs` adds `mod date; mod dates;`; `editors.rs` adds `EditorKind::Date`, `Editor::Date`; `row.rs` builds it and drops the moved date helpers; `style.css`; `sample-vault.sh`; `po/POTFILES`; core `is_date` rejects year 0000 with a core test; §20 gets the decisions)

Save as `task-8.diff`, run `git apply task-8.diff`. It is the diff from 14ec0de to the final state, so it already includes the fix round:

```diff
diff --git a/crates/burrow-core/src/frontmatter/mod.rs b/crates/burrow-core/src/frontmatter/mod.rs
index ad30c5c..c450134 100644
--- a/crates/burrow-core/src/frontmatter/mod.rs
+++ b/crates/burrow-core/src/frontmatter/mod.rs
@@ -278,6 +278,10 @@ fn is_date(s: &str) -> bool {
     else {
         return false;
     };
+    // Year 0000 isn't a date the picker can show (it starts at 0001).
+    if year == 0 {
+        return false;
+    }
     let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
     let last = match month {
         1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
diff --git a/crates/burrow-core/src/frontmatter/tests.rs b/crates/burrow-core/src/frontmatter/tests.rs
index 39a7459..c0f83a6 100644
--- a/crates/burrow-core/src/frontmatter/tests.rs
+++ b/crates/burrow-core/src/frontmatter/tests.rs
@@ -861,3 +861,14 @@ fn other_escapes_stay_editable() {
     assert_eq!(b.props[0].read_only, None);
     assert_eq!(b.props[0].value, Value::Text("a\tb\"c".into()));
 }
+
+#[test]
+fn year_zero_is_not_a_date() {
+    for (v, ty) in [
+        ("0000-01-01", PropType::Date),
+        ("0000-01-01T09:00", PropType::DateTime),
+    ] {
+        assert!(!fits(&Value::Text(v.into()), ty), "{v}");
+    }
+    assert!(fits(&Value::Text("0001-01-01".into()), PropType::Date));
+}
diff --git a/crates/burrow/src/properties/editors.rs b/crates/burrow/src/properties/editors.rs
index 2a2dafd..341541a 100644
--- a/crates/burrow/src/properties/editors.rs
+++ b/crates/burrow/src/properties/editors.rs
@@ -1,12 +1,12 @@
 //! The value editors of a property row (PROP-02): an inline entry for text,
-//! numbers and values that don't fit their type, a checkbox, and chips for
-//! lists (`chips.rs`). Rows of the other types stay display-only until their
-//! own editors exist.
+//! numbers and values that don't fit their type, a checkbox, chips for lists
+//! (`chips.rs`) and the date picker for dates and date-times (`date.rs`).
 //!
 //! An entry commits on Enter and when focus leaves it, and Esc restores the
 //! value (§20). A commit is a [`PropEdit`] the block turns into one undo step.
 
 use super::chips::ChipField;
+use super::date::DateField;
 use super::display::{RowModel, RowState, Shown};
 use super::links::LinkText;
 use super::{Host, PropEdit};
@@ -34,6 +34,11 @@ pub enum EditorKind {
     Check(bool),
     /// A list's items, as written.
     Chips(Vec<String>),
+    /// A date, or with `time` a date-time, as written; empty for no value.
+    Date {
+        time: bool,
+        value: String,
+    },
     /// Display-only: read-only values, and types whose editors come later.
     None,
 }
@@ -45,12 +50,23 @@ pub fn editor_kind(model: &RowModel) -> EditorKind {
         RowState::Value(Shown::Number(s)) => EditorKind::Field(Mode::Number, s.clone()),
         RowState::Value(Shown::Check(on)) => EditorKind::Check(*on),
         RowState::Value(Shown::Chips(items)) => EditorKind::Chips(items.clone()),
+        RowState::Value(Shown::Date(s)) => EditorKind::Date {
+            time: false,
+            value: s.clone(),
+        },
+        RowState::Value(Shown::DateTime(s)) => EditorKind::Date {
+            time: true,
+            value: s.clone(),
+        },
         RowState::Value(Shown::Empty) => match model.ty {
             PropType::Text => EditorKind::Field(Mode::Text, String::new()),
             PropType::Number => EditorKind::Field(Mode::Number, String::new()),
             PropType::Checkbox => EditorKind::Check(false),
             PropType::List | PropType::Tags | PropType::Aliases => EditorKind::Chips(Vec::new()),
-            _ => EditorKind::None,
+            PropType::Date | PropType::DateTime => EditorKind::Date {
+                time: model.ty == PropType::DateTime,
+                value: String::new(),
+            },
         },
         RowState::Mismatch {
             raw,
@@ -570,6 +586,7 @@ pub enum Editor {
     Field(TextField),
     Check(CheckField),
     Chips(ChipField),
+    Date(DateField),
     Stop(ValueStop),
 }
 
@@ -578,6 +595,7 @@ impl Editor {
         match self {
             Editor::Field(f) => f.commit(how),
             Editor::Chips(c) => c.commit(how),
+            Editor::Date(d) => d.commit(how),
             _ => {}
         }
     }
@@ -587,6 +605,7 @@ impl Editor {
             Editor::Field(f) => f.grab(),
             Editor::Check(c) => c.grab(),
             Editor::Chips(c) => c.grab(),
+            Editor::Date(d) => d.grab(),
             Editor::Stop(s) => {
                 s.grab_focus();
             }
@@ -734,11 +753,23 @@ mod tests {
         for ty in [PropType::List, PropType::Tags, PropType::Aliases] {
             assert_eq!(kind(ty, Shown::Empty), EditorKind::Chips(Vec::new()));
         }
-        // Dates get their editors in a later task.
-        assert_eq!(kind(PropType::Date, Shown::Empty), EditorKind::None);
+        // Dates get the picker, and an empty date an empty picker.
+        let date = |time, value: &str| EditorKind::Date {
+            time,
+            value: value.into(),
+        };
+        assert_eq!(kind(PropType::Date, Shown::Empty), date(false, ""));
+        assert_eq!(kind(PropType::DateTime, Shown::Empty), date(true, ""));
         assert_eq!(
             kind(PropType::Date, Shown::Date("2026-11-14".into())),
-            EditorKind::None
+            date(false, "2026-11-14")
+        );
+        assert_eq!(
+            kind(
+                PropType::DateTime,
+                Shown::DateTime("2026-11-14T09:30:15".into())
+            ),
+            date(true, "2026-11-14T09:30:15")
         );
     }
 
diff --git a/crates/burrow/src/properties/mod.rs b/crates/burrow/src/properties/mod.rs
index b43eb5d..78b7b3d 100644
--- a/crates/burrow/src/properties/mod.rs
+++ b/crates/burrow/src/properties/mod.rs
@@ -2,6 +2,8 @@
 //! a note's front matter as rows, or a warning when it isn't valid (PROP-06).
 
 mod chips;
+mod date;
+mod dates;
 pub mod display;
 mod editors;
 mod links;
diff --git a/crates/burrow/src/properties/row.rs b/crates/burrow/src/properties/row.rs
index 40b5447..9f39030 100644
--- a/crates/burrow/src/properties/row.rs
+++ b/crates/burrow/src/properties/row.rs
@@ -4,6 +4,7 @@
 
 use super::Host;
 use super::chips::{ChipField, display_chips};
+use super::date::{DateField, medium_date, medium_date_time};
 use super::display::{self, RowModel, RowState, Shown};
 use super::editors::{CheckField, Editor, EditorKind, TextField, ValueStop, editor_kind};
 use super::links::LinkText;
@@ -41,44 +42,6 @@ fn type_name(ty: PropType) -> String {
     }
 }
 
-/// PROP-02: the locale's medium date. UTC only carries the fields: a date in
-/// a file has no time zone, so nothing may shift it.
-fn medium_date(year: i32, month: u32, day: u32) -> Option<String> {
-    let date = glib::DateTime::from_utc(year, month as i32, day as i32, 0, 0, 0.0).ok()?;
-    // Translators: a date as GLib's g_date_time_format writes it, "14 Nov 2026".
-    let format = gettext("%-e %b %Y");
-    date.format(&format).ok().map(String::from)
-}
-
-/// Whether this locale writes times on a 12-hour clock.
-fn locale_twelve_hour() -> bool {
-    glib::DateTime::from_utc(2026, 1, 1, 13, 0, 0.0)
-        .and_then(|t| t.format("%X"))
-        .is_ok_and(|t| display::twelve_hour_clock(&t))
-}
-
-/// PROP-02: the locale's medium date and short time.
-fn medium_date_time(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Option<String> {
-    let date = glib::DateTime::from_utc(
-        year,
-        month as i32,
-        day as i32,
-        hour as i32,
-        minute as i32,
-        0.0,
-    )
-    .ok()?;
-    let time = date
-        .format(display::short_time_format(locale_twelve_hour()))
-        .ok()?;
-    let day = medium_date(year, month, day)?;
-    // Translators: a date and a time, "14 Nov 2026, 09:30".
-    Some(gettext_f(
-        "{date}, {time}",
-        &[("date", &day), ("time", &time)],
-    ))
-}
-
 /// What a value says, as text.
 fn value_text(shown: &Shown) -> String {
     match shown {
@@ -304,6 +267,11 @@ impl PropertyRow {
                 slot.append(check.widget());
                 Some(Editor::Check(check))
             }
+            EditorKind::Date { time, value } => {
+                let date = DateField::new(&model, time, &value, host.clone());
+                slot.append(date.widget());
+                Some(Editor::Date(date))
+            }
             EditorKind::None => None,
         });
         let mut texts = Vec::new();
@@ -401,6 +369,11 @@ impl PropertyRow {
             }
             (Some(Editor::Check(check)), EditorKind::Check(on)) => check.set_value(on),
             (Some(Editor::Chips(chips)), EditorKind::Chips(items)) => chips.set_items(&items),
+            (Some(Editor::Date(date)), EditorKind::Date { time, value })
+                if date.with_time() == time =>
+            {
+                date.set_value(&value)
+            }
             _ => return false,
         }
         self.icon.set_icon_name(Some(icon_name(model.ty)));
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index d5bf5f1..35ddcaf 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -103,6 +103,53 @@ entry.chip-entry:focus-within {
   outline: 2px solid alpha(@accent_color, 0.5);
   outline-offset: 1px;
 }
+/* A date value (PROP-02) is a flat button whose text sits where A1's does:
+   its padding lies outside the column, so the pill B2 draws while the picker
+   is open (and on hover) takes no room. */
+menubutton.property-date > button {
+  min-height: 20px;
+  padding: 5px 8px;
+  margin: 3px 0 3px -8px;
+  border-radius: 6px;
+  font-weight: normal;
+}
+menubutton.property-date label.property-text { padding: 0; }
+/* The date picker (B2): 40 by 36 px cells holding 32 px round days, the
+   month between its arrows, and Clear and Today along the bottom. */
+popover.date-picker > contents { padding: 8px 10px 11px 10px; }
+popover.date-picker .date-header { min-height: 36px; margin: 0 4px; }
+popover.date-picker .date-title { font-weight: bold; font-size: 15px; }
+popover.date-picker .date-weekday {
+  min-height: 28px;
+  font-size: 12px;
+  font-weight: 600;
+  color: rgb(from @view_fg_color r g b / 0.6);
+}
+popover.date-picker button.date-day {
+  min-width: 32px;
+  min-height: 32px;
+  padding: 0;
+  margin: 2px 4px;
+  border-radius: 9999px;
+  font-size: 14.5px;
+  font-weight: normal;
+  background: none;
+}
+popover.date-picker button.date-day:hover { background-color: alpha(currentColor, 0.07); }
+popover.date-picker button.date-day.other-month > label { opacity: 0.5; }
+popover.date-picker button.date-day.today { box-shadow: inset 0 0 0 1px @accent_color; }
+popover.date-picker button.date-day.selected {
+  background-color: @accent_bg_color;
+  color: @accent_fg_color;
+  font-weight: bold;
+  box-shadow: none;
+}
+popover.date-picker .date-grid.keyboard button.date-day:focus {
+  outline: 2px solid alpha(@accent_color, 0.5);
+  outline-offset: 1px;
+}
+popover.date-picker .date-time { margin: 8px 4px 0 4px; }
+popover.date-picker .date-actions { margin: 8px 2px 0 2px; }
 .spike-row { padding: 6px 0; }
 .spike-row label.key { color: alpha(@view_fg_color, 0.62); }
 
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 942aca6..1ed7f6a 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -1894,6 +1894,26 @@ with rabbit ears, in `design/icon/`).
   field's right-click is GTK's menu as for other fields.
 - **Suggestions for `tags` include the parents of nested tags** (`project`
   for `project/burrow`), as Obsidian's do.
+- **The date picker is a grid of buttons, not a `GtkCalendar`** (PROP-02,
+  B2). B2 puts the month and year between one pair of arrows, and every day
+  must be a focusable, named widget: the grid is one keyboard stop, the arrow
+  keys move the day, PageUp and PageDown the month, Enter picks, Esc closes
+  unchanged. A day reads as its full date, with "Selected" and "Today" as its
+  description. The week starts on the locale's first weekday, Monday where the
+  locale has none (C, POSIX).
+- **Picking a day keeps the time; with none it is 09:00** (PROP-02). A value
+  with seconds keeps them when only the day changes; changing the time writes
+  `HH:MM`. The time entry reads `HH:MM`, `H:MM` and, on a 12-hour clock,
+  `h:mm am/pm`; it commits on Enter or focus leaving, and invalid text marks
+  the entry and writes nothing. An empty Date opens on today with nothing
+  selected, and Clear writes an empty value (`key:`).
+- **Clear, Today and a picked day are one edit each** (PROP-02). A time typed
+  and not yet committed goes into that edit (Clear drops it). A pick while the
+  typed time isn't a time writes nothing: the entry stays marked, with its
+  text, and the picker stays open. Retyping the time a value already has
+  changes nothing, so its seconds stay. A valid time typed into an empty
+  Date & Time row, then left, writes today's date with that time. Year 0000
+  isn't a date (`fits` and the picker agree).
 
 ## 21. Revision history
 
diff --git a/po/POTFILES b/po/POTFILES
index 73214a2..90384cb 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -21,4 +21,5 @@ crates/burrow/src/properties/row.rs
 crates/burrow/src/properties/rename.rs
 crates/burrow/src/properties/editors.rs
 crates/burrow/src/properties/chips.rs
+crates/burrow/src/properties/date.rs
 crates/burrow/src/properties/suggest.rs
diff --git a/tools/sample-vault.sh b/tools/sample-vault.sh
index 065c979..a1448e4 100755
--- a/tools/sample-vault.sh
+++ b/tools/sample-vault.sh
@@ -190,7 +190,7 @@ EOF
 # can't edit, and comments that must survive edits (PROP-01 to PROP-06).
 mkdir -p .burrow
 cat > .burrow/types.json <<'EOF'
-{"types": {"reviewed": "date", "owner": "text"}}
+{"types": {"reviewed": "date", "owner": "text", "starts": "date", "call": "datetime"}}
 EOF
 
 cat > Properties.md <<'EOF'
@@ -222,12 +222,15 @@ related: "[[Weekly review]]"
 see:
   - "[[Missing note]]"
   - "[[Garden plan|the garden]]"
+starts:
+call: 2026-11-14T16:45:30
 ---
 # Properties
 
 Every property type, as the block shows it. **Reviewed** doesn't match its
 stored type, and **Address** and **Summary** are read-only. **Related** and
-**See** hold links: [[Missing note]] doesn't exist yet.
+**See** hold links: [[Missing note]] doesn't exist yet. **Starts** is an empty
+date, and **Call** is a date-time with seconds.
 EOF
 
 cat > "Broken properties.md" <<'EOF'
```

- [x] **Step 4: Regenerate the pot and run the gates**

```
sh tools/i18n/update-pot.sh          # 159 entries
cargo fmt --check
cargo test --workspace               # 905 passed
cargo clippy --workspace --all-targets -- -D warnings
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md | grep -c FAIL     # 0
```

- [x] **Step 5: Container runs** (`export BURROW_XVFB_CONTAINER=<yours>`; `sh tools/sample-vault.sh target/sample-vault`; window 1000x1000 via `size 1000,1000`; open Properties at `click 140,455`). Default locale is en_US (12-hour, Sunday first). For 24-hour and Monday use `BURROW_APP_ENV="LC_ALL= LC_TIME=C.UTF-8"`; for dark add `ADW_DEBUG_COLOR_SCHEME=prefer-dark`. After each, `sh grep -n '^due' Properties.md`.

| Run | Actions | Expect |
|---|---|---|
| v2 | click Due (520,307); click 12 (657,461) | `due: 2026-11-12` |
| v3 | the same, then click the body (700,977), `key ctrl+z` | `due: 2026-11-14` again (one undo step) |
| v2 | next-month arrow (737,361); click the first cell | the neighbouring day: `due: 2026-11-29` |
| v2 | Today (717,649) | `due: 2026-11-19` |
| v2 | Clear (517,649) | `due:` |
| v2 | Esc | file unchanged (same md5) |
| v7 | Esc, Return reopens; Right, Down, Return | `due: 2026-11-22`; Space reopens, Page_Down, Return: `due: 2026-12-22`; Shift+F10 opens Rename/Remove Property |
| v4 | Meeting (520,343), click 12 | `meeting: 2026-11-12T09:30` (time kept) |
| v4 | reopen, time entry (640,685): `3:15 pm` Return | `meeting: 2026-11-12T15:15` |
| v4 | `zz` Return | entry marked red, file unchanged; `10:05` Tab commits `T10:05` |
| v8 (24-hour) | the picker shows Monday first and `09:30`; `7:05` Return; `18:45` Return | `T07:05`, then `T18:45` |
| v6 | Call (520,912; the picker opens above), click 20 | `call: 2026-11-20T16:45:30` (seconds kept) |
| v6 | reopen, time `5:00 pm` | `call: 2026-11-20T17:00` |
| v6 | Starts (520,876) empty | opens on today, nothing selected, `starts:` unchanged until a pick |
| v7 | pick 20 in Starts | `starts: 2026-11-20` |
| f1 | Meeting: type `7:05`, click Today, then Ctrl+Z in the body once | `meeting: 2026-11-19T07:05`, then the original `2026-11-14T09:30` (one edit) |
| f2 | type `7:05`, click Clear, Ctrl+Z once | `meeting:` then the original |
| f3 | type `zz`, click a day | file unchanged; popover open, entry red (`f3-invalid-pick.png`) |
| f4 | Call (seconds): retype `16:45` Return | popover closes; `call: 2026-11-14T16:45:30` unchanged; `17:00` Return gives `T17:00` |
| f5 | type `7:05`, click 21 | `meeting: 2026-11-21T07:05` |
| v6 | click Reviewed (`next week`) | raw entry, no picker; file unchanged |

Screenshots to compare with B2 and A2: `v8-24h.png` and `v10-light-open.png` (light), `v10-dark-time.png` (dark). They must show the arrows either side of the month and year, weekday initials, dim neighbouring days, a ringed today, the accent-filled selected day, and Clear/Today at the bottom, with the arrow pointing at the pill's first characters.

- [x] **Step 6: Commit**

```
git add crates po tools docs
git commit   # two commits on m5-draft: feat(app): date and date-time pickers (PROP-02, PROP-05), then fix(app): date picker edits are one step each (PROP-02, PROP-05)
```

- [x] **Step 7: Controller: a note holding a NUL byte opens read-only instead of crashing (commit `d0a4e13`)**

Found while building Task 9; the crash dates from milestone 3 (`GStrInteriorNulError` when GTK is given the text). Test first: `nul_byte_opens_read_only` fails with `left: "a\0b"` before the change. Apply:

```diff
d0a4e13 fix(core): a note holding a NUL byte opens read-only instead of crashing (FILE-01)

diff --git a/crates/burrow-core/src/doc.rs b/crates/burrow-core/src/doc.rs
index b322a1f..ce526e2 100644
--- a/crates/burrow-core/src/doc.rs
+++ b/crates/burrow-core/src/doc.rs
@@ -28,13 +28,16 @@ pub struct Opened {
 }
 
 /// Read a note and decide whether it may be edited. Invalid UTF-8 or a NUL
-/// byte gives `NotUtf8` (text is lossy); a valid file over
+/// byte gives `NotUtf8` (text is lossy, a NUL shown as U+FFFD); a valid file over
 /// `LARGE_NOTE_BYTES` gives `TooLarge` (FILE-01).
 pub fn open_note(path: &Path) -> io::Result<Opened> {
     let bytes = std::fs::read(path)?;
     let hash = content_hash(&bytes);
     let (text, read_only) = match String::from_utf8(bytes) {
-        Ok(text) if text.contains('\0') => (text, Some(ReadOnly::NotUtf8)),
+        // GTK can't hold a NUL; the note is read-only, so it's never saved.
+        Ok(text) if text.contains('\0') => {
+            (text.replace('\0', "\u{FFFD}"), Some(ReadOnly::NotUtf8))
+        }
         Ok(text) if text.len() as u64 > LARGE_NOTE_BYTES => (text, Some(ReadOnly::TooLarge)),
         Ok(text) => (text, None),
         Err(e) => (
diff --git a/crates/burrow-core/tests/doc.rs b/crates/burrow-core/tests/doc.rs
index 087dc6a..782287c 100644
--- a/crates/burrow-core/tests/doc.rs
+++ b/crates/burrow-core/tests/doc.rs
@@ -46,7 +46,8 @@ fn invalid_utf8_opens_read_only_lossy() {
 fn nul_byte_opens_read_only() {
     let (_d, _p, o) = open_text("a\0b");
     assert_eq!(o.read_only, Some(ReadOnly::NotUtf8));
-    assert_eq!(o.text, "a\0b");
+    // Shown as U+FFFD: GTK can't take a NUL, and the note is never saved.
+    assert_eq!(o.text, "a\u{FFFD}b");
 }
 
 #[test]
```

Check in the container that a vault holding `printf '# Nul\n\na\0b\n'` opens the note read-only, with the UTF-8 banner and `a�b`, and doesn't crash.


### Task 9: Add property, the first property, and changing a type

**Requirements:** PROP-01, PROP-03, PROP-04, PROP-05, spec §20 (M5 decisions).

**Files:**
- Create: `crates/burrow/src/properties/add.rs`, `crates/burrow/src/properties/types_menu.rs`
- Modify: `crates/burrow/src/properties/mod.rs`, `properties/row.rs`, `properties/suggest.rs`, `crates/burrow/src/app/vault/properties.rs`, `crates/burrow/src/app/window/pane.rs`, `crates/burrow/src/note_header.rs`, `crates/burrow/src/style.css`, `po/POTFILES`, `po/burrow.pot`, `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`

**Interfaces:**
````rust
// crates/burrow/src/properties/mod.rs
pub enum PropEdit { /* Set, SetList, Rename, Remove as before, plus */ Add { key: String, ty: PropType } }
pub type TypeOf = Box<dyn Fn(&str) -> Option<PropType>>;
pub type SetType = Box<dyn Fn(&str, PropType) -> Result<(), String>>;
pub struct Lookup { /* resolves, values, follow as before, plus */
    pub names: Box<dyn Fn() -> Vec<PropertyName>>, // Index::property_names(); empty before the index is ready
    pub stored_type: TypeOf,
    pub set_type: SetType, // Err: the reason it wasn't stored
}
impl PropertiesBlock {
    pub fn set_header_active(&self, active: bool); // the title or header is hovered or focused
    pub fn overhang(&self) -> i32;                 // height of the faint row, which the text has no room for
}
// crates/burrow/src/properties/add.rs
pub fn default_type(key: &str, stored: Option<PropType>, names: &[PropertyName]) -> PropType;
pub fn type_to_store(key: &str, chosen: PropType, stored: Option<PropType>, inferred: Option<PropType>) -> Option<PropType>;
pub struct Init { pub names: Vec<PropertyName>, pub taken: Vec<String>, pub stored: TypeOf, pub add: AddHandler }
pub fn build(init: Init) -> gtk::Popover;
// crates/burrow/src/properties/types_menu.rs
pub const CHOICES: [PropType; 6];
pub fn icon_name(ty: PropType) -> &'static str;   // moved from row.rs
pub fn type_name(ty: PropType) -> String;         // moved from row.rs
pub struct TypeList; // new(current, on_choose), set_on_choose, connect_tab, set_current, current, widget
// crates/burrow/src/app/vault/properties.rs
pub type TypesSaveError = TypesError;
impl Vault { pub fn set_property_type(&self, key: &str, ty: PropType) -> Result<(), TypesSaveError>; }
// crates/burrow/src/note_header.rs
impl NoteHeader {
    pub fn set_overhang(&self, f: impl Fn() -> i32 + 'static);
    pub fn connect_active(&self, f: impl Fn(bool) + 'static);
}
````

**Contract changes:** `PropEdit::target()` returns `Option<(usize, &str)>`. `splice_for` handles `Add` before it requires a block (the first property makes one). `PropertyRow`'s icon is a `MenuButton` on an editable note (except `tags`/`aliases`). `SuggestList::show` re-presents an open popover when its rows change.

**Verification:** container-verified on `target/sv9` and `target/sv10` (made by `tools/sample-vault.sh`, with extra notes, below). The code is commits 7f2d49d and fix round 1 (eb4bb51) on `m5-draft`, with the controller's core fix d0a4e13 (a NUL byte no longer crashes a note on open) between them; it touches no file here. The diffs below are against edeefab, so they show the final code of both commits, and this section reproduces the branch on top of d0a4e13.

Test vault, made once (the app copies it for every run, so runs never change it):

```sh
tools/sample-vault.sh target/sv9
cd target/sv9
printf 'Plain note body.\n\nSecond paragraph.\n' > Plain.md
printf -- '---\r\ntitle: x\r\n---\r\nCRLF body\r\n' > Crlf.md
printf '\xef\xbb\xbfBOM body line\n' > Bom.md
printf 'Crlf nofm\r\nline two\r\n' > CrlfNone.md
printf -- '---\nowner: 7\nrating: 2\n---\nOther note.\n' > Other.md
cat > "Home server setup.md" <<'EOT'
---
status: In progress
tags: [homelab, linux]
due: 2026-11-14
ordered parts: true
---
Running on the old ThinkPad in the hall cupboard. Backups go to the [[NAS]] every night, and the VLAN layout is in [[the network notes]]. #homelab

## To do
- [x] Install **Fedora Server** on the SSD
- [x] Move Jellyfin to Podman
EOT
cd ../..
```

- [x] **Step 1: The vault stores a type (write the tests first)**

Apply this diff to `crates/burrow/src/app/vault/properties.rs`. Its new tests fail before the code and pass after (`cargo test -p burrow app::vault::properties`).

````diff
diff --git a/crates/burrow/src/app/vault/properties.rs b/crates/burrow/src/app/vault/properties.rs
index 711c51c..2204567 100644
--- a/crates/burrow/src/app/vault/properties.rs
+++ b/crates/burrow/src/app/vault/properties.rs
@@ -7,7 +7,7 @@
 use super::{Inner, Vault};
 use crate::app::window::WinMsg;
 use burrow_core::frontmatter::PropType;
-use burrow_core::frontmatter::types::{TypesFile, load, types_path};
+use burrow_core::frontmatter::types::{TypesError, TypesFile, load, save, types_path};
 use relm4::gtk::gio::{self, prelude::*};
 use std::path::Path;
 use std::rc::Rc;
@@ -20,7 +20,46 @@ pub(super) fn read_types(root: &Path) -> TypesFile {
     load(&types_path(root, USE_OBSIDIAN)).unwrap_or_default()
 }
 
+/// Why a type couldn't be stored (PROP-03). `Malformed` means the types
+/// file isn't one Burrow understands: it is left exactly as it was.
+pub type TypesSaveError = TypesError;
+
+/// `key`'s type stored in the vault's types file. `Ok(None)` when it already
+/// was this type, so nothing is written (FILE-03); otherwise the file as
+/// saved. Only that entry changes: the file is loaded, one entry set and the
+/// rest written back as it was (PROP-03).
+fn store_type(
+    root: &Path,
+    use_obsidian: bool,
+    key: &str,
+    ty: PropType,
+) -> Result<Option<TypesFile>, TypesSaveError> {
+    let path = types_path(root, use_obsidian);
+    let mut file = load(&path)?;
+    if !file.set(key, ty) {
+        return Ok(None);
+    }
+    save(&path, &file)?;
+    Ok(Some(file))
+}
+
 impl Vault {
+    /// PROP-03: store `ty` as the type of `key` across the vault, and tell
+    /// every window. No note changes. A types file that can't be read is
+    /// never overwritten.
+    pub fn set_property_type(&self, key: &str, ty: PropType) -> Result<(), TypesSaveError> {
+        let stored = store_type(&self.root(), USE_OBSIDIAN, key, ty)?;
+        if let Some(file) = stored {
+            // The watcher would find this too, but a window shouldn't wait.
+            // Replaced before the message, so the reload that follows the
+            // write finds nothing new and doesn't send it again.
+            if replace_types(&mut self.0.borrow_mut(), file) {
+                self.send_all(|| WinMsg::PropertyTypesChanged);
+            }
+        }
+        Ok(())
+    }
+
     /// PROP-03: the type stored for this key.
     pub fn property_type(&self, key: &str) -> Option<PropType> {
         self.0.borrow().types.get(key)
@@ -114,4 +153,62 @@ mod tests {
         .unwrap();
         assert_eq!(read_types(dir.path()).get("due"), Some(PropType::Date));
     }
+
+    fn put(root: &Path, rel: &str, text: &str) -> std::path::PathBuf {
+        let path = root.join(rel);
+        fs::create_dir_all(path.parent().unwrap()).unwrap();
+        fs::write(&path, text).unwrap();
+        path
+    }
+
+    #[test]
+    fn a_new_type_creates_the_burrow_file() {
+        let dir = tempfile::tempdir().unwrap();
+        let stored = store_type(dir.path(), true, "due", PropType::Date).unwrap();
+        assert_eq!(stored.unwrap().get("due"), Some(PropType::Date));
+        assert_eq!(
+            fs::read_to_string(dir.path().join(".burrow/types.json")).unwrap(),
+            "{\n  \"types\": {\n    \"due\": \"date\"\n  }\n}"
+        );
+        assert!(!dir.path().join(".obsidian").exists());
+    }
+
+    #[test]
+    fn the_same_type_writes_nothing() {
+        let dir = tempfile::tempdir().unwrap();
+        let src = "{\"types\":{\"due\":\"date\"}}";
+        let path = put(dir.path(), ".burrow/types.json", src);
+        assert!(
+            store_type(dir.path(), true, "due", PropType::Date)
+                .unwrap()
+                .is_none()
+        );
+        assert_eq!(fs::read_to_string(path).unwrap(), src);
+    }
+
+    #[test]
+    fn only_the_one_entry_changes_in_obsidians_file() {
+        let dir = tempfile::tempdir().unwrap();
+        let src = "{\n  \"other\": {\n    \"a\": 1\n  },\n  \"types\": {\n    \"odd\": \"rating\",\n    \"due\": \"text\"\n  },\n  \"z\": [\n    true\n  ]\n}\n";
+        let path = put(dir.path(), ".obsidian/types.json", src);
+        put(dir.path(), ".burrow/types.json", "{}");
+        store_type(dir.path(), true, "due", PropType::Date).unwrap();
+        assert_eq!(
+            fs::read_to_string(path).unwrap(),
+            src.replace("\"text\"", "\"date\"")
+        );
+        assert_eq!(
+            fs::read_to_string(dir.path().join(".burrow/types.json")).unwrap(),
+            "{}"
+        );
+    }
+
+    #[test]
+    fn a_malformed_file_is_never_overwritten() {
+        let dir = tempfile::tempdir().unwrap();
+        let path = put(dir.path(), ".burrow/types.json", "{not json");
+        let got = store_type(dir.path(), true, "due", PropType::Date);
+        assert!(matches!(got, Err(TypesError::Malformed)));
+        assert_eq!(fs::read_to_string(path).unwrap(), "{not json");
+    }
 }
````

- [x] **Step 2: The type list (`properties/types_menu.rs`, new file)**

The six types as rows with icon, name and a check mark. `icon_name` and `type_name` move here from `row.rs`.

````rust
//! Add property (PROP-04, board B1): a popover with a name entry that
//! suggests the vault's property names, the six types with the chosen one
//! checked, and an Add button. Enter in the name is the same as Add.

use super::rename::key_problem;
use super::suggest::{MAX_SUGGESTIONS, SuggestList, Take, rank};
use super::types_menu::TypeList;
use crate::i18n::gettext;
use burrow_core::frontmatter::PropType;
use burrow_core::index::PropertyName;
use relm4::gtk::{self, gdk, glib, prelude::*};
use relm4::view;
use std::cell::Cell;
use std::rc::{Rc, Weak};

/// The type the list starts on for `key` (PROP-04): a special key's own, then
/// the type stored for it, then the type its notes give it, else Text. A
/// stored `tags` or `aliases` on another key reads as List, which is what
/// the six choices have for it.
pub fn default_type(key: &str, stored: Option<PropType>, names: &[PropertyName]) -> PropType {
    let one_of_six = |t: PropType| match t {
        PropType::Tags | PropType::Aliases => PropType::List,
        other => other,
    };
    if let Some(special) = PropType::special(key) {
        return one_of_six(special);
    }
    stored
        .or_else(|| names.iter().find(|n| n.key == key).map(|n| n.ty))
        .map_or(PropType::Text, one_of_six)
}

/// The type to store for a new property, if any (§20): never for `tags` and
/// `aliases`, never when the vault already stores it. Otherwise whenever the
/// choice differs from what the key would show without it: the new row's
/// empty value says Text, and the other notes' values say `inferred`. So a
/// Text pick is kept when the notes imply something else, and a Number that
/// only the notes imply is kept too, since an empty value couldn't say it.
pub fn type_to_store(
    key: &str,
    chosen: PropType,
    stored: Option<PropType>,
    inferred: Option<PropType>,
) -> Option<PropType> {
    if PropType::special(key).is_some() || stored == Some(chosen) {
        return None;
    }
    let implied_text = matches!(inferred, None | Some(PropType::Text));
    (stored.is_some() || chosen != PropType::Text || !implied_text).then_some(chosen)
}

/// Where the trimmed name and the chosen type go. An error is the reason
/// they couldn't be used: the popover shows it and stays open.
pub type AddHandler = Box<dyn Fn(&str, PropType) -> Result<(), String>>;

/// What the popover needs.
pub struct Init {
    /// The vault's property names; empty until the index is ready.
    pub names: Vec<PropertyName>,
    /// The note's own keys, which can't be added again.
    pub taken: Vec<String>,
    /// The type stored for a key.
    pub stored: super::TypeOf,
    /// Called with the trimmed name and the chosen type when Add or Enter
    /// confirms them.
    pub add: AddHandler,
}

struct State {
    popover: glib::WeakRef<gtk::Popover>,
    entry: gtk::Entry,
    error: gtk::Label,
    button: gtk::Button,
    types: TypeList,
    suggest: SuggestList,
    candidates: Vec<(String, usize)>,
    init: Init,
    /// The user picked a type: the name no longer changes it.
    chosen: Cell<bool>,
    /// An input method is composing text, so the keys are its (M4's rule).
    preedit: Cell<bool>,
    /// The name is being set by the program (a suggestion taken).
    programmatic: Cell<bool>,
}

/// The popover, not yet parented.
pub fn build(init: Init) -> gtk::Popover {
    let heading = gettext("Type");
    view! {
        popover = gtk::Popover {
            add_css_class: "property-add",
            set_has_arrow: true,
            set_halign: gtk::Align::Start,

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_width_request: 280,

                #[name = "entry"]
                gtk::Entry {
                    set_placeholder_text: Some(&gettext("Property name")),
                    set_activates_default: false,
                },
                #[name = "error"]
                gtk::Label {
                    add_css_class: "error",
                    set_xalign: 0.0,
                    set_wrap: true,
                    set_max_width_chars: 30,
                    set_visible: false,
                },
                gtk::Label {
                    set_label: &heading,
                    set_xalign: 0.0,
                    add_css_class: "type-heading",
                },
                #[name = "types_box"]
                gtk::Box {},
                gtk::Separator {
                    add_css_class: "type-separator",
                },
                gtk::Box {
                    set_halign: gtk::Align::End,

                    #[name = "button"]
                    gtk::Button {
                        set_label: &gettext("Add"),
                        add_css_class: "suggested-action",
                        set_sensitive: false,
                    },
                },
            },
        }
    }
    entry.update_property(&[gtk::accessible::Property::Label(&gettext("Property name"))]);
    entry.update_relation(&[gtk::accessible::Relation::ErrorMessage(&[
        error.upcast_ref()
    ])]);
    let types = TypeList::new(Some(PropType::Text), |_| {});
    types_box.append(types.widget());
    let suggest = SuggestList::new();
    suggest.popover.set_parent(&entry);
    let candidates = init
        .names
        .iter()
        .map(|n| (n.key.clone(), n.notes))
        .collect();
    let st = Rc::new(State {
        popover: popover.downgrade(),
        entry,
        error,
        button,
        types,
        suggest,
        candidates,
        init,
        chosen: Cell::new(false),
        preedit: Cell::new(false),
        programmatic: Cell::new(false),
    });
    // A pick on the list is the user's: the name no longer changes it.
    let weak = Rc::downgrade(&st);
    st.types.set_on_choose(move |_| {
        if let Some(st) = weak.upgrade() {
            st.chosen.set(true);
        }
    });
    // The type list is one Tab stop between the name and Add.
    let weak = Rc::downgrade(&st);
    st.types.connect_tab(move |forward| {
        let Some(st) = weak.upgrade() else {
            return false;
        };
        let target: &gtk::Widget = if forward {
            st.button.upcast_ref()
        } else {
            st.entry.upcast_ref()
        };
        target.grab_focus()
    });
    st.refresh(false);
    connect(&st);
    // The suggestion list is a child of the entry, which can't outlive it.
    let sg = st.suggest.popover.clone();
    popover.connect_closed(move |_| sg.popdown());
    // The entry takes focus as the popover opens.
    let weak = Rc::downgrade(&st);
    popover.connect_map(move |_| {
        if let Some(st) = weak.upgrade() {
            st.entry.grab_focus();
        }
    });
    // The state lives as long as the popover does (the handlers hold it
    // weakly), and the suggestions come off the entry before it goes.
    let keep = st.clone();
    popover.connect_destroy(move |_| {
        if keep.suggest.popover.parent().is_some() {
            keep.suggest.popover.unparent();
        }
    });
    popover
}

impl State {
    /// The name, trimmed.
    fn name(&self) -> String {
        self.entry.text().trim().to_string()
    }

    /// Show what's wrong with the name, if anything, and take the type the
    /// name implies. An empty name is said only when asked for, so the
    /// popover doesn't open with a complaint (`say_empty`).
    fn refresh(&self, say_empty: bool) -> bool {
        let name = self.name();
        let problem =
            key_problem(&name, &self.init.taken).filter(|_| !name.is_empty() || say_empty);
        let ok = !name.is_empty() && problem.is_none();
        self.button.set_sensitive(ok);
        self.show_problem(problem.as_deref());
        let special = PropType::special(&name).is_some();
        // A special key's type can't be changed, so its list is shown, off.
        self.types.widget().set_sensitive(!special);
        if special || !self.chosen.get() {
            let stored = (self.init.stored)(&name);
            let ty = default_type(&name, stored, &self.init.names);
            self.types.set_current(Some(ty));
        }
        ok
    }

    /// The line under the entry, and the entry's error state.
    fn show_problem(&self, problem: Option<&str>) {
        self.error.set_label(problem.unwrap_or(""));
        self.error.set_visible(problem.is_some());
        let state = if problem.is_some() {
            self.entry.add_css_class("error");
            gtk::AccessibleInvalidState::True
        } else {
            self.entry.remove_css_class("error");
            gtk::AccessibleInvalidState::False
        };
        self.entry
            .update_state(&[gtk::accessible::State::Invalid(state)]);
    }

    fn suggestions(&self) {
        let found = rank(
            &self.candidates,
            &self.entry.text(),
            false,
            &self.init.taken,
            MAX_SUGGESTIONS,
        );
        self.suggest.show(found);
    }

    /// A suggestion taken fills the name and its type.
    fn take(&self, value: Option<String>) {
        let Some(value) = value else { return };
        self.suggest.close();
        self.programmatic.set(true);
        self.entry.set_text(&value);
        self.entry.set_position(-1);
        self.programmatic.set(false);
        self.refresh(false);
    }

    fn confirm(&self) {
        if !self.refresh(true) {
            return;
        }
        let name = self.name();
        let ty = self.types.current().unwrap_or(PropType::Text);
        let ty = PropType::special(&name).unwrap_or(ty);
        match (self.init.add)(&name, ty) {
            Ok(()) => {
                if let Some(p) = self.popover.upgrade() {
                    p.popdown();
                }
            }
            // The name stays, with the reason under it.
            Err(reason) => self.show_problem(Some(&reason)),
        }
    }

    /// The entry's keys, ahead of the entry: the suggestion list's.
    fn key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        if !mods.is_empty() || self.preedit.get() {
            return false;
        }
        if !self.suggest.is_open() {
            if matches!(key, gdk::Key::Down | gdk::Key::KP_Down) {
                self.suggestions();
                return self.suggest.is_open();
            }
            return false;
        }
        match key {
            gdk::Key::Up | gdk::Key::KP_Up => self.suggest.step(-1),
            gdk::Key::Down | gdk::Key::KP_Down => self.suggest.step(1),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => {
                // §20: Enter takes a suggestion only if the user arrowed to
                // it; otherwise it is Add, with the name as typed.
                match self.suggest.take(Take::Enter) {
                    Some(v) => self.take(Some(v)),
                    None => {
                        self.suggest.close();
                        return false;
                    }
                }
            }
            gdk::Key::Tab => match self.suggest.take(Take::Tab) {
                Some(v) => self.take(Some(v)),
                None => return false,
            },
            // Esc closes the list; the popover stays.
            gdk::Key::Escape => self.suggest.close(),
            _ => return false,
        }
        true
    }

    /// The list is as wide as the entry it hangs from.
    fn size_suggestions(&self) {
        self.suggest.list().set_width_request(self.entry.width());
    }
}

fn connect(st: &Rc<State>) {
    let weak = Rc::downgrade(st);
    st.entry.connect_changed(move |_| {
        let Some(st) = weak.upgrade() else { return };
        if st.programmatic.get() {
            return;
        }
        st.refresh(false);
        st.size_suggestions();
        st.suggestions();
    });
    let weak = Rc::downgrade(st);
    st.entry.connect_activate(move |_| {
        if let Some(st) = weak.upgrade() {
            st.confirm();
        }
    });
    let weak = Rc::downgrade(st);
    st.button.connect_clicked(move |_| {
        if let Some(st) = weak.upgrade() {
            st.confirm();
        }
    });
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak: Weak<State> = Rc::downgrade(st);
    keys.connect_key_pressed(move |_, key, _, mods| match weak.upgrade() {
        Some(st) if st.key(key, mods) => glib::Propagation::Stop,
        _ => glib::Propagation::Proceed,
    });
    st.entry.add_controller(keys);
    if let Some(text) = st
        .entry
        .delegate()
        .and_then(|d| d.downcast::<gtk::Text>().ok())
    {
        let weak = Rc::downgrade(st);
        text.connect_preedit_changed(move |_, preedit| {
            if let Some(st) = weak.upgrade() {
                st.preedit.set(!preedit.is_empty());
            }
        });
    }
    // A click on a suggestion takes it.
    let weak = Rc::downgrade(st);
    st.suggest.list().connect_row_activated(move |_, row| {
        if let Some(st) = weak.upgrade() {
            st.take(st.suggest.value_at(row.index()));
            st.entry.grab_focus_without_selecting();
        }
    });
    // Focus leaving the entry closes the list.
    let focus = gtk::EventControllerFocus::new();
    let weak = Rc::downgrade(st);
    focus.connect_leave(move |_| {
        if let Some(st) = weak.upgrade() {
            st.suggest.close();
        }
    });
    st.entry.add_controller(focus);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(key: &str, ty: PropType) -> PropertyName {
        PropertyName {
            key: key.into(),
            ty,
            notes: 1,
        }
    }

    #[test]
    fn the_default_type_is_the_stored_one_then_the_vaults_then_text() {
        let names = [name("due", PropType::Date), name("n", PropType::Number)];
        assert_eq!(default_type("due", None, &names), PropType::Date);
        assert_eq!(
            default_type("due", Some(PropType::Text), &names),
            PropType::Text
        );
        assert_eq!(default_type("new", None, &names), PropType::Text);
        assert_eq!(default_type("", None, &names), PropType::Text);
        // A key is exact.
        assert_eq!(default_type("Due", None, &names), PropType::Text);
    }

    #[test]
    fn tags_and_aliases_are_lists_whatever_is_stored() {
        let names = [name("tags", PropType::Text)];
        assert_eq!(
            default_type("tags", Some(PropType::Text), &names),
            PropType::List
        );
        assert_eq!(default_type("aliases", None, &[]), PropType::List);
        // Another key stored as tags reads as one of the six.
        assert_eq!(
            default_type("topics", Some(PropType::Tags), &[]),
            PropType::List
        );
    }

    #[test]
    fn a_type_is_stored_only_when_the_key_wouldnt_say_it() {
        let (text, num) = (PropType::Text, PropType::Number);
        // Nothing stored, notes say nothing or Text: an empty value infers Text.
        assert_eq!(type_to_store("k", text, None, None), None);
        assert_eq!(type_to_store("k", text, None, Some(text)), None);
        assert_eq!(type_to_store("k", num, None, None), Some(num));
        assert_eq!(type_to_store("k", num, None, Some(num)), Some(num));
        assert_eq!(
            type_to_store("k", PropType::DateTime, None, None),
            Some(PropType::DateTime)
        );
        // Other notes imply Number: an explicit Text is kept.
        assert_eq!(type_to_store("k", text, None, Some(num)), Some(text));
        // Already stored: nothing to write, unless it differs, Text included.
        assert_eq!(type_to_store("k", num, Some(num), None), None);
        assert_eq!(type_to_store("k", text, Some(num), None), Some(text));
        assert_eq!(
            type_to_store("k", PropType::List, Some(PropType::Tags), None),
            Some(PropType::List)
        );
        // The special keys are never stored.
        assert_eq!(type_to_store("tags", PropType::List, None, None), None);
        assert_eq!(type_to_store("aliases", num, Some(text), Some(num)), None);
    }
}
````

- [x] **Step 3: The Add property popover (`properties/add.rs`, new file; pure logic first)**

The three unit tests at the bottom (`the_default_type_is_...`, `tags_and_aliases_are_lists...`, `a_type_is_stored_only_when...`) cover the pure logic. `cargo test -p burrow properties::add`.

````rust
//! Add property (PROP-04, board B1): a popover with a name entry that
//! suggests the vault's property names, the six types with the chosen one
//! checked, and an Add button. Enter in the name is the same as Add.

use super::rename::key_problem;
use super::suggest::{MAX_SUGGESTIONS, SuggestList, Take, rank};
use super::types_menu::TypeList;
use crate::i18n::gettext;
use burrow_core::frontmatter::PropType;
use burrow_core::index::PropertyName;
use relm4::gtk::{self, gdk, glib, prelude::*};
use relm4::view;
use std::cell::Cell;
use std::rc::{Rc, Weak};

/// The type the list starts on for `key` (PROP-04): a special key's own, then
/// the type stored for it, then the type its notes give it, else Text. A
/// stored `tags` or `aliases` on another key reads as List, which is what
/// the six choices have for it.
pub fn default_type(key: &str, stored: Option<PropType>, names: &[PropertyName]) -> PropType {
    let one_of_six = |t: PropType| match t {
        PropType::Tags | PropType::Aliases => PropType::List,
        other => other,
    };
    if let Some(special) = PropType::special(key) {
        return one_of_six(special);
    }
    stored
        .or_else(|| names.iter().find(|n| n.key == key).map(|n| n.ty))
        .map_or(PropType::Text, one_of_six)
}

/// The type to store for a new property, if any (§20): never for `tags` and
/// `aliases`, never when the vault already stores it, and not Text for a key
/// with nothing stored, because an empty value infers Text. An inferred type
/// is never written, so a Number that only the notes' values imply is
/// stored: the new row's empty value couldn't say it.
pub fn type_to_store(key: &str, chosen: PropType, stored: Option<PropType>) -> Option<PropType> {
    if PropType::special(key).is_some() || stored == Some(chosen) {
        return None;
    }
    (stored.is_some() || chosen != PropType::Text).then_some(chosen)
}

/// Where the trimmed name and the chosen type go.
pub type AddHandler = Box<dyn Fn(&str, PropType)>;

/// What the popover needs.
pub struct Init {
    /// The vault's property names; empty until the index is ready.
    pub names: Vec<PropertyName>,
    /// The note's own keys, which can't be added again.
    pub taken: Vec<String>,
    /// The type stored for a key.
    pub stored: super::TypeOf,
    /// Called with the trimmed name and the chosen type when Add or Enter
    /// confirms them.
    pub add: AddHandler,
}

struct State {
    popover: glib::WeakRef<gtk::Popover>,
    entry: gtk::Entry,
    error: gtk::Label,
    button: gtk::Button,
    types: TypeList,
    suggest: SuggestList,
    candidates: Vec<(String, usize)>,
    init: Init,
    /// The user picked a type: the name no longer changes it.
    chosen: Cell<bool>,
    /// An input method is composing text, so the keys are its (M4's rule).
    preedit: Cell<bool>,
    /// The name is being set by the program (a suggestion taken).
    programmatic: Cell<bool>,
}

/// The popover, not yet parented.
pub fn build(init: Init) -> gtk::Popover {
    let heading = gettext("Type");
    view! {
        popover = gtk::Popover {
            add_css_class: "property-add",
            set_has_arrow: true,
            set_halign: gtk::Align::Start,

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_width_request: 280,

                #[name = "entry"]
                gtk::Entry {
                    set_placeholder_text: Some(&gettext("Property name")),
                    set_activates_default: false,
                },
                #[name = "error"]
                gtk::Label {
                    add_css_class: "error",
                    set_xalign: 0.0,
                    set_wrap: true,
                    set_max_width_chars: 30,
                    set_visible: false,
                },
                gtk::Label {
                    set_label: &heading,
                    set_xalign: 0.0,
                    add_css_class: "type-heading",
                },
                #[name = "types_box"]
                gtk::Box {},
                gtk::Separator {
                    add_css_class: "type-separator",
                },
                gtk::Box {
                    set_halign: gtk::Align::End,

                    #[name = "button"]
                    gtk::Button {
                        set_label: &gettext("Add"),
                        add_css_class: "suggested-action",
                        set_sensitive: false,
                    },
                },
            },
        }
    }
    entry.update_property(&[gtk::accessible::Property::Label(&gettext("Property name"))]);
    entry.update_relation(&[gtk::accessible::Relation::ErrorMessage(&[
        error.upcast_ref()
    ])]);
    let types = TypeList::new(Some(PropType::Text), |_| {});
    types_box.append(types.widget());
    let suggest = SuggestList::new();
    suggest.popover.set_parent(&entry);
    let candidates = init
        .names
        .iter()
        .map(|n| (n.key.clone(), n.notes))
        .collect();
    let st = Rc::new(State {
        popover: popover.downgrade(),
        entry,
        error,
        button,
        types,
        suggest,
        candidates,
        init,
        chosen: Cell::new(false),
        preedit: Cell::new(false),
        programmatic: Cell::new(false),
    });
    // A pick on the list is the user's: the name no longer changes it.
    let weak = Rc::downgrade(&st);
    st.types.set_on_choose(move |_| {
        if let Some(st) = weak.upgrade() {
            st.chosen.set(true);
        }
    });
    // The type list is one Tab stop between the name and Add.
    let weak = Rc::downgrade(&st);
    st.types.connect_tab(move |forward| {
        let Some(st) = weak.upgrade() else {
            return false;
        };
        let target: &gtk::Widget = if forward {
            st.button.upcast_ref()
        } else {
            st.entry.upcast_ref()
        };
        target.grab_focus()
    });
    st.refresh(false);
    connect(&st);
    // The suggestion list is a child of the entry, which can't outlive it.
    let sg = st.suggest.popover.clone();
    popover.connect_closed(move |_| sg.popdown());
    // The entry takes focus as the popover opens.
    let weak = Rc::downgrade(&st);
    popover.connect_map(move |_| {
        if let Some(st) = weak.upgrade() {
            st.entry.grab_focus();
        }
    });
    // The state lives as long as the popover does (the handlers hold it
    // weakly), and the suggestions come off the entry before it goes.
    let keep = st.clone();
    popover.connect_destroy(move |_| {
        if keep.suggest.popover.parent().is_some() {
            keep.suggest.popover.unparent();
        }
    });
    popover
}

impl State {
    /// The name, trimmed.
    fn name(&self) -> String {
        self.entry.text().trim().to_string()
    }

    /// Show what's wrong with the name, if anything, and take the type the
    /// name implies. An empty name is said only when asked for, so the
    /// popover doesn't open with a complaint (`say_empty`).
    fn refresh(&self, say_empty: bool) -> bool {
        let name = self.name();
        let problem = key_problem(&name, &self.init.taken)
            .filter(|_| !name.is_empty() || say_empty && self.entry.text().is_empty());
        let ok = !name.is_empty() && problem.is_none();
        self.button.set_sensitive(ok);
        self.error.set_label(problem.as_deref().unwrap_or(""));
        self.error.set_visible(problem.is_some());
        let state = if problem.is_some() {
            self.entry.add_css_class("error");
            gtk::AccessibleInvalidState::True
        } else {
            self.entry.remove_css_class("error");
            gtk::AccessibleInvalidState::False
        };
        self.entry
            .update_state(&[gtk::accessible::State::Invalid(state)]);
        let special = PropType::special(&name).is_some();
        // A special key's type can't be changed, so its list is shown, off.
        self.types.widget().set_sensitive(!special);
        if special || !self.chosen.get() {
            let stored = (self.init.stored)(&name);
            let ty = default_type(&name, stored, &self.init.names);
            self.types.set_current(Some(ty));
        }
        ok
    }

    fn suggestions(&self) {
        let found = rank(
            &self.candidates,
            &self.entry.text(),
            false,
            &self.init.taken,
            MAX_SUGGESTIONS,
        );
        self.suggest.show(found);
    }

    /// A suggestion taken fills the name and its type.
    fn take(&self, value: Option<String>) {
        let Some(value) = value else { return };
        self.suggest.close();
        self.programmatic.set(true);
        self.entry.set_text(&value);
        self.entry.set_position(-1);
        self.programmatic.set(false);
        self.refresh(false);
    }

    fn confirm(&self) {
        if !self.refresh(true) {
            return;
        }
        let name = self.name();
        let ty = self.types.current().unwrap_or(PropType::Text);
        let ty = PropType::special(&name).unwrap_or(ty);
        (self.init.add)(&name, ty);
        if let Some(p) = self.popover.upgrade() {
            p.popdown();
        }
    }

    /// The entry's keys, ahead of the entry: the suggestion list's.
    fn key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        if !mods.is_empty() || self.preedit.get() {
            return false;
        }
        if !self.suggest.is_open() {
            if matches!(key, gdk::Key::Down | gdk::Key::KP_Down) {
                self.suggestions();
                return self.suggest.is_open();
            }
            return false;
        }
        match key {
            gdk::Key::Up | gdk::Key::KP_Up => self.suggest.step(-1),
            gdk::Key::Down | gdk::Key::KP_Down => self.suggest.step(1),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => {
                // §20: Enter takes a suggestion only if the user arrowed to
                // it; otherwise it is Add, with the name as typed.
                match self.suggest.take(Take::Enter) {
                    Some(v) => self.take(Some(v)),
                    None => {
                        self.suggest.close();
                        return false;
                    }
                }
            }
            gdk::Key::Tab => match self.suggest.take(Take::Tab) {
                Some(v) => self.take(Some(v)),
                None => return false,
            },
            // Esc closes the list; the popover stays.
            gdk::Key::Escape => self.suggest.close(),
            _ => return false,
        }
        true
    }

    /// The list is as wide as the entry it hangs from.
    fn size_suggestions(&self) {
        self.suggest.list().set_width_request(self.entry.width());
    }
}

fn connect(st: &Rc<State>) {
    let weak = Rc::downgrade(st);
    st.entry.connect_changed(move |_| {
        let Some(st) = weak.upgrade() else { return };
        if st.programmatic.get() {
            return;
        }
        st.refresh(false);
        st.size_suggestions();
        st.suggestions();
    });
    let weak = Rc::downgrade(st);
    st.entry.connect_activate(move |_| {
        if let Some(st) = weak.upgrade() {
            st.confirm();
        }
    });
    let weak = Rc::downgrade(st);
    st.button.connect_clicked(move |_| {
        if let Some(st) = weak.upgrade() {
            st.confirm();
        }
    });
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak: Weak<State> = Rc::downgrade(st);
    keys.connect_key_pressed(move |_, key, _, mods| match weak.upgrade() {
        Some(st) if st.key(key, mods) => glib::Propagation::Stop,
        _ => glib::Propagation::Proceed,
    });
    st.entry.add_controller(keys);
    if let Some(text) = st
        .entry
        .delegate()
        .and_then(|d| d.downcast::<gtk::Text>().ok())
    {
        let weak = Rc::downgrade(st);
        text.connect_preedit_changed(move |_, preedit| {
            if let Some(st) = weak.upgrade() {
                st.preedit.set(!preedit.is_empty());
            }
        });
    }
    // A click on a suggestion takes it.
    let weak = Rc::downgrade(st);
    st.suggest.list().connect_row_activated(move |_, row| {
        if let Some(st) = weak.upgrade() {
            st.take(st.suggest.value_at(row.index()));
            st.entry.grab_focus_without_selecting();
        }
    });
    // Focus leaving the entry closes the list.
    let focus = gtk::EventControllerFocus::new();
    let weak = Rc::downgrade(st);
    focus.connect_leave(move |_| {
        if let Some(st) = weak.upgrade() {
            st.suggest.close();
        }
    });
    st.entry.add_controller(focus);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(key: &str, ty: PropType) -> PropertyName {
        PropertyName {
            key: key.into(),
            ty,
            notes: 1,
        }
    }

    #[test]
    fn the_default_type_is_the_stored_one_then_the_vaults_then_text() {
        let names = [name("due", PropType::Date), name("n", PropType::Number)];
        assert_eq!(default_type("due", None, &names), PropType::Date);
        assert_eq!(
            default_type("due", Some(PropType::Text), &names),
            PropType::Text
        );
        assert_eq!(default_type("new", None, &names), PropType::Text);
        assert_eq!(default_type("", None, &names), PropType::Text);
        // A key is exact.
        assert_eq!(default_type("Due", None, &names), PropType::Text);
    }

    #[test]
    fn tags_and_aliases_are_lists_whatever_is_stored() {
        let names = [name("tags", PropType::Text)];
        assert_eq!(
            default_type("tags", Some(PropType::Text), &names),
            PropType::List
        );
        assert_eq!(default_type("aliases", None, &[]), PropType::List);
        // Another key stored as tags reads as one of the six.
        assert_eq!(
            default_type("topics", Some(PropType::Tags), &[]),
            PropType::List
        );
    }

    #[test]
    fn a_type_is_stored_only_when_the_key_wouldnt_say_it() {
        // Nothing stored: an empty value infers Text, so only others are kept.
        assert_eq!(type_to_store("k", PropType::Text, None), None);
        assert_eq!(
            type_to_store("k", PropType::Number, None),
            Some(PropType::Number)
        );
        assert_eq!(
            type_to_store("k", PropType::DateTime, None),
            Some(PropType::DateTime)
        );
        // Already stored: nothing to write, unless it differs, Text included.
        assert_eq!(
            type_to_store("k", PropType::Number, Some(PropType::Number)),
            None
        );
        assert_eq!(
            type_to_store("k", PropType::Text, Some(PropType::Number)),
            Some(PropType::Text)
        );
        assert_eq!(
            type_to_store("k", PropType::List, Some(PropType::Tags)),
            Some(PropType::List)
        );
        // The special keys are never stored.
        assert_eq!(type_to_store("tags", PropType::List, None), None);
        assert_eq!(
            type_to_store("aliases", PropType::Number, Some(PropType::Text)),
            None
        );
    }
}
````

- [x] **Step 4: The block: `PropEdit::Add`, the Add button, the faint row, `Lookup` (`properties/mod.rs`)**

Apply this diff. It includes four new tests of `splice_for` for the first property (LF, CRLF, BOM, empty file), adding last, and the refusals. `cargo test -p burrow properties::tests`.

````diff
diff --git a/crates/burrow/src/properties/mod.rs b/crates/burrow/src/properties/mod.rs
index 78b7b3d..978fb74 100644
--- a/crates/burrow/src/properties/mod.rs
+++ b/crates/burrow/src/properties/mod.rs
@@ -1,6 +1,7 @@
 //! The properties block in the note header (PROP-01, ED-24, boards A1, A2):
 //! a note's front matter as rows, or a warning when it isn't valid (PROP-06).
 
+mod add;
 mod chips;
 mod date;
 mod dates;
@@ -10,12 +11,14 @@ mod links;
 mod rename;
 mod row;
 mod suggest;
+mod types_menu;
 
 use crate::app::context_menu::{menu_anchor, popup_menu};
 use crate::editor::links::Follow;
 use crate::i18n::gettext;
 use burrow_core::frontmatter::edit::{self, EditError, NewValue, Splice};
 use burrow_core::frontmatter::{Parsed, PropType, parse};
+use burrow_core::index::PropertyName;
 use burrow_core::markdown::{LinkKind, LinkRef, Pos, Range};
 use display::ValueLink;
 use editors::{Commit, Editor};
@@ -54,15 +57,24 @@ pub enum PropEdit {
         index: usize,
         key: String,
     },
+    /// Add property (PROP-04): `key` goes last, with an empty value. `ty` is
+    /// the type the user chose. The vault has stored it already, and the
+    /// note's text doesn't say it.
+    Add {
+        key: String,
+        ty: PropType,
+    },
 }
 
 impl PropEdit {
-    fn target(&self) -> (usize, &str) {
+    /// The row an edit of an existing property is for.
+    fn target(&self) -> Option<(usize, &str)> {
         match self {
             PropEdit::Set { index, key, .. }
             | PropEdit::SetList { index, key, .. }
             | PropEdit::Rename { index, key, .. }
-            | PropEdit::Remove { index, key } => (*index, key),
+            | PropEdit::Remove { index, key } => Some((*index, key)),
+            PropEdit::Add { .. } => None,
         }
     }
 }
@@ -78,10 +90,18 @@ pub enum Refusal {
 /// The splice for `edit` against `text`, the note as it is now. `Ok(None)`
 /// when the note already says this (FILE-03).
 pub fn splice_for(text: &str, edit: &PropEdit) -> Result<Option<Splice>, Refusal> {
+    if let PropEdit::Add { key, .. } = edit {
+        // The first property makes the block, so there may be none yet.
+        return edit::add(text, &parse(text), key, &NewValue::Empty)
+            .map(Some)
+            .map_err(Refusal::Core);
+    }
     let Parsed::Block(block) = parse(text) else {
         return Err(Refusal::Stale);
     };
-    let (index, key) = edit.target();
+    let Some((index, key)) = edit.target() else {
+        return Err(Refusal::Stale);
+    };
     let Some(prop) = block.props.get(index).filter(|p| p.key == key) else {
         return Err(Refusal::Stale);
     };
@@ -97,6 +117,7 @@ pub fn splice_for(text: &str, edit: &PropEdit) -> Result<Option<Splice>, Refusal
         }
         PropEdit::Rename { new_key, .. } => edit::rename_key(text, &block, index, new_key),
         PropEdit::Remove { .. } => edit::remove(text, &block, index).map(Some),
+        PropEdit::Add { .. } => Ok(None),
     }
     .map_err(Refusal::Core)
 }
@@ -104,13 +125,17 @@ pub fn splice_for(text: &str, edit: &PropEdit) -> Result<Option<Splice>, Refusal
 /// What the toast says about a refused edit (§15, §20).
 pub fn refusal_text(refusal: &Refusal, edit: &PropEdit) -> String {
     let rename = matches!(edit, PropEdit::Rename { .. });
+    let add = matches!(edit, PropEdit::Add { .. });
     match refusal {
         Refusal::Stale => gettext("This property has changed, so the edit wasn't made"),
         Refusal::Core(EditError::KeyTaken) => gettext("This name is already taken"),
-        Refusal::Core(EditError::BadInput) if rename => {
+        Refusal::Core(EditError::BadInput) if rename || add => {
             gettext("This name can't be used for a property")
         }
         Refusal::Core(EditError::BadInput) => gettext("This value can't be written"),
+        Refusal::Core(EditError::NotEditable) if add => {
+            gettext("Burrow can't add a property here. Use Show Markdown Syntax to change it.")
+        }
         Refusal::Core(EditError::NotEditable) if rename => {
             gettext("Burrow can't rename this property. Use Show Markdown Syntax to change it.")
         }
@@ -123,6 +148,12 @@ pub fn refusal_text(refusal: &Refusal, edit: &PropEdit) -> String {
     }
 }
 
+/// The type stored for a key.
+pub type TypeOf = Box<dyn Fn(&str) -> Option<PropType>>;
+
+/// Stores a key's type, or says why it couldn't (a message for the user).
+pub type SetType = Box<dyn Fn(&str, PropType) -> Result<(), String>>;
+
 /// A key's values across the vault, with how many notes use each.
 pub type ValuesFn = Box<dyn Fn(&str) -> Option<Vec<(String, usize)>>>;
 
@@ -138,6 +169,14 @@ pub struct Lookup {
     pub values: ValuesFn,
     /// ED-10: the user followed a link in a value.
     pub follow: Box<dyn Fn(Follow)>,
+    /// PROP-04: the property names the vault uses, for Add property's
+    /// suggestions. Empty until the index is built.
+    pub names: Box<dyn Fn() -> Vec<PropertyName>>,
+    /// PROP-03: the type stored for a key.
+    pub stored_type: TypeOf,
+    /// PROP-03, PROP-04: store a key's type across the vault. An error is
+    /// the reason it couldn't be: nothing changed.
+    pub set_type: SetType,
 }
 
 type EditHandler = Rc<dyn Fn(PropEdit)>;
@@ -147,9 +186,20 @@ type NoticeHandler = Rc<dyn Fn(String)>;
 
 struct Inner {
     root: gtk::Box,
+    /// The rule under the title, which a block of only an Add property row
+    /// has no use for.
+    rule: gtk::Separator,
     list: gtk::Box,
+    /// PROP-01, PROP-04: Add property, under the rows.
+    add: gtk::MenuButton,
     invalid: gtk::Image,
     rows: RefCell<Vec<PropertyRow>>,
+    /// The title or the header is hovered or has focus: a note with no
+    /// properties shows its faint Add property row (PROP-01).
+    header_active: Cell<bool>,
+    /// The Add property popover is open (or opening): its button stays,
+    /// though the pointer and focus are in the popover, not the header.
+    add_open: Cell<bool>,
     /// What `show` was last given, to show again when the types change.
     parsed: RefCell<Parsed>,
     /// Show Markdown Syntax is on (ED-06).
@@ -301,6 +351,21 @@ impl Host {
         });
     }
 
+    /// PROP-03: store `ty` for `key`, or why it couldn't be.
+    pub(crate) fn set_type(&self, key: &str, ty: PropType) -> Result<(), String> {
+        match self.lookup() {
+            Some(l) => (l.set_type)(key, ty),
+            None => Err(gettext("The property type couldn't be saved")),
+        }
+    }
+
+    /// The type menu's pick: a toast if it couldn't be stored.
+    pub(crate) fn change_type(&self, key: &str, ty: PropType) {
+        if let Err(text) = self.set_type(key, ty) {
+            self.notice(text);
+        }
+    }
+
     fn notice(&self, text: String) {
         let handler = self
             .0
@@ -344,6 +409,10 @@ impl Host {
 /// column.
 const RENAME_ANCHOR_X: i32 = 148;
 
+/// The width of the rectangle the Add property popover points at, which
+/// puts its arrow near its start (B1).
+const ADD_ANCHOR_WIDTH: i32 = 64;
+
 /// How far along the row a menu opened from the keyboard points.
 const MENU_KEY_X: i32 = 48;
 
@@ -363,12 +432,14 @@ impl WeakBlock {
 
 impl PropertiesBlock {
     pub fn new() -> Self {
+        let add_label = gettext("Add property");
         relm4::view! {
             root = gtk::Box {
                 set_orientation: gtk::Orientation::Vertical,
                 set_visible: false,
                 add_css_class: "properties-block",
 
+                #[name = "rule"]
                 gtk::Separator {
                     set_orientation: gtk::Orientation::Horizontal,
                 },
@@ -377,6 +448,27 @@ impl PropertiesBlock {
                     set_orientation: gtk::Orientation::Vertical,
                     add_css_class: "property-list",
                 },
+                #[name = "add"]
+                gtk::MenuButton {
+                    set_halign: gtk::Align::Start,
+                    set_has_frame: false,
+                    set_visible: false,
+                    set_direction: gtk::ArrowType::Down,
+                    add_css_class: "property-add-button",
+                    update_property: &[gtk::accessible::Property::Label(&add_label)],
+
+                    #[wrap(Some)]
+                    set_child = &gtk::Box {
+                        set_spacing: 8,
+
+                        gtk::Image {
+                            set_icon_name: Some("list-add-symbolic"),
+                        },
+                        gtk::Label {
+                            set_label: &add_label,
+                        },
+                    },
+                },
                 #[name = "invalid"]
                 gtk::Image {
                     set_icon_name: Some("dialog-warning-symbolic"),
@@ -395,9 +487,13 @@ impl PropertiesBlock {
         ]);
         let block = Self(Rc::new(Inner {
             root,
+            rule,
             list,
+            add,
             invalid,
             rows: RefCell::default(),
+            header_active: Cell::new(false),
+            add_open: Cell::new(false),
             parsed: RefCell::new(Parsed::None),
             raw: Cell::new(false),
             editable: Cell::new(true),
@@ -410,6 +506,13 @@ impl PropertiesBlock {
             focus_before: RefCell::default(),
         }));
         block.install_actions();
+        let weak = block.downgrade();
+        block.0.add.set_create_popup_func(move |button| {
+            if let Some(block) = weak.upgrade() {
+                block.0.add_open.set(true);
+                button.set_popover(Some(&block.add_popover(button)));
+            }
+        });
         // THEME-01: the links' colours follow the style and the accent.
         let sm = adw::StyleManager::default();
         for prop in ["dark", "accent-color"] {
@@ -509,6 +612,7 @@ impl PropertiesBlock {
             self.0.list.remove(row.widget());
         }
         self.update_rows(models);
+        self.update_visibility();
     }
 
     /// The edit of row `index` couldn't be written: its field shows that and
@@ -585,6 +689,113 @@ impl PropertiesBlock {
         popover.popup();
     }
 
+    /// PROP-04: the Add property popover, built as it opens, from what the
+    /// vault and this note hold now.
+    fn add_popover(&self, button: &gtk::MenuButton) -> gtk::Popover {
+        let lookup = self.0.lookup.borrow().clone();
+        let names = lookup.as_ref().map(|l| (l.names)()).unwrap_or_default();
+        let taken = (self.0.rows.borrow().iter())
+            .map(|r| r.model().key.clone())
+            .collect();
+        let (weak, host) = (self.downgrade(), Host(Rc::downgrade(&self.0)));
+        let popover = add::build(add::Init {
+            names,
+            taken,
+            stored: Box::new(move |key| host.lookup().and_then(|l| (l.stored_type)(key))),
+            add: Box::new(move |key, ty| match weak.upgrade() {
+                Some(block) => block.add_property(key, ty),
+                None => Ok(()),
+            }),
+        });
+        let weak = self.downgrade();
+        popover.connect_closed(move |_| {
+            if let Some(block) = weak.upgrade() {
+                block.0.add_open.set(false);
+                block.update_visibility();
+            }
+        });
+        // As the context menus: the arrow near the popover's start, which
+        // lines up with the button's (B1).
+        popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(
+            0,
+            0,
+            ADD_ANCHOR_WIDTH,
+            button.height(),
+        )));
+        popover
+    }
+
+    /// Add property (PROP-04, PROP-05): store the type the user chose, if
+    /// the vault has to hold it, then add the key, last and empty, and give
+    /// its editor the focus. A types file Burrow can't read stops it all,
+    /// and the reason comes back for the popover to show.
+    fn add_property(&self, key: &str, ty: PropType) -> Result<(), String> {
+        let host = Host(Rc::downgrade(&self.0));
+        let lookup = host.lookup();
+        let stored = lookup.as_ref().and_then(|l| (l.stored_type)(key));
+        let inferred = lookup
+            .as_ref()
+            .and_then(|l| (l.names)().into_iter().find(|n| n.key == key).map(|n| n.ty));
+        if let Some(store) = add::type_to_store(key, ty, stored, inferred) {
+            host.set_type(key, store)?;
+        }
+        let index = self.0.rows.borrow().len();
+        let handler = self.0.on_edit.borrow().clone();
+        if let Some(f) = handler {
+            f(PropEdit::Add {
+                key: key.to_string(),
+                ty,
+            });
+        }
+        // Once the popover has closed and given focus back, and the new
+        // row has been made from the edit.
+        let weak = self.downgrade();
+        let key = key.to_string();
+        glib::idle_add_local_once(move || {
+            let Some(block) = weak.upgrade() else { return };
+            let editor = {
+                let rows = block.0.rows.borrow();
+                rows.get(index)
+                    .filter(|r| r.model().key == key)
+                    .and_then(|r| r.editor().cloned())
+            };
+            if let Some(editor) = editor {
+                editor.grab();
+            }
+        });
+        Ok(())
+    }
+
+    /// The header (the title, or anything in it) is hovered or has focus:
+    /// a note without properties shows its faint Add property row (PROP-01).
+    pub fn set_header_active(&self, active: bool) {
+        if self.0.header_active.replace(active) != active {
+            self.update_visibility();
+        }
+    }
+
+    /// How much of the block lies below what the note's text is made room
+    /// for: the faint Add property row, which floats over the text's first
+    /// lines while it shows, so that showing it never moves them.
+    pub fn overhang(&self) -> i32 {
+        if self.0.root.is_visible() && self.faint() {
+            self.0.root.measure(gtk::Orientation::Vertical, -1).1
+        } else {
+            0
+        }
+    }
+
+    /// Whether the block is only the Add property row: no rows to show.
+    fn faint(&self) -> bool {
+        self.0.rows.borrow().is_empty() && !self.0.invalid.get_visible()
+    }
+
+    /// PROP-04, PROP-06: a note with valid or no front matter, that Burrow
+    /// can change, can have a property added.
+    fn can_add(&self) -> bool {
+        self.0.editable.get() && matches!(&*self.0.parsed.borrow(), Parsed::Block(_) | Parsed::None)
+    }
+
     /// Remove Property (PROP-01): at once, one undo step, no dialog.
     fn remove_row(&self, index: usize, key: String) {
         self.edit_and_focus(PropEdit::Remove { index, key }, index);
@@ -679,7 +890,25 @@ impl PropertiesBlock {
     }
 
     fn update_visibility(&self) {
-        let content = !self.0.rows.borrow().is_empty() || self.0.invalid.get_visible();
+        let faint = self.faint();
+        let can_add = self.can_add();
+        // With rows, Add property is part of the block. Without, it is a
+        // faint row that shows while the title or the header is hovered or
+        // focused (PROP-01).
+        let add = can_add && (!faint || self.0.header_active.get());
+        // The popover that is open keeps its button, whatever is hovered.
+        let add = add || (can_add && self.0.add_open.get());
+        self.0.add.set_visible(add);
+        if faint {
+            self.0.root.add_css_class("faint");
+        } else {
+            self.0.root.remove_css_class("faint");
+        }
+        self.0
+            .rule
+            .set_visible(!faint || self.0.invalid.get_visible());
+        self.0.list.set_visible(!faint);
+        let content = !faint || self.0.invalid.get_visible() || add;
         self.0.root.set_visible(content && !self.0.raw.get());
     }
 }
@@ -808,4 +1037,78 @@ mod tests {
         };
         assert_eq!(applied(t, &remove), "---\nc: 2\n---\n");
     }
+
+    fn add_edit(key: &str) -> PropEdit {
+        PropEdit::Add {
+            key: key.into(),
+            ty: PropType::Text,
+        }
+    }
+
+    #[test]
+    fn the_first_property_makes_the_block_in_the_notes_line_ending() {
+        assert_eq!(applied("Body\n", &add_edit("k")), "---\nk:\n---\nBody\n");
+        assert_eq!(
+            applied("one\r\ntwo\r\n", &add_edit("k")),
+            "---\r\nk:\r\n---\r\none\r\ntwo\r\n"
+        );
+        // After a byte order mark, which stays first.
+        assert_eq!(
+            applied("\u{feff}Body\n", &add_edit("k")),
+            "\u{feff}---\nk:\n---\nBody\n"
+        );
+        assert_eq!(applied("", &add_edit("k")), "---\nk:\n---\n");
+    }
+
+    #[test]
+    fn a_new_property_goes_last_with_an_empty_value() {
+        let t = "---\na: 1 # why\nb: [x]\n---\nBody\n";
+        assert_eq!(
+            applied(t, &add_edit("c")),
+            "---\na: 1 # why\nb: [x]\nc:\n---\nBody\n"
+        );
+        let crlf = "---\r\na: 1\r\n---\r\n";
+        assert_eq!(
+            applied(crlf, &add_edit("c")),
+            "---\r\na: 1\r\nc:\r\n---\r\n"
+        );
+    }
+
+    #[test]
+    fn adding_is_refused_for_a_taken_or_unusable_name_or_invalid_front_matter() {
+        let t = "---\na: 1\n---\n";
+        assert_eq!(
+            splice_for(t, &add_edit("a")),
+            Err(Refusal::Core(EditError::KeyTaken))
+        );
+        for bad in ["", "two\nlines", "<<"] {
+            assert_eq!(
+                splice_for(t, &add_edit(bad)),
+                Err(Refusal::Core(EditError::BadInput)),
+                "{bad:?}"
+            );
+        }
+        // Front matter that isn't valid is never changed (PROP-06).
+        assert_eq!(
+            splice_for("---\na: [\n---\nBody\n", &add_edit("b")),
+            Err(Refusal::Core(EditError::NotEditable))
+        );
+    }
+
+    #[test]
+    fn the_refusal_for_an_add_says_what_happened() {
+        let e = add_edit("k");
+        assert_eq!(
+            refusal_text(&Refusal::Core(EditError::KeyTaken), &e),
+            "This name is already taken"
+        );
+        assert_eq!(
+            refusal_text(&Refusal::Core(EditError::BadInput), &e),
+            "This name can't be used for a property"
+        );
+        assert!(
+            refusal_text(&Refusal::Core(EditError::NotEditable), &e)
+                .starts_with("Burrow can't add a property here")
+        );
+    }
 }
````

- [x] **Step 5: The row: the type icon is a menu (`properties/row.rs`), and the suggestion list shrinks (`properties/suggest.rs`)**

````diff
diff --git a/crates/burrow/src/properties/row.rs b/crates/burrow/src/properties/row.rs
index 9f39030..f6fb957 100644
--- a/crates/burrow/src/properties/row.rs
+++ b/crates/burrow/src/properties/row.rs
@@ -8,40 +8,16 @@ use super::date::{DateField, medium_date, medium_date_time};
 use super::display::{self, RowModel, RowState, Shown};
 use super::editors::{CheckField, Editor, EditorKind, TextField, ValueStop, editor_kind};
 use super::links::LinkText;
+use super::types_menu::{TypeList, icon_name, type_name};
 use crate::i18n::{gettext, gettext_f};
 use burrow_core::frontmatter::PropType;
 use relm4::gtk::{self, gdk, gio, glib, pango, prelude::*};
+use std::cell::Cell;
+use std::rc::Rc;
 
 /// Where the value column starts, measured on A1.
 const KEY_COLUMN: i32 = 148;
 
-/// PROP-02's icon for a type. Aliases are a list.
-fn icon_name(ty: PropType) -> &'static str {
-    match ty {
-        PropType::Text => "burrow-prop-text-symbolic",
-        PropType::List | PropType::Aliases => "burrow-prop-list-symbolic",
-        PropType::Number => "burrow-prop-number-symbolic",
-        PropType::Checkbox => "burrow-prop-checkbox-symbolic",
-        PropType::Date => "burrow-prop-date-symbolic",
-        PropType::DateTime => "burrow-prop-datetime-symbolic",
-        PropType::Tags => "burrow-prop-tags-symbolic",
-    }
-}
-
-/// The type's name, as the mismatch tooltip says it.
-fn type_name(ty: PropType) -> String {
-    match ty {
-        PropType::Text => gettext("Text"),
-        PropType::List => gettext("List"),
-        PropType::Number => gettext("Number"),
-        PropType::Checkbox => gettext("Checkbox"),
-        PropType::Date => gettext("Date"),
-        PropType::DateTime => gettext("Date & Time"),
-        PropType::Tags => gettext("Tags"),
-        PropType::Aliases => gettext("Aliases"),
-    }
-}
-
 /// What a value says, as text.
 fn value_text(shown: &Shown) -> String {
     match shown {
@@ -175,9 +151,95 @@ fn row_menu(index: usize, key: &str) -> gio::Menu {
     menu
 }
 
+/// The row's type icon. On a note that can be edited it opens the menu of
+/// types (PROP-04), except for `tags` and `aliases`, whose type is fixed.
+enum TypeIcon {
+    Plain(gtk::Image),
+    Menu {
+        button: gtk::MenuButton,
+        /// The type the menu checks, kept current by `set`.
+        current: Rc<Cell<PropType>>,
+    },
+}
+
+/// What the icon says to a screen reader.
+fn type_label(ty: PropType) -> String {
+    gettext_f("Property type: {type}", &[("type", &type_name(ty))])
+}
+
+impl TypeIcon {
+    fn new(model: &RowModel, host: &Host, changeable: bool) -> Self {
+        if !changeable || PropType::special(&model.key).is_some() {
+            relm4::view! {
+                icon = gtk::Image {
+                    set_icon_name: Some(icon_name(model.ty)),
+                    set_valign: gtk::Align::Center,
+                }
+            }
+            return TypeIcon::Plain(icon);
+        }
+        relm4::view! {
+            button = gtk::MenuButton {
+                set_icon_name: icon_name(model.ty),
+                set_valign: gtk::Align::Center,
+                set_has_frame: false,
+                set_direction: gtk::ArrowType::Down,
+                add_css_class: "property-type",
+            }
+        }
+        let current = Rc::new(Cell::new(model.ty));
+        let (host, key, shown) = (host.clone(), model.key.clone(), current.clone());
+        // The menu is built when it opens, not for every row.
+        button.set_create_popup_func(move |button| {
+            let (host, key) = (host.clone(), key.clone());
+            let popover = gtk::Popover::new();
+            popover.add_css_class("type-menu");
+            let weak = popover.downgrade();
+            let list = TypeList::new(Some(shown.get()), move |ty| {
+                if let Some(p) = weak.upgrade() {
+                    p.popdown();
+                }
+                // After the menu has closed, so the row can be rebuilt.
+                let (host, key) = (host.clone(), key.clone());
+                glib::idle_add_local_once(move || host.change_type(&key, ty));
+            });
+            popover.set_child(Some(list.widget()));
+            // The list's handlers hold it weakly: it lives as long as the
+            // popover does.
+            popover.connect_destroy(move |_| {
+                let _ = &list;
+            });
+            button.set_popover(Some(&popover));
+        });
+        let icon = TypeIcon::Menu { button, current };
+        icon.set(model.ty);
+        icon
+    }
+
+    fn set(&self, ty: PropType) {
+        match self {
+            TypeIcon::Plain(icon) => icon.set_icon_name(Some(icon_name(ty))),
+            TypeIcon::Menu { button, current } => {
+                current.set(ty);
+                button.set_icon_name(icon_name(ty));
+                let label = type_label(ty);
+                button.set_tooltip_text(Some(&label));
+                button.update_property(&[gtk::accessible::Property::Label(&label)]);
+            }
+        }
+    }
+
+    fn widget(&self) -> gtk::Widget {
+        match self {
+            TypeIcon::Plain(i) => i.clone().upcast(),
+            TypeIcon::Menu { button, .. } => button.clone().upcast(),
+        }
+    }
+}
+
 pub struct PropertyRow {
     root: gtk::Box,
-    icon: gtk::Image,
+    icon: TypeIcon,
     slot: gtk::Box,
     warning: gtk::Image,
     editor: Option<Editor>,
@@ -214,6 +276,7 @@ impl PropertyRow {
             root = gtk::Box::builder().accessible_role(gtk::AccessibleRole::Group).build() {
                 add_css_class: "property-row",
 
+                #[name = "key_box"]
                 gtk::Box {
                     add_css_class: "property-key",
                     set_size_request: (KEY_COLUMN, -1),
@@ -222,11 +285,6 @@ impl PropertyRow {
                     set_valign: gtk::Align::Start,
                     set_spacing: 8,
 
-                    #[name = "icon"]
-                    gtk::Image {
-                        set_icon_name: Some(icon_name(model.ty)),
-                        set_valign: gtk::Align::Center,
-                    },
                     gtk::Label {
                         set_label: &model.label,
                         // A long key ellipsizes: the whole key is here.
@@ -247,6 +305,8 @@ impl PropertyRow {
                 },
             }
         }
+        let icon = TypeIcon::new(&model, host, editable);
+        key_box.prepend(&icon.widget());
         let warning = warning_icon();
         let edit_host = editable.then_some(host);
         let mut editor = edit_host.and_then(|host| match editor_kind(&model) {
@@ -376,7 +436,7 @@ impl PropertyRow {
             }
             _ => return false,
         }
-        self.icon.set_icon_name(Some(icon_name(model.ty)));
+        self.icon.set(model.ty);
         self.model = model.clone();
         self.show_state();
         true
diff --git a/crates/burrow/src/properties/suggest.rs b/crates/burrow/src/properties/suggest.rs
index d8d85d1..bc5e5f6 100644
--- a/crates/burrow/src/properties/suggest.rs
+++ b/crates/burrow/src/properties/suggest.rs
@@ -151,6 +151,12 @@ impl SuggestList {
             }
             *self.shown.borrow_mut() = items;
             self.list.unselect_all();
+            // A popover that is open keeps the height it had, so a shorter
+            // list would sit in a tall empty box (§6.1 G19).
+            if self.popover.is_visible() {
+                self.popover.queue_resize();
+                self.popover.present();
+            }
         }
         if !self.popover.is_visible() {
             self.popover.popup();
````

- [x] **Step 6: The header and the pane: the faint row floats, the lookup is wired (`note_header.rs`, `app/window/pane.rs`)**

The faint row is part of the header, but the text is made no room for it (`overhang`), so showing it never moves the text. Showing is immediate and hiding waits 250 ms, because showing changes the header size and GTK then re-checks the pointer, which otherwise flickers the row.

````diff
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index 7ddaf69..235813a 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -22,6 +22,7 @@ use crate::note_header::{NoteHeader, TitleEvent};
 use crate::properties::{self, Lookup, PropEdit, PropertiesBlock, Refusal};
 use burrow_core::doc::{DiskStep, NoteDoc, Opened, ReadOnly, SaveStep, open_note};
 use burrow_core::frontmatter::edit::EditError;
+use burrow_core::frontmatter::types::TypesError;
 use burrow_core::frontmatter::{self, PropType};
 use burrow_core::fs::{ContentHash, LineEnding, content_hash, write_note};
 use burrow_core::links::ImageTarget;
@@ -330,6 +331,7 @@ fn install_property_lookup(
 ) {
     let (w1, n1) = (vault.downgrade(), from.clone());
     let w2 = vault.downgrade();
+    let (w3, w4, w5) = (vault.downgrade(), vault.downgrade(), vault.downgrade());
     let slot = follow.clone();
     block.set_lookup(Lookup {
         resolves: Box::new(move |target| {
@@ -354,9 +356,33 @@ fn install_property_lookup(
                 h(f);
             }
         }),
+        names: Box::new(move || {
+            let vault = w3.upgrade();
+            vault
+                .and_then(|v| v.with_index(|ix| ix.property_names()))
+                .unwrap_or_default()
+        }),
+        stored_type: Box::new(move |key| stored_type(&w4, key)),
+        set_type: Box::new(move |key, ty| {
+            let vault = w5.upgrade().ok_or_else(|| gettext("The vault is closed"))?;
+            vault
+                .set_property_type(key, ty)
+                .map_err(|e| types_error_text(&e))
+        }),
     });
 }
 
+/// What the toast says when a property's type couldn't be stored (§15). A
+/// types file that isn't valid JSON is left as it is.
+fn types_error_text(e: &TypesError) -> String {
+    match e {
+        TypesError::Malformed => {
+            gettext("The vault's property types file isn't valid, so the type wasn't changed")
+        }
+        TypesError::Io(_) => gettext("The property type couldn't be saved"),
+    }
+}
+
 /// PROP-03: the type stored for a key, while the vault is there.
 fn stored_type(vault: &WeakVault, key: &str) -> Option<PropType> {
     vault.upgrade()?.property_type(key)
@@ -474,16 +500,27 @@ impl Pane {
                 block.show(parsed, &|key| stored_type(&w, key));
                 margin.sync_top_margin();
             });
+            let on_toast: Rc<dyn Fn(String)> = Rc::new(on_toast);
             install_property_lookup(&properties, vault, &link_from, &follow);
             properties.set_title_widget(header.title());
+            // Weak: the header holds these handlers, and the block lives in it.
+            let block = properties.downgrade();
+            header.set_overhang(move || block.upgrade().map_or(0, |b| b.overhang()));
+            let block = properties.downgrade();
+            header.connect_active(move |on| {
+                if let Some(b) = block.upgrade() {
+                    b.set_header_active(on);
+                }
+            });
             properties.set_editable(opened.read_only.is_none());
-            let on_toast: Rc<dyn Fn(String)> = Rc::new(on_toast);
             let toast = on_toast.clone();
             properties.connect_notice(move |text| toast(text));
             // Weak: the editor's handler above holds the block.
             let (ed, block, l) = (editor.downgrade(), properties.downgrade(), loaded.clone());
             properties.connect_edit(move |edit| {
                 let Some(ed) = ed.upgrade().filter(|_| l.get()) else {
+                    // Not loaded yet, or gone: an edit is never dropped silently.
+                    on_toast(properties::refusal_text(&Refusal::Stale, &edit));
                     return;
                 };
                 if let Err(refusal) = apply_property_edit(&ed, &edit) {
@@ -499,6 +536,7 @@ impl Pane {
         }
         if probe::requested().is_some() {
             // The leak probe (BURROW_LEAK_PROBE): weak handles on what must die.
+            let p = properties.downgrade();
             let (b, v, s, h) = (
                 view.buffer().downgrade(),
                 view.downgrade(),
@@ -510,6 +548,7 @@ impl Pane {
                 ("view", Box::new(move || v.upgrade().is_some())),
                 ("scroller", Box::new(move || s.upgrade().is_some())),
                 ("header", Box::new(move || h.upgrade().is_some())),
+                ("properties", Box::new(move || p.upgrade().is_some())),
             ];
             if let Body::Live(e) = &body {
                 let w = e.downgrade();
diff --git a/crates/burrow/src/note_header.rs b/crates/burrow/src/note_header.rs
index 44a1fb2..86e00f6 100644
--- a/crates/burrow/src/note_header.rs
+++ b/crates/burrow/src/note_header.rs
@@ -19,6 +19,10 @@ use std::rc::Rc;
 pub const HEADER_TOP: i32 = 40;
 pub const HEADER_GAP: i32 = 16;
 
+/// How long the faint Add property row stays after the pointer and the
+/// focus have left the header.
+const ACTIVE_LINGER: std::time::Duration = std::time::Duration::from_millis(250);
+
 mod imp {
     use super::*;
 
@@ -191,6 +195,26 @@ pub struct NoteHeader {
     adjustment: gtk::Adjustment,
     /// The top margin the view has, or is about to get.
     reserved: Rc<Cell<i32>>,
+    /// How much of the header's height the text isn't made room for.
+    overhang: Overhang,
+    /// Told when the pointer or focus enters or leaves the header.
+    on_active: ActiveHandler,
+}
+
+/// Where "the header is active" goes.
+type ActiveHandler = Rc<RefCell<Option<Rc<dyn Fn(bool)>>>>;
+
+/// Height at the header's bottom that the text's top margin leaves out: the
+/// properties block's faint Add property row (PROP-01), which floats over the
+/// text's first lines while it shows.
+type Overhang = Rc<RefCell<Option<Rc<dyn Fn() -> i32>>>>;
+
+/// How tall the part of the header the text has room for is.
+fn reserved_height(overhang: &Overhang, height: i32) -> i32 {
+    // Cloned out: the source measures widgets.
+    let source = overhang.borrow().clone();
+    let over = source.map_or(0, |f| f());
+    HEADER_TOP + (height - over).max(0) + HEADER_GAP
 }
 
 impl NoteHeader {
@@ -320,8 +344,14 @@ impl NoteHeader {
         overlay.add_overlay(&header);
 
         let reserved = Rc::new(Cell::new(-1));
+        let overhang: Overhang = Rc::default();
         let adj = scroller.vadjustment();
-        let (v, a, r) = (view.clone(), adj.clone(), reserved.clone());
+        let (v, a, r, oh) = (
+            view.clone(),
+            adj.clone(),
+            reserved.clone(),
+            overhang.clone(),
+        );
         overlay.connect_get_child_position(move |_, child| {
             let x = v.left_margin();
             let avail = header_width(v.width(), x, v.right_margin());
@@ -329,7 +359,7 @@ impl NoteHeader {
             // Before the view has a width the header can't be measured at
             // one: measure it unconstrained, and don't reserve room yet.
             let (_, height, _, _) = child.measure(gtk::Orientation::Vertical, avail.unwrap_or(-1));
-            let want = HEADER_TOP + height + HEADER_GAP;
+            let want = reserved_height(&oh, height);
             if avail.is_some() && r.get() != want {
                 r.set(want);
                 // Changing the margin re-lays out the view; never do that from
@@ -357,6 +387,40 @@ impl NoteHeader {
                 o.queue_allocate();
             }
         });
+        // PROP-01: a note with no properties shows its faint Add property row
+        // while the pointer or the focus is anywhere in the header. It
+        // shows at once and goes after a moment: showing it changes the
+        // header's size, which makes GTK re-check what the pointer is over,
+        // and the row would flicker.
+        let on_active: ActiveHandler = Rc::default();
+        let (cb, was) = (on_active.clone(), Cell::new(false));
+        let pending: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
+        header.connect_state_flags_changed(move |h, _| {
+            let flags = h.state_flags();
+            let now = flags.intersects(gtk::StateFlags::PRELIGHT | gtk::StateFlags::FOCUS_WITHIN);
+            if was.replace(now) == now {
+                return;
+            }
+            if let Some(id) = pending.take() {
+                id.remove();
+            }
+            if now {
+                let f = cb.borrow().clone();
+                if let Some(f) = f {
+                    f(true);
+                }
+                return;
+            }
+            let (cb, slot) = (cb.clone(), pending.clone());
+            let id = glib::timeout_add_local_once(ACTIVE_LINGER, move || {
+                slot.take();
+                let f = cb.borrow().clone();
+                if let Some(f) = f {
+                    f(false);
+                }
+            });
+            *pending.borrow_mut() = Some(id);
+        });
         Self {
             overlay,
             header,
@@ -365,6 +429,8 @@ impl NoteHeader {
             view,
             adjustment: adj,
             reserved,
+            overhang,
+            on_active,
         }
     }
 
@@ -378,7 +444,7 @@ impl NoteHeader {
             return;
         };
         let (_, height, _, _) = self.header.measure(gtk::Orientation::Vertical, width);
-        let want = HEADER_TOP + height + HEADER_GAP;
+        let want = reserved_height(&self.overhang, height);
         let was = v.top_margin();
         self.reserved.set(want);
         if was == want {
@@ -393,6 +459,16 @@ impl NoteHeader {
         }
     }
 
+    /// Where the height the text isn't made room for comes from (one source).
+    pub fn set_overhang(&self, f: impl Fn() -> i32 + 'static) {
+        *self.overhang.borrow_mut() = Some(Rc::new(f));
+    }
+
+    /// Where "the header is hovered or has focus" goes (one handler).
+    pub fn connect_active(&self, f: impl Fn(bool) + 'static) {
+        *self.on_active.borrow_mut() = Some(Rc::new(f));
+    }
+
     /// Where `TitleEvent`s go (one handler).
     pub fn connect_title(&self, f: impl Fn(TitleEvent) + 'static) {
         *self.state.on_event.borrow_mut() = Some(Rc::new(f));
````

- [x] **Step 7: CSS, strings and the spec**

````diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index 35ddcaf..ee9af24 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -58,6 +58,67 @@ entry.property-entry:focus-within {
   outline-offset: 3px;
 }
 entry.property-entry.error:focus-within { outline-color: alpha(@error_color, 0.5); }
+/* Add property (PROP-01, A1, B1): a flat button under the rows, its text on
+   the column's edge, so its padding lies outside it. With no rows it is a
+   faint row over the text's first lines (the block says how far it
+   overhangs), so it has a background of its own. */
+menubutton.property-add-button > button {
+  min-height: 20px;
+  padding: 5px 8px;
+  margin: -5px 0 7px -8px;
+  border-radius: 6px;
+  font-size: 14px;
+  font-weight: normal;
+  color: rgb(from @view_fg_color r g b / 0.6);
+}
+menubutton.property-add-button > button:checked {
+  background-color: alpha(currentColor, 0.1);
+}
+.properties-block.faint { background-color: @view_bg_color; }
+.properties-block.faint menubutton.property-add-button > button {
+  min-height: 20px;
+  padding: 0 8px;
+  margin: 0 0 0 -8px;
+  font-size: 13px;
+  color: rgb(from @view_fg_color r g b / 0.45);
+}
+/* The type icon is a button on a note that can be edited. Its padding lies
+   outside the 16 px the icon takes in the key column. */
+menubutton.property-type > button {
+  min-width: 16px;
+  min-height: 16px;
+  padding: 4px;
+  margin: -4px;
+  border-radius: 6px;
+  color: inherit;
+}
+/* The Add property popover (B1) and the type menu: the six types as rows
+   with a check mark on the chosen one. */
+popover.property-add > contents { padding: 10px; }
+popover.property-add entry {
+  background-color: @popover_bg_color;
+  box-shadow: inset 0 0 0 1px alpha(currentColor, 0.2);
+}
+popover.property-add label.error {
+  color: @error_color;
+  font-size: 12px;
+  margin: 6px 6px 0 6px;
+}
+popover.property-add label.type-heading {
+  font-size: 12px;
+  font-weight: 700;
+  margin: 12px 6px 4px 6px;
+  color: rgb(from @view_fg_color r g b / 0.6);
+}
+popover.property-add separator.type-separator { margin: 6px 0 10px 0; }
+popover.type-menu > contents { padding: 6px; }
+list.type-list { padding: 0; }
+list.type-list > row {
+  margin: 0;
+  min-height: 0;
+  padding: 8px 10px;
+  border-radius: 8px;
+}
 /* A value that can't be edited here is still a keyboard stop (§20). */
 .property-stop { border-radius: 4px; }
 .property-stop:focus-visible {
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 1ed7f6a..103ecff 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -1914,6 +1914,31 @@ with rabbit ears, in `design/icon/`).
   changes nothing, so its seconds stay. A valid time typed into an empty
   Date & Time row, then left, writes today's date with that time. Year 0000
   isn't a date (`fits` and the picker agree).
+- **The faint Add property row floats over the body** (PROP-01). A note with
+  no properties has no gap under its title (A3), so the row takes no room: it
+  shows over the text's first lines while the pointer or focus is in the
+  header, and goes a moment after both have left, and the text never moves
+  for it. A valid block with no keys shows it the same way. Tab from the
+  title reaches it. A note Burrow won't change, and front matter that isn't
+  valid (PROP-06), have no Add property.
+- **Add property keeps a type the user chose** (PROP-04). The list starts on
+  the name's type (stored, else the notes') and follows the name until the
+  user picks one. `tags` and `aliases` show List and can't be changed. A type
+  is stored unless the vault stores it already or the key would show it
+  without: an empty value reads as Text, and the other notes' values as what
+  they infer. So a new Text property in a vault with no other use of the key
+  writes no types file, but a Text pick on a key other notes use as a number is
+  stored. A types file that can't be read stops the add: the popover stays
+  open, with the name and the reason under it. When Burrow first changes a
+  types file it writes it in Obsidian's own format (two-space JSON); only that
+  entry's value changes, and other members, unknown types and the order stay. Enter in
+  the name is Add; Enter on a suggestion the user arrowed to takes it; the
+  type list is one Tab stop between the name and Add. When the new row is a
+  date, its button takes the focus and the picker stays closed.
+- **A property's type icon is its menu** (PROP-04). On a note Burrow can
+  change, a click, Enter or Space on the icon opens the six types with the
+  current one checked (not for `tags` and `aliases`). The icon is a keyboard
+  stop named "Property type: Text".
 
 ## 21. Revision history
 
diff --git a/po/POTFILES b/po/POTFILES
index 90384cb..6351edd 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -19,6 +19,8 @@ crates/burrow/src/app/vault/trashing.rs
 crates/burrow/src/properties/mod.rs
 crates/burrow/src/properties/row.rs
 crates/burrow/src/properties/rename.rs
+crates/burrow/src/properties/add.rs
+crates/burrow/src/properties/types_menu.rs
 crates/burrow/src/properties/editors.rs
 crates/burrow/src/properties/chips.rs
 crates/burrow/src/properties/date.rs
````

Then regenerate the strings: `tools/i18n/update-pot.sh` (167 entries). Run `cargo fmt`.

- [x] **Step 8: Checks**

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
export BURROW_XVFB_CONTAINER=burrow-m5-draft
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md | grep -c FAIL   # 0 (142 PASS)
```

Expect all green: 916 tests (905 before, plus 11 new: 4 in `app::vault::properties`, 3 in `properties::add`, 4 in `properties::tests`; d0a4e13's core tests are counted in the 905 only if present, so expect the total your tree gives).

- [x] **Step 9: Real-app runs (container)**

Every run: `export BURROW_XVFB_CONTAINER=burrow-m5-draft`, then `tools/xvfb/app.sh NAME "ACTIONS" target/sv9`. Click coordinates are for the default 1000 by 760 window. Note on tooling: a popover that reaches past the window's edge doesn't take a click unless the pointer was moved onto the item first (`move X,Y; wait 1; click X,Y`). Keys go to a focused popover row only if sent one at a time (`key Down; wait 0.5; ...`).

Sidebar rows (default window, vault sv9): Bom 341, Broken properties 379, Crlf 417, CrlfNone 455, Home 493, Home server setup 531, Images 569, Other 607, Plain 645, Properties 683 (x about 80). The window is 1000 by 760.

1. **Faint row, then the first property (Plain, no front matter).** `"click 80,645; wait 1; move 500,100; wait 1; shot a; click 400,148; wait 1; type priority; click 410,331; click 592,484; wait 1; type 3; key Return; wait 3; sh cat Plain.md; sh cat .burrow/types.json"`. The screenshot shows a faint "+ Add property" row between the title and the text, its pill drawn on hover, and the text unmoved. The file is `---\npriority: 3\n---\nPlain note body.` and `.burrow/types.json` gains `"priority": "number"` after the sample's four entries.
2. **A Text, a Date and a List property.** Continue from run 1 (or repeat it): click Add property under the rows (`click 387,197`), `type note; key Return` (Text: nothing stored), `type hello; key Return`; `click 387,233; type when; key Down; key Down; key Down; key Down; key Down; key space; key Tab; key Return` (each key a separate action with `wait 0.5`; five Downs reach "Date" from the entry), then `click 387,269; type labels; key Down; key Down; key space; key Tab; key Return; type a,b,`. The file ends with `note: hello`, `when:` and `labels:\n  - a\n  - b`, and `types.json` gains `"when": "date"` and `"labels": "multitext"`, and no `note` entry.
3. **Line endings and BOM.** CrlfNone (no front matter, CRLF): add `k`; `sh cat -A CrlfNone.md` shows `---^M$ k:^M$ ---^M$` then the body. Bom: add `k`; `sh od -c Bom.md | head -3` shows `357 273 277 - - - \n k : \n - - - \n B O M`. Crlf (has a block): add `k2`; the new line is `k2:^M$`, last in the block.
4. **Suggestions and a vault type.** In Plain: `type du` shows one suggestion "due" with "du" highlighted; `key Down; key Return` takes it and checks Date. A second add of `due` shows "This name is already taken" under the entry, and Enter does nothing.
5. **A malformed types file.** In `target/sv10` (a copy of sv9 with `.burrow/types.json` containing `{not json`), add a Number: the popover stays open with the name and, in red under it, "The vault's property types file isn't valid, so the type wasn't changed"; the note and the file are unchanged. Two spaces and Enter show "Enter a name". In sv9, add `rating` and pick Text (click the Text row, Tab, Enter): `types.json` gains `"rating": "text"`, though other notes use `rating` as a number.
   - **Leak probe:** `BURROW_APP_ENV="BURROW_LEAK_PROBE=20" tools/xvfb/app.sh leak "wait 45" target/sv9; grep 'LEAK PROBE' shots/leak.log` prints PASS with buffer, view, scroller, header, properties and editor all 0 alive. Repeat with eight rounds of `move 500,100; click 400,148; key Escape; click 341,163; key Escape` before the wait, which open the Add popover and the type menu meanwhile: PASS.
6. **Changing a type, two windows, `.obsidian/types.json`.** Put in the vault `.obsidian/types.json` with `{"other": {"a": 1}, "types": {"rating": "stars", "owner": "text"}, "z": [true]}` (pretty-printed in a file). Open Properties in window 1 and Other in window 2 (`act new-window`, `size`, `wmove`). Click Rating's icon in window 1, `move 310,460; wait 1; click 310,460` (Text). `.obsidian/types.json` then holds the same members, in the same order, with `"rating": "text"` as the only changed value (it is reformatted pretty, as serde_json writes it), `.burrow/types.json` is untouched, `Properties.md` is byte-identical, and the Rating row of Other in window 2 has changed to the Text icon.
7. **Ctrl+Z.** Plain: click the end of "Second paragraph." and press End, add `k`, press Tab twice and type `Y`: `Second paragraph.Y` (the cursor was kept). Separately, after an add, Ctrl+Z in the body removes the whole block in one step.
8. **No Add property.** On a non-UTF-8 note (`printf '---\na: 1\n---\nabc\xffdef\n' > Binary.md` in sv10) and on Broken properties, hovering the title shows no Add property, and the icon is not a button.
9. **Screenshots next to the mockups** (light and dark; dark with `BURROW_APP_ENV="ADW_DEBUG_COLOR_SCHEME=prefer-dark"`): `"size 1000,760; click 120,531; wait 1.5; shot X0; click 387,307; wait 1.5; type Priority; wait 0.5; key Down; wait 0.5; key Down; wait 0.5; key Down; wait 0.5; key space; wait 1; shot X1"` on "Home server setup". Compare X0 with A1 (A2 for dark) and X1 with B1: the rows, the pill under them, the popover with the name entry, "Type", the six rows with Number checked and grey, and the blue Add button. Differences: the popover has no arrow or rounded corners under Xvfb (no compositing), as every popover there.
10. **Keyboard.** Click the title, Tab: the focus ring is on the faint row; Enter opens the popover, `type kb`, Enter adds it; the new row's field has focus.
11. **Accessibility** (`BURROW_APP_ENV="NO_AT_BRIDGE=0"`, walking AT-SPI): the icons of Status, Due and Ordered parts are named "Property type: Text", "Property type: Date", "Property type: Checkbox"; the Tags icon is not a button.

### Task 10: Close out milestone 5

- [x] **Step 1: Merge.** With Ben's approval of this plan, merge `m5-draft` into `m5-properties`.
- [x] **Step 2: Full verification.** Run:
  - fmt, clippy and the tests
  - the fixtures and fidelity on r1, spacing, home-server and long-5000
  - the bench, including PERF-05 on the fixture vault
  - the leak probe
  - the pot.
- [x] **Step 3: Final review.** A whole-branch review on the most capable model available, followed by one fix dispatch, one scoped re-review, and adjudication.
- [x] **Step 4: As built.** Ticks, rulings, deferrals and known limits.
- [x] **Step 5: Ben's checklist.** Hand it to Ben, in fish. Anything he reports is fixed or logged before the merge.

**Ben's checklist** (TEST-05 and the roadmap's exit list: edit properties on notes made in Obsidian, and check the YAML diff is minimal):

**Setup:**

```fish
cd $HOME/source/burrow
git switch m5-properties
git pull
tools/sample-vault.sh $HOME/burrow-sample-vault-m5        # needs ImageMagick
cargo run --release -p burrow
```

Open `$HOME/burrow-sample-vault-m5` with Open Existing Folder…, and start at `Properties`. The vault is a git repo, so `git -C $HOME/burrow-sample-vault-m5 diff` shows exactly what each edit wrote.

1. **The block (PROP-01, PROP-02).** Compare `Properties` with A1 (light) and A2 (dark): icons, keys, values, chips, the date, the checkbox. `Reviewed` shows the mismatch warning; `Address` and `Summary` are read-only with a tooltip. Ctrl+M hides the block and shows raw YAML. `Broken properties` shows its YAML as text with a warning icon; fix it by typing, and the block appears once the cursor leaves the YAML. Under Xvfb, faint specks sometimes stayed after Ctrl+M; tell me if you see any on your display.
2. **Editing (PROP-05).** Edit a text value, a number (try an invalid one), a checkbox, and a value with a comment after it. Rename a property and remove one from the row menu (right-click, Menu key, Shift+F10). Ctrl+Z undoes each. After each, `git diff` should show only that line. Right-clicking in a field keeps Cut, Copy and Paste with Rename and Remove added. Under xdotool a right-click straight after removing a row once failed to open the menu: try it.
3. **Lists and tags.** Add and remove chips in `Tags` and `Parts`; type a new tag that partly matches an existing one and press Enter (it adds what you typed); arrow to a suggestion and press Enter, or Tab for the top one; a space ends a tag. Suggestions include nested-tag parents (`project` from `project/burrow`), as Obsidian does. Removing the last chip leaves `tags:`; the first edit of a `tags: a, b` line rewrites it as a block list: judge both. If you use an input method, try it in a chip entry.
4. **Links in values.** `Related` and `See` show links: click, Ctrl+click, and the dashed one creates its note. Click beside a link to edit it as text.
5. **Dates.** Open `Due`'s picker (B2): pick a day, change month, Today, Clear, Esc. In `Call` (date and time), change the time. If your locale uses a 12-hour clock, check the time reads that way.
6. **Add property (PROP-04, B1).** Add a Number, a Date and a List property. Pick a name another note uses: its type is preselected. A taken name is refused. Down in the name entry reopens the suggestions; Tab reaches the type list. After adding a Date, check where the focus lands. Compare the popover's arrow and dark look with B1.
7. **The first property.** Open `Home` (no front matter): hover the title, and a faint "Add property" row appears over the top of the first line. Judge the hover (it hides 250 ms after the pointer leaves) and the overlap. Add one and check the inserted `---` block in `git diff`.
8. **Types (PROP-03).** Click a row's type icon and change its type: other open windows follow, nothing in any note changes, and `.burrow/types.json` gains one entry. Then make an Obsidian-style vault: `mkdir $HOME/burrow-sample-vault-m5/.obsidian; echo '{"types":{"due":"date","x":"weird"}}' > $HOME/burrow-sample-vault-m5/.obsidian/types.json`, reopen the vault, change a type, and check `.obsidian/types.json` kept `x`.
9. **Feel.** Dark mode across the block, the pickers and the popovers; Tab from the title through every field into the body; a long note with properties scrolls and types as before.

## As built

### Commits by task
| Task | Commits |
|---|---|
| 0 Planning decisions, plan | 1f04f15, 23f4248 (plan) |
| 1 Front matter model | bc141e9, e463f9f |
| 2 Surgical edits | c93718c, a5ab2f2, 6b42b83 |
| 3 Types storage | 4f4d353 |
| 4 Index property data | 6c51fbb; controller 6a9bb8b (§20), ec54fdc |
| 5 The block, displayed | b381e81, e3c8f57 |
| 6 Editing, rename, remove | 02a2e2f, e971d45; controller 9173a4f |
| 7 Chips, suggestions, links in values | 929fce7, 14ec0de |
| 8 Date pickers | 6abbad8, edeefab; controller d0a4e13 |
| 9 Add property, type changes | 7f2d49d, eb4bb51 |
| 10 Close out | 489cd55 (merge), e12408c (final review), f362254 (re-review) |

### How it differs from the original plan
- **Drafted from code.** As in milestones 3 and 4, every task was built and reviewed on `m5-draft`, and this plan records that code. Execution was the merge (489cd55) plus Task 10.
- **The narrow summary row (G1) moved to milestone 8** (Ben, 2026-11-18).
- **Tasks 8 and 9 were finished and reviewed on Sonnet** after the Opus subagents hit their weekly limit on 2026-11-19. The final review and its re-review ran on Opus.
- **A milestone 3 crash was fixed on the way:** a note holding a NUL byte crashed Burrow when opened (d0a4e13).

### Rulings
Every ruling is in spec §20 under "Decided while planning milestone 5", with its reason and cost. Ben is most likely to notice: lists with comments inside are read-only; rare YAML forms stay raw; front matter being typed stays open until the cursor leaves it, but Burrow's own edits never count as typing; chip suggestions start unselected (Enter adds what was typed, Tab takes the top one) and a space ends a tag; right-click in a field keeps Cut, Copy and Paste; read-only rows are Tab stops; a date-time picked with no time gets 09:00; a types file is written in Obsidian's two-space format when Burrow first changes it.

### Final review (Task 10 Step 3)
- **Fixed:** Add property on an empty note left the block raw with no row (Important); a types change from elsewhere dropped a value being typed; the block went stale while typed front matter was open.
- **Re-review:** a types change committed half-typed text in unrelated rows, and a refused add could focus an existing row. Both fixed (f362254).

### Known limits
- **The faint Add property row covers the top of the first line** while it shows (§20; Ben to judge).
- **Under Xvfb only:** faint specks after Ctrl+M (a cairo renderer artefact, gone with GL), and popovers without arrows.
- **Not driven automatically:** input methods in chip and property fields (the container has none), a real 12-hour locale beyond en_US, and a right-click straight after removing a row (failed twice under xdotool, not reproduced since).
- **A stray types entry** can remain after an add that was refused once the type was saved; harmless, since types are vault-wide.
- **Two list rewrites** follow Task 2's rules: removing the last chip leaves `key:`, and the first chip edit of `tags: a, b` writes a block list.

### Deferred items
| Item | Target |
|---|---|
| Properties summary row (G1), narrow layouts | M8 |
| Tags section, tag clicks (C3) | M6 |
| "Use Obsidian Property Types" in Preferences | M8 |

### Final verification (f362254)
- **Checks:** `cargo fmt --check`, clippy `-D warnings` and `cargo test --workspace` (916 tests) are clean.
- **Fidelity:** at 489cd55, r1 142/0, spacing 114/0 (5 SKIP), home-server 140/0, long-5000 (release) 142/0. After the final fixes, r1 150/0, spacing 122/0 (5 SKIP), home-server 148/0.
- **Bench:** every check passes. Open, first screen styled: median 21.0 ms; keystroke median 7.13 ms.
- **PERF-05:** median 202 ms (target 3 s); `property_names` 0.5 ms, `property_values` 0.3 ms.
- **Leak probe:** 20 switches, 0 alive, including the properties block.
- **pot:** 167 entries.

### Ben's checklist, first round (2026-11-23)

Ben's report, fixed on two parallel branches (A: the header and editor; B: property widgets), then reviewed once (approve with fixes). The review's I1 and M1–M4 are fixed. The rulings are in spec §20, under "Decided from Ben's milestone 5 checklist", and the GTK cause is §6.1 G20.

- **Fixed:**
  - even space around the faint Add property row
  - Ctrl+M keeps the top of the note in view (G20), also when undo turns valid front matter invalid
  - the wheel and touchpad scroll the note over the header
  - raw mode drawn out of step after fixing YAML by typing
  - invalid front matter has no block, with a warning on its opening `---`
  - a stack overflow when a separator was typed inside `[[…]]` in a chip entry, and Enter now commits from the entry's own key handler
  - `[[` opens the link popup in Text values and List entries (a shared `LinkPopover` in `editor/complete.rs`)
  - date popover arrows use `menu_anchor`
  - a Date & Time picker stays open after a day click
  - times follow GNOME's `clock-format` (12-hour display and am/pm typing)
  - property names that differ only in case are taken
  - the GtkStack `none-open` warning
- **Open, for Ben's re-test:**
  - **Fence specks after Ctrl+M:** the main cause, out-of-step drawing, is fixed. A 3 × 1 px stale row still reproduced once under cairo in the container.
  - **A link typed into See:** Ben's original symptom of Enter doing nothing didn't reproduce under X11.
  - **Popover arrows:** they can't be drawn under Xvfb, so they were checked by geometry only.
  - **Touchpad coasting over the header:** it can't be tested without a touchpad.
- **Verification (1ca99dc):** fmt and clippy are clean. 923 tests pass. Fidelity r1 is 161 PASS, 0 FAIL. The pot has 169 entries.

### Ben's checklist, second round (2026-11-24)

Ben re-tested round one. The only problem left was the faint Add property row: it floated over the text, so its space below was short. Ben ruled that the row takes room and the text jumps down while it shows (§20), and that fix is in 9c0d199. He approved it, and the checklist is closed.
