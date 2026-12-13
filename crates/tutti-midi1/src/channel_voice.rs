//! The MIDI 1.0 Channel Voice messages (MIDI 1.0 Detailed Specification, Channel Voice
//! Messages) and the values they carry: note numbers, controller numbers and Registered and
//! Non-Registered Parameter Numbers.

mod controller_number;
mod note_number;
mod rpn;

pub use controller_number::ControllerNumber;
pub use note_number::{NoteNumber, NoteNumberError};
pub use rpn::{Nrpn, RegisteredData, Rpn};

use crate::{U7, U14};

/// MIDI 1.0 Channel Voice messages. A Note On at velocity 0 is a Note On here; reading it as
/// a Note Off is a receiver's.
///
/// Exhaustive on purpose: MIDI 1.0's channel voice set is closed, and a match
/// that ignores one is a match that should not compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ChannelVoice {
    /// Note Off.
    NoteOff {
        /// The note.
        note: NoteNumber,
        /// The release velocity.
        velocity: U7,
    },
    /// Note On.
    NoteOn {
        /// The note.
        note: NoteNumber,
        /// The velocity.
        velocity: U7,
    },
    /// Polyphonic key pressure.
    PolyPressure {
        /// The note.
        note: NoteNumber,
        /// The pressure.
        pressure: U7,
    },
    /// Control Change.
    ControlChange {
        /// The controller.
        controller: ControllerNumber,
        /// Its value.
        value: U7,
    },
    /// Program Change.
    ProgramChange(U7),
    /// Channel pressure.
    ChannelPressure(U7),
    /// Pitch Bend, `0x2000` centred.
    PitchBend(U14),
}

impl ChannelVoice {
    /// A Note On. At velocity 0 it is still a Note On here (a receiver reads
    /// it as a Note Off, MIDI 1.0 Detailed Specification, Note On).
    #[inline]
    #[must_use]
    pub const fn note_on(note: NoteNumber, velocity: U7) -> Self {
        Self::NoteOn { note, velocity }
    }

    /// A Note Off with release `velocity`.
    #[inline]
    #[must_use]
    pub const fn note_off(note: NoteNumber, velocity: U7) -> Self {
        Self::NoteOff { note, velocity }
    }

    /// A Control Change.
    #[inline]
    #[must_use]
    pub const fn control_change(controller: ControllerNumber, value: U7) -> Self {
        Self::ControlChange { controller, value }
    }
}
