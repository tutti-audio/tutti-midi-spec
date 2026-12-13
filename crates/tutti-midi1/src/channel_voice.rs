//! The MIDI 1.0 Channel Voice messages (MIDI 1.0 Detailed Specification, Channel Voice
//! Messages, Table II) and the note numbers they carry; the controllers are in
//! [`control_change`](crate::control_change).

mod note_number;

pub use note_number::{NoteNumber, NoteNumberError};

use crate::control_change::ControllerNumber;
use crate::{U7, U14};

/// A MIDI 1.0 Channel Voice message (MIDI 1.0 Detailed Specification, Channel Voice Messages,
/// Table II): Note On, Note Off, Program Change and the others that apply to one channel.
///
/// A Note On with velocity 0 is kept as a Note On; many devices treat it as a Note Off, see
/// [`Message::ended_note`]. The enum is not `non_exhaustive`: MIDI 1.0 will not gain new Channel
/// Voice messages.
///
/// # Examples
///
/// ```
/// use tutti_midi1::{MidiChannel, U7, channel_voice::{Message, NoteNumber}};
///
/// let channel = MidiChannel::new(1).unwrap();
/// let note = Message::NoteOn { note: NoteNumber::new(60).unwrap(), velocity: U7::new(100).unwrap() };
/// assert_eq!(note.to_bytes(channel).as_slice(), [0x91, 60, 100]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Message {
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
    /// Polyphonic Key Pressure (Aftertouch).
    PolyphonicKeyPressure {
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
    /// Channel Pressure (Aftertouch).
    ChannelPressure(U7),
    /// Pitch Bend Change, `0x2000` centred.
    PitchBend(U14),
}

impl Message {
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

    /// Returns the note this message starts, or `None`. Only a Note On with a velocity above 0
    /// starts a note: a velocity of 0 means Note Off (MIDI 1.0 Detailed Specification, Note On).
    #[inline]
    #[must_use]
    pub const fn started_note(&self) -> Option<NoteNumber> {
        match *self {
            Self::NoteOn { note, velocity } if velocity.get() != 0 => Some(note),
            _ => None,
        }
    }

    /// Returns the note this message ends, or `None`: a Note Off, or a Note On with a velocity of
    /// 0 (MIDI 1.0 Detailed Specification, Note On).
    #[inline]
    #[must_use]
    pub const fn ended_note(&self) -> Option<NoteNumber> {
        match *self {
            Self::NoteOff { note, .. } => Some(note),
            Self::NoteOn { note, velocity } if velocity.get() == 0 => Some(note),
            _ => None,
        }
    }
}
