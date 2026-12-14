use crate::dev::harness::Report;
use crate::editor::LiveEditor;
use sourceview5::prelude::*;

/// FILE-01: in a CRLF file typed and pasted line breaks are inserted as
/// `\r\n`, in an LF file pasted `\r\n` becomes `\n`, and each is one undo
/// step. Uses an editor of its own, so the one under test keeps loading text
/// verbatim.
pub(super) fn file_line_endings(r: &mut Report) {
    let run = |text: &str, nl: &'static str, insert: &dyn Fn(&LiveEditor)| -> (String, String) {
        let ed = LiveEditor::new(std::path::PathBuf::new());
        ed.load(text);
        ed.set_newline(nl);
        let b = ed.buffer().clone();
        b.set_enable_undo(true);
        b.place_cursor(&b.end_iter());
        insert(&ed);
        let after = ed.text();
        b.undo();
        (after, ed.text())
    };
    // A load is verbatim whatever the last `set_newline` said (ED-01), so
    // a reload can't rewrite a mixed-ending note.
    {
        let ed = LiveEditor::new(std::path::PathBuf::new());
        ed.load("one\r\n");
        ed.set_newline("\r\n");
        let mixed = "a\r\nb\nc\r\n";
        ed.load(mixed);
        r.check(
            "a load after set_newline(CRLF) keeps mixed endings byte for byte",
            ed.text() == mixed,
            || format!("buffer {:?}", ed.text()),
        );
    }
    // Enter: GtkTextView inserts "\n" at the cursor.
    let (after, undone) = run("one\r\ntwo\r\n", "\r\n", &|ed| {
        ed.view().emit_by_name::<()>("insert-at-cursor", &[&"\n"]);
    });
    r.check(
        "Enter in a CRLF file inserts \\r\\n, as one undo step",
        after == "one\r\ntwo\r\n\r\n" && undone == "one\r\ntwo\r\n",
        || format!("after {after:?}, undone {undone:?}"),
    );
    // A paste: several lines at once, some already CRLF.
    let (after, undone) = run("one\r\n", "\r\n", &|ed| {
        ed.buffer().insert_interactive_at_cursor("a\nb\r\nc", true);
    });
    r.check(
        "pasted line breaks in a CRLF file become \\r\\n, as one undo step",
        after == "one\r\na\r\nb\r\nc" && undone == "one\r\n",
        || format!("after {after:?}, undone {undone:?}"),
    );
    let (after, undone) = run("one\ntwo\n", "\n", &|ed| {
        ed.buffer().insert_interactive_at_cursor("a\r\nb\nc", true);
    });
    r.check(
        "pasted CRLF in an LF file becomes \\n, as one undo step",
        after == "one\ntwo\na\nb\nc" && undone == "one\ntwo\n",
        || format!("after {after:?}, undone {undone:?}"),
    );
}

/// FILE-01, VLT-08: what autosave writes is `text()`, hidden syntax and
/// all, and reading the file back gives the same bytes, after typing too.
pub(super) fn save_round_trip(ed: &LiveEditor, original: &str, r: &mut Report) {
    ed.load(original);
    let path = std::env::temp_dir().join(format!("burrow-fidelity-{}.md", std::process::id()));
    let saved = ed.text();
    let ok = burrow_core::fs::write_note(&path, &saved)
        .and_then(|_| std::fs::read(&path))
        .map(|bytes| bytes == original.as_bytes())
        .unwrap_or(false);
    r.check(
        "saving an untouched note writes the file byte for byte",
        ok,
        || "the file read back differs from the original".into(),
    );
    // An edit at the end, then the same trip: only that edit differs.
    let b = ed.buffer().clone();
    b.begin_user_action();
    b.insert(&mut b.end_iter(), "x");
    b.end_user_action();
    ed.reparse_now();
    let typed = ed.text();
    let ok = burrow_core::fs::write_note(&path, &typed)
        .and_then(|_| std::fs::read_to_string(&path))
        .map(|t| t == format!("{original}x"))
        .unwrap_or(false);
    let _ = std::fs::remove_file(&path);
    r.check(
        "saving after typing writes the original plus the edit",
        ok,
        || "the file read back is not the original plus the typed character".into(),
    );
    ed.load(original);
}

/// PERF-01: the bench's mismatch count sees a missing pill room or indent
/// tag, not only body, style and hiding tags.
pub(super) fn pill_mismatches(ed: &LiveEditor, original: &str, r: &mut Report) {
    ed.load("a `code` b #tag c\n#tag first, `code` `more`\n");
    ed.reparse_now();
    ed.drain_restyle();
    let before = ed.style_mismatches_all();
    let broke = ed.strip_pill_tags();
    let after = ed.style_mismatches_all();
    r.check(
        "style mismatches notice missing pill room and indent tags",
        broke > 0 && before == 0 && after > 0,
        || format!("{broke} tags stripped, mismatches {before} then {after}"),
    );
    ed.load(original);
}

/// The callout icon cache keys on size as well as scale and kind.
pub(super) fn icon_cache(ed: &LiveEditor, r: &mut Report) {
    let (small, large) = ed.view().callout_icon_sizes(16, 32);
    r.check(
        "callout icons are cached per size",
        small > 0 && large > small,
        || format!("a 16 px icon measures {small}, a 32 px icon {large}"),
    );
}
