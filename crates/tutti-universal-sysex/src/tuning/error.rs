//! [`ListError`] and [`PitchOutOfRange`].

use super::MAX_KEY_CHANGES;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_units::Semitones;

/// A list of the wrong length for a tuning table or a note change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ListError {
    /// A key table needs exactly 128 pitches.
    #[error("a key table holds 128 frequency words, not {count}")]
    KeyTable {
        /// How many the list had.
        count: usize,
    },
    /// A note change holds at most [`MAX_KEY_CHANGES`] keys.
    #[error("a Single Note Tuning Change holds at most {MAX_KEY_CHANGES} changes, not {count}")]
    KeyChanges {
        /// How many the list had.
        count: usize,
    },
}

/// A pitch that a tuning cannot express, from
/// [`KeyTable::from_pitches`](super::KeyTable::from_pitches).
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
#[error("key {} has a pitch of {} semitones, which no frequency word names", .key.get(), .pitch.get())]
pub struct PitchOutOfRange {
    /// The key.
    pub key: NoteNumber,
    /// The pitch given for it, in semitones above MIDI note 0.
    pub pitch: Semitones,
}
