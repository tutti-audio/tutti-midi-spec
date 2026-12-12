//! The stateless translation between MIDI 1.0 and MIDI 2.0 channel voice
//! messages (M2-104 Appendix D, M2-115 section 3): `From` and `TryFrom` on the
//! voice types, and the methods that apply them to a [`Message`] or a packet.

use crate::field::scale;
use crate::midi1::Midi1Bytes;
use crate::{
    Attribute, BendValue, ControlValue, ControllerNumber, Message, MidiChannel, NoteVelocity, U7,
    U14, Voice1, Voice2,
};

/// The release velocity a MIDI 1.0 Note On at velocity 0 becomes (M2-104
/// Appendix D.3.1).
const NOTE_ON_ZERO_RELEASE: NoteVelocity = NoteVelocity::new(0x8000);

/// Why a message has no single MIDI 1.0 message (the refusal of [`ExtremeValues::translate`]
/// and [`Message::to_midi1_bytes`]): the kind of message, as M2-104 Appendix D.2 groups the
/// MIDI 2.0 channel voice messages, then the other message types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum NoMidi1FormError {
    /// A Registered or Assignable Per-Note Controller, or Per-Note Pitch Bend
    /// (D.2.8): MIDI 1.0 has no per-note expression.
    #[error("a per-note controller or bend has no MIDI 1.0 message")]
    PerNote,
    /// A Registered or Assignable Controller as one [`Voice1`]
    /// ([`ExtremeValues::translate`] writes one message): MIDI 1.0 sends it as
    /// the run of four Control Changes of D.2.3, which
    /// [`Message::to_midi1_bytes`] writes.
    #[error("a registered or assignable controller is four MIDI 1.0 messages")]
    Parameter,
    /// A Relative Registered or Relative Assignable Controller (D.2.8): there
    /// is no translation to the MIDI 1.0 Protocol.
    #[error("a relative registered or assignable controller has no MIDI 1.0 message")]
    Relative,
    /// Per-Note Management: MIDI 1.0 has no per-note state to manage.
    #[error("per-note management has no MIDI 1.0 message")]
    PerNoteManagement,
    /// A Utility message: outside the UMP Format it is not used with MIDI 1.0
    /// (D.2.9).
    #[error("a Utility message has no MIDI 1.0 message")]
    Utility,
    /// A System Exclusive 7 packet: MIDI 1.0 sends a whole message between
    /// `0xF0` and `0xF7`, which [`frame`](crate::midi1::frame) writes.
    #[error("a System Exclusive 7 packet is part of a message that frame writes")]
    Sysex7,
    /// A System Exclusive 8 or Mixed Data Set packet (D.2.9).
    #[error("a System Exclusive 8 or Mixed Data Set packet has no MIDI 1.0 message")]
    Data128,
    /// A Flex Data message: MIDI 1.0 has no equivalent.
    #[error("a Flex Data message has no MIDI 1.0 message")]
    Flex,
    /// A UMP Stream message: the endpoint's own conversation, not a MIDI 1.0
    /// message.
    #[error("a UMP Stream message has no MIDI 1.0 message")]
    Stream,
}

/// Why a MIDI 1.0 voice message has no MIDI 2.0 message by itself: a Control Change
/// a MIDI 2.0 Protocol receiver ignores (M2-104 section 7.4.6, which
/// [`ControllerNumber::is_ignored_in_midi2`] names), because Bank Select, Data Entry and the
/// RPN and NRPN selects are carried by the Program Change, Registered Controller and Assignable
/// Controller messages, which only a translator that sees the run of Control Changes can
/// assemble (M2-115 section 4).
///
/// The error is the refused controller, so a stateful translator can take the Control Change on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("Control Change {} is ignored by a MIDI 2.0 Protocol receiver", .0.get())]
pub struct IgnoredInMidi2Error(pub ControllerNumber);

