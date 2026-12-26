//! The messages about playing on one channel: notes, pressure, controllers, program and pitch bend.
//!
//! They are the MIDI 1.0 Channel Voice messages (Table II). The controllers are in
//! [`control_change`](crate::control_change).

mod note_number;

pub use note_number::{NoteNumber, NoteNumberError};

use crate::control_change::ControllerNumber;
use crate::{U7, U14};

/// The release velocity of a note whose release nobody measured: 64.
///
/// A Note On of velocity 0 is a Note Off with this velocity (MIDI 1.0 Detailed Specification,
/// Note Off, p. 10), and a keyboard with no release velocity sends it. Give it to a note you
/// end for another reason too: an All Notes Off, a mode message, a stop.
///
/// The MIDI 2.0 form is `Velocity::DEFAULT_RELEASE` in `tutti-ump`.
///
/// # Examples
///
/// ```
/// use tutti_midi1::channel_voice::{self, DEFAULT_RELEASE_VELOCITY, NoteNumber};
///
/// let note = NoteNumber::new(60).unwrap();
/// let off = channel_voice::Message::note_off(note, DEFAULT_RELEASE_VELOCITY);
/// assert_eq!(DEFAULT_RELEASE_VELOCITY.get(), 64);
/// assert_eq!(off.ended_note(), Some(note));
/// ```
pub const DEFAULT_RELEASE_VELOCITY: U7 = U7::new(64).unwrap();

/// A message that plays one channel: Note On, Note Off, Program Change and the others.
///
/// These are the Channel Voice messages (MIDI 1.0 Detailed Specification, Table II). MIDI 1.0 will
/// not gain new ones, so the enum is not `non_exhaustive`.
///
/// A Note On with velocity 0 is kept as a Note On, though MIDI reads it as a Note Off. Use
/// [`ended_note`](Self::ended_note) to treat both the same.
///
/// # Examples
///
/// Pressing middle C and writing the bytes:
///
/// ```
/// use tutti_midi1::{MidiChannel, U7, channel_voice::{Message, NoteNumber}};
///
/// let channel = MidiChannel::new(1).unwrap();
/// let note = Message::NoteOn {
///     note: NoteNumber::new(60).unwrap(),
///     velocity: U7::new(100).unwrap(),
/// };
/// assert_eq!(note.to_bytes(channel).as_slice(), [0x91, 60, 100]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Message {
    /// A key was released (Note Off).
    NoteOff {
        /// The key.
        note: NoteNumber,
        /// How fast it was released.
        velocity: U7,
    },
    /// A key was pressed (Note On).
    NoteOn {
        /// The key.
        note: NoteNumber,
        /// How hard it was pressed. 0 means it was released.
        velocity: U7,
    },
    /// Pressure on one key after it is down (Polyphonic Key Pressure, or aftertouch).
    PolyphonicKeyPressure {
        /// The key.
        note: NoteNumber,
        /// The pressure.
        pressure: U7,
    },
    /// A knob, slider or pedal moved (Control Change).
    ControlChange {
        /// Which controller.
        controller: ControllerNumber,
        /// Its new value.
        value: U7,
    },
    /// Another sound was chosen (Program Change).
    ProgramChange(U7),
    /// Pressure on the keyboard as a whole (Channel Pressure, or aftertouch).
    ChannelPressure(U7),
    /// The pitch wheel moved (Pitch Bend Change). `0x2000` is centre.
    PitchBend(U14),
}

impl Message {
    /// Creates a Note On.
    ///
    /// At velocity 0 it is still a Note On here. A receiver reads it as a Note Off (MIDI 1.0
    /// Detailed Specification, Note On).
    ///
    /// # Examples
    ///
    /// A key press and its release:
    ///
    /// ```
    /// use tutti_midi1::{U7, channel_voice::{Message, NoteNumber}};
    ///
    /// let c4 = NoteNumber::new(60).unwrap();
    /// let press = Message::note_on(c4, U7::new(100).unwrap());
    /// let release = Message::note_off(c4, U7::new(64).unwrap());
    ///
    /// assert_eq!(press.started_note(), Some(c4));
    /// assert_eq!(release.ended_note(), Some(c4));
    /// ```
    #[inline]
    #[must_use]
    pub const fn note_on(note: NoteNumber, velocity: U7) -> Self {
        Self::NoteOn { note, velocity }
    }

