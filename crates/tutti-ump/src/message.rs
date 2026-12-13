//! The message catalogue: one value per defined M2-104 message, `Copy`, with
//! no lifetime.

use crate::flex;
use crate::midi2;
use crate::mixed_data_set;
use crate::stream::Stream;
use crate::utility::Utility;
use crate::{Address, MessageType, MidiGroup, Ump};
use crate::{sysex7, sysex8};
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::controller::ChannelEffect;
use tutti_midi1::system::System;

/// A decoded Universal MIDI Packet: one variant for each message type of the
/// specification.
///
/// A MIDI 1.0 channel voice message and a MIDI 2.0 one are different variants,
/// because they are different message types on the wire; [`Message::channel_voice`]
/// gives both as the MIDI 2.0 form. Utility and UMP Stream messages have no Group
/// (M2-104 section 2.1.2), so their variants carry none.
///
/// This enum is exhaustive, as are [`crate::midi1::channel_voice::ChannelVoice`]
/// and [`crate::midi2::ChannelVoice`]: the packet format has a fixed set of
/// message types, and a packet this crate does not know is [`Unknown`], so a
/// match needs no wildcard arm for future revisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Message {
    /// Message type `0x0`.
    Utility(Utility),
    /// Message type `0x1`.
    System(MidiGroup, System),
    /// Message type `0x2`.
    Midi1ChannelVoice(Address, tutti_midi1::channel_voice::ChannelVoice),
    /// Message type `0x3`: one System Exclusive packet.
    SysEx7(MidiGroup, sysex7::Packet),
    /// Message type `0x4`.
    Midi2ChannelVoice(Address, midi2::ChannelVoice),
    /// Message type `0x5`: a System Exclusive 8 packet (section 7.8).
    SysEx8(MidiGroup, sysex8::Packet),
    /// Message type `0x5`: a Mixed Data Set packet (section 7.9).
    MixedData(MidiGroup, mixed_data_set::Packet),
    /// Message type `0xD`.
    FlexData(MidiGroup, flex::Data),
    /// Message type `0xF`.
    Stream(Stream),
}

/// A packet that [`Ump::decode`] cannot read as a message, with its words kept.
///
/// It is returned for a reserved message type, an undefined status or opcode,
/// or a packet that cannot be framed (see [`Ump::decode`]). A reserved value in
/// an enumerated field is not `Unknown`: it decodes, keeping the value. Pass an
/// `Unknown` on unchanged rather than drop it, so a message from a later
/// revision of the specification is forwarded intact. It implements
/// [`Error`](core::error::Error) so that it works with `?`, but it is not a
/// failure of your program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no defined message in the packet {}", .0)]
pub struct Unknown(pub(crate) Ump);

impl Unknown {
    /// The packet that is no message, to forward unchanged.
    #[must_use]
    pub const fn ump(self) -> Ump {
        self.0
    }
}

// ---- Constructors ----------------------------------------------------------

impl Message {
    /// The Channel and note a Channel Voice message of either protocol starts, or `None` for
    /// any other message: a note is named by its Group, Channel and Note Number whichever
    /// protocol carries it (M2-104 Appendix D.3 translates the two field for field). See
    /// [`midi1::channel_voice::ChannelVoice::starts`](tutti_midi1::channel_voice::ChannelVoice::starts)
    /// and [`midi2::ChannelVoice::starts`] for what starts one in each.
    #[must_use]
    pub const fn starts(&self) -> Option<(Address, NoteNumber)> {
        match *self {
            Self::Midi1ChannelVoice(address, voice) => match voice.starts() {
                Some(note) => Some((address, note)),
                None => None,
            },
            Self::Midi2ChannelVoice(address, voice) => match voice.starts() {
                Some(note) => Some((address, note)),
                None => None,
            },
            _ => None,
        }
    }

