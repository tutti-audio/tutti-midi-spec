//! The stateless translation between MIDI 1.0 and MIDI 2.0 channel voice
//! messages (M2-104 Appendix D, M2-115 section 3): `From` and `TryFrom` on the
//! voice types, and the methods that apply them to a [`Message`] or a packet.

use crate::midi2;
use crate::scale;

use crate::midi2::Attribute;
use crate::{Address, Message};
use crate::{channel_voice::BendValue, channel_voice::ControlValue, channel_voice::NoteVelocity};
use tutti_midi1::controller::ControllerNumber;
use tutti_midi1::{MidiChannel, U7, U14};

/// The release velocity a MIDI 1.0 Note On at velocity 0 becomes (M2-104
/// Appendix D.3.1).
const NOTE_ON_ZERO_RELEASE: NoteVelocity = NoteVelocity::new(0x8000);

/// Why a message has no MIDI 1.0 message (the refusal of [`Message::to_midi1`]): the kind of message, as M2-104 Appendix D.2 groups the
/// MIDI 2.0 channel voice messages, then the other message types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum NoMidi1FormError {
    /// A Registered or Assignable Per-Note Controller, or Per-Note Pitch Bend
    /// (D.2.8): MIDI 1.0 has no per-note expression.
    #[error("a per-note controller or bend has no MIDI 1.0 message")]
    PerNote,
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
    /// `0xF0` and `0xF7`, which [`frame`](crate::midi1::wire::frame) writes.
    #[error("a System Exclusive 7 packet is part of a message that frame writes")]
    SysEx7,
    /// A System Exclusive 8 packet (D.2.9).
    #[error("a System Exclusive 8 packet has no MIDI 1.0 message")]
    SysEx8,
    /// A Mixed Data Set packet (D.2.9).
    #[error("a Mixed Data Set packet has no MIDI 1.0 message")]
    MixedData,
    /// A Flex Data message: MIDI 1.0 has no equivalent.
    #[error("a Flex Data message has no MIDI 1.0 message")]
    FlexData,
    /// A UMP Stream message: the endpoint's own conversation, not a MIDI 1.0
    /// message.
    #[error("a UMP Stream message has no MIDI 1.0 message")]
    Stream,
}

/// Why a MIDI 1.0 voice message has no MIDI 2.0 message by itself: a Control Change
/// a MIDI 2.0 Protocol receiver ignores (M2-104 section 7.4.6, which
/// [`receivers_ignore`] names). M2-104 Appendix D.3.3: "Individual use of controllers CC 6,
/// 38, 98, 99, 100, and 101 do not translate to the MIDI 2.0 Protocol, unless they are
/// properly formed RPN/NRPN messages", and CC 0 and CC 32 alone "shall not translate ... unless
/// they are used in a MIDI 2.0 Protocol Program Change message with the Bank Valid bit set".
/// Only a translator that sees the run of Control Changes can assemble those messages
/// (M2-115 section 4).
///
/// Each variant is the cause and holds the refused controller, so a stateful translator can
/// take the Control Change on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum IgnoredInMidi2Error {
    /// Bank Select, CC 0 or CC 32: a Program Change with the Bank Valid bit carries the bank.
    #[error("Control Change {} (Bank Select) is ignored by a MIDI 2.0 Protocol receiver", .0.get())]
    BankSelect(ControllerNumber),
    /// Data Entry, CC 6 or CC 38: part of a Registered or Assignable Controller.
    #[error("Control Change {} (Data Entry) is ignored by a MIDI 2.0 Protocol receiver", .0.get())]
    DataEntry(ControllerNumber),
    /// A Registered Parameter Number select, CC 101 or CC 100.
    #[error("Control Change {} (RPN select) is ignored by a MIDI 2.0 Protocol receiver", .0.get())]
    Rpn(ControllerNumber),
    /// A Non-Registered Parameter Number select, CC 99 or CC 98.
    #[error("Control Change {} (NRPN select) is ignored by a MIDI 2.0 Protocol receiver", .0.get())]
    Nrpn(ControllerNumber),
}

