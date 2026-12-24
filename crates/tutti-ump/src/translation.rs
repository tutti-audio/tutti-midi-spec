//! Translation between MIDI 1.0 and MIDI 2.0 messages (M2-104 Appendix D, "Translation: MIDI
//! 1.0 and MIDI 2.0 Messages"; M2-115 section 3):
//!
//! - [`Message::to_midi1`](crate::Message::to_midi1) is D.2, "MIDI 2.0 to MIDI 1.0 Default
//!   Translation"; [`Message::to_midi2`](crate::Message::to_midi2) and
//!   `crate::midi2::ChannelVoice::try_from` are D.3, "MIDI 1.0 to MIDI 2.0 Default
//!   Translation", one message at a time: `From` and `TryFrom` on the voice types, and the
//!   methods that apply them to a [`Message`] or a packet.
//! - [`Translator`] is D.3 over a stream of MIDI 1.0 packets, combining Control Change
//!   sequences such as RPN/NRPN and Bank Select into single messages.
//! - [`Translation`] is the Translation Mode: the Default Translation Mode or the Special
//!   Considerations of D.1.5.

mod translator;
#[cfg(feature = "receiver")]
pub(crate) use translator::Channel as TranslatorChannel;

pub use translator::Translator;

use crate::midi2;
use crate::scale;

use crate::midi2::Attribute;
use crate::{Address, Message};
use crate::{midi2::BendValue, midi2::ControlValue, midi2::Velocity};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7, U14};

/// The release velocity a MIDI 1.0 Note On at velocity 0 becomes (M2-104
/// Appendix D.3.1).
const NOTE_ON_ZERO_RELEASE: Velocity = Velocity::new(0x8000);

/// The error returned by [`Message::to_midi1`] when a message has no MIDI 1.0 form.
///
/// Each variant names the kind of message, as M2-104 Appendix D.2 groups the MIDI 2.0
/// channel voice messages, then the other message types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Untranslatable {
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
    /// A MIDI 2.0 Control Change of CC 0, 6, 32, 38 or 98 to 101
    /// ([`is_ignored_by_midi2_receivers`]): a receiver of the MIDI 2.0 Protocol ignores it
    /// (M2-104 section 7.4.6), so it is not the MIDI 1.0 controller of that number. Bank
    /// Select and the parameters come from Program Change and the Registered and
    /// Assignable Controllers (D.2.3, D.2.4).
    #[error("a Control Change a MIDI 2.0 receiver ignores has no MIDI 1.0 message")]
    Ignored(#[source] IgnoredInMidi2Error),
    /// A Utility message: Utility messages exist only in UMP (D.2.9).
    #[error("a Utility message has no MIDI 1.0 message")]
    Utility,
    /// A System Exclusive 7 packet: MIDI 1.0 sends a whole message between
    /// `0xF0` and `0xF7`, which [`frame`](crate::midi1::data_format::system_exclusive) writes.
    #[error("a System Exclusive 7 packet is part of a message that frame writes")]
    SysEx7,
    /// A System Exclusive 8 packet (D.2.9).
    #[error("a System Exclusive 8 packet has no MIDI 1.0 message")]
    SysEx8,
    /// A Mixed Data Set packet (D.2.9).
    #[error("a Mixed Data Set packet has no MIDI 1.0 message")]
    MixedDataSet,
    /// A Flex Data message: MIDI 1.0 has no equivalent.
    #[error("a Flex Data message has no MIDI 1.0 message")]
    FlexData,
    /// A UMP Stream message: the endpoint's own conversation, not a MIDI 1.0
    /// message.
    #[error("a UMP Stream message has no MIDI 1.0 message")]
    Stream,
}

