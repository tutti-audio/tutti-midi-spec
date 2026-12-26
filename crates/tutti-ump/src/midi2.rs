//! The MIDI 2.0 messages for notes, knobs, pedals and pitch bend.
//!
//! When a key is pressed, the keyboard sends a *message* saying which note and how hard. These
//! are the *Channel Voice* messages (M2-104 section 7.4), and [`ChannelVoice`] is one of them.
//! The value types they carry, such as [`Velocity`] and [`Pitch`], are here too.

mod attribute;
mod bank;
mod bend_value;
mod control_value;
mod data_words;
mod per_note_management;
mod pitch;
mod stepped;
mod velocity;

pub use attribute::{Attribute, OtherAttribute, OtherAttributeError};
pub use bank::Bank;
pub use bend_value::BendValue;
pub use control_value::ControlValue;
pub use per_note_management::Tracker;
pub use pitch::Pitch;
pub use stepped::StepCount;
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

/// A standard knob that acts on one note instead of the whole keyboard.
///
/// The list is M2-104 Appendix A, Table 22. The number 74 is *brightness*, for example, so a
/// finger sliding on one key can brighten that note alone.
///
/// [`TryFrom<u8>`] accepts a number in the table and refuses the others. A decoded message keeps
/// an unlisted number as a [reserved value](crate::reserved::MaybeReserved).
///
/// # Examples
///
/// Looking up a number:
///
/// ```
/// use tutti_ump::midi2::RegisteredPerNoteController;
///
/// let brightness = RegisteredPerNoteController::try_from(74).unwrap();
/// assert_eq!(brightness, RegisteredPerNoteController::SoundController5);
/// assert_eq!(brightness.number(), 74);
/// // 4 is not in the table.
/// assert!(RegisteredPerNoteController::try_from(4).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum RegisteredPerNoteController {
    /// 1: Modulation.
    Modulation = 1,
    /// 2: Breath.
    Breath = 2,
    /// 3: the pitch of one note (section 7.4.15.2), a [`Pitch`] in Q7.25.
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
    /// 92: Effects 2 Depth (once Tremolo Depth).
    Effects2Depth = 92,
    /// 93: Effects 3 Depth, Chorus Send Level.
    Effects3Depth = 93,
    /// 94: Effects 4 Depth (formerly Celeste Depth).
    Effects4Depth = 94,
    /// 95: Effects 5 Depth (once Phaser Depth).
    Effects5Depth = 95,
}

impl RegisteredPerNoteController {
    /// Every controller Appendix A defines, in the order of their numbers.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi2::RegisteredPerNoteController;
    ///
    /// let defined = (0..=u8::MAX).filter(|&number| RegisteredPerNoteController::try_from(number).is_ok());
    /// assert!(RegisteredPerNoteController::ALL.map(u8::from).into_iter().eq(defined));
    /// ```
    pub const ALL: [Self; 22] = [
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

    /// Returns the number sent in the message.
    ///
    /// See the example on [`RegisteredPerNoteController`].
    #[must_use]
    pub const fn number(self) -> u8 {
        self as u8
    }
}

impl TryFrom<u8> for RegisteredPerNoteController {
    type Error = Reserved;

