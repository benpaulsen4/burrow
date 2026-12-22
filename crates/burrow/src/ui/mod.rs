//! Helpers the feature modules share: result rows and match highlights for
//! suggestion lists, the chipped snippets of backlinks and search, the keys
//! that move through a list and the input method's composition, and a timer
//! that waits for a pause.
//! They live here so no feature module imports another's.

pub(crate) mod debounce;
pub(crate) mod keys;
pub(crate) mod snippet;
pub(crate) mod suggest;
