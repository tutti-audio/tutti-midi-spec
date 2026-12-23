//! The MIDI 2.0 Channel Voice messages (M2-104 section 7.4), with the per-note
//! controllers they carry.

mod attribute;
mod bank;
mod bend_value;
mod control_value;
mod data_words;
mod per_note_management;
mod pitch;
mod velocity;

pub use attribute::{Attribute, OtherAttribute, OtherAttributeError};
pub use bank::Bank;
pub use bend_value::BendValue;
pub use control_value::ControlValue;
pub use per_note_management::Tracker;
pub use pitch::Pitch;
pub use velocity::Velocity;

use crate::reserved::MaybeReserved;
use crate::reserved::Reserved;
use crate::translation::is_ignored_by_midi2_receivers;
use tutti_midi1::U7;
use tutti_midi1::control_change::{ChannelEffect, ChannelState, StateValue};
use tutti_midi1::{
    channel_voice::NoteNumber, control_change::ControllerNumber, parameter_number::Nrpn,
    parameter_number::Rpn,
};

/// A Registered Per-Note Controller number, one of the controllers defined in M2-104
/// Appendix A, Table 22. A number the table does not define decodes as a reserved value; see
/// [`reserved::MaybeReserved`](crate::reserved::MaybeReserved). [`TryFrom<u8>`] accepts a number the table
/// defines and refuses a reserved one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum RegisteredPerNoteController {
    /// 1: Modulation.
    Modulation = 1,
    /// 2: Breath.
    Breath = 2,
    /// 3: Pitch 7.25 (section 7.4.15.2); the value is a [`Pitch`] in Q7.25.
    Pitch7_25 = 3,
    /// 7: Volume.
    Volume = 7,
    /// 8: Balance.
    Balance = 8,
    /// 10: Pan.
    Pan = 10,
    /// 11: Expression.
    Expression = 11,
    /// 70: Sound Controller 1, Sound Variation.
    SoundController1 = 70,
    /// 71: Sound Controller 2, Timbre / Harmonic Intensity.
    SoundController2 = 71,
    /// 72: Sound Controller 3, Release Time.
    SoundController3 = 72,
    /// 73: Sound Controller 4, Attack Time.
    SoundController4 = 73,
    /// 74: Sound Controller 5, Brightness.
    SoundController5 = 74,
    /// 75: Sound Controller 6, Decay Time.
    SoundController6 = 75,
    /// 76: Sound Controller 7, Vibrato Rate.
    SoundController7 = 76,
    /// 77: Sound Controller 8, Vibrato Depth.
    SoundController8 = 77,
    /// 78: Sound Controller 9, Vibrato Delay.
    SoundController9 = 78,
    /// 79: Sound Controller 10, undefined.
    SoundController10 = 79,
    /// 91: Effects 1 Depth, Reverb Send Level.
    Effects1Depth = 91,
    /// 92: Effects 2 Depth (formerly Tremolo Depth).
    Effects2Depth = 92,
    /// 93: Effects 3 Depth, Chorus Send Level.
    Effects3Depth = 93,
    /// 94: Effects 4 Depth (formerly Celeste Depth).
    Effects4Depth = 94,
    /// 95: Effects 5 Depth (formerly Phaser Depth).
    Effects5Depth = 95,
}

impl RegisteredPerNoteController {
    /// Every controller Appendix A defines: the variants a number is matched
    /// against.
    const NAMED: [Self; 22] = [
        Self::Modulation,
        Self::Breath,
        Self::Pitch7_25,
        Self::Volume,
        Self::Balance,
        Self::Pan,
        Self::Expression,
        Self::SoundController1,
        Self::SoundController2,
        Self::SoundController3,
        Self::SoundController4,
        Self::SoundController5,
        Self::SoundController6,
        Self::SoundController7,
        Self::SoundController8,
        Self::SoundController9,
        Self::SoundController10,
        Self::Effects1Depth,
        Self::Effects2Depth,
        Self::Effects3Depth,
        Self::Effects4Depth,
        Self::Effects5Depth,
    ];

    /// The controller number on the wire.
    #[must_use]
    pub const fn number(self) -> u8 {
        self as u8
    }
}

impl TryFrom<u8> for RegisteredPerNoteController {
    type Error = Reserved;

    /// The controller Appendix A defines at `number`, or the reserved number
    /// itself.
    fn try_from(number: u8) -> Result<Self, Reserved> {
        Self::NAMED
            .into_iter()
            .find(|controller| controller.number() == number)
            .ok_or(Reserved::from_wire(number))
    }
}

impl From<RegisteredPerNoteController> for u8 {
    fn from(controller: RegisteredPerNoteController) -> u8 {
        controller.number()
    }
}

/// What a Per-Note Management message does: `Detach` (the controllers stop affecting notes
/// already sounding), `Reset` (the controllers return to their defaults), or both
/// (M2-104 section 7.4.5, the D and S option flags). A message with neither flag set has no
/// defined function, so it is not a value of this type, and [`Ump::decode`](crate::Ump::decode)
/// returns it as [`Unknown`](crate::Unknown).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PerNoteManagement {
    /// D: the controllers are detached from the notes that sound, which keep
    /// their values until they end.
    Detach,
    /// S: the controllers are set back to their defaults.
    Reset,
    /// D and S: detach first, then reset, so the sounding notes keep their
    /// values and the defaults apply to future notes only.
    DetachAndReset,
}

