//! [`KeyChange`] and [`KeyChanges`]: the changes of a Single Note Tuning Change, and when it takes hold.

use alloc::vec::Vec;
use tutti_ump::NoteNumber;

use super::{TuningFrequency, TuningListError};
use crate::inline_list::InlineList;

/// When a tuning change takes hold of a note that sounds: the real-time
/// messages affect currently sounding notes, the non-real-time ones
/// do not update them (CA-020).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Timing {
    /// Universal Real Time (`7F`): sounding notes follow at once.
    RealTime,
    /// Universal Non-Real Time (`7E`): a setup message; sounding notes are
    /// left, the next Note On has it.
    NonRealTime,
}

/// One change of a Single Note Tuning Change: a key and its new word
/// (`kk xx yy zz`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct KeyChange {
    /// The key.
    pub key: NoteNumber,
    /// What it is tuned to (or no change).
    pub frequency: TuningFrequency,
}

/// The most changes one message holds: `ll` is a data byte.
pub const MAX_KEY_CHANGES: usize = 127;

/// The changes of one Single Note Tuning Change, in message order (the count is the byte `ll`, at most 127). Fixed
/// size, so reading one allocates nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "Vec<KeyChange>", into = "Vec<KeyChange>")
)]
pub struct KeyChanges(InlineList<KeyChange, MAX_KEY_CHANGES>);

impl KeyChanges {
    /// The filler of the slots no change has taken.
    const BLANK: KeyChange = KeyChange {
        key: NoteNumber::new(0).unwrap(),
        frequency: TuningFrequency::NO_CHANGE,
    };

    /// No changes.
    #[must_use]
    pub const fn new() -> Self {
        Self(InlineList::with_filler(Self::BLANK))
    }

    /// Adds a change, or gives it back when the message already holds 127.
    ///
    /// # Errors
    ///
    /// The `change` itself, when there is no room.
    pub fn push_within_capacity(&mut self, change: KeyChange) -> Result<(), KeyChange> {
        self.0.push_within_capacity(change)
    }

    /// The changes, in order.
    #[must_use]
    pub fn as_slice(&self) -> &[KeyChange] {
        self.0.as_slice()
    }
}

impl Default for KeyChanges {
    fn default() -> Self {
        Self::new()
    }
}

impl From<KeyChanges> for Vec<KeyChange> {
    fn from(changes: KeyChanges) -> Self {
        changes.as_slice().to_vec()
    }
}

impl TryFrom<Vec<KeyChange>> for KeyChanges {
    type Error = TuningListError;

    fn try_from(list: Vec<KeyChange>) -> Result<Self, Self::Error> {
        InlineList::from_slice_with(Self::BLANK, &list)
            .map(Self)
            .ok_or(TuningListError::KeyChanges { count: list.len() })
    }
}

impl<'a> IntoIterator for &'a KeyChanges {
    type Item = &'a KeyChange;
    type IntoIter = core::slice::Iter<'a, KeyChange>;

    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}
