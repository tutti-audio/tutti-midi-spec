//! [`KeyTable`] and [`TuningName`]: a tuning's 128 words and its name.

use alloc::vec::Vec;
use tutti_ump::{NoteNumber, U7};

use super::TuningFrequency;

/// A tuning's frequency data for all 128 keys, in order from note 0 to
/// note 127: what a Bulk Tuning Dump holds and what a tuning program stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "Vec<TuningFrequency>", into = "Vec<TuningFrequency>")
)]
pub struct KeyTable([TuningFrequency; 128]);

/// A list of frequency words that is not a key table: it does not hold 128.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a key table holds 128 frequency words, not {0}")]
pub struct KeyTableError(usize);

impl KeyTableError {
    /// How many words the list held.
    #[must_use]
    pub const fn count(self) -> usize {
        self.0
    }
}

impl From<KeyTable> for Vec<TuningFrequency> {
    fn from(table: KeyTable) -> Self {
        table.0.to_vec()
    }
}

impl TryFrom<Vec<TuningFrequency>> for KeyTable {
    type Error = KeyTableError;

    fn try_from(words: Vec<TuningFrequency>) -> Result<Self, Self::Error> {
        let len = words.len();
        <[TuningFrequency; 128]>::try_from(words)
            .map(Self)
            .map_err(|_| KeyTableError(len))
    }
}

impl KeyTable {
    /// Twelve-tone equal temperament: every key at its own number (RP-020:
    /// an instrument starts in equal temperament).
    ///
    /// # Panics
    ///
    /// Never: every key below 128 is a note number.
    #[must_use]
    pub const fn equal_temperament() -> Self {
        let mut words = [TuningFrequency::NO_CHANGE; 128];
        let mut key = 0;
        while key < 128 {
            words[key] = TuningFrequency::equal(NoteNumber::new(key as u8).unwrap());
            key += 1;
        }
        Self(words)
    }

    /// A table from its 128 words.
    #[must_use]
    pub const fn new(words: [TuningFrequency; 128]) -> Self {
        Self(words)
    }

    /// The word of `key`.
    #[must_use]
    pub const fn get(&self, key: NoteNumber) -> TuningFrequency {
        self.0[key.get() as usize]
    }

    /// Sets the word of `key`. No change leaves what is stored (the spec
    /// has the instrument keep its stored frequency data for that key).
    pub fn set(&mut self, key: NoteNumber, word: TuningFrequency) {
        if !word.is_no_change() {
            self.0[usize::from(key.get())] = word;
        }
    }

    /// The words, key 0 first.
    #[must_use]
    pub const fn words(&self) -> &[TuningFrequency; 128] {
        &self.0
    }
}

/// A tuning's name: 16 ASCII characters. A data byte is 7-bit before it gets
/// here, so every byte is ASCII.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TuningName([U7; 16]);

impl TuningName {
    /// A name of its sixteen bytes.
    #[must_use]
    pub const fn new(bytes: [U7; 16]) -> Self {
        Self(bytes)
    }

    /// The bytes.
    #[must_use]
    pub const fn bytes(&self) -> &[U7; 16] {
        &self.0
    }
}
