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

use tutti_midi1::channel_voice;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_ump::midi2::ChannelVoice;
use tutti_ump::{Message, Ump};

pub use error::{ListError, PitchOutOfRange};
pub use frequency::FrequencyData;
pub use key_change::{KeyChange, KeyChanges, MAX_KEY_CHANGES};
pub use key_table::{KeyTable, Name};
pub use message::{NonRealTime, Offsets, RealTime, ScaleOctave, SingleNoteTuningChangeBank};
pub use store::{Capacity, Changed, Count, NoSuchTuning, Store};

/// Returns whether `packet` may read or write a tuning program, so that a sender that has
/// tuning programs yet to send keeps it back until they are out: a System Exclusive packet,
/// which may be part of a MIDI Tuning Standard message, a Tuning Program or Tuning Bank Select
/// (RPN 3 and 4), or in MIDI 1.0 a Data Entry, Increment or Decrement (CC 6, 38, 96 and 97),
/// since what it sets is chosen by messages before it.
///
/// # Examples
///
/// ```
/// use tutti_midi1::control_change::ControllerNumber;
/// use tutti_midi1::{MidiChannel, U7, channel_voice};
/// use tutti_ump::{Message, Ump};
/// use tutti_universal_sysex::tuning::may_use_program;
///
/// let change = |controller| {
///     let change = channel_voice::Message::control_change(controller, U7::MIN);
///     Ump::from(Message::midi1(MidiChannel::MIN, change))
/// };
/// assert!(may_use_program(change(ControllerNumber::DATA_ENTRY_MSB)));
/// assert!(!may_use_program(change(ControllerNumber::CHANNEL_VOLUME)));
/// ```
#[must_use]
pub fn may_use_program(packet: Ump) -> bool {
    match packet.decode() {
        Ok(Message::SysEx7(..)) => true,
        Ok(Message::Midi1ChannelVoice(
            _,
            channel_voice::Message::ControlChange { controller, .. },
        )) => matches!(
            controller,
            ControllerNumber::DATA_ENTRY_MSB
                | ControllerNumber::DATA_ENTRY_LSB
                | ControllerNumber::DATA_INCREMENT
                | ControllerNumber::DATA_DECREMENT
        ),
        Ok(Message::Midi2ChannelVoice(
            _,
            ChannelVoice::RegisteredController { controller, .. }
            | ChannelVoice::RelativeRegisteredController { controller, .. },
        )) => matches!(
            controller,
            Rpn::TUNING_PROGRAM_SELECT | Rpn::TUNING_BANK_SELECT
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