/// The error returned by [`Message::to_midi2`] and `midi2::ChannelVoice::try_from` for a
/// MIDI 1.0 Control Change that cannot be converted on its own: Bank Select, Data Entry,
/// or an RPN/NRPN select.
///
/// These only make sense as part of a sequence, such as a Program Change with its bank or
/// a Registered or Assignable Controller with its value. Use a
/// [`Translator`], which follows the sequence. A MIDI 2.0
/// receiver ignores a Control Change with these indexes (M2-104 section 7.4.6; see
/// [`is_ignored_by_midi2_receivers`]), and Appendix D.3.3 says they do not translate alone.
///
/// Each variant holds the controller number that was refused.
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
        match controller {
            ControllerNumber::BANK_SELECT | ControllerNumber::BANK_SELECT_LSB => {
                Some(Self::BankSelect(controller))
            }
            ControllerNumber::DATA_ENTRY_MSB | ControllerNumber::DATA_ENTRY_LSB => {
                Some(Self::DataEntry(controller))
            }
            ControllerNumber::RPN_LSB | ControllerNumber::RPN_MSB => Some(Self::Rpn(controller)),
            ControllerNumber::NRPN_LSB | ControllerNumber::NRPN_MSB => Some(Self::Nrpn(controller)),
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

/// Returns `true` if a MIDI 2.0 receiver ignores Control Change messages for `controller`:
/// Bank Select (0 and 32), Data Entry (6 and 38) and the RPN and NRPN selects (98 to 101).
///
/// Those controllers have their own MIDI 2.0 messages: Program Change, Registered
/// Controller and Assignable Controller (M2-104 section 7.4.6, Implementation
/// Recommendations).
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::control_change::ControllerNumber;
/// use tutti_ump::translation::is_ignored_by_midi2_receivers;
///
/// assert!(is_ignored_by_midi2_receivers(ControllerNumber::BANK_SELECT));
/// assert!(is_ignored_by_midi2_receivers(ControllerNumber::RPN_MSB));
/// assert!(!is_ignored_by_midi2_receivers(ControllerNumber::CHANNEL_VOLUME));
/// ```
#[must_use]
pub const fn is_ignored_by_midi2_receivers(controller: ControllerNumber) -> bool {
    IgnoredInMidi2Error::from_controller(controller).is_some()
}

/// How to convert a MIDI 2.0 value to MIDI 1.0 when the result would be the smallest or
/// largest MIDI 1.0 value (0 or 127, or the 14-bit limits).
///
/// Some MIDI 1.0 devices give those two values a meaning of their own (M2-104 D.1.5), so a
/// conversion may keep a value that is not the extreme away from them.
///
/// Converting to MIDI 2.0 needs no such mode: a MIDI 1.0 value above 0 is above 0 and one
/// below the maximum is below it (M2-115 section 3.1), so that direction never lands a value
/// on an extreme it was not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Translation {
    /// Converts by dropping the low bits (the Default Translation, M2-115 section 3.4).
    /// A value just above the minimum can become 0, and one just below the maximum can
    /// become the maximum. A Note On velocity is the one exception, in every mode: it
    /// never becomes 0 (D.2.1).
    #[default]
    Default,
    /// Never produces the minimum or maximum unless the MIDI 2.0 value was exactly that: a
    /// value above its minimum becomes at least 1, and one below its maximum becomes at
    /// most the maximum less 1. It covers every value scaled from a minimum through a
    /// centre to a maximum: a velocity, a pressure, a Control Change, a Pitch Bend and the
    /// data of a Registered or Assignable Controller that is scaled that way.
    ///
    /// It does not apply to the Registered Controllers that M2-115 section 4.1
    /// zero-extends (indices 0 to 31): they are fixed-point numbers or pairs of fields with
    /// no special extreme, and they convert as in [`Default`](Self::Default). M2-104 D.1.5
    /// says "some properties" and names none.
    SpecialConsiderations,
}

impl Translation {
    /// `downscaled`, the 7-bit downscaling of `source` (`source_bits` wide), with
    /// this mode's extremes applied.
    #[must_use]
    fn seven(self, downscaled: U7, source: u32, source_bits: u32) -> U7 {
        match self {
            Self::Default => downscaled,
            Self::SpecialConsiderations => {
                U7::masked(avoid(u32::from(downscaled.get()), source, source_bits, 7) as u8)
            }
        }
    }

