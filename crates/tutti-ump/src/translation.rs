//! Converting messages between MIDI 1.0 and MIDI 2.0.
//!
//! MIDI 1.0 numbers run from 0 to 127, and MIDI 2.0 ones are far wider. An old instrument and a
//! new computer need the two translated. The rules are M2-104 Appendix D and M2-115 section 3.
//!
//! - [`Message::to_midi1`](crate::Message::to_midi1) goes to MIDI 1.0 (D.2).
//! - [`Message::to_midi2`](crate::Message::to_midi2) goes to MIDI 2.0, one message at a time
//!   (D.3).
//! - [`Translator`] goes to MIDI 2.0 over a stream, joining messages that belong together.
//! - [`Translation`] chooses how the lowest and highest values convert (D.1.5).
//!
//! A MIDI 1.0 note converted to MIDI 2.0 and back:
//!
//! ```
//! use tutti_ump::midi1::channel_voice::{self, NoteNumber};
//! use tutti_ump::midi1::{MidiChannel, U7};
//! use tutti_ump::translation::Translation;
//! use tutti_ump::Message;
//!
//! let note = NoteNumber::new(60).unwrap();
//! let press = channel_voice::Message::note_on(note, U7::new(100).unwrap());
//! let old = Message::midi1(MidiChannel::MIN, press);
//!
//! let new = old.to_midi2().unwrap();
//! let back: Vec<_> = new.to_midi1(Translation::Default).unwrap().collect();
//! assert_eq!(back.len(), 1);
//! assert_eq!(back[0].as_slice(), [0x90, 60, 100]);
//! ```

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

/// The error of [`Message::to_midi1`] for a message MIDI 1.0 cannot express.
///
/// MIDI 1.0 has no knobs for a single note, for example. Each variant names the kind of message,
/// as M2-104 Appendix D.2 groups them.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::channel_voice::NoteNumber;
/// use tutti_ump::midi1::MidiChannel;
/// use tutti_ump::midi2::{BendValue, ChannelVoice};
/// use tutti_ump::translation::{Translation, Untranslatable};
/// use tutti_ump::Message;
///
/// let note = NoteNumber::new(60).unwrap();
/// let bend = ChannelVoice::PerNotePitchBend { note, value: BendValue::MAX };
/// let result = Message::midi2(MidiChannel::MIN, bend).to_midi1(Translation::Default);
/// assert_eq!(result.err(), Some(Untranslatable::PerNote));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Untranslatable {
    /// A knob or bend for one note (D.2.8): MIDI 1.0 has none.
    #[error("a per-note controller or bend has no MIDI 1.0 message")]
    PerNote,
    /// A relative change to a setting (D.2.8): MIDI 1.0 has no translation.
    #[error("a relative registered or assignable controller has no MIDI 1.0 message")]
    Relative,
    /// Per-Note Management: MIDI 1.0 has no per-note state.
    #[error("per-note management has no MIDI 1.0 message")]
    PerNoteManagement,
    /// A Control Change of controller 0, 6, 32, 38 or 98 to 101
    /// ([`is_ignored_by_midi2_receivers`]).
    ///
    /// A MIDI 2.0 receiver ignores it (M2-104 section 7.4.6), so it is not the MIDI 1.0 controller
    /// of that number. Bank Select and the settings come from Program Change and the Registered and
    /// Assignable Controllers (D.2.3, D.2.4).
    #[error("a Control Change a MIDI 2.0 receiver ignores has no MIDI 1.0 message")]
    Ignored(#[source] IgnoredInMidi2Error),
    /// A Utility message, which exists only in the packet format (D.2.9).
    #[error("a Utility message has no MIDI 1.0 message")]
    Utility,
    /// A System Exclusive 7 packet, one piece of a longer message.
    ///
    /// MIDI 1.0 sends the whole message between `0xF0` and `0xF7`, which
    /// [`frame`](crate::midi1::data_format::system_exclusive) writes.
    #[error("a System Exclusive 7 packet is part of a message that frame writes")]
    SysEx7,
    /// A System Exclusive 8 packet (D.2.9).
    #[error("a System Exclusive 8 packet has no MIDI 1.0 message")]
    SysEx8,
    /// A Mixed Data Set packet (D.2.9).
    #[error("a Mixed Data Set packet has no MIDI 1.0 message")]
    MixedDataSet,
    /// A Flex Data message, such as a tempo or lyrics: MIDI 1.0 has no equivalent.
    #[error("a Flex Data message has no MIDI 1.0 message")]
    FlexData,
    /// A UMP Stream message, which is about the connection itself.
    #[error("a UMP Stream message has no MIDI 1.0 message")]
    Stream,
}

