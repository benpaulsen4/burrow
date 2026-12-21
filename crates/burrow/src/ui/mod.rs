//! Helpers the feature modules share: result rows and match highlights for
//! suggestion lists, and the chipped snippets of backlinks and search.
//! They live here so no feature module imports another's.

pub(crate) mod snippet;
pub(crate) mod suggest;
