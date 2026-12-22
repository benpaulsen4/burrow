//! The properties block's summary row (PROP-01, board G1): what the block
//! folds to in a narrow window (WIN-04).

use super::date;
use super::display::{self, RowModel};
use crate::i18n::{gettext_f, ngettext_f};
use relm4::gtk::{self, prelude::*};

/// Show `models` in the summary row: its text, and what a screen reader says
/// for it. The row is the button; `label` is the text inside it.
pub(super) fn show(button: &gtk::Button, label: &gtk::Label, models: &[RowModel]) {
    let text = summary_text(&display::summary(models), models.len());
    label.set_label(&text);
    // Translators: what a screen reader says for the narrow window's
    // properties summary row, "Properties: In progress · 2 tags".
    button.update_property(&[gtk::accessible::Property::Label(&gettext_f(
        "Properties: {summary}",
        &[("summary", &text)],
    ))]);
}

/// A date in the summary row after its key, "Due 14 Nov" (G1).
fn keyed(key: &str, date: &str) -> String {
    // Translators: a date property in the narrow window's properties
    // summary: its name, then the date, "Due 14 Nov".
    gettext_f("{key} {date}", &[("key", key), ("date", date)])
}

/// The summary row's text (PROP-01, G1): the values `display::summary`
/// chose, in the locale, joined by " · ". A block whose values are all
/// empty says how many properties it has.
fn summary_text(parts: &[display::Part], rows: usize) -> String {
    use display::Part;
    if parts.is_empty() {
        return ngettext_f(
            "{n} property",
            "{n} properties",
            rows as u32,
            &[("n", &rows.to_string())],
        );
    }
    let said: Vec<String> = parts
        .iter()
        .map(|p| match p {
            Part::Text(s) | Part::Key(s) => s.clone(),
            Part::Count { tags: true, n } => {
                ngettext_f("{n} tag", "{n} tags", *n as u32, &[("n", &n.to_string())])
            }
            Part::Count { tags: false, n } => {
                ngettext_f("{n} item", "{n} items", *n as u32, &[("n", &n.to_string())])
            }
            Part::Date { key, iso } => keyed(key, &display::date_text(iso, &date::short_date)),
            Part::DateTime { key, iso } => {
                keyed(key, &display::date_time_text(iso, &date::short_date_time))
            }
        })
        .collect();
    // PROP-01's separator, as the spec writes it.
    said.join(" · ")
}