/// The error for a MIDI 1.0 Control Change that means nothing on its own.
///
/// Bank Select, Data Entry and the parameter selects only make sense in a sequence: a Program
/// Change with its bank, or a setting with its value. Use a [`Translator`], which follows the
/// sequence.
///
/// A MIDI 2.0 receiver ignores these numbers (M2-104 section 7.4.6, see
/// [`is_ignored_by_midi2_receivers`]), and Appendix D.3.3 says they do not translate alone. Each
/// variant carries the refused controller.
///
/// # Examples
///
/// A lone Data Entry cannot be converted:
///
/// ```
/// use tutti_ump::midi1::control_change::ControllerNumber;
/// use tutti_ump::translation::IgnoredInMidi2Error;
///
/// let data = ControllerNumber::DATA_ENTRY_MSB;
/// let error = IgnoredInMidi2Error::from_controller(data).unwrap();
/// assert_eq!(error, IgnoredInMidi2Error::DataEntry(data));
/// assert_eq!(error.controller(), data);
/// assert_eq!(IgnoredInMidi2Error::from_controller(ControllerNumber::PAN), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum IgnoredInMidi2Error {
    /// Bank Select, controller 0 or 32: a Program Change carries the bank.
    #[error("Control Change {} (Bank Select) is ignored by a MIDI 2.0 Protocol receiver", .0.get())]
    BankSelect(ControllerNumber),
    /// Data Entry, controller 6 or 38: part of a Registered or Assignable Controller.
    #[error("Control Change {} (Data Entry) is ignored by a MIDI 2.0 Protocol receiver", .0.get())]
    DataEntry(ControllerNumber),
    /// A Registered Parameter Number select, controller 101 or 100.
    #[error("Control Change {} (RPN select) is ignored by a MIDI 2.0 Protocol receiver", .0.get())]
    Rpn(ControllerNumber),
    /// A Non-Registered Parameter Number select, controller 99 or 98.
    #[error("Control Change {} (NRPN select) is ignored by a MIDI 2.0 Protocol receiver", .0.get())]
    Nrpn(ControllerNumber),
}

impl IgnoredInMidi2Error {
    /// Returns why a MIDI 2.0 receiver ignores `controller`, or `None` for one it takes
    /// (M2-104 section 7.4.6).
    ///
    /// # Examples
    ///
    /// See the example on [`IgnoredInMidi2Error`].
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

    /// Returns the refused controller.
    ///
    /// See the example on [`IgnoredInMidi2Error`].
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

/// Returns `true` if a MIDI 2.0 receiver ignores Control Changes for `controller`.
///
/// These are Bank Select (0 and 32), Data Entry (6 and 38) and the parameter selects (98 to
/// 101). They have messages of their own in MIDI 2.0: Program Change, Registered Controller and
/// Assignable Controller (M2-104 section 7.4.6, Implementation Recommendations).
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

/// How to convert the lowest and highest MIDI 2.0 values to MIDI 1.0 (the *Translation Mode*).
///
/// Some MIDI 1.0 devices give the values 0 and 127 (or the 14-bit ends) a meaning of their own
/// (M2-104 D.1.5). This chooses whether a value near an end may turn into it.
///
/// Going to MIDI 2.0 needs no such choice. A MIDI 1.0 value above 0 stays above 0, and one below
/// the maximum stays below it (M2-115 section 3.1).
///
/// # Examples
///
/// A value just above zero, converted both ways:
///
/// ```
/// use tutti_ump::midi2::ControlValue;
/// use tutti_ump::translation::Translation;
///
/// let barely = ControlValue::new(1);
/// assert_eq!(Translation::Default.assignable(barely).get(), 0);
/// assert_eq!(Translation::SpecialConsiderations.assignable(barely).get(), 1);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Translation {
    /// Drops the low bits: the Default Translation (M2-115 section 3.4).
    ///
    /// A value just above the minimum can become 0, and one just below the maximum can become the
    /// maximum. A Note On velocity never becomes 0, in either mode (D.2.1).
    #[default]
    Default,
    /// Never produces the minimum or maximum unless the MIDI 2.0 value was exactly that.
    ///
    /// A value above the minimum becomes at least 1, and one below the maximum becomes at most the
    /// maximum less 1. This covers velocity, pressure, Control Change, Pitch Bend and the data of a
    /// Registered or Assignable Controller that is scaled from a middle.
    ///
    /// It does not apply to Registered Controllers 0 to 31, which M2-115 section 4.1 zero-extends.
    /// Those are fixed-point numbers or pairs of fields, and convert as in
    /// [`Default`](Self::Default). M2-104 D.1.5 says "some properties" and names none.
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

