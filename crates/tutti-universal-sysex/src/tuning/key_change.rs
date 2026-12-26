//! [`KeyChange`] and [`KeyChanges`]: retuning single keys.

use alloc::vec::Vec;
use tutti_midi1::channel_voice::NoteNumber;

use super::{FrequencyData, ListError};
use crate::inline_list::InlineList;

/// One key and its new pitch (`kk xx yy zz`).
///
/// Specification: MIDI Tuning Updated Specification, section "SINGLE NOTE TUNING CHANGE
/// (REAL-TIME)" (`kk xx yy zz`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct KeyChange {
    /// The key.
    pub key: NoteNumber,
    /// What it is tuned to, or "no change".
    pub frequency: FrequencyData,
}

/// The most keys one message retunes.
pub const MAX_KEY_CHANGES: usize = 127;

/// The keys of one Single Note Tuning Change, in order, at most 127.
///
/// It has a fixed size, so reading one does not allocate. See
/// [`RealTime::NoteChange`](super::RealTime::NoteChange).
///
/// # Examples
///
/// Retune middle C (key 60) a quarter tone up:
///
/// ```
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_units::Semitones;
/// use tutti_universal_sysex::tuning::{FrequencyData, KeyChange, KeyChanges};
///
/// let mut changes = KeyChanges::new();
/// changes.push_within_capacity(KeyChange {
///     key: NoteNumber::new(60).unwrap(),
///     frequency: FrequencyData::nearest(Semitones::new(60.5)),
/// }).unwrap();
/// assert_eq!(changes.as_slice().len(), 1);
/// ```
///
/// Specification: MIDI Tuning Updated Specification, section "SINGLE NOTE TUNING CHANGE
/// (REAL-TIME)".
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
        frequency: FrequencyData::NO_CHANGE,
    };

    /// Creates an empty list.
    #[must_use]
    pub const fn new() -> Self {
        Self(InlineList::with_filler(Self::BLANK))
    }

    /// Adds a change.
    ///
    /// # Errors
    ///
    /// Returns `change` itself if there are already [`MAX_KEY_CHANGES`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_universal_sysex::tuning::{FrequencyData, KeyChange, KeyChanges, MAX_KEY_CHANGES};
    ///
    /// let change = KeyChange { key: NoteNumber::new(60).unwrap(), frequency: FrequencyData::TOP };
    /// let mut changes = KeyChanges::new();
    /// for _ in 0..MAX_KEY_CHANGES {
    ///     assert_eq!(changes.push_within_capacity(change), Ok(()));
    /// }
    /// // A full list gives the change back.
    /// assert_eq!(changes.push_within_capacity(change), Err(change));
    /// ```
    pub fn push_within_capacity(&mut self, change: KeyChange) -> Result<(), KeyChange> {
        self.0.push_within_capacity(change)
    }

    /// Returns the changes, in order.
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
    type Error = ListError;

    fn try_from(list: Vec<KeyChange>) -> Result<Self, Self::Error> {
        InlineList::from_slice_with(Self::BLANK, &list)
            .map(Self)
            .ok_or(ListError::KeyChanges { count: list.len() })
    }
}

impl<'a> IntoIterator for &'a KeyChanges {
    type Item = &'a KeyChange;
    type IntoIter = core::slice::Iter<'a, KeyChange>;

    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}
