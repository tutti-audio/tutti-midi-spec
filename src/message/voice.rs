//! The channel voice messages: MIDI 1.0 ([`Voice1`], M2-104 section 7.3) and MIDI 2.0
//! ([`Voice2`], section 7.4), with the per-note controllers they carry.

use crate::{
    Attribute, BendValue, ControlValue, ControllerNumber, Field, NoteNumber, NoteVelocity, Nrpn,
    Reserved, Rpn, U7, U14,
};

// ---- MIDI 1.0 channel voice ------------------------------------------------

/// MIDI 1.0 Channel Voice messages (M2-104 §7.3). A Note On at velocity 0 is
/// a Note On here; reading it as a Note Off is translation's.
///
/// Exhaustive on purpose: MIDI 1.0's channel voice set is closed, and a match
/// that ignores one is a match that should not compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Voice1 {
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

impl Voice1 {
    /// A Note On. At velocity 0 it is still a Note On here (a receiver reads
    /// it as a Note Off, M2-104 section 7.3.2).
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

// ---- MIDI 2.0 channel voice ------------------------------------------------

/// A Registered Per-Note Controller number (M2-104 Appendix A, Table 22, and
/// M2-123 §8.2's Playing Position). A number the table leaves reserved is a
/// [`Field::Reserved`] of one, which only the decoder builds, so its message
/// re-encodes exactly and no sender names one. [`TryFrom<u8>`] names a number
/// the table defines and refuses a reserved one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum RegisteredPerNoteController {
    /// 1: Modulation.
    Modulation = 1,
    /// 2: Breath.
    Breath = 2,
    /// 3: Pitch 7.25 (§7.4.15.2); the value is a [`Pitch`](crate::Pitch) in Q7.25.
    Pitch = 3,
    /// 7: Volume.
    Volume = 7,
    /// 8: Balance.
    Balance = 8,
    /// 10: Pan.
    Pan = 10,
    /// 11: Expression.
    Expression = 11,
    /// 12: Playing Position (M2-123 §8.2).
    PlayingPosition = 12,
    /// 70: Sound Controller 1, Sound Variation.
    SoundVariation = 70,
    /// 71: Sound Controller 2, Timbre / Harmonic Intensity.
    Timbre = 71,
    /// 72: Sound Controller 3, Release Time.
    ReleaseTime = 72,
    /// 73: Sound Controller 4, Attack Time.
    AttackTime = 73,
    /// 74: Sound Controller 5, Brightness.
    Brightness = 74,
    /// 75: Sound Controller 6, Decay Time.
    DecayTime = 75,
    /// 76: Sound Controller 7, Vibrato Rate.
    VibratoRate = 76,
    /// 77: Sound Controller 8, Vibrato Depth.
    VibratoDepth = 77,
    /// 78: Sound Controller 9, Vibrato Delay.
    VibratoDelay = 78,
    /// 79: Sound Controller 10, undefined.
    SoundController10 = 79,
    /// 91: Effects 1 Depth, Reverb Send Level.
    ReverbSend = 91,
    /// 92: Effects 2 Depth (formerly Tremolo Depth).
    Effects2Depth = 92,
    /// 93: Effects 3 Depth, Chorus Send Level.
    ChorusSend = 93,
    /// 94: Effects 4 Depth (formerly Celeste Depth).
    Effects4Depth = 94,
    /// 95: Effects 5 Depth (formerly Phaser Depth).
    Effects5Depth = 95,
}

impl RegisteredPerNoteController {
    /// Every controller Appendix A defines: the variants a number is matched
    /// against.
    const NAMED: [Self; 23] = [
        Self::Modulation,
        Self::Breath,
        Self::Pitch,
        Self::Volume,
        Self::Balance,
        Self::Pan,
        Self::Expression,
        Self::PlayingPosition,
        Self::SoundVariation,
        Self::Timbre,
        Self::ReleaseTime,
        Self::AttackTime,
        Self::Brightness,
        Self::DecayTime,
        Self::VibratoRate,
        Self::VibratoDepth,
        Self::VibratoDelay,
        Self::SoundController10,
        Self::ReverbSend,
        Self::Effects2Depth,
        Self::ChorusSend,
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
            .ok_or(Reserved::wire(number))
    }
}

impl From<RegisteredPerNoteController> for u8 {
    fn from(controller: RegisteredPerNoteController) -> u8 {
        controller.number()
    }
}

