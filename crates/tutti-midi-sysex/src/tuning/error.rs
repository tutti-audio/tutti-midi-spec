//! [`TuningListError`]: a list of words or changes of the wrong length.

use super::MAX_KEY_CHANGES;

/// A list that is not a key table or a Single Note Tuning Change: the wrong number of items.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum TuningListError {
    /// A key table holds 128 frequency words.
    #[error("a key table holds 128 frequency words, not {count}")]
    KeyTable {
        /// How many words the list held.
        count: usize,
    },
    /// A Single Note Tuning Change holds at most [`MAX_KEY_CHANGES`] changes.
    #[error("a Single Note Tuning Change holds at most {MAX_KEY_CHANGES} changes, not {count}")]
    KeyChanges {
        /// How many changes the list held.
        count: usize,
    },
}