    /// Returns the controller Appendix A defines at `number`, or the reserved number itself.
    fn try_from(number: u8) -> Result<Self, Reserved> {
        Self::ALL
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

/// What to do with the knobs of a note: detach them, reset them, or both.
///
/// Per-note knobs belong to a note number. Before a key is struck again, a sender can detach the
/// earlier notes, so that new knob movements leave them alone. This is the Per-Note Management
/// message (M2-104 section 7.4.5, the D and S option flags).
///
/// A message with neither flag set has no defined function. It is not a value of this type, and
/// [`Ump::decode`](crate::Ump::decode) returns it as [`Unknown`](crate::Unknown).
///
/// # Examples
///
/// Building the message for middle C, the note number 60:
///
/// ```
/// use tutti_ump::midi1::channel_voice::NoteNumber;
/// use tutti_ump::midi2::PerNoteManagement;
///
/// let note = NoteNumber::new(60).unwrap();
/// let message = PerNoteManagement::DetachAndReset.voice(note);
/// assert_eq!(message.note(), Some(note));
/// assert!(PerNoteManagement::Detach.detaches() && !PerNoteManagement::Detach.resets());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PerNoteManagement {
    /// D: notes already sounding keep their values and stop following the knobs.
    Detach,
    /// S: the knobs go back to their default values.
    Reset,
    /// D and S: detach first, then reset. Sounding notes keep their values, and future notes get
    /// the defaults.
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

    /// Returns `true` if the D (detach) flag is set.
    ///
    /// See the example on [`PerNoteManagement`].
    #[must_use]
    pub const fn detaches(self) -> bool {
        matches!(self, Self::Detach | Self::DetachAndReset)
    }

    /// Returns `true` if the S (reset) flag is set.
    ///
    /// See the example on [`PerNoteManagement`].
    #[must_use]
    pub const fn resets(self) -> bool {
        matches!(self, Self::Reset | Self::DetachAndReset)
    }

    /// Returns the Per-Note Management message for `note`.
    ///
    /// See the example on [`PerNoteManagement`].
    #[must_use]
    pub const fn voice(self, note: NoteNumber) -> ChannelVoice {
        ChannelVoice::PerNoteManagement {
            note,
            management: self,
        }
    }
}

/// One MIDI 2.0 message about a note, a knob, a pedal or the pitch wheel.
///
/// Pressing middle C sends a *Note On*: the note number (60) and the *velocity*, how hard the key
/// was struck. Letting go sends a *Note Off*.
///
/// The *channel* (one of 16, so that several instruments can share a cable) is not part of this
/// value. It is in the [`Address`](crate::Address) of the [`Message`](crate::Message).
///
/// The numbers are the ones sent. To move them to or from the smaller MIDI 1.0 ranges, use
/// [`Message::to_midi1`](crate::Message::to_midi1),
/// [`Message::to_midi2`](crate::Message::to_midi2) or the conversions of the value types.
///
/// The list is complete: a `match` needs no wildcard arm for later revisions.
///
/// # Examples
///
/// A key press and release, as a receiver reads them:
///
/// ```
/// use tutti_ump::midi1::channel_voice::NoteNumber;
/// use tutti_ump::midi2::{ChannelVoice, Velocity};
///
/// let note = NoteNumber::new(60).unwrap();
/// let press = ChannelVoice::note_on(note, Velocity::new(0xC000));
/// let release = ChannelVoice::note_off(note, Velocity::new(0x4000));
///
/// for message in [press, release] {
///     match message {
///         ChannelVoice::NoteOn { note, velocity, .. } => assert_eq!((note.get(), velocity.get()), (60, 0xC000)),
///         ChannelVoice::NoteOff { note, .. } => assert_eq!(note.get(), 60),
///         _ => unreachable!(),
///     }
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ChannelVoice {
    /// A standard knob turned for one note.
    RegisteredPerNoteController {
        /// The note number.
        note: NoteNumber,
        /// Which knob, from the standard list.
        controller: MaybeReserved<RegisteredPerNoteController>,
        /// The new value.
        value: ControlValue,
    },
    /// A knob with a device-specific meaning, turned for one note.
    AssignablePerNoteController {
        /// The note number.
        note: NoteNumber,
        /// Which knob, `0..=255`.
        ///
        /// This is not a [`ControllerNumber`], which stops at 127. The field is a full byte with
        /// 256 controllers (section 7.4.4).
        controller: u8,
        /// The new value.
        value: ControlValue,
    },
    /// A standard setting, such as how far the pitch wheel bends (the MIDI 2.0 form of an RPN).
    RegisteredController {
        /// Which setting: a bank and an index (the RPN MSB and LSB).
        controller: Rpn,
        /// The 32-bit value.
        value: ControlValue,
    },
    /// A device-specific setting (the MIDI 2.0 form of an NRPN).
    AssignableController {
        /// Which setting: a bank and an index (the NRPN MSB and LSB).
        controller: Nrpn,
        /// The 32-bit value.
        value: ControlValue,
    },
    /// A change to a standard setting, up or down from where it is.
    RelativeRegisteredController {
        /// Which setting.
        controller: Rpn,
        /// The amount to add, a signed number.
        data: i32,
    },
    /// A change to a device-specific setting, up or down from where it is.
    RelativeAssignableController {
        /// Which setting.
        controller: Nrpn,
        /// The amount to add, a signed number.
        data: i32,
    },
    /// The pitch of one note bent up or down.
    PerNotePitchBend {
        /// The note number.
        note: NoteNumber,
        /// The bend. [`BendValue::CENTER`] is no bend.
        value: BendValue,
    },
    /// A key released.
    NoteOff {
        /// The note number.
        note: NoteNumber,
        /// How fast the key was released.
        velocity: Velocity,
        /// Extra information about the note.
        attribute: Attribute,
    },
    /// A key pressed. A velocity of 0 is still a Note On (section 7.4.2).
    NoteOn {
        /// The note number.
        note: NoteNumber,
        /// How hard the key was struck.
        velocity: Velocity,
        /// Extra information about the note.
        attribute: Attribute,
    },
    /// How hard one key is being pressed down, after it was struck.
    PolyPressure {
        /// The note number.
        note: NoteNumber,
        /// The pressure.
        value: ControlValue,
    },
    /// A knob or pedal of the channel moved, such as the volume (controller 7).
    ControlChange {
        /// Which knob or pedal.
        controller: ControllerNumber,
        /// Its new value.
        value: ControlValue,
    },
    /// Selects a sound (a *program*), optionally from a given bank of sounds.
    ProgramChange {
        /// The program number.
        program: U7,
        /// The bank, present when the Bank Valid bit is set.
        bank: Option<Bank>,
    },
    /// How hard the keyboard is pressed, as one value for the whole channel.
    ChannelPressure(ControlValue),
    /// The pitch wheel, for the whole channel. [`BendValue::CENTER`] is no bend.
    PitchBend(BendValue),
    /// Detaches or resets the knobs of one note.
    PerNoteManagement {
        /// The note number.
        note: NoteNumber,
        /// Whether it detaches, resets, or both.
        management: PerNoteManagement,
    },
}

impl From<StateValue> for ChannelVoice {
    /// Returns the message that sets `value`.
    ///
    /// The MIDI 1.0 value is scaled up to MIDI 2.0's range by M2-115's min-center-max rule: the
    /// lowest, middle and highest values stay lowest, middle and highest.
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
    /// Returns what the message changes on its channel, or `None`.
    ///
    /// Notes, key pressure, per-note and relative controllers and Per-Note Management change no
    /// channel state.
    ///
    /// A Control Change of a controller that has a MIDI 2.0 message of its own also returns `None`.
    /// Those are Bank Select, Data Entry and the parameter selects (M2-104 section 7.4.2). For
    /// MIDI 1.0, see [`Message::effect`](tutti_midi1::channel_voice::Message::effect).
    ///
    /// # Examples
    ///
    /// A volume knob changes the channel, a key press does not:
    ///
    /// ```
    /// use tutti_ump::midi1::control_change::ControllerNumber;
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue, Velocity};
    ///
    /// let volume = ChannelVoice::control_change(ControllerNumber::CHANNEL_VOLUME, ControlValue::MAX);
    /// assert!(volume.effect().is_some());
    /// let press = ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::MAX);
    /// assert!(press.effect().is_none());
    /// ```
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

