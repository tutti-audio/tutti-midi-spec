//! [`KeyChange`] and [`KeyChanges`]: the changes of a Single Note Tuning Change, and when it takes hold.

use alloc::vec::Vec;
use tutti_ump::NoteNumber;

use super::TuningFrequency;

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
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "Vec<KeyChange>", into = "Vec<KeyChange>")
)]
pub struct KeyChanges {
    len: u8,
    items: [KeyChange; MAX_KEY_CHANGES],
}

impl KeyChanges {
    const BLANK: KeyChange = KeyChange {
        key: NoteNumber::new(0).unwrap(),
        frequency: TuningFrequency::NO_CHANGE,
    };

    /// No changes.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            len: 0,
            items: [Self::BLANK; MAX_KEY_CHANGES],
        }
    }

    /// Adds a change; whether there was room (127).
    pub fn push(&mut self, change: KeyChange) -> bool {
        let Some(slot) = self.items.get_mut(usize::from(self.len)) else {
            return false;
        };
        *slot = change;
        self.len += 1;
        true
    }

    /// The changes, in order.
    #[must_use]
    pub fn as_slice(&self) -> &[KeyChange] {
        &self.items[..usize::from(self.len)]
    }
}

/// A list of key changes longer than [`MAX_KEY_CHANGES`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a Single Note Tuning Change holds at most {MAX_KEY_CHANGES} changes, not {0}")]
pub struct KeyChangesError(usize);

impl KeyChangesError {
    /// How many changes the list held.
    #[must_use]
    pub const fn count(self) -> usize {
        self.0
    }
}

impl From<KeyChanges> for Vec<KeyChange> {
    fn from(changes: KeyChanges) -> Self {
        changes.as_slice().to_vec()
    }
}

impl TryFrom<Vec<KeyChange>> for KeyChanges {
    type Error = KeyChangesError;

    fn try_from(list: Vec<KeyChange>) -> Result<Self, Self::Error> {
        let mut changes = Self::new();
        for change in &list {
            if !changes.push(*change) {
                return Err(KeyChangesError(list.len()));
            }
        }
        Ok(changes)
    }
}

impl Default for KeyChanges {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for KeyChanges {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl Eq for KeyChanges {}

impl<'a> IntoIterator for &'a KeyChanges {
    type Item = &'a KeyChange;
    type IntoIter = core::slice::Iter<'a, KeyChange>;

    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}

impl core::hash::Hash for KeyChanges {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.as_slice().hash(state);
    }
}
