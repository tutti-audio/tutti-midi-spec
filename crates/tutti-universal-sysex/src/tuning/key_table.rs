//! [`KeyTable`] and [`Name`]: a tuning's 128 words and its name.

use alloc::vec::Vec;
use tutti_midi1::U7;
use tutti_midi1::channel_voice::NoteNumber;

use super::{FrequencyData, ListError};

/// A tuning's frequency data for all 128 keys, in order from note 0 to
/// note 127: what a Bulk Tuning Dump holds and what a tuning program stores.
///
/// Specification: MIDI Tuning Updated Specification, section "BULK TUNING DUMP" (the 128 frequency data words).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "Vec<FrequencyData>", into = "Vec<FrequencyData>")
)]
pub struct KeyTable([FrequencyData; 128]);

impl From<KeyTable> for Vec<FrequencyData> {
    fn from(table: KeyTable) -> Self {
        table.0.to_vec()
    }
}

impl TryFrom<Vec<FrequencyData>> for KeyTable {
    type Error = ListError;

    fn try_from(words: Vec<FrequencyData>) -> Result<Self, Self::Error> {
        let len = words.len();
        <[FrequencyData; 128]>::try_from(words)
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
        let mut words = [FrequencyData::NO_CHANGE; 128];
        let mut key: u8 = 0;
        while key < 128 {
            words[key as usize] = FrequencyData::equal_tempered(NoteNumber::new(key).unwrap());
            key += 1;
        }
        Self(words)
    };

    /// A table from its 128 words.
    #[must_use]
    pub const fn new(words: [FrequencyData; 128]) -> Self {
        Self(words)
    }

    /// The word of `key`.
    #[must_use]
    pub const fn get(&self, key: NoteNumber) -> FrequencyData {
        self.0[key.get() as usize]
    }

    /// Sets the word of `key`. A [`FrequencyData::NO_CHANGE`] word leaves what is stored (the
    /// specification has the instrument keep its stored frequency data for that key).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_universal_sysex::tuning::{FrequencyData, KeyTable};
    ///
    /// let key = NoteNumber::new(60).unwrap();
    /// let mut table = KeyTable::equal_temperament();
    /// table.set(key, FrequencyData::NO_CHANGE);
    /// assert_eq!(table.get(key), FrequencyData::equal_tempered(key));
    /// ```
    pub fn set(&mut self, key: NoteNumber, word: FrequencyData) {
        if !word.is_no_change() {
            self.0[usize::from(key.get())] = word;
        }
    }

    /// The words, key 0 first.
    #[must_use]
    pub const fn words(&self) -> &[FrequencyData; 128] {
        &self.0
    }
}

/// A tuning's name: 16 ASCII characters. A data byte is 7-bit before it gets
/// here, so every byte is ASCII; [`Display`](core::fmt::Display) writes them as text, padding
/// included.
///
/// Specification: MIDI Tuning Updated Specification, section "BULK TUNING DUMP" (`<tuning name>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Name([U7; 16]);

impl Name {
    /// Sixteen spaces: the name of a tuning no dump has named.
    pub const BLANK: Self = Self([U7::new(b' ').unwrap(); 16]);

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

impl Default for KeyTable {
    fn default() -> Self {
        Self::equal_temperament()
    }
}

impl Default for Name {
    fn default() -> Self {
        Self::BLANK
    }
}