    /// Creates a Note On with no attribute.
    ///
    /// # Examples
    ///
    /// In MIDI 2.0 a velocity of 0 is still a Note On:
    ///
    /// ```
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    /// use tutti_ump::midi2::{ChannelVoice, Velocity};
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let on = ChannelVoice::note_on(note, Velocity::new(0));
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

    /// Creates a Note Off with no attribute.
    ///
    /// The velocity is how fast the key was released.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    /// use tutti_ump::midi2::{ChannelVoice, Velocity};
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let off = ChannelVoice::note_off(note, Velocity::new(0x4000));
    /// assert_eq!(off.ended_note(), Some(note));
    /// assert_eq!(off.started_note(), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn note_off(note: NoteNumber, velocity: Velocity) -> Self {
        Self::NoteOff {
            note,
            velocity,
            attribute: Attribute::NoAttributeData,
        }
    }

    /// Creates a Control Change, a knob or pedal at a value.
    ///
    /// # Examples
    ///
    /// The sustain pedal is controller 64:
    ///
    /// ```
    /// use tutti_ump::midi1::control_change::ControllerNumber;
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    ///
    /// let pedal = ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// assert_eq!(pedal.note(), None);
    /// assert!(matches!(pedal, ChannelVoice::ControlChange { .. }));
    /// ```
    #[inline]
    #[must_use]
    pub const fn control_change(controller: ControllerNumber, value: ControlValue) -> Self {
        Self::ControlChange { controller, value }
    }

    /// Returns the note this message starts, or `None`.
    ///
    /// Only a Note On starts a note, whatever its velocity. In the MIDI 2.0 Protocol a velocity of
    /// zero is not a Note Off (M2-104 section 7.4.2). See [`note_on`](Self::note_on).
    #[inline]
    #[must_use]
    pub const fn started_note(&self) -> Option<NoteNumber> {
        match *self {
            Self::NoteOn { note, .. } => Some(note),
            _ => None,
        }
    }

    /// Returns the note this message ends, or `None`.
    ///
    /// Only a Note Off ends a note (M2-104 section 7.4.2). See [`note_on`](Self::note_on).
    #[inline]
    #[must_use]
    pub const fn ended_note(&self) -> Option<NoteNumber> {
        match *self {
            Self::NoteOff { note, .. } => Some(note),
            _ => None,
        }
    }

    /// Returns the note number a message is about, or `None` for a message about the whole channel.
    ///
    /// That covers Note On and Off, key pressure, the per-note messages and Per-Note Management:
    /// the note in byte 3 (M2-104 section 7.4).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    /// use tutti_ump::midi2::{BendValue, ChannelVoice};
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let bend_one = ChannelVoice::PerNotePitchBend { note, value: BendValue::MAX };
    /// assert_eq!(bend_one.note(), Some(note));
    /// assert_eq!(ChannelVoice::PitchBend(BendValue::MAX).note(), None);
    /// ```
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