/// A Program Change's bank (§7.4.9), present when the Bank Valid bit is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Bank {
    /// Bank MSB.
    pub msb: U7,
    /// Bank LSB.
    pub lsb: U7,
}

/// What a Per-Note Management message does (M2-104 §7.4.5, the D and S option
/// flags). A message that does neither has no defined function, so it is not a
/// value of this type, and the decoder refuses it.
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
    pub const fn voice(self, note: NoteNumber) -> Voice2 {
        Voice2::PerNoteManagement {
            note,
            management: self,
        }
    }
}

/// MIDI 2.0 Channel Voice messages (M2-104 §7.4). Values are the wire's
/// integers; M2-115 scaling is translation's.
///
/// Exhaustive on purpose: a message added to the set should break the match of
/// an instrument that would otherwise ignore it without anyone choosing to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Voice2 {
    /// Registered Per-Note Controller.
    RegisteredPerNote {
        /// The note.
        note: NoteNumber,
        /// The controller.
        controller: Field<RegisteredPerNoteController>,
        /// Its value.
        value: ControlValue,
    },
    /// Assignable Per-Note Controller.
    AssignablePerNote {
        /// The note.
        note: NoteNumber,
        /// The controller, `0..=255`. Not a [`ControllerNumber`]: a Control Change
        /// index is 7 bits, and this field is a full byte with 256
        /// controllers (§7.4.4), so a `ControllerNumber` could not hold one above 127.
        controller: u8,
        /// Its value.
        value: ControlValue,
    },
    /// Registered Controller (RPN).
    Registered {
        /// Its address: bank (the RPN MSB) and index (the RPN LSB).
        controller: Rpn,
        /// Its value.
        value: ControlValue,
    },
    /// Assignable Controller (NRPN).
    Assignable {
        /// Its address: bank (the NRPN MSB) and index (the NRPN LSB).
        controller: Nrpn,
        /// Its value.
        value: ControlValue,
    },
    /// Relative Registered Controller.
    RelativeRegistered {
        /// Its address.
        controller: Rpn,
        /// The two's-complement change.
        delta: i32,
    },
    /// Relative Assignable Controller.
    RelativeAssignable {
        /// Its address.
        controller: Nrpn,
        /// The two's-complement change.
        delta: i32,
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
        velocity: NoteVelocity,
        /// The attribute.
        attribute: Attribute,
    },
    /// Note On. Velocity 0 is a Note On (§7.4.2).
    NoteOn {
        /// The note.
        note: NoteNumber,
        /// The 16-bit velocity.
        velocity: NoteVelocity,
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
        /// What it does.
        management: PerNoteManagement,
    },
}

impl Voice2 {
    /// A Note On with no attribute.
    #[inline]
    #[must_use]
    pub const fn note_on(note: NoteNumber, velocity: NoteVelocity) -> Self {
        Self::NoteOn {
            note,
            velocity,
            attribute: Attribute::None,
        }
    }

    /// A Note Off with no attribute.
    #[inline]
    #[must_use]
    pub const fn note_off(note: NoteNumber, velocity: NoteVelocity) -> Self {
        Self::NoteOff {
            note,
            velocity,
            attribute: Attribute::None,
        }
    }

    /// A Control Change.
    #[inline]
    #[must_use]
    pub const fn control_change(controller: ControllerNumber, value: ControlValue) -> Self {
        Self::ControlChange { controller, value }
    }

    /// The note a message addresses: the one in byte 3 of a Note On or Off,
    /// Polyphonic Pressure, Per-Note Pitch Bend, a Registered or Assignable
    /// Per-Note Controller or Per-Note Management (M2-104 section 7.4). `None`
    /// for a channel-wide message.
    #[inline]
    #[must_use]
    pub const fn note(&self) -> Option<NoteNumber> {
        match *self {
            Self::RegisteredPerNote { note, .. }
            | Self::AssignablePerNote { note, .. }
            | Self::PerNotePitchBend { note, .. }
            | Self::NoteOff { note, .. }
            | Self::NoteOn { note, .. }
            | Self::PolyPressure { note, .. }
            | Self::PerNoteManagement { note, .. } => Some(note),
            Self::Registered { .. }
            | Self::Assignable { .. }
            | Self::RelativeRegistered { .. }
            | Self::RelativeAssignable { .. }
            | Self::ControlChange { .. }
            | Self::ProgramChange { .. }
            | Self::ChannelPressure(_)
            | Self::PitchBend(_) => None,
        }
    }
}