/// How a value that translates to the smallest or largest MIDI 1.0 value is
/// translated (M2-104 D.1.5): some devices give those two values a meaning of
/// their own, and a translator that knows of it may keep a value that is not
/// the extreme away from them.
///
/// Translating to MIDI 2.0 needs no such mode: a MIDI 1.0 value above 0 is
/// above 0 and one below the maximum is below it (M2-115 section 3.1), so
/// that direction never lands a value on an extreme it was not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ExtremeValues {
    /// The Default Translation: the plain shift of M2-115 section 3.4, so a
    /// value just above 0 translates to 0 and one just below the maximum to the
    /// maximum. A Note On velocity is the one exception, and an exception in
    /// every mode: it never translates to 0 (D.2.1).
    #[default]
    Scaled,
    /// A value above its minimum translates to at least 1, and one below its
    /// maximum to at most the maximum less 1. The minimum and the maximum
    /// translate to themselves. It covers every Min-Center-Max scaled value: a
    /// velocity, a pressure, a Control Change, a Pitch Bend and the data of a
    /// Registered or Assignable Controller that is scaled that way. D.1.5 says
    /// "some properties" and names none; this reads the Registered Controllers
    /// that M2-115 section 4.1 zero-extends (indices 0 to 31) as not among
    /// them, since they are fixed-point numbers or pairs of fields with no
    /// special extreme, and they translate as in [`Scaled`](Self::Scaled).
    Avoided,
}

impl ExtremeValues {
    /// `downscaled`, the 7-bit downscaling of `source` (`source_bits` wide), with
    /// this mode's extremes applied.
    #[must_use]
    fn seven(self, downscaled: U7, source: u32, source_bits: u32) -> U7 {
        match self {
            Self::Scaled => downscaled,
            Self::Avoided => {
                U7::masked(avoid(u32::from(downscaled.get()), source, source_bits, 7) as u8)
            }
        }
    }

    /// The 14-bit MIDI 1.0 data of Registered Controller `index`, the inverse of
    /// [`ControlValue::from_registered`]: rounded for an index of 0 to 31 (M2-115
    /// section 4.4.1), otherwise [`assignable`](Self::assignable).
    #[inline]
    #[must_use]
    pub fn registered(self, index: U7, value: ControlValue) -> U14 {
        if scale::zero_extended(index) {
            // `rounded_u14` clamps to 14 bits.
            U14::masked(scale::rounded_u14(value.get()))
        } else {
            self.assignable(value)
        }
    }

    /// The 14-bit MIDI 1.0 data of an Assignable Controller, or of a Registered
    /// one that M2-115 scales Min-Center-Max: the top 14 bits (as
    /// [`BendValue::to_u14`] does a bend), with this mode's extremes applied.
    #[inline]
    #[must_use]
    pub fn assignable(self, value: ControlValue) -> U14 {
        self.fourteen(BendValue::new(value.get()).to_u14(), value.get())
    }

    /// `downscaled`, the 14-bit downscaling of the 32-bit `source`, with this
    /// mode's extremes applied.
    #[must_use]
    fn fourteen(self, downscaled: U14, source: u32) -> U14 {
        match self {
            Self::Scaled => downscaled,
            Self::Avoided => U14::masked(avoid(u32::from(downscaled.get()), source, 32, 14) as u16),
        }
    }

    /// `voice` at MIDI 1.0 resolution with this mode's extreme values (M2-104
    /// D.1.5), or the [`NoMidi1FormError`] that says why MIDI 1.0 has no single
    /// message for it. [`Scaled`](Self::Scaled) is the Default Translation
    /// (M2-115 section 3.4); [`Message::to_midi1_bytes`] translates a whole [`Message`]
    /// with it.
    ///
    /// A Note On whose velocity translates to 0 becomes velocity 1, because a
    /// MIDI 1.0 Note On at velocity 0 is a Note Off (M2-104 section 7.4.2). A
    /// Program Change keeps its program and loses its bank
    /// ([`Message::to_midi1_bytes`] sends the bank as Bank Select). A reserved attribute
    /// type is not read: MIDI 1.0 has no attribute.
    ///
    /// # Errors
    ///
    /// [`NoMidi1FormError`] for a per-note message, a registered or assignable
    /// controller ([`Parameter`](NoMidi1FormError::Parameter): it is four
    /// messages, not one), a relative one, or per-note management.
    pub fn translate(self, voice: Voice2) -> Result<Voice1, NoMidi1FormError> {
        Ok(match voice {
            Voice2::NoteOn { note, velocity, .. } => Voice1::NoteOn {
                note,
                velocity: self.seven(velocity.to_note_on_u7(), u32::from(velocity.get()), 16),
            },
            Voice2::NoteOff { note, velocity, .. } => Voice1::NoteOff {
                note,
                velocity: self.seven(velocity.to_u7(), u32::from(velocity.get()), 16),
            },
            Voice2::PolyPressure { note, value } => Voice1::PolyPressure {
                note,
                pressure: self.seven(value.to_u7(), value.get(), 32),
            },
            Voice2::ControlChange { controller, value } => Voice1::ControlChange {
                controller,
                value: self.seven(value.to_u7(), value.get(), 32),
            },
            Voice2::ProgramChange { program, .. } => Voice1::ProgramChange(program),
            Voice2::ChannelPressure(value) => {
                Voice1::ChannelPressure(self.seven(value.to_u7(), value.get(), 32))
            }
            Voice2::PitchBend(bend) => Voice1::PitchBend(self.fourteen(bend.to_u14(), bend.get())),
            Voice2::RegisteredPerNote { .. }
            | Voice2::AssignablePerNote { .. }
            | Voice2::PerNotePitchBend { .. } => return Err(NoMidi1FormError::PerNote),
            Voice2::Registered { .. } | Voice2::Assignable { .. } => {
                return Err(NoMidi1FormError::Parameter);
            }
            Voice2::RelativeRegistered { .. } | Voice2::RelativeAssignable { .. } => {
                return Err(NoMidi1FormError::Relative);
            }
            Voice2::PerNoteManagement { .. } => return Err(NoMidi1FormError::PerNoteManagement),
        })
    }
}

