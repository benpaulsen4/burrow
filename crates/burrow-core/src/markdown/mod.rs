//! Markdown → render model (spec §6, ED-02, ED-07).

mod diff;
mod images;
mod model;
mod parse;
mod pos;
mod reveal;

pub use diff::{Edit, LineSpan, dirty_spans, line_signatures, merge_spans, shift_spans};
pub use images::{PLACEHOLDER, display_size};
pub use model::*;
pub use parse::{front_matter_in_lines, parse};
pub use pos::{Caret, Pos, Range, line_breaks};
pub use reveal::{Cursor, active_elements};

pub(crate) use parse::front_matter_close;
pub(crate) use pos::{BOM, Src, columns};
