//! The MIDI Tuning Standard (MTS): changing what pitch each key plays.
//!
//! Instruments normally play *equal temperament*, the tuning of a modern piano, with twelve equal
//! steps to the octave. MTS lets you send any other: a historical tuning, a scale from another
//! tradition, or a single retuned note.
//!
//! There are two ideas. A *tuning program* is a table with a pitch for each of the 128 MIDI notes
//! ([`KeyTable`]); an instrument can store several, numbered by program and *bank* (a group of
//! programs). A *Scale/Octave* message instead nudges the twelve note names, C to B, on chosen
//! channels ([`ScaleOctave`]).
//!
//! # Where to look
//!
//! - [`FrequencyData`]: one pitch.
//! - [`KeyTable`]: a whole tuning.
//! - [`NonRealTime`] and [`RealTime`]: the messages, set up ahead or applied to sounding notes.
//! - [`Store`]: what a receiver keeps.
//! - `receiver::Receiver` (feature `receiver`): applies tunings to notes.
//!
//! # A pitch on the wire
//!
//! A pitch is three bytes (21 bits): the nearest semitone below the frequency, then 14 bits (most
//! significant first) of how far above it, in parts of 100 cents (a cent is a hundredth of a
//! semitone). [`FrequencyData::pitch`] reads it as [`Semitones`](tutti_units::Semitones) above MIDI
//! note 0. `7F 7F 7F` means "no change", not a pitch: [`FrequencyData::NO_CHANGE`].
//!
//! # Specification
//!
//! The MIDI Tuning Updated Specification: CA-020, CA-021 and RP-020.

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