    /// Converts the 32-bit data of Registered Controller `index` to MIDI 1.0's 14 bits.
    ///
    /// It undoes [`ControlValue::from_registered`]. For an index of 0 to 31 the data is rounded
    /// (M2-115 section 4.4.1). Any other converts as [`assignable`](Self::assignable) does.
    ///
    /// # Examples
    ///
    /// Index 0 is the pitch wheel's range, here 12 semitones:
    ///
    /// ```
    /// use tutti_ump::translation::Translation;
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::midi1::U7;
    ///
    /// let data = Translation::Default.registered(U7::MIN, ControlValue::new(12 << 25));
    /// assert_eq!((data.msb().get(), data.lsb().get()), (12, 0));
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

    /// Converts the 32-bit data of a device-specific setting to 14 bits.
    ///
    /// Also used for a Registered Controller that is scaled from its middle. The result is the top
    /// 14 bits, as [`BendValue::to_u14`] gives, with this mode applied.
    ///
    /// # Examples
    ///
    /// See the example on [`Translation`].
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

    /// The MIDI 1.0 messages of the MIDI 2.0 `voice` on `address`, with this mode's extremes
    /// (D.1.5): one for a plain voice message, two for a Note On or Off with a velocity prefix,
    /// three for a Program Change with a bank, four for a Registered or Assignable Controller
    /// (D.2.3).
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

/// Converts one MIDI 1.0 note or knob message to its MIDI 2.0 form.
///
/// Values are scaled up so that 0 stays 0, 64 becomes the middle and 127 the maximum (M2-115
/// section 3). A Note On at velocity 0 becomes a Note Off with release velocity `0x8000`
/// (M2-104 D.3.1), and a Program Change has no bank.
///
/// # Errors
///
/// Returns [`IgnoredInMidi2Error`] for a Control Change that a MIDI 2.0 receiver ignores
/// ([`is_ignored_by_midi2_receivers`]). A sequence of those is a bank or a setting, which only a
/// [`Translator`] builds (M2-104 D.3.3).
///
/// # Examples
///
/// The top of the volume range stays the top:
///
/// ```
/// use tutti_ump::midi2::{ChannelVoice, ControlValue};
/// use tutti_ump::midi1::{channel_voice, control_change::ControllerNumber, U7};
///
/// let cc = ControllerNumber::CHANNEL_VOLUME;
/// let volume = channel_voice::Message::control_change(cc, U7::new(127).unwrap());
/// assert_eq!(
///     ChannelVoice::try_from(volume),
///     Ok(ChannelVoice::control_change(cc, ControlValue::MAX)),
/// );
/// ```
///
/// A silent Note On is a Note Off:
///
/// ```
/// use tutti_ump::midi2::{ChannelVoice, Velocity};
/// use tutti_ump::midi1::{channel_voice::{self, NoteNumber}, U7};
///
/// let note = NoteNumber::new(60).unwrap();
/// let silent = channel_voice::Message::note_on(note, U7::MIN);
/// let Ok(ChannelVoice::NoteOff { velocity, .. }) = ChannelVoice::try_from(silent) else {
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
    /// Converts a MIDI 1.0 note or knob message to MIDI 2.0, leaving every other message as it is.
    ///
    /// The address is kept, and the conversion is that of `crate::midi2::ChannelVoice::try_from`.
    /// It sees one message only. So a Control Change that belongs to a Bank Select, Data Entry or
    /// parameter sequence is refused. A [`Translator`] converts those.
    ///
    /// # Errors
    ///
    /// Returns [`IgnoredInMidi2Error`] for a Control Change a MIDI 2.0 receiver ignores.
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

    /// Returns the note or knob message in its MIDI 2.0 form, whichever protocol sent it.
    ///
    /// Use it to write one `match` for both. A MIDI 1.0 Note On at velocity 0 comes out as a Note
    /// Off, while a MIDI 2.0 one stays a Note On (M2-104 Appendix D.3.1).
    ///
    /// Returns `None` for every other message. That includes a MIDI 1.0 Control Change that a MIDI
    /// 2.0 receiver ignores, which a [`Translator`] assembles instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Message;
    /// use tutti_ump::midi1::{channel_voice::{self, NoteNumber}, MidiChannel, U7};
    /// use tutti_ump::midi2::ChannelVoice;
    ///
    /// let press = channel_voice::Message::note_on(NoteNumber::new(60).unwrap(), U7::new(64).unwrap());
    /// let on = Message::midi1(MidiChannel::MIN, press);
    /// let Some((_, ChannelVoice::NoteOn { velocity, .. })) = on.channel_voice() else {
    ///     unreachable!()
    /// };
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

