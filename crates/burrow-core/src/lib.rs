//! Burrow's GTK-free core (spec §16).

pub mod attach;
pub mod callout;
pub mod code_keys;
pub mod doc;
pub mod edit;
pub mod find;
#[cfg(any(test, feature = "fixture"))]
pub mod fixture;
pub mod frontmatter;
pub mod fs;
pub mod fuzzy;
pub mod history;
pub mod index;
pub mod insert;
pub mod links;
pub mod markdown;
mod ranges;
pub mod search;
pub mod snippet;
pub mod table;
pub mod tags;
pub mod title;
pub mod trash;
pub mod vault;