    /// Converts the 32-bit data of Registered Controller `index` to the 14-bit data of
    /// MIDI 1.0.
    ///
    /// It is the inverse of [`ControlValue::from_registered`]: the data is rounded for an
    /// index of 0 to 31 (M2-115 section 4.4.1), otherwise it converts as
    /// [`assignable`](Self::assignable) does.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::translation::Translation;
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::midi1::U7;
    ///
    /// // Index 0 (pitch bend sensitivity) is zero-extended: 12 semitones is 12 << 25.
    /// let data = Translation::Default.registered(U7::MIN, ControlValue::new(12 << 25));
    /// assert_eq!(data.msb().get(), 12);
    /// assert_eq!(data.lsb().get(), 0);
    /// ```
    #[inline]
    #[must_use]
    pub fn registered(self, index: U7, value: ControlValue) -> U14 {
        if scale::is_zero_extended(index) {
            // `rounded_u14` clamps to 14 bits.
            U14::masked(scale::rounded_u14(value.get()))
        } else {
            self.assignable(value)
        }
    }

    /// Converts the 32-bit data of an Assignable Controller, or of a Registered one that
    /// M2-115 scales from minimum through centre to maximum, to 14 bits.
    ///
    /// The result is the top 14 bits (as [`BendValue::to_u14`] does for a bend), with this
    /// mode's extremes applied.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::translation::Translation;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// // 1 is just above the minimum: it scales to 0, or is kept off 0 when avoiding extremes.
    /// assert_eq!(Translation::Default.assignable(ControlValue::new(1)).get(), 0);
    /// assert_eq!(Translation::SpecialConsiderations.assignable(ControlValue::new(1)).get(), 1);
    /// ```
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
            Self::Default => downscaled,
            Self::SpecialConsiderations => {
                U14::masked(avoid(u32::from(downscaled.get()), source, 32, 14) as u16)
            }
        }
    }

    /// The velocity byte of a Note On or Note Off of `velocity`, whose 7-bit downscaling is
    /// `downscaled`, and the value of the High Resolution Velocity Prefix (CC 88, CA-031) that
    /// goes before it, if one does (D.2.1): the low 7 bits of the top 14.
    ///
    /// No prefix goes before the upscaling of a 7-bit velocity, so that one comes back as it
    /// was (D.1.2), or before a velocity byte that is not the top 7 bits of `velocity`: the 1
    /// of a quiet Note On, the least 14-bit velocity being `0x0080` (D.2.1), and a value moved
    /// off an extreme (D.1.5).
    #[must_use]
    fn velocity(self, velocity: Velocity, downscaled: U7) -> (U7, Option<U7>) {
        let byte = self.seven(downscaled, u32::from(velocity.get()), 16);
        let top = velocity.to_u7();
        let low = U7::masked((velocity.get() >> 2) as u8);
        let prefixed = byte == top && velocity != Velocity::from(top) && low != U7::MIN;
        (byte, prefixed.then_some(low))
    }

    /// The MIDI 1.0 messages of the MIDI 2.0 `voice` on `address`, with this mode's
    /// extremes (D.1.5): one for a plain voice message, two for a Note On or Off with a
    /// velocity prefix, three for a Program Change with a bank, four for a Registered or Assignable Controller (D.2.3).
    fn voice(
        self,
        address: Address,
        voice: midi2::ChannelVoice,
    ) -> Result<[Option<tutti_midi1::data_format::Bytes>; 4], Untranslatable> {
        let channel = address.channel;
        let none = None;
        let one = |voice: tutti_midi1::channel_voice::Message| {
            [Some(voice.to_bytes(channel)), none, none, none]
        };
        Ok(match voice {
            midi2::ChannelVoice::NoteOn { note, velocity, .. } => {
                let (high, prefix) = self.velocity(velocity, velocity.to_note_on_u7());
                let on = tutti_midi1::channel_voice::Message::NoteOn {
                    note,
                    velocity: high,
                };
                prefixed(channel, prefix, on)
            }
            midi2::ChannelVoice::NoteOff { note, velocity, .. } => {
                let (high, prefix) = self.velocity(velocity, velocity.to_u7());
                let off = tutti_midi1::channel_voice::Message::NoteOff {
                    note,
                    velocity: high,
                };
                prefixed(channel, prefix, off)
            }
            midi2::ChannelVoice::PolyPressure { note, value } => {
                one(tutti_midi1::channel_voice::Message::PolyphonicKeyPressure {
                    note,
                    pressure: self.seven(value.to_u7(), value.get(), 32),
                })
            }
            midi2::ChannelVoice::ControlChange { controller, value } => {
                if let Some(ignored) = IgnoredInMidi2Error::from_controller(controller) {
                    return Err(Untranslatable::Ignored(ignored));
                }
                one(tutti_midi1::channel_voice::Message::ControlChange {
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
                        tutti_midi1::channel_voice::Message::ProgramChange(program)
                            .to_bytes(channel),
                    ),
                    none,
                ]
            }
            midi2::ChannelVoice::ProgramChange {
                program,
                bank: None,
            } => one(tutti_midi1::channel_voice::Message::ProgramChange(program)),
            midi2::ChannelVoice::ChannelPressure(value) => {
                one(tutti_midi1::channel_voice::Message::ChannelPressure(
                    self.seven(value.to_u7(), value.get(), 32),
                ))
            }
            midi2::ChannelVoice::PitchBend(bend) => {
                one(tutti_midi1::channel_voice::Message::PitchBend(
                    self.fourteen(bend.to_u14(), bend.get()),
                ))
            }
            midi2::ChannelVoice::RegisteredController { controller, value } => {
                parameter_control_changes(
                    channel,
                    (ControllerNumber::RPN_MSB, controller.bank()),
                    (ControllerNumber::RPN_LSB, controller.index()),
                    self.registered(controller.index(), value),
                )
            }
            midi2::ChannelVoice::AssignableController { controller, value } => {
                parameter_control_changes(
                    channel,
                    (ControllerNumber::NRPN_MSB, controller.bank()),
                    (ControllerNumber::NRPN_LSB, controller.index()),
                    self.assignable(value),
                )
            }
            midi2::ChannelVoice::RegisteredPerNoteController { .. }
            | midi2::ChannelVoice::AssignablePerNoteController { .. }
            | midi2::ChannelVoice::PerNotePitchBend { .. } => {
                return Err(Untranslatable::PerNote);
            }
            midi2::ChannelVoice::RelativeRegisteredController { .. }
            | midi2::ChannelVoice::RelativeAssignableController { .. } => {
                return Err(Untranslatable::Relative);
            }
            midi2::ChannelVoice::PerNoteManagement { .. } => {
                return Err(Untranslatable::PerNoteManagement);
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

/// Converts one MIDI 1.0 channel voice message to the MIDI 2.0 message that means the same.
/// The [`Address`] is kept unchanged by the caller.
///
/// A 7-bit value is scaled up to 32 bits so that 0 stays 0, 64 becomes the centre and 127
/// becomes the maximum (M2-115 section 3). A Note On at velocity 0 becomes a Note Off at
/// release velocity `0x8000` (M2-104 D.3.1), and a Program Change has no bank.
///
/// # Errors
///
/// Returns [`IgnoredInMidi2Error`] for a Control Change that a MIDI 2.0 receiver ignores
/// ([`is_ignored_by_midi2_receivers`]: Bank Select, Data Entry, the RPN and NRPN selects). A sequence of them
/// is a Program Change bank or a Registered or Assignable Controller, which only a
/// [`Translator`] builds (M2-104 D.3.3).
///
/// # Examples
///
/// ```
/// use tutti_ump::{midi2::ControlValue, midi2::Velocity};
/// use tutti_ump::midi1::{control_change::ControllerNumber, channel_voice::NoteNumber};
/// use tutti_ump::midi1::U7;
///
/// // 127 is the top of the 7-bit range, so it becomes the top of the 32-bit range.
/// let volume = tutti_ump::midi1::channel_voice::Message::control_change(ControllerNumber::CHANNEL_VOLUME, U7::new(127).unwrap());
/// assert_eq!(
///     tutti_ump::midi2::ChannelVoice::try_from(volume),
///     Ok(tutti_ump::midi2::ChannelVoice::control_change(ControllerNumber::CHANNEL_VOLUME, ControlValue::new(u32::MAX))),
/// );
/// // M2-104 D.3.1: a Note On at velocity 0 is a Note Off at release velocity 0x8000.
/// let note = NoteNumber::new(60).unwrap();
/// let tutti_ump::midi2::ChannelVoice::NoteOff { velocity, .. } = tutti_ump::midi2::ChannelVoice::try_from(tutti_ump::midi1::channel_voice::Message::note_on(note, U7::MIN)).unwrap() else {
///     unreachable!()
/// };
/// assert_eq!(velocity, Velocity::new(0x8000));
/// ```
impl TryFrom<tutti_midi1::channel_voice::Message> for midi2::ChannelVoice {
    type Error = IgnoredInMidi2Error;

    #[inline]
    fn try_from(voice: tutti_midi1::channel_voice::Message) -> Result<Self, Self::Error> {
        Ok(match voice {
            tutti_midi1::channel_voice::Message::NoteOn { note, velocity }
                if velocity.get() == 0 =>
            {
                Self::NoteOff {
                    note,
                    velocity: NOTE_ON_ZERO_RELEASE,
                    attribute: Attribute::NoAttributeData,
                }
            }
            tutti_midi1::channel_voice::Message::NoteOn { note, velocity } => Self::NoteOn {
                note,
                velocity: Velocity::from(velocity),
                attribute: Attribute::NoAttributeData,
            },
            tutti_midi1::channel_voice::Message::NoteOff { note, velocity } => Self::NoteOff {
                note,
                velocity: Velocity::from(velocity),
                attribute: Attribute::NoAttributeData,
            },
            tutti_midi1::channel_voice::Message::PolyphonicKeyPressure { note, pressure } => {
                Self::PolyPressure {
                    note,
                    value: ControlValue::from(pressure),
                }
            }
            tutti_midi1::channel_voice::Message::ControlChange { controller, value } => {
                if let Some(error) = IgnoredInMidi2Error::from_controller(controller) {
                    return Err(error);
                }
                Self::ControlChange {
                    controller,
                    value: ControlValue::from(value),
                }
            }
            tutti_midi1::channel_voice::Message::ProgramChange(program) => Self::ProgramChange {
                program,
                bank: None,
            },
            tutti_midi1::channel_voice::Message::ChannelPressure(pressure) => {
                Self::ChannelPressure(ControlValue::from(pressure))
            }
            tutti_midi1::channel_voice::Message::PitchBend(bend) => {
                Self::PitchBend(BendValue::from(bend))
            }
        })
    }
}

impl Message {
    /// Converts a MIDI 1.0 channel voice message to MIDI 2.0, leaving every other message
    /// unchanged.
    ///
    /// The address is kept, and the conversion is that of
    /// `crate::midi2::ChannelVoice::try_from`: a MIDI 1.0 Note On with velocity 0 becomes a
    /// Note Off. It looks at one message only, so a Control Change that is part of a Bank
    /// Select, Data Entry or RPN/NRPN sequence is refused; a
    /// [`Translator`] can convert those.
    ///
    /// # Errors
    ///
    /// Returns [`IgnoredInMidi2Error`] for a Control Change a MIDI 2.0 receiver ignores
    /// (Bank Select, Data Entry, the RPN and NRPN selects).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::channel_voice::{self, NoteNumber};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::midi2;
    /// use tutti_ump::Message;
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let off = Message::midi1(MidiChannel::MIN, channel_voice::Message::note_on(note, U7::MIN));
    /// assert!(matches!(
    ///     off.to_midi2(),
    ///     Ok(Message::Midi2ChannelVoice(_, midi2::ChannelVoice::NoteOff { .. }))
    /// ));
    /// ```
    #[inline]
    pub fn to_midi2(self) -> Result<Self, IgnoredInMidi2Error> {
        Ok(match self {
            Self::Midi1ChannelVoice(address, voice) => {
                Self::Midi2ChannelVoice(address, midi2::ChannelVoice::try_from(voice)?)
            }
            other => other,
        })
    }

    /// Returns the channel voice message in its MIDI 2.0 form, whichever protocol it was
    /// sent in, so you can match once on [`crate::midi2::ChannelVoice`] instead of writing
    /// the same arms for both.
    ///
    /// A MIDI 2.0 message is returned as it is. A MIDI 1.0 one is converted by
    /// `crate::midi2::ChannelVoice::try_from`, so its Note On at velocity 0 is a Note Off,
    /// while a MIDI 2.0 Note On at velocity 0 stays a Note On (M2-104 Appendix D.3.1).
    /// Returns `None` for every other message, and for a MIDI 1.0 Control Change that a
    /// MIDI 2.0 receiver ignores (Bank Select, Data Entry, the RPN and NRPN selects; the
    /// refusal of [`to_midi2`](Self::to_midi2)): a
    /// [`Translator`] assembles those into the messages
    /// they stand for.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::{Message, Ump};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    ///
    /// let on = Message::midi1(MidiChannel::MIN, tutti_ump::midi1::channel_voice::Message::note_on(NoteNumber::new(60).unwrap(), U7::new(64).unwrap()));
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

    /// Returns the MIDI 1.0 messages this message stands for, as the bytes of the wire, in
    /// the order to send them (M2-104 Appendix D.2).
    ///
    /// It keeps no state, so it fits an output that speaks MIDI 1.0 and nothing else.
    /// `extremes` is how a value that converts to the smallest or largest MIDI 1.0 value is
    /// written (D.1.5); [`Translation::Default`] is the Default Translation (M2-115
    /// section 3.4).
    ///
    /// - A MIDI 1.0 channel voice or System message is its own bytes.
    /// - A MIDI 2.0 Registered or Assignable Controller is four Control Changes
    ///   (D.2.3): CC 101 and CC 100 (Registered) or CC 99 and CC 98 (Assignable) select
    ///   the parameter, then Data Entry MSB (CC 6) and LSB (CC 38) carry the top 14 bits
    ///   of the 32-bit value. All four are sent for every message, even for the
    ///   parameter the previous one selected, and the selection is not cleared afterwards
    ///   (no RPN Null, CC 101 and CC 100 set to 127, follows). A
    ///   Registered Controller of index 0 to 31 downscales with rounding
    ///   (M2-115 sections 4.1 and 4.4), every other by the plain shift of section 3.4.
    /// - A MIDI 2.0 Note On or Note Off whose velocity has more than 7 bits is two
    ///   messages: a High Resolution Velocity Prefix (CC 88, CA-031) with the low 7 bits
    ///   of the top 14, then the note with the top 7 (D.2.1). The prefix is left out when
    ///   those low bits are 0, and when the velocity is what a 7-bit one scales up to, so
    ///   that a MIDI 1.0 velocity translated to MIDI 2.0 comes back as it was (D.1.2).
    ///   A [`Translator`] reads the prefix back.
    /// - A MIDI 2.0 Program Change with a bank is three messages: Bank Select
    ///   MSB (CC 0), Bank Select LSB (CC 32), then the Program Change
    ///   (D.2.4); without a bank, the Program Change alone.
    /// - Any other MIDI 2.0 channel voice message is one message of its own kind. A
    ///   Note On whose velocity translates to 0 is velocity 1, because a MIDI 1.0
    ///   Note On at velocity 0 is a Note Off (M2-104 section 7.4.2); the MIDI 2.0
    ///   attribute is not written, MIDI 1.0 having none.
    /// - A MIDI 2.0 Control Change of CC 0, 6, 32, 38 or 98 to 101 is refused: a MIDI
    ///   2.0 receiver ignores it (M2-104 section 7.4.6), and as MIDI 1.0 it would select
    ///   a bank or a parameter, or set one.
    /// - A message with no MIDI 1.0 form (a per-note controller, a relative
    ///   controller, per-note management, and every Utility, SysEx7, Data 128,
    ///   Flex and Stream message) is refused: a SysEx7 payload goes out through
    ///   [`frame`](crate::midi1::data_format::system_exclusive).
    ///
    /// At most four messages of three bytes each.
    ///
    /// # Errors
    ///
    /// Returns [`Untranslatable`], naming the kind of message that has no MIDI 1.0 form.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::translation::Translation;
    /// use tutti_ump::{Address, Message, Group};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::midi2::Bank;
    ///
    /// let to = Address { group: Group::MIN, channel: MidiChannel::new(5).unwrap() };
    /// let bank = Bank { msb: U7::new(3).unwrap(), lsb: U7::new(4).unwrap() };
    /// let program = tutti_ump::midi2::ChannelVoice::ProgramChange { program: U7::new(9).unwrap(), bank: Some(bank) };
    /// let sent: Vec<Vec<u8>> = Message::Midi2ChannelVoice(to, program)
    ///     .to_midi1(Translation::Default)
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
    /// use tutti_ump::translation::Translation;
    /// use tutti_ump::{Address, Message, Group};
    /// use tutti_ump::midi1::MidiChannel;
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::midi1::parameter_number::Rpn;
    ///
    /// let to = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// let bend_range = tutti_ump::midi2::ChannelVoice::RegisteredController {
    ///     controller: Rpn::PITCH_BEND_SENSITIVITY,
    ///     value: ControlValue::new(12 << 25),
    /// };
    /// let sent: Vec<Vec<u8>> = Message::Midi2ChannelVoice(to, bend_range)
    ///     .to_midi1(Translation::Default)
    ///     .unwrap()
    ///     .map(|bytes| bytes.as_slice().to_vec())
    ///     .collect();
    /// // CC 101, CC 100, CC 6 (12), CC 38 (0).
    /// assert_eq!(sent, [[0xB0, 101, 0], [0xB0, 100, 0], [0xB0, 6, 12], [0xB0, 38, 0]]);
    /// ```
    #[must_use = "the translation is the returned messages"]
    pub fn to_midi1(
        self,
        extremes: Translation,
    ) -> Result<impl Iterator<Item = tutti_midi1::data_format::Bytes>, Untranslatable> {
        let none = None;
        let slots = match self {
            Self::Midi1ChannelVoice(address, voice) => {
                [Some(voice.to_bytes(address.channel)), none, none, none]
            }
            Self::System(_, system) => [Some(system.to_bytes()), none, none, none],
            Self::Midi2ChannelVoice(address, voice) => extremes.voice(address, voice)?,
            Self::Utility(_) => return Err(Untranslatable::Utility),
            Self::SysEx7(..) => return Err(Untranslatable::SysEx7),
            Self::SysEx8(..) => return Err(Untranslatable::SysEx8),
            Self::MixedDataSet(..) => return Err(Untranslatable::MixedDataSet),
            Self::FlexData(..) => return Err(Untranslatable::FlexData),
            Self::Stream(_) => return Err(Untranslatable::Stream),
        };
        Ok(slots.into_iter().flatten())
    }
}

/// A Note On or Note Off, after the High Resolution Velocity Prefix (CC 88) of `prefix` if
/// it has one.
fn prefixed(
    channel: MidiChannel,
    prefix: Option<U7>,
    note: tutti_midi1::channel_voice::Message,
) -> [Option<tutti_midi1::data_format::Bytes>; 4] {
    let note = Some(note.to_bytes(channel));
    match prefix {
        Some(low) => {
            let prefix = tutti_midi1::channel_voice::Message::control_change(
                ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX,
                low,
            );
            [Some(prefix.to_bytes(channel)), note, None, None]
        }
        None => [note, None, None, None],
    }
}

/// One controller as D.2.3's four Control Changes: the two selects, then the
/// data's MSB and LSB.
fn parameter_control_changes(
    channel: MidiChannel,
    (msb_select, msb): (ControllerNumber, U7),
    (lsb_select, lsb): (ControllerNumber, U7),
    data: U14,
) -> [Option<tutti_midi1::data_format::Bytes>; 4] {
    let control_change = |controller, value| {
        Some(
            tutti_midi1::channel_voice::Message::control_change(controller, value)
                .to_bytes(channel),
        )
    };
    [
        control_change(msb_select, msb),
        control_change(lsb_select, lsb),
        control_change(ControllerNumber::DATA_ENTRY_MSB, data.msb()),
        control_change(ControllerNumber::DATA_ENTRY_LSB, data.lsb()),
    ]
}