/// `downscaled`, the `dst_bits` wide downscaling of `source` (`source_bits` wide),
/// moved off the minimum when `source` is not 0 and off the maximum when
/// `source` is not its maximum (D.1.5).
fn avoid(downscaled: u32, source: u32, source_bits: u32, dst_bits: u32) -> u32 {
    let source_max = u64::MAX >> (64 - source_bits);
    let dst_max = (1u32 << dst_bits) - 1;
    if downscaled == 0 && source != 0 {
        1
    } else if downscaled == dst_max && u64::from(source) != source_max {
        dst_max - 1
    } else {
        downscaled
    }
}

/// The MIDI 2.0 message that means what the MIDI 1.0 `voice` means (M2-104
/// Appendix D.3, M2-115 section 3). The caller keeps the [`Address`](crate::Address) unchanged.
///
/// A Note On at velocity 0 is the Note Off at release velocity `0x8000` (D.3.1). A Program Change
/// has no bank. A Control Change that a MIDI 2.0 Protocol receiver ignores
/// ([`ControllerNumber::is_ignored_in_midi2`]: Bank Select, Data Entry, the RPN and NRPN
/// selects) is refused with [`IgnoredInMidi2Error`], never converted as a plain Control Change:
/// the run of them is a Program Change bank or a Registered or Assignable Controller, which a
/// stateful translator builds.
///
/// ```
/// use tutti_ump::midi1::IgnoredInMidi2Error;
/// use tutti_ump::{ControllerNumber, U7, Voice1, Voice2};
///
/// let volume = Voice1::control_change(ControllerNumber::VOLUME, U7::new(64).unwrap());
/// assert!(Voice2::try_from(volume).is_ok());
/// let bank = Voice1::control_change(ControllerNumber::BANK_SELECT, U7::new(3).unwrap());
/// assert_eq!(Voice2::try_from(bank), Err(IgnoredInMidi2Error(ControllerNumber::BANK_SELECT)));
/// ```
impl TryFrom<Voice1> for Voice2 {
    type Error = IgnoredInMidi2Error;

    #[inline]
    fn try_from(voice: Voice1) -> Result<Self, IgnoredInMidi2Error> {
        Ok(match voice {
            Voice1::NoteOn { note, velocity } if velocity.get() == 0 => Self::NoteOff {
                note,
                velocity: NOTE_ON_ZERO_RELEASE,
                attribute: Attribute::None,
            },
            Voice1::NoteOn { note, velocity } => Self::NoteOn {
                note,
                velocity: NoteVelocity::from(velocity),
                attribute: Attribute::None,
            },
            Voice1::NoteOff { note, velocity } => Self::NoteOff {
                note,
                velocity: NoteVelocity::from(velocity),
                attribute: Attribute::None,
            },
            Voice1::PolyPressure { note, pressure } => Self::PolyPressure {
                note,
                value: ControlValue::from(pressure),
            },
            Voice1::ControlChange { controller, .. } if controller.is_ignored_in_midi2() => {
                return Err(IgnoredInMidi2Error(controller));
            }
            Voice1::ControlChange { controller, value } => Self::ControlChange {
                controller,
                value: ControlValue::from(value),
            },
            Voice1::ProgramChange(program) => Self::ProgramChange {
                program,
                bank: None,
            },
            Voice1::ChannelPressure(pressure) => {
                Self::ChannelPressure(ControlValue::from(pressure))
            }
            Voice1::PitchBend(bend) => Self::PitchBend(BendValue::from(bend)),
        })
    }
}