impl IgnoredInMidi2Error {
    /// The cause that makes a MIDI 2.0 Protocol receiver ignore `controller`, or `None` for a
    /// controller it takes as a Control Change (M2-104 section 7.4.6).
    #[must_use]
    pub const fn from_controller(controller: ControllerNumber) -> Option<Self> {
        match controller.get() {
            0 | 32 => Some(Self::BankSelect(controller)),
            6 | 38 => Some(Self::DataEntry(controller)),
            100 | 101 => Some(Self::Rpn(controller)),
            98 | 99 => Some(Self::Nrpn(controller)),
            _ => None,
        }
    }

    /// The refused controller.
    #[must_use]
    pub const fn controller(self) -> ControllerNumber {
        match self {
            Self::BankSelect(controller)
            | Self::DataEntry(controller)
            | Self::Rpn(controller)
            | Self::Nrpn(controller) => controller,
        }
    }
}

/// Whether devices receiving the MIDI 2.0 Protocol ignore `controller` as a Control Change index.
/// M2-104 §7.4.6, Implementation Recommendations: "Devices receiving the MIDI 2.0 Protocol
/// should ignore Control Change messages with indexes of 0, 6, 32, 38, 98, 99, 100, and 101":
/// Bank Select (0 and 32), Data Entry (6 and 38) and the RPN and NRPN selects (98 to 101),
/// which the Program Change, Registered Controller and Assignable Controller messages carry
/// instead.
///
/// ```
/// use tutti_ump::midi1::controller::ControllerNumber;
/// use tutti_ump::byte_stream::receivers_ignore;
///
/// assert!(receivers_ignore(ControllerNumber::BANK_SELECT));
/// assert!(receivers_ignore(ControllerNumber::RPN_MSB));
/// assert!(!receivers_ignore(ControllerNumber::VOLUME));
/// ```
#[must_use]
pub const fn receivers_ignore(controller: ControllerNumber) -> bool {
    IgnoredInMidi2Error::from_controller(controller).is_some()
}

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

    /// The MIDI 1.0 messages of the MIDI 2.0 `voice` on `address`, with this mode's
    /// extremes (D.1.5): one for a plain voice message, three for a Program Change
    /// with a bank, four for a Registered or Assignable Controller (D.2.3).
    fn voice(
        self,
        address: Address,
        voice: midi2::ChannelVoice,
    ) -> Result<[Option<tutti_midi1::wire::Bytes>; 4], NoMidi1FormError> {
        let channel = address.channel;
        let none = None;
        let one = |voice: tutti_midi1::channel_voice::ChannelVoice| {
            [Some(voice.to_bytes(channel)), none, none, none]
        };
        Ok(match voice {
            midi2::ChannelVoice::NoteOn { note, velocity, .. } => {
                one(tutti_midi1::channel_voice::ChannelVoice::NoteOn {
                    note,
                    velocity: self.seven(velocity.to_note_on_u7(), u32::from(velocity.get()), 16),
                })
            }
            midi2::ChannelVoice::NoteOff { note, velocity, .. } => {
                one(tutti_midi1::channel_voice::ChannelVoice::NoteOff {
                    note,
                    velocity: self.seven(velocity.to_u7(), u32::from(velocity.get()), 16),
                })
            }
            midi2::ChannelVoice::PolyPressure { note, value } => {
                one(tutti_midi1::channel_voice::ChannelVoice::PolyPressure {
                    note,
                    pressure: self.seven(value.to_u7(), value.get(), 32),
                })
            }
            midi2::ChannelVoice::ControlChange { controller, value } => {
                one(tutti_midi1::channel_voice::ChannelVoice::ControlChange {
                    controller,
                    value: self.seven(value.to_u7(), value.get(), 32),
                })
            }
            midi2::ChannelVoice::ProgramChange {
                program,
                bank: Some(bank),
            } => {
                let [msb, lsb] = bank.to_bytes(channel);
                [
                    Some(msb),
                    Some(lsb),
                    Some(
                        tutti_midi1::channel_voice::ChannelVoice::ProgramChange(program)
                            .to_bytes(channel),
                    ),
                    none,
                ]
            }
            midi2::ChannelVoice::ProgramChange {
                program,
                bank: None,
            } => one(tutti_midi1::channel_voice::ChannelVoice::ProgramChange(
                program,
            )),
            midi2::ChannelVoice::ChannelPressure(value) => {
                one(tutti_midi1::channel_voice::ChannelVoice::ChannelPressure(
                    self.seven(value.to_u7(), value.get(), 32),
                ))
            }
            midi2::ChannelVoice::PitchBend(bend) => {
                one(tutti_midi1::channel_voice::ChannelVoice::PitchBend(
                    self.fourteen(bend.to_u14(), bend.get()),
                ))
            }
            midi2::ChannelVoice::Registered { controller, value } => parameter_run(
                channel,
                (ControllerNumber::RPN_MSB, controller.bank()),
                (ControllerNumber::RPN_LSB, controller.index()),
                self.registered(controller.index(), value),
            ),
            midi2::ChannelVoice::Assignable { controller, value } => parameter_run(
                channel,
                (ControllerNumber::NRPN_MSB, controller.bank()),
                (ControllerNumber::NRPN_LSB, controller.index()),
                self.assignable(value),
            ),
            midi2::ChannelVoice::RegisteredPerNote { .. }
            | midi2::ChannelVoice::AssignablePerNote { .. }
            | midi2::ChannelVoice::PerNotePitchBend { .. } => {
                return Err(NoMidi1FormError::PerNote);
            }
            midi2::ChannelVoice::RelativeRegistered { .. }
            | midi2::ChannelVoice::RelativeAssignable { .. } => {
                return Err(NoMidi1FormError::Relative);
            }
            midi2::ChannelVoice::PerNoteManagement { .. } => {
                return Err(NoMidi1FormError::PerNoteManagement);
            }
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

/// The MIDI 2.0 message that means what the MIDI 1.0 `voice` means, one message at a time (M2-104
/// Appendix D.3, M2-115 section 3). The caller keeps the [`Address`] unchanged.
///
/// A Note On at velocity 0 is the Note Off at release velocity `0x8000` (D.3.1), a Program
/// Change has no bank, and a 7-bit value is scaled up by M2-115's min-center-max rule. A Control
/// Change that a MIDI 2.0 Protocol receiver ignores
/// ([`receivers_ignore`]: Bank Select, Data Entry, the RPN and NRPN
/// selects) is refused with [`IgnoredInMidi2Error`]: the run of them is a Program Change bank
/// or a Registered or Assignable Controller, which only a stateful
/// [`Translator`](crate::byte_stream::Translator) builds (M2-104 D.3.3).
///
/// ```
/// use tutti_ump::{channel_voice::ControlValue, channel_voice::NoteVelocity};
/// use tutti_ump::midi1::{controller::ControllerNumber, channel_voice::NoteNumber};
/// use tutti_ump::midi1::U7;
///
/// // M2-115 section 3.3: a value above the center is bit-repeated up to the top.
/// let volume = tutti_ump::midi1::channel_voice::ChannelVoice::control_change(ControllerNumber::VOLUME, U7::new(127).unwrap());
/// assert_eq!(
///     tutti_ump::midi2::ChannelVoice::try_from(volume),
///     Ok(tutti_ump::midi2::ChannelVoice::control_change(ControllerNumber::VOLUME, ControlValue::new(u32::MAX))),
/// );
/// // M2-104 D.3.1: a Note On at velocity 0 is a Note Off at release velocity 0x8000.
/// let note = NoteNumber::new(60).unwrap();
/// let tutti_ump::midi2::ChannelVoice::NoteOff { velocity, .. } = tutti_ump::midi2::ChannelVoice::try_from(tutti_ump::midi1::channel_voice::ChannelVoice::note_on(note, U7::MIN)).unwrap() else {
///     unreachable!()
/// };
/// assert_eq!(velocity, NoteVelocity::new(0x8000));
/// ```
impl TryFrom<tutti_midi1::channel_voice::ChannelVoice> for midi2::ChannelVoice {
    type Error = IgnoredInMidi2Error;

    #[inline]
    fn try_from(voice: tutti_midi1::channel_voice::ChannelVoice) -> Result<Self, Self::Error> {
        Ok(match voice {
            tutti_midi1::channel_voice::ChannelVoice::NoteOn { note, velocity }
                if velocity.get() == 0 =>
            {
                Self::NoteOff {
                    note,
                    velocity: NOTE_ON_ZERO_RELEASE,
                    attribute: Attribute::None,
                }
            }
            tutti_midi1::channel_voice::ChannelVoice::NoteOn { note, velocity } => Self::NoteOn {
                note,
                velocity: NoteVelocity::from(velocity),
                attribute: Attribute::None,
            },
            tutti_midi1::channel_voice::ChannelVoice::NoteOff { note, velocity } => Self::NoteOff {
                note,
                velocity: NoteVelocity::from(velocity),
                attribute: Attribute::None,
            },
            tutti_midi1::channel_voice::ChannelVoice::PolyPressure { note, pressure } => {
                Self::PolyPressure {
                    note,
                    value: ControlValue::from(pressure),
                }
            }
            tutti_midi1::channel_voice::ChannelVoice::ControlChange { controller, value } => {
                if let Some(error) = IgnoredInMidi2Error::from_controller(controller) {
                    return Err(error);
                }
                Self::ControlChange {
                    controller,
                    value: ControlValue::from(value),
                }
            }
            tutti_midi1::channel_voice::ChannelVoice::ProgramChange(program) => {
                Self::ProgramChange {
                    program,
                    bank: None,
                }
            }
            tutti_midi1::channel_voice::ChannelVoice::ChannelPressure(pressure) => {
                Self::ChannelPressure(ControlValue::from(pressure))
            }
            tutti_midi1::channel_voice::ChannelVoice::PitchBend(bend) => {
                Self::PitchBend(BendValue::from(bend))
            }
        })
    }
}

impl Message {
    /// This message as MIDI 2.0 when it is a MIDI 1.0 channel voice message
    /// (`crate::midi2::ChannelVoice::try_from`, address kept); every other message as it came.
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
            Self::Midi1ChannelVoice(address, voice) => {
                Self::Midi2ChannelVoice(address, midi2::ChannelVoice::try_from(voice)?)
            }
            other => other,
        })
    }

    /// The channel voice message this message carries, as the MIDI 2.0 message it means, whichever
    /// protocol it was sent in: a MIDI 2.0 one as it is, a MIDI 1.0 one by `crate::midi2::ChannelVoice::try_from`
    /// (so its Note On at velocity 0 is a Note Off, while a MIDI 2.0 Note On at velocity 0 stays a
    /// Note On, M2-104 Appendix D.3.1). `None` for every other message, and for a MIDI 1.0 Control
    /// Change that a MIDI 2.0 receiver ignores (Bank Select, Data Entry, the RPN and NRPN selects,
    /// [`to_midi2`](Self::to_midi2)'s refusal): a [`Translator`](crate::byte_stream::Translator)
    /// assembles those into the messages they stand for.
    ///
    /// What an instrument reads: one match on [`crate::midi2::ChannelVoice`] in place of the same arms for
    /// `Midi1` and `Midi2`.
    ///
    /// ```
    /// use tutti_ump::{Message, Ump};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    ///
    /// let on = Message::midi1(MidiChannel::MIN, tutti_ump::midi1::channel_voice::ChannelVoice::note_on(NoteNumber::new(60).unwrap(), U7::new(64).unwrap()));
    /// let Some((_, tutti_ump::midi2::ChannelVoice::NoteOn { velocity, .. })) = on.channel_voice() else { unreachable!() };
    /// assert_eq!(velocity.get(), 0x8000);
    /// ```
    #[inline]
    #[must_use]
    pub fn channel_voice(self) -> Option<(Address, midi2::ChannelVoice)> {
        match self.to_midi2().ok()? {
            Self::Midi2ChannelVoice(address, voice) => Some((address, voice)),
            _ => None,
        }
    }

    /// The MIDI 1.0 messages this message stands for, as the bytes of the wire,
    /// in the order to send them (M2-104 Appendix D.2). Stateless, so it fits an
    /// output that speaks MIDI 1.0 and keeps no state. `extremes` is how a value
    /// that translates to the smallest or largest MIDI 1.0 value is written (D.1.5);
    /// [`ExtremeValues::Scaled`] is the Default Translation (M2-115 section 3.4).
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
    /// - Any other MIDI 2.0 channel voice message is one message of its own kind. A
    ///   Note On whose velocity translates to 0 is velocity 1, because a MIDI 1.0
    ///   Note On at velocity 0 is a Note Off (M2-104 section 7.4.2); the MIDI 2.0
    ///   attribute is not written, MIDI 1.0 having none.
    /// - A message with no MIDI 1.0 form (a per-note controller, a relative
    ///   controller, per-note management, and every Utility, SysEx7, Data 128,
    ///   Flex and Stream message) is refused: a SysEx7 payload goes out through
    ///   [`frame`](crate::midi1::wire::frame).
    ///
    /// At most four messages of three bytes each.
    ///
    /// # Errors
    ///
    /// [`NoMidi1FormError`], naming the kind of message that has no MIDI 1.0 form.
    ///
    /// ```
    /// use tutti_ump::byte_stream::ExtremeValues;
    /// use tutti_ump::{Address, Message, MidiGroup};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::channel_voice::Bank;
    ///
    /// let to = Address { group: MidiGroup::MIN, channel: MidiChannel::new(5).unwrap() };
    /// let bank = Bank { msb: U7::new(3).unwrap(), lsb: U7::new(4).unwrap() };
    /// let program = tutti_ump::midi2::ChannelVoice::ProgramChange { program: U7::new(9).unwrap(), bank: Some(bank) };
    /// let sent: Vec<Vec<u8>> = Message::Midi2ChannelVoice(to, program)
    ///     .to_midi1(ExtremeValues::Scaled)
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
    /// use tutti_ump::byte_stream::ExtremeValues;
    /// use tutti_ump::{Address, Message, MidiGroup};
    /// use tutti_ump::midi1::MidiChannel;
    /// use tutti_ump::channel_voice::ControlValue;
    /// use tutti_ump::midi1::controller::Rpn;
    ///
    /// let to = Address { group: MidiGroup::MIN, channel: MidiChannel::MIN };
    /// let bend_range = tutti_ump::midi2::ChannelVoice::Registered {
    ///     controller: Rpn::PITCH_BEND_SENSITIVITY,
    ///     value: ControlValue::new(12 << 25),
    /// };
    /// let sent: Vec<Vec<u8>> = Message::Midi2ChannelVoice(to, bend_range)
    ///     .to_midi1(ExtremeValues::Scaled)
    ///     .unwrap()
    ///     .map(|bytes| bytes.as_slice().to_vec())
    ///     .collect();
    /// // CC 101, CC 100, CC 6 (12), CC 38 (0).
    /// assert_eq!(sent, [[0xB0, 101, 0], [0xB0, 100, 0], [0xB0, 6, 12], [0xB0, 38, 0]]);
    /// ```
    #[must_use = "the translation is the returned messages"]
    pub fn to_midi1(
        self,
        extremes: ExtremeValues,
    ) -> Result<impl Iterator<Item = tutti_midi1::wire::Bytes>, NoMidi1FormError> {
        let none = None;
        let slots = match self {
            Self::Midi1ChannelVoice(address, voice) => {
                [Some(voice.to_bytes(address.channel)), none, none, none]
            }
            Self::System(_, system) => [Some(system.to_bytes()), none, none, none],
            Self::Midi2ChannelVoice(address, voice) => extremes.voice(address, voice)?,
            Self::Utility(_) => return Err(NoMidi1FormError::Utility),
            Self::SysEx7(..) => return Err(NoMidi1FormError::SysEx7),
            Self::SysEx8(..) => return Err(NoMidi1FormError::SysEx8),
            Self::MixedData(..) => return Err(NoMidi1FormError::MixedData),
            Self::FlexData(..) => return Err(NoMidi1FormError::FlexData),
            Self::Stream(_) => return Err(NoMidi1FormError::Stream),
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
) -> [Option<tutti_midi1::wire::Bytes>; 4] {
    let cc = |controller, value| {
        Some(
            tutti_midi1::channel_voice::ChannelVoice::control_change(controller, value)
                .to_bytes(channel),
        )
    };
    [
        cc(msb_select, msb),
        cc(lsb_select, lsb),
        cc(ControllerNumber::DATA_ENTRY, data.msb()),
        cc(ControllerNumber::DATA_ENTRY_LSB, data.lsb()),
    ]
}
