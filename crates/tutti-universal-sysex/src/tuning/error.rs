//! [`ListError`], a list of words or changes of the wrong length, and [`PitchOutOfRange`], a
//! pitch no frequency word names.

use super::MAX_KEY_CHANGES;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_units::Semitones;

/// A list that is not a key table or a Single Note Tuning Change: the wrong number of items.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ListError {
    /// A key table holds 128 frequency words.
    #[error("a key table holds 128 frequency words, not {count}")]
    KeyTable {
        /// How many words the list kept.
        count: usize,
    },
    /// A Single Note Tuning Change holds at most [`MAX_KEY_CHANGES`] changes.
    #[error("a Single Note Tuning Change holds at most {MAX_KEY_CHANGES} changes, not {count}")]
    KeyChanges {
        /// How many changes the list kept.
        count: usize,
    },
}

/// A pitch given for a key that no frequency data word names: what
/// [`KeyTable::from_pitches`](super::KeyTable::from_pitches) refuses.
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
#[error("key {} has a pitch of {} semitones, which no frequency word names", .key.get(), .pitch.get())]
pub struct PitchOutOfRange {
    /// The key.
    pub key: NoteNumber,
    /// The pitch given for it, in semitones above MIDI note 0.
    pub pitch: Semitones,
}