impl Message {
    /// This message as MIDI 2.0 when it is a MIDI 1.0 channel voice message
    /// (`Voice2::try_from`, address kept); every other message as it came.
    ///
    /// Stateless: a Control Change that is part of a Bank Select, Data Entry or RPN
    /// or NRPN run is refused, because only a translator that sees the whole run can
    /// make its MIDI 2.0 message.
    ///
    /// # Errors
    ///
    /// [`IgnoredInMidi2Error`] for a Control Change a MIDI 2.0 Protocol receiver
    /// ignores.
    #[inline]
    pub fn to_midi2(self) -> Result<Self, IgnoredInMidi2Error> {
        Ok(match self {
            Self::Midi1(address, voice) => Self::Midi2(address, voice.try_into()?),
            other => other,
        })
    }

    /// The MIDI 1.0 messages this message stands for, as the bytes of the wire,
    /// in the order to send them: the Default Translation (M2-115 section 3.4,
    /// M2-104 Appendix D.2), [`ExtremeValues::Scaled`]. Stateless, so it fits an
    /// output that speaks MIDI 1.0 and keeps no state: [`ExtremeValues::to_midi1_bytes`]
    /// takes the other mode.
    ///
    /// - A MIDI 1.0 channel voice or System message is its own bytes.
    /// - A MIDI 2.0 Registered or Assignable Controller is four Control Changes
    ///   (D.2.3): CC 101 and CC 100 (Registered) or CC 99 and CC 98 (Assignable) select
    ///   the parameter, then Data Entry MSB (CC 6) and LSB (CC 38) carry the top 14 bits
    ///   of the 32-bit value. All four are sent for every message, even for the
    ///   parameter the previous one selected, and no Null Function follows. A
    ///   Registered Controller of index 0 to 31 downscales with rounding
    ///   (M2-115 sections 4.1 and 4.4), every other by the plain shift of section 3.4.
    /// - A MIDI 2.0 Program Change with a bank is three messages: Bank Select
    ///   MSB (CC 0), Bank Select LSB (CC 32), then the Program Change
    ///   (D.2.4); without a bank, the Program Change alone.
    /// - Any other MIDI 2.0 channel voice message is one, as
    ///   [`ExtremeValues::translate`] writes it.
    /// - A message with no MIDI 1.0 form (a per-note controller, a relative
    ///   controller, per-note management, and every Utility, SysEx7, Data 128,
    ///   Flex and Stream message) is refused: a SysEx7 payload goes out through
    ///   [`frame`](crate::midi1::frame).
    ///
    /// At most [`Self::MIDI1_MESSAGES`] messages, [`Self::MIDI1_BYTES`] bytes.
    ///
    /// # Errors
    ///
    /// [`NoMidi1FormError`], naming the kind of message that has no MIDI 1.0 form.
    ///
    /// ```
    /// use tutti_ump::{Address, Bank, Message, MidiChannel, MidiGroup, U7, Voice2};
    ///
    /// let to = Address { group: MidiGroup::MIN, channel: MidiChannel::new(5).unwrap() };
    /// let bank = Bank { msb: U7::new(3).unwrap(), lsb: U7::new(4).unwrap() };
    /// let program = Voice2::ProgramChange { program: U7::new(9).unwrap(), bank: Some(bank) };
    /// let sent: Vec<Vec<u8>> = Message::Midi2(to, program)
    ///     .to_midi1_bytes()
    ///     .unwrap()
    ///     .map(|bytes| bytes.as_slice().to_vec())
    ///     .collect();
    /// assert_eq!(sent, [vec![0xB5, 0, 3], vec![0xB5, 32, 4], vec![0xC5, 9]]);
    /// ```
    ///
    /// A Registered Controller, pitch bend sensitivity of 12 semitones (RPN 0/0,
    /// zero-extended):
    ///
    /// ```
    /// use tutti_ump::{Address, ControlValue, Message, MidiChannel, MidiGroup, Rpn, Voice2};
    ///
    /// let to = Address { group: MidiGroup::MIN, channel: MidiChannel::MIN };
    /// let bend_range = Voice2::Registered {
    ///     controller: Rpn::PITCH_BEND_SENSITIVITY,
    ///     value: ControlValue::new(12 << 25),
    /// };
    /// let sent: Vec<Vec<u8>> = Message::Midi2(to, bend_range)
    ///     .to_midi1_bytes()
    ///     .unwrap()
    ///     .map(|bytes| bytes.as_slice().to_vec())
    ///     .collect();
    /// // CC 101, CC 100, CC 6 (12), CC 38 (0).
    /// assert_eq!(sent, [[0xB0, 101, 0], [0xB0, 100, 0], [0xB0, 6, 12], [0xB0, 38, 0]]);
    /// ```
    #[must_use = "the translation is the returned messages"]
    pub fn to_midi1_bytes(self) -> Result<impl Iterator<Item = Midi1Bytes>, NoMidi1FormError> {
        ExtremeValues::Scaled.to_midi1_bytes(self)
    }

