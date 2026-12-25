//! The MIDI Tuning Standard's values (MTS, the MIDI Tuning Updated Specification:
//! CA-020, CA-021, RP-020): the frequency data word, the key table and the
//! messages that carry them, as typed values.
//!
//! [`NonRealTime`] and [`RealTime`] are what [`Tuning`](crate::universal::RealTime::MidiTuningStandard) of each class
//! holds. The messages carry tuning data only. This module defines the values and messages,
//! and [`Store`], what a receiver keeps of them; `receiver::Receiver` (behind the `receiver`
//! feature) applies it to notes.
//!
//! # The frequency data word
//!
//! A frequency data word is three bytes (21 bits): the first is the nearest
//! equal-tempered semitone below the frequency, the next two (14 bits, most
//! significant first) the fraction of 100 cents above that semitone. So a
//! word is a pitch in units of `1/16384` semitone above MIDI note 0, and
//! [`FrequencyData::pitch`] reads it as that many [`Semitones`](tutti_units::Semitones). `7F 7F 7F` is
//! reserved to mean no change rather than a frequency: it is
//! [`FrequencyData::NO_CHANGE`], a value of the same type, and has no pitch.

mod error;
mod frequency;
mod key_change;
mod key_table;
mod message;
mod store;

pub use error::{ListError, PitchOutOfRange};
pub use frequency::FrequencyData;
pub use key_change::{KeyChange, KeyChanges, MAX_KEY_CHANGES};
pub use key_table::{KeyTable, Name};
pub use message::{NonRealTime, Offsets, RealTime, ScaleOctave, SingleNoteTuningChangeBank};
pub use store::{Capacity, Changed, Count, NoSuchTuning, Store};

#[cfg(test)]
mod tests;
