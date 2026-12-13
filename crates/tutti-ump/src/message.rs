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
    /// Returns the channel and note that this message turns on, or `None` if it is not a
    /// Note On. A note is named by its Group, Channel and Note Number whichever protocol
    /// carries it. A MIDI 1.0 Note On with velocity 0 is a Note Off, so it returns `None`;
    /// a MIDI 2.0 Note On with velocity 0 is still a Note On. See
    /// [`midi1::channel_voice::ChannelVoice::started_note`](tutti_midi1::channel_voice::ChannelVoice::started_note)
    /// and [`midi2::ChannelVoice::started_note`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::channel_voice::{ChannelVoice, NoteNumber};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::Message;
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let on = Message::midi1(MidiChannel::MIN, ChannelVoice::note_on(note, U7::new(100).unwrap()));
    /// let silent = Message::midi1(MidiChannel::MIN, ChannelVoice::note_on(note, U7::new(0).unwrap()));
    /// assert_eq!(on.started_note().map(|(_, n)| n), Some(note));
    /// assert_eq!(silent.started_note(), None);
    /// ```
    #[must_use]
    pub const fn started_note(&self) -> Option<(Address, NoteNumber)> {
        match *self {
            Self::Midi1ChannelVoice(address, voice) => match voice.started_note() {
                Some(note) => Some((address, note)),
                None => None,
            },
            Self::Midi2ChannelVoice(address, voice) => match voice.started_note() {
                Some(note) => Some((address, note)),
                None => None,
            },
            _ => None,
        }
    }

    /// Returns the channel and note that this message turns off, or `None` if it is not a
    /// Note Off. A MIDI 1.0 Note On with velocity 0 counts as a Note Off; a MIDI 2.0 one
    /// does not (see [`started_note`](Self::started_note)). [`Ump::is_note_off`] reads the same fact
    /// from a packet.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::channel_voice::{ChannelVoice, NoteNumber};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::Message;
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let silent = Message::midi1(MidiChannel::MIN, ChannelVoice::note_on(note, U7::new(0).unwrap()));
    /// assert_eq!(silent.ended_note().map(|(_, n)| n), Some(note));
    /// ```
    #[must_use]
    pub const fn ended_note(&self) -> Option<(Address, NoteNumber)> {
        match *self {
            Self::Midi1ChannelVoice(address, voice) => match voice.ended_note() {
                Some(note) => Some((address, note)),
                None => None,
            },
            Self::Midi2ChannelVoice(address, voice) => match voice.ended_note() {
                Some(note) => Some((address, note)),
                None => None,
            },
            _ => None,
        }
    }

    /// Returns what this message changes about its channel (a controller value, the
    /// program, pitch bend, ...), or `None` for a message that is not a channel voice
    /// message or changes no channel state. See
    /// [`tutti_midi1::channel_voice::ChannelVoice::effect`] and [`midi2::ChannelVoice::effect`].
    #[must_use]
    pub fn effect(&self) -> Option<ChannelEffect> {
        match *self {
            Self::Midi1ChannelVoice(_, voice) => voice.effect(),
            Self::Midi2ChannelVoice(_, voice) => voice.effect(),
            _ => None,
        }
    }

    /// Returns the message type this message is carried under (M2-104 Table 4): the
    /// type of the packet [`Ump::from`] writes for it.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::channel_voice::{ChannelVoice, NoteNumber};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::{Message, MessageType};
    ///
    /// let note = Message::midi1(
    ///     MidiChannel::MIN,
    ///     ChannelVoice::note_on(NoteNumber::new(60).unwrap(), U7::new(100).unwrap()),
    /// );
    /// assert_eq!(note.message_type(), MessageType::Midi1ChannelVoice);
    /// ```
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

    /// Creates a MIDI 1.0 channel voice message (message type `0x2`) at `address`;
    /// a bare [`MidiChannel`](crate::midi1::MidiChannel) addresses the first Group.
    ///
    /// ```
    /// use tutti_ump::Message;
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    ///
    /// let note = Message::midi1(MidiChannel::MIN, tutti_ump::midi1::channel_voice::ChannelVoice::note_on(NoteNumber::new(60).unwrap(), U7::new(100).unwrap()));
    /// assert_eq!(tutti_ump::Ump::from(note).words()[0] >> 28, 2);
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