    /// The most MIDI 1.0 messages one [`to_midi1_bytes`](Self::to_midi1_bytes) yields: a
    /// Registered or Assignable Controller's run of Control Changes (D.2.3).
    pub const MIDI1_MESSAGES: usize = 4;

    /// The most bytes one [`to_midi1_bytes`](Self::to_midi1_bytes) yields: four 3-byte
    /// messages.
    pub const MIDI1_BYTES: usize = 12;
}

impl ExtremeValues {
    /// [`Message::to_midi1_bytes`] with this mode's extremes (M2-104 D.1.5): the
    /// data of a Registered or Assignable Controller and the values of every other
    /// message translate by [`translate`](Self::translate)'s rule.
    ///
    /// # Errors
    ///
    /// [`NoMidi1FormError`], as [`Message::to_midi1_bytes`]: it never returns
    /// [`Parameter`](NoMidi1FormError::Parameter), the controller being its run.
    #[must_use = "the translation is the returned messages"]
    pub fn to_midi1_bytes(
        self,
        message: Message,
    ) -> Result<impl Iterator<Item = Midi1Bytes>, NoMidi1FormError> {
        let none = None;
        let slots = match message {
            Message::Midi1(..) | Message::System(..) => [message.midi1_bytes(), none, none, none],
            Message::Midi2(address, Voice2::Registered { controller, value }) => parameter_run(
                address.channel,
                (ControllerNumber::RPN_MSB, controller.bank()),
                (ControllerNumber::RPN_LSB, controller.index()),
                self.registered(controller.index(), value),
            ),
            Message::Midi2(address, Voice2::Assignable { controller, value }) => parameter_run(
                address.channel,
                (ControllerNumber::NRPN_MSB, controller.bank()),
                (ControllerNumber::NRPN_LSB, controller.index()),
                self.assignable(value),
            ),
            Message::Midi2(
                address,
                Voice2::ProgramChange {
                    program,
                    bank: Some(bank),
                },
            ) => {
                let [msb, lsb] = bank.bytes(address.channel);
                let program = Voice1::ProgramChange(program).bytes(address.channel);
                [Some(msb), Some(lsb), Some(program), none]
            }
            Message::Midi2(address, voice) => [
                Some(self.translate(voice)?.bytes(address.channel)),
                none,
                none,
                none,
            ],
            Message::Utility(_) => return Err(NoMidi1FormError::Utility),
            Message::Sysex7(..) => return Err(NoMidi1FormError::Sysex7),
            Message::Data128(..) => return Err(NoMidi1FormError::Data128),
            Message::Flex(..) => return Err(NoMidi1FormError::Flex),
            Message::Stream(_) => return Err(NoMidi1FormError::Stream),
        };
        Ok(slots.into_iter().flatten())
    }
}

/// One controller as D.2.3's four Control Changes: the two selects, then the
/// data's MSB and LSB.
fn parameter_run(
    channel: MidiChannel,
    (msb_select, msb): (ControllerNumber, U7),
    (lsb_select, lsb): (ControllerNumber, U7),
    data: U14,
) -> [Option<Midi1Bytes>; 4] {
    let cc = |controller, value| Some(Voice1::control_change(controller, value).bytes(channel));
    [
        cc(msb_select, msb),
        cc(lsb_select, lsb),
        cc(ControllerNumber::DATA_ENTRY, data.msb()),
        cc(ControllerNumber::DATA_ENTRY_LSB, data.lsb()),
    ]
}
