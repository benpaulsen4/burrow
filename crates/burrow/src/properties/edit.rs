//! What a row asks of the note and how the note answers: a [`PropEdit`]
//! becomes a splice against the note's current text, or a [`Refusal`] the
//! window says in a toast (PROP-03, PROP-04, PROP-05).

use super::display;
use crate::i18n::gettext;
use burrow_core::edit::Splice;
use burrow_core::frontmatter::edit::{self, EditError, NewValue};
use burrow_core::frontmatter::{Block, Parsed, Prop, PropType, Value, parse};

/// What a row asks for. The block turns it into a splice against the note's
/// *current* text.
#[derive(Clone, Debug, PartialEq)]
pub enum PropEdit {
    /// `base` is the text a field showed when the user began typing: if the
    /// note's value reads differently now, the edit is stale and refused
    /// rather than overwriting the other change (PROP-03). `None` for an
    /// edit that is one click, which has no typing to go stale.
    Set {
        index: usize,
        key: String,
        value: NewValue,
        base: Option<String>,
    },
    /// A list row's new items. `base` is the list the row showed when the
    /// user acted: if the note's list is different now, the edit is stale
    /// and refused rather than undoing the other change.
    SetList {
        index: usize,
        key: String,
        /// The row's type, which says how a scalar reads as a list.
        ty: PropType,
        base: Vec<String>,
        items: Vec<String>,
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
    /// Add property (PROP-04): `key` goes last, with an empty value. `ty` is
    /// the type the user chose. The vault has stored it already, and the
    /// note's text doesn't say it.
    Add {
        key: String,
        ty: PropType,
    },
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
    match edit {
        PropEdit::Add { key, .. } => add_splice(text, key),
        PropEdit::Set {
            index,
            key,
            value,
            base,
        } => {
            let block = existing(text, *index, key)?;
            if let Some(base) = base
                && !reads_as(&block.props[*index], base)
            {
                return Err(Refusal::Stale);
            }
            edit::set_value(text, &block, *index, value).map_err(Refusal::Core)
        }
        PropEdit::SetList {
            index,
            key,
            ty,
            base,
            items,
        } => {
            let block = existing(text, *index, key)?;
            if display::list_items(&block.props[*index].value, *ty).as_ref() != Some(base) {
                return Err(Refusal::Stale);
            }
            // Tag chips are names; the written items they came from change
            // only where a chip was added or removed (PROP-01).
            let items = if *ty == PropType::Tags {
                burrow_core::tags::written_after_edit(&block.props[*index].value, items)
            } else {
                items.clone()
            };
            edit::set_value(text, &block, *index, &NewValue::List(items)).map_err(Refusal::Core)
        }
        PropEdit::Rename {
            index,
            key,
            new_key,
        } => {
            let block = existing(text, *index, key)?;
            edit::rename_key(text, &block, *index, new_key).map_err(Refusal::Core)
        }
        PropEdit::Remove { index, key } => {
            let block = existing(text, *index, key)?;
            edit::remove(text, &block, *index)
                .map(Some)
                .map_err(Refusal::Core)
        }
    }
}

/// Add property: `key` goes last, with an empty value. The first property
/// makes the block, so there may be none yet.
fn add_splice(text: &str, key: &str) -> Result<Option<Splice>, Refusal> {
    edit::add(text, &parse(text), key, &NewValue::Empty)
        .map(Some)
        .map_err(Refusal::Core)
}

/// The note's block, if it still has property `key` at row `index`.
fn existing(text: &str, index: usize, key: &str) -> Result<Block, Refusal> {
    match parse(text) {
        Parsed::Block(block) if block.props.get(index).is_some_and(|p| p.key == key) => Ok(block),
        _ => Err(Refusal::Stale),
    }
}

/// Whether a text field that showed `text` still shows it for `prop`: as
/// the value reads, or as the file writes it (a value that doesn't fit its
/// type is edited as written).
fn reads_as(prop: &Prop, text: &str) -> bool {
    prop.raw == text
        || match &prop.value {
            Value::Empty => text.is_empty(),
            Value::Text(s) | Value::Number(s) => s == text,
            Value::Bool(_) | Value::List { .. } => false,
        }
}

/// What the toast says about a refused edit (§15, §20).
pub fn refusal_text(refusal: &Refusal, edit: &PropEdit) -> String {
    let rename = matches!(edit, PropEdit::Rename { .. });
    let add = matches!(edit, PropEdit::Add { .. });
    match refusal {
        Refusal::Stale => gettext("This property has changed, so the edit wasn’t made"),
        Refusal::Core(EditError::KeyTaken) => gettext("This name is already taken"),
        Refusal::Core(EditError::BadInput) if rename || add => {
            gettext("This name can’t be used for a property")
        }
        Refusal::Core(EditError::BadInput) => gettext("This value can’t be written"),
        Refusal::Core(EditError::NotEditable) if add => {
            gettext("Burrow can’t add a property here. Use Show Markdown Syntax to change it.")
        }
        Refusal::Core(EditError::NotEditable) if rename => {
            gettext("Burrow can’t rename this property. Use Show Markdown Syntax to change it.")
        }
        Refusal::Core(EditError::NotEditable) => {
            gettext("Burrow can’t edit this value. Use Show Markdown Syntax to change it.")
        }
        Refusal::Core(EditError::Unsafe) => {
            gettext("Burrow couldn’t make this edit safely, so the note wasn’t changed")
        }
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
            base: None,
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

    fn set_from(index: usize, key: &str, base: &str, value: &str) -> PropEdit {
        PropEdit::Set {
            index,
            key: key.into(),
            value: NewValue::Text(value.into()),
            base: Some(base.into()),
        }
    }

    /// PROP-03 (§20): a text edit made against a value the note no longer
    /// holds is refused, as a list edit is; one made against the value it
    /// holds goes in. A raw field's base is the value as written.
    #[test]
    fn a_text_edit_against_a_changed_value_is_stale() {
        let t = "---\na: new\nb:\nc: 'q'\nd: [x]\n---\n";
        assert_eq!(
            splice_for(t, &set_from(0, "a", "old", "typed")),
            Err(Refusal::Stale)
        );
        assert_eq!(
            applied(t, &set_from(0, "a", "new", "typed")),
            "---\na: typed\nb:\nc: 'q'\nd: [x]\n---\n"
        );
        // An empty field's base is nothing; a quoted value reads decoded,
        // and a raw field's base is as written.
        assert!(splice_for(t, &set_from(1, "b", "", "typed")).is_ok());
        assert_eq!(
            splice_for(t, &set_from(1, "b", "was", "typed")),
            Err(Refusal::Stale)
        );
        assert!(splice_for(t, &set_from(2, "c", "q", "typed")).is_ok());
        assert!(splice_for(t, &set_from(2, "c", "'q'", "typed")).is_ok());
        // A list is not a text field's value.
        assert_eq!(
            splice_for(t, &set_from(3, "d", "x", "typed")),
            Err(Refusal::Stale)
        );
        // An edit with no base (a click) is not checked.
        assert!(splice_for(t, &set(0, "a", "typed")).is_ok());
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

    fn set_list(
        t: &str,
        key: &str,
        base: &[&str],
        items: &[&str],
    ) -> Result<Option<Splice>, Refusal> {
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect();
        splice_for(
            t,
            &PropEdit::SetList {
                index: 0,
                key: key.into(),
                ty: PropType::special(key).unwrap_or(PropType::List),
                base: v(base),
                items: v(items),
            },
        )
    }

    #[test]
    fn a_list_edit_against_a_list_that_changed_is_stale() {
        let t = "---\ntags: [a, b]\n---\n";
        let s = set_list(t, "tags", &["a", "b"], &["a", "b", "c"])
            .unwrap()
            .unwrap();
        assert_eq!(edit::apply(t, &s), "---\ntags: [a, b, c]\n---\n");
        assert_eq!(
            set_list(t, "tags", &["a"], &["a", "c"]),
            Err(Refusal::Stale)
        );
        // A scalar `tags` reads as its split items, and an empty value as [].
        let t = "---\ntags: a, b\nl:\n---\n";
        assert!(set_list(t, "tags", &["a", "b"], &["a"]).unwrap().is_some());
        let t = "---\nl:\n---\n";
        assert!(set_list(t, "l", &[], &["x"]).unwrap().is_some());
    }

    #[test]
    fn a_tag_chip_edit_changes_only_the_item_it_touches() {
        let apply = |t: &str, base: &[&str], items: &[&str]| {
            let s = set_list(t, "tags", base, items).unwrap().unwrap();
            edit::apply(t, &s)
        };
        let t = "---\ntags: [a, \"#b\", 2024, \"[[My note]]\"]\n---\n";
        let shown = ["a", "b", "[[My", "note]]"];
        assert_eq!(
            apply(t, &shown, &["a", "b", "[[My", "note]]", "new"]),
            "---\ntags: [a, \"#b\", 2024, \"[[My note]]\", new]\n---\n"
        );
        let t = "---\ntags: [a b, c]\n---\n";
        assert_eq!(
            apply(t, &["a", "b", "c"], &["a", "c"]),
            "---\ntags: [a, c]\n---\n"
        );
        let t = "---\ntags: [a, \"#b\", c]\n---\n";
        assert_eq!(
            apply(t, &["a", "b", "c"], &["a", "c"]),
            "---\ntags: [a, c]\n---\n"
        );
    }

    #[test]
    fn tag_chip_edits_are_byte_exact_in_every_list_style() {
        let apply = |t: &str, base: &[&str], items: &[&str]| {
            let s = set_list(t, "tags", base, items).unwrap().unwrap();
            edit::apply(t, &s)
        };
        // A block list with a quoted item and a number; the comment after
        // it is outside the list.
        let t = "---\ntags:\n  - a\n  - \"#b\"\n  - 2024\n# after\n---\nBody\n";
        assert_eq!(
            apply(t, &["a", "b"], &["a", "b", "new"]),
            "---\ntags:\n  - a\n  - \"#b\"\n  - 2024\n  - new\n# after\n---\nBody\n"
        );
        assert_eq!(
            apply(t, &["a", "b"], &["a"]),
            "---\ntags:\n  - a\n  - 2024\n# after\n---\nBody\n"
        );
        // A comment inside the list makes it read-only: no chip edit.
        let t = "---\ntags:\n  - a  # note\n  - b\n---\nBody\n";
        assert!(set_list(t, "tags", &["a", "b"], &["a"]).is_err());
        // A flow list.
        let t = "---\ntags: [a,  \"#b\", 2024, \"c d\"]\n---\nBody\n";
        assert_eq!(
            apply(t, &["a", "b", "c", "d"], &["a", "b", "c", "d", "new"]),
            "---\ntags: [a,  \"#b\", 2024, \"c d\",  new]\n---\nBody\n"
        );
        assert_eq!(
            apply(t, &["a", "b", "c", "d"], &["a", "b", "d"]),
            "---\ntags: [a,  \"#b\", 2024, d]\n---\nBody\n"
        );
        // A scalar.
        let t = "---\ntags: a b\n---\nBody\n";
        assert_eq!(
            apply(t, &["a", "b"], &["a", "b", "new"]),
            "---\ntags:\n  - a b\n  - new\n---\nBody\n"
        );
        assert_eq!(
            apply(t, &["a", "b"], &["a"]),
            "---\ntags:\n  - a\n---\nBody\n"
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

    fn add_edit(key: &str) -> PropEdit {
        PropEdit::Add {
            key: key.into(),
            ty: PropType::Text,
        }
    }

    #[test]
    fn the_first_property_makes_the_block_in_the_notes_line_ending() {
        assert_eq!(applied("Body\n", &add_edit("k")), "---\nk:\n---\nBody\n");
        assert_eq!(
            applied("one\r\ntwo\r\n", &add_edit("k")),
            "---\r\nk:\r\n---\r\none\r\ntwo\r\n"
        );
        // After a byte order mark, which stays first.
        assert_eq!(
            applied("\u{feff}Body\n", &add_edit("k")),
            "\u{feff}---\nk:\n---\nBody\n"
        );
        assert_eq!(applied("", &add_edit("k")), "---\nk:\n---\n");
    }

    #[test]
    fn a_new_property_goes_last_with_an_empty_value() {
        let t = "---\na: 1 # why\nb: [x]\n---\nBody\n";
        assert_eq!(
            applied(t, &add_edit("c")),
            "---\na: 1 # why\nb: [x]\nc:\n---\nBody\n"
        );
        let crlf = "---\r\na: 1\r\n---\r\n";
        assert_eq!(
            applied(crlf, &add_edit("c")),
            "---\r\na: 1\r\nc:\r\n---\r\n"
        );
    }

    #[test]
    fn adding_is_refused_for_a_taken_or_unusable_name_or_invalid_front_matter() {
        let t = "---\na: 1\n---\n";
        assert_eq!(
            splice_for(t, &add_edit("a")),
            Err(Refusal::Core(EditError::KeyTaken))
        );
        for bad in ["", "two\nlines", "<<"] {
            assert_eq!(
                splice_for(t, &add_edit(bad)),
                Err(Refusal::Core(EditError::BadInput)),
                "{bad:?}"
            );
        }
        // Front matter that isn't valid is never changed (PROP-06).
        assert_eq!(
            splice_for("---\na: [\n---\nBody\n", &add_edit("b")),
            Err(Refusal::Core(EditError::NotEditable))
        );
    }

    #[test]
    fn the_refusal_for_an_add_says_what_happened() {
        let e = add_edit("k");
        assert_eq!(
            refusal_text(&Refusal::Core(EditError::KeyTaken), &e),
            "This name is already taken"
        );
        assert_eq!(
            refusal_text(&Refusal::Core(EditError::BadInput), &e),
            "This name can’t be used for a property"
        );
        assert!(
            refusal_text(&Refusal::Core(EditError::NotEditable), &e)
                .starts_with("Burrow can’t add a property here")
        );
    }
}
