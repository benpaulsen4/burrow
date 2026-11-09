//! Markdown → render model (spec §6, ED-02, ED-07).

mod model;
mod parse;
mod pos;

pub use model::*;
pub use parse::parse;
pub use pos::{Caret, Pos, Range};

pub(crate) use parse::front_matter_close;
pub(crate) use pos::{BOM, Src};
