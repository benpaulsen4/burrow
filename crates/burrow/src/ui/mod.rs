//! Helpers the feature modules share: result rows and match highlights for
//! suggestion lists, the chipped snippets of backlinks and search, and what
//! the modal pickers have in common.
//! They live here so no feature module imports another's.

pub(crate) mod picker;
pub(crate) mod snippet;
pub(crate) mod suggest;