impl PerNoteManagement {
    /// The management a message with these flags asks for, or `None` for D=0
    /// and S=0, which has no defined function.
    #[must_use]
    pub(crate) const fn from_flags(detach: bool, reset: bool) -> Option<Self> {
        match (detach, reset) {
            (true, false) => Some(Self::Detach),
            (false, true) => Some(Self::Reset),
            (true, true) => Some(Self::DetachAndReset),
            (false, false) => None,
        }
    }

    /// Whether it detaches (the D flag).
    #[must_use]
    pub const fn detaches(self) -> bool {
        matches!(self, Self::Detach | Self::DetachAndReset)
    }

    /// Whether it resets (the S flag).
    #[must_use]
    pub const fn resets(self) -> bool {
        matches!(self, Self::Reset | Self::DetachAndReset)
    }

    /// The Per-Note Management message for `note`.
    #[must_use]
    pub const fn voice(self, note: NoteNumber) -> ChannelVoice {
        ChannelVoice::PerNoteManagement {
            note,
            management: self,
        }
    }
}

/// A MIDI 2.0 Channel Voice message: notes, controllers, pressure, pitch bend and program
/// change (M2-104 section 7.4).
///
/// Values are the integers on the wire. To convert them to or from MIDI 1.0's ranges, use
/// [`Message::to_midi1`](crate::Message::to_midi1) and
/// [`Message::to_midi2`](crate::Message::to_midi2), or the conversions of the value types
/// such as [`ControlValue`]. This enum is exhaustive: a match needs no wildcard arm for
/// future revisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ChannelVoice {
    /// Registered Per-Note Controller.
    RegisteredPerNoteController {
        /// The note.
        note: NoteNumber,
        /// The controller.
        controller: MaybeReserved<RegisteredPerNoteController>,
        /// Its value.
        value: ControlValue,
    },
    /// Assignable Per-Note Controller.
    AssignablePerNoteController {
        /// The note.
        note: NoteNumber,
        /// The controller, `0..=255`. Not a [`ControllerNumber`]: a Control Change
        /// index is 7 bits, and this field is a full byte with 256
        /// controllers (section 7.4.4), so a `ControllerNumber` could not hold one above 127.
        controller: u8,
        /// Its value.
        value: ControlValue,
    },
    /// A Registered Controller (the MIDI 2.0 form of an RPN): a parameter chosen by bank and
    /// index, with a 32-bit value.
    RegisteredController {
        /// Its address: bank (the RPN MSB) and index (the RPN LSB).
        controller: Rpn,
        /// Its value.
        value: ControlValue,
    },
    /// An Assignable Controller (the MIDI 2.0 form of an NRPN): a parameter chosen by bank
    /// and index, with a 32-bit value.
    AssignableController {
        /// Its address: bank (the NRPN MSB) and index (the NRPN LSB).
        controller: Nrpn,
        /// Its value.
        value: ControlValue,
    },
    /// Relative Registered Controller.
    RelativeRegisteredController {
        /// Its address.
        controller: Rpn,
        /// How much to change the value by, as a signed 32-bit number.
        data: i32,
    },
    /// Relative Assignable Controller.
    RelativeAssignableController {
        /// Its address.
        controller: Nrpn,
        /// How much to change the value by, as a signed 32-bit number.
        data: i32,
    },
    /// Per-Note Pitch Bend, [`BendValue::CENTER`] centred.
    PerNotePitchBend {
        /// The note.
        note: NoteNumber,
        /// The bend.
        value: BendValue,
    },
    /// Note Off.
    NoteOff {
        /// The note.
        note: NoteNumber,
        /// The 16-bit release velocity.
        velocity: Velocity,
        /// The attribute.
        attribute: Attribute,
    },
    /// Note On. Velocity 0 is a Note On (section 7.4.2).
    NoteOn {
        /// The note.
        note: NoteNumber,
        /// The 16-bit velocity.
        velocity: Velocity,
        /// The attribute.
        attribute: Attribute,
    },
    /// Polyphonic key pressure.
    PolyPressure {
        /// The note.
        note: NoteNumber,
        /// The pressure.
        value: ControlValue,
    },
    /// Control Change.
    ControlChange {
        /// The controller.
        controller: ControllerNumber,
        /// Its value.
        value: ControlValue,
    },
    /// Program Change, with an optional bank.
    ProgramChange {
        /// The program.
        program: U7,
        /// The bank, when the Bank Valid bit is set.
        bank: Option<Bank>,
    },
    /// Channel pressure.
    ChannelPressure(ControlValue),
    /// Pitch Bend, [`BendValue::CENTER`] centred.
    PitchBend(BendValue),
    /// Per-Note Management.
    PerNoteManagement {
        /// The note.
        note: NoteNumber,
        /// Whether it detaches, resets, or both.
        management: PerNoteManagement,
    },
}