    /// Returns the MIDI 1.0 bytes this message stands for, in the order to send them (M2-104
    /// Appendix D.2).
    ///
    /// It keeps no state, so it suits an output that speaks only MIDI 1.0. `extremes` says how the
    /// lowest and highest values convert (see [`Translation`]). At most four messages of three
    /// bytes each come out.
    ///
    /// # What comes out
    ///
    /// - A MIDI 1.0 or System message is its own bytes.
    /// - A MIDI 2.0 Note On or Off with more than 7 bits of velocity is two messages: a High
    ///   Resolution Velocity Prefix (CC 88, CA-031), then the note (D.2.1).
    /// - A Program Change with a bank is Bank Select MSB (CC 0), Bank Select LSB (CC 32), then the
    ///   Program Change (D.2.4).
    /// - A Registered or Assignable Controller is four Control Changes (D.2.3), described below.
    /// - Any other note or knob message is one message.
    ///
    /// # Velocity
    ///
    /// The prefix carries the low 7 bits of the top 14, and the note the top 7. The prefix is left
    /// out when those low bits are 0. It is also left out when the velocity is one a 7-bit value
    /// scales up to, so that such a value comes back unchanged (D.1.2). A [`Translator`] reads the
    /// prefix back.
    ///
    /// A Note On that would get velocity 0 gets 1, since a MIDI 1.0 Note On at 0 is a Note Off
    /// (M2-104 section 7.4.2). The attribute is not written, MIDI 1.0 having none.
    ///
    /// # Registered and Assignable Controllers
    ///
    /// CC 101 and 100 (Registered) or CC 99 and 98 (Assignable) select the setting. Then Data Entry
    /// MSB (CC 6) and LSB (CC 38) carry the top 14 bits of the value.
    ///
    /// All four are sent for every message, even for the setting the previous one selected. The
    /// selection is not cleared afterwards: no RPN Null (CC 101 and 100 set to 127) follows.
    ///
    /// A Registered Controller of index 0 to 31 is rounded (M2-115 sections 4.1 and 4.4). Every
    /// other one drops the low bits (section 3.4).
    ///
    /// # Errors
    ///
    /// Returns [`Untranslatable`], naming the kind of message. A MIDI 2.0 Control Change of CC 0,
    /// 6, 32, 38 or 98 to 101 is refused, because as MIDI 1.0 it would select a bank or a setting
    /// (M2-104 section 7.4.6). So are per-note and relative controllers, per-note management, and
    /// every Utility, SysEx7, Data 128, Flex and Stream message. A SysEx7 payload goes out through
    /// [`frame`](crate::midi1::data_format::system_exclusive).
    ///
    /// # Examples
    ///
    /// A program from a bank is three messages:
    ///
    /// ```
    /// use tutti_ump::translation::Translation;
    /// use tutti_ump::{Address, Message, Group};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::midi2::{Bank, ChannelVoice};
    ///
    /// let to = Address { group: Group::MIN, channel: MidiChannel::new(5).unwrap() };
    /// let bank = Bank { msb: U7::new(3).unwrap(), lsb: U7::new(4).unwrap() };
    /// let program = ChannelVoice::ProgramChange { program: U7::new(9).unwrap(), bank: Some(bank) };
    /// let sent: Vec<Vec<u8>> = Message::Midi2ChannelVoice(to, program)
    ///     .to_midi1(Translation::Default)
    ///     .unwrap()
    ///     .map(|bytes| bytes.as_slice().to_vec())
    ///     .collect();
    /// assert_eq!(sent, [vec![0xB5, 0, 3], vec![0xB5, 32, 4], vec![0xC5, 9]]);
    /// ```
    ///
    /// Setting the pitch wheel's range to 12 semitones (setting 0 of bank 0):
    ///
    /// ```
    /// use tutti_ump::translation::Translation;
    /// use tutti_ump::{Address, Message, Group};
    /// use tutti_ump::midi1::MidiChannel;
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// use tutti_ump::midi1::parameter_number::Rpn;
    ///
    /// let to = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// let bend_range = ChannelVoice::RegisteredController {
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
