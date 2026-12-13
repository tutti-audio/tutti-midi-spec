//! [`KeyTable`] and [`Name`]: a tuning's 128 words and its name.

use alloc::vec::Vec;
use tutti_midi1::U7;
use tutti_midi1::channel_voice::NoteNumber;

use super::{Frequency, ListError};

/// A tuning's frequency data for all 128 keys, in order from note 0 to
/// note 127: what a Bulk Tuning Dump holds and what a tuning program stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "Vec<Frequency>", into = "Vec<Frequency>")
)]
pub struct KeyTable([Frequency; 128]);

impl From<KeyTable> for Vec<Frequency> {
    fn from(table: KeyTable) -> Self {
        table.0.to_vec()
    }
}

impl TryFrom<Vec<Frequency>> for KeyTable {
    type Error = ListError;

    fn try_from(words: Vec<Frequency>) -> Result<Self, Self::Error> {
        let len = words.len();
        <[Frequency; 128]>::try_from(words)
            .map(Self)
            .map_err(|_| ListError::KeyTable { count: len })
    }
}

impl KeyTable {
    /// Twelve-tone equal temperament: every key at its own number (RP-020:
    /// an instrument starts in equal temperament).
    #[must_use]
    pub const fn equal_temperament() -> Self {
        Self::EQUAL_TEMPERAMENT
    }

    /// The table of [`equal_temperament`](Self::equal_temperament), built when the crate compiles.
    const EQUAL_TEMPERAMENT: Self = {
        let mut words = [Frequency::NO_CHANGE; 128];
        let mut key: u8 = 0;
        while key < 128 {
            words[key as usize] = Frequency::equal(NoteNumber::new(key).unwrap());
            key += 1;
        }
        Self(words)
    };

    /// A table from its 128 words.
    #[must_use]
    pub const fn new(words: [Frequency; 128]) -> Self {
        Self(words)
    }

    /// The word of `key`.
    #[must_use]
    pub const fn get(&self, key: NoteNumber) -> Frequency {
        self.0[key.get() as usize]
    }

    /// Sets the word of `key`. A [`Frequency::NO_CHANGE`] word leaves what is stored (the
    /// specification has the instrument keep its stored frequency data for that key).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_universal_sysex::tuning::{Frequency, KeyTable};
    ///
    /// let key = NoteNumber::new(60).unwrap();
    /// let mut table = KeyTable::equal_temperament();
    /// table.set(key, Frequency::NO_CHANGE);
    /// assert_eq!(table.get(key), Frequency::equal(key));
    /// ```
    pub fn set(&mut self, key: NoteNumber, word: Frequency) {
        if !word.is_no_change() {
            self.0[usize::from(key.get())] = word;
        }
    }

    /// The words, key 0 first.
    #[must_use]
    pub const fn words(&self) -> &[Frequency; 128] {
        &self.0
    }
}

/// A tuning's name: 16 ASCII characters. A data byte is 7-bit before it gets
/// here, so every byte is ASCII; [`Display`](core::fmt::Display) writes them as text, padding
/// included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Name([U7; 16]);

impl Name {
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

impl Name {
    /// The characters of the name, each byte as the ASCII character it is.
    pub fn chars(&self) -> impl Iterator<Item = char> + '_ {
        self.0.iter().map(|byte| char::from(byte.get()))
    }
}

impl core::fmt::Display for Name {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.chars()
            .try_for_each(|c| core::fmt::Write::write_char(f, c))
    }
}