impl From<StateValue> for ChannelVoice {
    /// The message that sets `value`, its MIDI 1.0 resolution scaled to MIDI 2.0's by
    /// M2-115's min-center-max rule.
    fn from(value: StateValue) -> Self {
        match value {
            StateValue::Controller { controller, value } => {
                Self::control_change(controller, value.into())
            }
            StateValue::ChannelPressure(pressure) => Self::ChannelPressure(pressure.into()),
            StateValue::PitchBend(bend) => Self::PitchBend(bend.into()),
        }
    }
}

impl ChannelVoice {
    /// What the message does to its channel's state, or `None` when it is no channel state
    /// (notes, Polyphonic Pressure, the per-note and relative controllers, Per-Note
    /// Management). A Control Change of a controller that has its own MIDI 2.0 message (Bank
    /// Select, Data Entry and the parameter selects, M2-104 section 7.4.2) is none: it never
    /// travels as one. See [`ChannelVoice::effect`](tutti_midi1::channel_voice::Message::effect) for MIDI 1.0.
    #[must_use]
    pub fn effect(&self) -> Option<ChannelEffect> {
        match *self {
            Self::ControlChange { controller, .. }
                if !is_ignored_by_midi2_receivers(controller) =>
            {
                controller.effect()
            }
            Self::ProgramChange { .. } => Some(ChannelEffect::Sets(ChannelState::Program)),
            Self::ChannelPressure(_) => Some(ChannelEffect::Sets(ChannelState::ChannelPressure)),
            Self::PitchBend(_) => Some(ChannelEffect::Sets(ChannelState::PitchBend)),
            Self::RegisteredController { controller, .. } => {
                Some(ChannelEffect::Sets(ChannelState::Registered(controller)))
            }
            Self::AssignableController { controller, .. } => {
                Some(ChannelEffect::Sets(ChannelState::NonRegistered(controller)))
            }
            _ => None,
        }
    }

    /// A Note On with no attribute.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi2::Velocity;
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    /// use tutti_ump::midi2::ChannelVoice;
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let on = ChannelVoice::note_on(note, Velocity::new(0));
    /// // Velocity 0 is still a Note On in MIDI 2.0.
    /// assert_eq!(on.started_note(), Some(note));
    /// assert_eq!(on.ended_note(), None);
    /// let off = ChannelVoice::note_off(note, Velocity::new(0x8000));
    /// assert_eq!(off.ended_note(), Some(note));
    /// ```
    #[inline]
    #[must_use]
    pub const fn note_on(note: NoteNumber, velocity: Velocity) -> Self {
        Self::NoteOn {
            note,
            velocity,
            attribute: Attribute::NoAttributeData,
        }
    }

    /// A Note Off with no attribute.
    #[inline]
    #[must_use]
    pub const fn note_off(note: NoteNumber, velocity: Velocity) -> Self {
        Self::NoteOff {
            note,
            velocity,
            attribute: Attribute::NoAttributeData,
        }
    }

    /// A Control Change.
    #[inline]
    #[must_use]
    pub const fn control_change(controller: ControllerNumber, value: ControlValue) -> Self {
        Self::ControlChange { controller, value }
    }

    /// Returns the note this message starts: the note of a Note On, whatever its velocity, or
    /// `None` for any other message. In the MIDI 2.0 Protocol a velocity of zero is not a Note
    /// Off (M2-104 section 7.4.2).
    #[inline]
    #[must_use]
    pub const fn started_note(&self) -> Option<NoteNumber> {
        match *self {
            Self::NoteOn { note, .. } => Some(note),
            _ => None,
        }
    }

    /// Returns the note this message ends: the note of a Note Off, or `None` for any other
    /// message (M2-104 section 7.4.2).
    #[inline]
    #[must_use]
    pub const fn ended_note(&self) -> Option<NoteNumber> {
        match *self {
            Self::NoteOff { note, .. } => Some(note),
            _ => None,
        }
    }

    /// The note a message addresses: the one in byte 3 of a Note On or Off,
    /// Polyphonic Pressure, Per-Note Pitch Bend, a Registered or Assignable
    /// Per-Note Controller or Per-Note Management (M2-104 section 7.4). `None`
    /// for a channel-wide message.
    #[inline]
    #[must_use]
    pub const fn note(&self) -> Option<NoteNumber> {
        match *self {
            Self::RegisteredPerNoteController { note, .. }
            | Self::AssignablePerNoteController { note, .. }
            | Self::PerNotePitchBend { note, .. }
            | Self::NoteOff { note, .. }
            | Self::NoteOn { note, .. }
            | Self::PolyPressure { note, .. }
            | Self::PerNoteManagement { note, .. } => Some(note),
            Self::RegisteredController { .. }
            | Self::AssignableController { .. }
            | Self::RelativeRegisteredController { .. }
            | Self::RelativeAssignableController { .. }
            | Self::ControlChange { .. }
            | Self::ProgramChange { .. }
            | Self::ChannelPressure(_)
            | Self::PitchBend(_) => None,
        }
    }
}