    /// The Channel and note a Channel Voice message of either protocol ends, or `None` for any
    /// other message. A MIDI 1.0 Note On at velocity 0 ends its note and a MIDI 2.0 one starts
    /// it (see [`starts`](Self::starts)); [`Ump::is_note_off`] reads the same fact off a
    /// packet.
    #[must_use]
    pub const fn ends(&self) -> Option<(Address, NoteNumber)> {
        match *self {
            Self::Midi1ChannelVoice(address, voice) => match voice.ends() {
                Some(note) => Some((address, note)),
                None => None,
            },
            Self::Midi2ChannelVoice(address, voice) => match voice.ends() {
                Some(note) => Some((address, note)),
                None => None,
            },
            _ => None,
        }
    }

    /// What a Channel Voice message of either protocol does to its channel's state, or `None`
    /// when it is no channel state or is no Channel Voice message (see
    /// [`tutti_midi1::channel_voice::ChannelVoice::effect`] and [`midi2::ChannelVoice::effect`]).
    #[must_use]
    pub fn effect(&self) -> Option<ChannelEffect> {
        match *self {
            Self::Midi1ChannelVoice(_, voice) => voice.effect(),
            Self::Midi2ChannelVoice(_, voice) => voice.effect(),
            _ => None,
        }
    }

    /// The message type nibble this message is carried under (M2-104 Table 4): the type of the
    /// packet [`Ump::from`] writes for it.
    #[must_use]
    pub const fn message_type(&self) -> MessageType {
        match self {
            Self::Utility(_) => MessageType::Utility,
            Self::System(..) => MessageType::System,
            Self::Midi1ChannelVoice(..) => MessageType::Midi1ChannelVoice,
            Self::SysEx7(..) => MessageType::SysEx7,
            Self::Midi2ChannelVoice(..) => MessageType::Midi2ChannelVoice,
            Self::SysEx8(..) | Self::MixedData(..) => MessageType::Data128,
            Self::FlexData(..) => MessageType::FlexData,
            Self::Stream(_) => MessageType::Stream,
        }
    }

    /// A MIDI 1.0 channel voice message (message type `0x2`) at `address`;
    /// a bare [`MidiChannel`](crate::midi1::MidiChannel) addresses the first Group.
    ///
    /// ```
    /// use tutti_ump::Message;
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    ///
    /// let note = Message::midi1(MidiChannel::MIN, tutti_ump::midi1::channel_voice::ChannelVoice::note_on(NoteNumber::new(60).unwrap(), U7::new(100).unwrap()));
    /// # let _ = note;
    /// ```
    #[inline]
    #[must_use]
    pub fn midi1(
        address: impl Into<Address>,
        voice: tutti_midi1::channel_voice::ChannelVoice,
    ) -> Self {
        Self::Midi1ChannelVoice(address.into(), voice)
    }

    /// A MIDI 2.0 channel voice message (message type `0x4`) at `address`;
    /// a bare [`MidiChannel`](crate::midi1::MidiChannel) addresses the first Group. A 7-bit value reaches
    /// a MIDI 2.0 field through M2-115's scaling, not by a shift.
    ///
    /// ```
    /// use tutti_ump::{Address, Message, MidiGroup};
    /// use tutti_ump::midi1::MidiChannel;
    /// use tutti_ump::{channel_voice::BendValue, channel_voice::NoteVelocity};
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    ///
    /// let channel = MidiChannel::new(3).unwrap();
    /// let note = Message::midi2(
    ///     channel,
    ///     tutti_ump::midi2::ChannelVoice::note_on(NoteNumber::new(60).unwrap(), NoteVelocity::new(0xC000)),
    /// );
    /// let bend = Message::midi2(
    ///     Address { group: MidiGroup::new(2).unwrap(), channel },
    ///     tutti_ump::midi2::ChannelVoice::PitchBend(BendValue::CENTER),
    /// );
    /// # let _ = (note, bend);
    /// ```
    #[inline]
    #[must_use]
    pub fn midi2(address: impl Into<Address>, voice: midi2::ChannelVoice) -> Self {
        Self::Midi2ChannelVoice(address.into(), voice)
    }
}