    /// Creates a Note Off with release `velocity`.
    ///
    /// See [`note_on`](Self::note_on) for an example.
    #[inline]
    #[must_use]
    pub const fn note_off(note: NoteNumber, velocity: U7) -> Self {
        Self::NoteOff { note, velocity }
    }

    /// Creates a Note On from a source that does not sense how hard a key is struck: velocity
    /// 64 (MIDI 1.0 Detailed Specification p. 10).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_voice::{Message, NoteNumber};
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let on = Message::note_on_without_velocity(note);
    /// assert!(matches!(on, Message::NoteOn { velocity, .. } if velocity.get() == 64));
    /// ```
    #[inline]
    #[must_use]
    pub const fn note_on_without_velocity(note: NoteNumber) -> Self {
        const UNMEASURED: U7 = U7::new(64).unwrap();
        Self::note_on(note, UNMEASURED)
    }

    /// Creates the Note Off of a keyboard that does not sense how a key is let go: release
    /// velocity [`DEFAULT_RELEASE_VELOCITY`] (MIDI 1.0 Detailed Specification p. 10-11).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_voice::{Message, NoteNumber};
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let off = Message::note_off_without_velocity(note);
    /// assert!(matches!(off, Message::NoteOff { velocity, .. } if velocity.get() == 64));
    /// ```
    #[inline]
    #[must_use]
    pub const fn note_off_without_velocity(note: NoteNumber) -> Self {
        Self::note_off(note, DEFAULT_RELEASE_VELOCITY)
    }
    /// Creates a Control Change.
    ///
    /// # Examples
    ///
    /// Pressing the sustain pedal:
    ///
    /// ```
    /// use tutti_midi1::{MidiChannel, U7, channel_voice::Message};
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// let pedal = Message::control_change(ControllerNumber::DAMPER_PEDAL, U7::MAX);
    /// assert_eq!(pedal.to_bytes(MidiChannel::MIN).as_slice(), [0xB0, 64, 127]);
    /// ```
    #[inline]
    #[must_use]
    pub const fn control_change(controller: ControllerNumber, value: U7) -> Self {
        Self::ControlChange { controller, value }
    }

    /// Returns the note this message starts, or `None`.
    ///
    /// Only a Note On with a velocity above 0 starts a note: velocity 0 means Note Off (MIDI 1.0
    /// Detailed Specification, Note On).
    ///
    /// # Examples
    ///
    /// The two ways a note can end:
    ///
    /// ```
    /// use tutti_midi1::{U7, channel_voice::{Message, NoteNumber}};
    ///
    /// let c4 = NoteNumber::new(60).unwrap();
    /// let silent_on = Message::note_on(c4, U7::MIN);
    ///
    /// assert_eq!(silent_on.started_note(), None);
    /// assert_eq!(silent_on.ended_note(), Some(c4));
    /// assert_eq!(Message::note_off(c4, U7::MIN).ended_note(), Some(c4));
    /// ```
    #[inline]
    #[must_use]
    pub const fn started_note(&self) -> Option<NoteNumber> {
        match *self {
            Self::NoteOn { note, velocity } if velocity.get() != 0 => Some(note),
            _ => None,
        }
    }

    /// Returns the note this message ends, or `None`.
    ///
    /// A Note Off ends a note, and so does a Note On with velocity 0 (MIDI 1.0 Detailed
    /// Specification, Note On). See [`started_note`](Self::started_note) for an example.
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

#[cfg(test)]
mod velocity_tests {
    use super::*;
    use crate::MidiChannel;

    /// MIDI 1.0 p. 10-11: without velocity sensing, 64 both ways.
    ///
    /// Spec: m1/p.10#4, m1/p.10#8
    #[test]
    fn a_key_with_no_velocity_is_64_on_and_off() {
        let note = NoteNumber::new(60).unwrap();
        assert_eq!(
            Message::note_on_without_velocity(note)
                .to_bytes(MidiChannel::MIN)
                .as_slice(),
            [0x90, 60, 64]
        );
        assert_eq!(
            Message::note_off_without_velocity(note)
                .to_bytes(MidiChannel::MIN)
                .as_slice(),
            [0x80, 60, 64]
        );
    }
}
