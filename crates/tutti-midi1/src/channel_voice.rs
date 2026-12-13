//! The MIDI 1.0 Channel Voice messages (MIDI 1.0 Detailed Specification, Channel Voice
//! Messages) and the note numbers they carry; the controllers are in [`controller`](crate::controller).

mod note_number;

pub use note_number::{NoteNumber, NoteNumberError};

use crate::controller::ControllerNumber;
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

    /// The note this message starts: a Note On with a velocity above 0, since "a velocity of 0
    /// = Note Off" (MIDI 1.0 Detailed Specification, Note On).
    #[inline]
    #[must_use]
    pub const fn starts(&self) -> Option<NoteNumber> {
        match *self {
            Self::NoteOn { note, velocity } if velocity.get() != 0 => Some(note),
            _ => None,
        }
    }

    /// The note this message ends: a Note Off, or a Note On with a velocity of 0 (MIDI 1.0
    /// Detailed Specification, Note On: "a velocity of 0 = Note Off").
    #[inline]
    #[must_use]
    pub const fn ends(&self) -> Option<NoteNumber> {
        match *self {
            Self::NoteOff { note, .. } => Some(note),
            Self::NoteOn { note, velocity } if velocity.get() == 0 => Some(note),
            _ => None,
        }
    }
}
