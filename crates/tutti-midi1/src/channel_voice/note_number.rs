//! The MIDI note number (MIDI 1.0 Detailed Specification, Note Number; M2-104 section 7.4.15.2)
//! and its conversion with a musical note.

use crate::U7;
use tutti_music::{Note, PitchClass};
use tutti_units::Unit;

/// A MIDI note number on the wire, from 0 to 127 ("note number (0 - 127)", Table II), not a
/// musical pitch.
///
/// # Examples
///
/// ```
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_music::Note;
///
/// // Number 69 is A4.
/// assert_eq!(NoteNumber::try_from(Note::A4).map(NoteNumber::get), Ok(69));
/// assert_eq!(Note::from(NoteNumber::new(69).unwrap()), Note::A4);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 7))]
pub struct NoteNumber(u8);

impl From<NoteNumber> for U7 {
    /// The data byte that carries the number.
    fn from(number: NoteNumber) -> Self {
        Self::masked(number.0)
    }
}

impl From<U7> for NoteNumber {
    /// Every data byte is a note number.
    fn from(byte: U7) -> Self {
        Self(byte.get())
    }
}

impl tutti_midi_set::Slot for NoteNumber {
    type Bits = u128;

    const SLOTS: u128 = u128::MAX;

    fn position(self) -> u8 {
        self.get()
    }

    fn from_position(slot: u8) -> Option<Self> {
        NoteNumber::new(slot)
    }
}

/// The error converting a [`Note`] outside MIDI's `0..=127` note numbers to a
/// [`NoteNumber`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[error("{0} has no MIDI note number")]
pub struct NoteNumberError(pub Note);

/// MIDI's note-number encoding of a pitch: number 0 is C-1 and 69 is A4.
///
/// A [`Note`] is an absolute pitch (a class and a scientific-pitch octave, A4 = 440 Hz). Number
/// 69 is A4 (440 Hz) in twelve-tone equal temperament (UMP specification M2-104, section
/// 7.4.15.2). The conversion counts semitones from that anchor, so it does not depend on which
/// octave name (C3 or C4) a manufacturer gives note 60.
impl From<NoteNumber> for Note {
    /// Every note number names a note, so this cannot fail.
    fn from(number: NoteNumber) -> Self {
        let number = number.get();
        let class = PitchClass::from_semitones_above_c(number % 12);
        // Number 0 is C-1, so the octave is the count of whole octaves less one: -1..=9.
        let octave = (number / 12).cast_signed() - 1;
        Note::new(class, octave)
    }
}

impl TryFrom<Note> for NoteNumber {
    type Error = NoteNumberError;

    /// A note above G9 or below C-1 has no number and is refused.
    fn try_from(note: Note) -> Result<Self, Self::Error> {
        u8::try_from(note.semitones_above_c0() + MIDI_C0_OFFSET)
            .ok()
            .and_then(NoteNumber::new)
            .ok_or(NoteNumberError(note))
    }
}

/// MIDI note 0 is C-1, twelve semitones below C0.
const MIDI_C0_OFFSET: i32 = 12;
