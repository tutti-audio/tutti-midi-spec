//! [`KeyTable`], a whole tuning, and [`Name`], its name.

use alloc::vec::Vec;
use tutti_midi1::U7;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_units::Semitones;

use super::{FrequencyData, ListError, PitchOutOfRange};

/// A whole tuning: the pitch of each of the 128 keys, from note 0 to note 127.
///
/// This is what a Bulk Tuning Dump carries and what a tuning program stores.
///
/// # Examples
///
/// Raise middle C by a quarter tone and leave the rest:
///
/// ```
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_units::Semitones;
/// use tutti_universal_sysex::tuning::{FrequencyData, KeyTable};
///
/// let middle_c = NoteNumber::new(60).unwrap();
/// let mut table = KeyTable::equal_temperament();
/// table.set(middle_c, FrequencyData::nearest(Semitones::new(60.5)));
/// assert_eq!(table.get(middle_c).pitch(), Some(Semitones::new(60.5)));
/// assert_eq!(table.words()[61], FrequencyData::equal_tempered(NoteNumber::new(61).unwrap()));
/// ```
///
/// Specification: MIDI Tuning Updated Specification, section "BULK TUNING DUMP".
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
    /// Returns equal temperament, the normal tuning: every key at its own number (RP-020: an
    /// instrument starts in it).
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

    /// Creates a table from its 128 pitches.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_universal_sysex::tuning::{FrequencyData, KeyTable};
    ///
    /// let table = KeyTable::new([FrequencyData::TOP; 128]);
    /// assert_eq!(table.get(NoteNumber::new(60).unwrap()), FrequencyData::TOP);
    /// ```
    #[must_use]
    pub const fn new(words: [FrequencyData; 128]) -> Self {
        Self(words)
    }

    /// Creates the table that tunes each key to the pitch `pitch` gives for it, in semitones above
    /// MIDI note 0 (69 is A440 at master tuning's centre): each word is
    /// [`FrequencyData::checked_nearest`] that pitch. A key given `None`, an unmapped key,
    /// holds [`FrequencyData::NO_CHANGE`].
    ///
    /// "No change" is not silence: a receiver keeps what it has for that key, which on a
    /// fresh instrument is equal temperament at A440.
    ///
    /// `pitch` is called once for each key in order from note 0, up to the first it is
    /// refused for.
    ///
    /// # Errors
    ///
    /// [`PitchOutOfRange`], with the first such key, for a pitch no word names (see
    /// [`FrequencyData::checked_nearest`]): nothing is saturated.
    ///
    /// # Examples
    ///
    /// A tuning reaches past the words more often than it may seem: twelve equal steps with
    /// A4 at 432 Hz put key 0 below note 0. Given every pitch, the table is refused. To leave
    /// such keys as the receiver has them, give `None` for a pitch no word names.
    ///
    /// ```
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_units::{FrequencyRatio, Semitones};
    /// use tutti_universal_sysex::tuning::{FrequencyData, KeyTable};
    ///
    /// let below = Semitones::from_pitch_ratio(FrequencyRatio::new(432.0 / 440.0).unwrap());
    /// let a432 = |key: NoteNumber| Semitones::new(f64::from(key.get())) + below;
    ///
    /// // Strict: every key is to be tuned, and key 0 cannot be.
    /// let refused = KeyTable::from_pitches(|key| Some(a432(key))).unwrap_err();
    /// assert_eq!(refused.key.get(), 0);
    ///
    /// // Filtered: key 0 is "no change", so a fresh instrument plays it at A440.
    /// let table = KeyTable::from_pitches(|key| {
    ///     Some(a432(key)).filter(|&pitch| FrequencyData::checked_nearest(pitch).is_some())
    /// })?;
    /// assert!(table.get(NoteNumber::new(0).unwrap()).is_no_change());
    /// assert!(!table.get(NoteNumber::new(1).unwrap()).is_no_change());
    /// # Ok::<(), tutti_universal_sysex::tuning::PitchOutOfRange>(())
    /// ```
    pub fn from_pitches(
        mut pitch: impl FnMut(NoteNumber) -> Option<Semitones>,
    ) -> Result<Self, PitchOutOfRange> {
        let mut words = [FrequencyData::NO_CHANGE; 128];
        for (key, word) in (0..=127).filter_map(NoteNumber::new).zip(&mut words) {
            let Some(pitch) = pitch(key) else { continue };
            *word = FrequencyData::checked_nearest(pitch).ok_or(PitchOutOfRange { key, pitch })?;
        }
        Ok(Self(words))
    }

    /// Returns the pitch of `key`.
    ///
    /// See the example of [`new`](Self::new).
    #[must_use]
    pub const fn get(&self, key: NoteNumber) -> FrequencyData {
        self.0[key.get() as usize]
    }

    /// Sets the pitch of `key`.
    ///
    /// [`FrequencyData::NO_CHANGE`] changes nothing: the specification has the instrument keep what it
    /// has stored.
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

    /// Returns all 128 pitches, key 0 first.
    #[must_use]
    pub const fn words(&self) -> &[FrequencyData; 128] {
        &self.0
    }
}

/// A tuning's name: 16 ASCII characters, padded with spaces.
///
/// [`Display`](core::fmt::Display) writes them as text, padding included. Every byte is ASCII, as
/// MIDI data bytes are 7 bits.
///
/// Specification: MIDI Tuning Updated Specification, section "BULK TUNING DUMP" (`<tuning name>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Name([U7; 16]);

impl Name {
    /// Sixteen spaces: the name of a tuning no one has named.
    pub const BLANK: Self = Self([U7::new(b' ').unwrap(); 16]);

    /// Creates a name from its sixteen bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::tuning::Name;
    ///
    /// let name = Name::new([U7::new(b'A').unwrap(); 16]);
    /// assert_eq!(name.to_string(), "AAAAAAAAAAAAAAAA");
    /// ```
    #[must_use]
    pub const fn new(bytes: [U7; 16]) -> Self {
        Self(bytes)
    }

    /// Returns the bytes.
    #[must_use]
    pub const fn bytes(&self) -> &[U7; 16] {
        &self.0
    }
}

impl Name {
    /// Returns the characters of the name.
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
