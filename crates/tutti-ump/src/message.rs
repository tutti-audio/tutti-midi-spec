//! The message catalogue: one value per defined M2-104 message, `Copy`, with
//! no lifetime.

use crate::flex;
use crate::mds;
use crate::midi2;
use crate::stream::Stream;
use crate::utility::Utility;
use crate::{Address, Form, MidiGroup, Ump};
use crate::{sysex7, sysex8};
use tutti_midi1::system::System;

/// One UMP, decoded.
///
/// `Midi1` and `Midi2` are different message types on the wire and stay
/// different here. Utility and Stream messages have no group (M2-104 §2.1.2),
/// so they carry none.
///
/// Exhaustive on purpose, as [`tutti_midi1::channel_voice::ChannelVoice`] and [`crate::midi2::ChannelVoice`] are: the wire format
/// closes the set of message types, and [`Unknown`] carries a packet no
/// revision defined (or this crate cannot frame), so a later revision is not a
/// new variant. A consumer that matches on it, and on the voice messages, is
/// made to decide what a new message means when one is added here.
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
    MixedData(MidiGroup, mds::Packet),
    /// Message type `0xD`.
    FlexData(MidiGroup, flex::Data),
    /// Message type `0xF`.
    Stream(Stream),
}

/// A packet no definition covers: a reserved message type, a defined type
/// with an undefined status, or a defined message with a reserved value in a
/// field. The words are kept, so a later revision's message can be forwarded
/// unchanged.
///
/// It implements [`Error`](core::error::Error), as the `Err` of
/// [`Ump::decode`], but it is not named `...Error`: it is a packet to forward,
/// not a failure of the caller's.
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
    /// The message a MIDI 1.0 byte stream's reader yielded, on `group`: MIDI 1.0 has no group, so
    /// a stream is one cable and the group is a property of the port it came in on. A Channel
    /// Voice message is message type `0x2`, a System message type `0x1`, and a run of System
    /// Exclusive bytes a SysEx7 packet (type `0x3`) that begins, continues or ends its message as
    /// the run does.
    ///
    /// ```
    /// use tutti_midi1::wire::Parser;
    /// use tutti_ump::{Message, MidiGroup};
    ///
    /// let mut parser = Parser::new();
    /// let group = MidiGroup::new(2).unwrap();
    /// let note_on: Vec<Message> = parser
    ///     .push_all(&[0x90, 60, 100])
    ///     .map(|message| Message::from_midi1(group, message))
    ///     .collect();
    /// assert!(matches!(note_on[..], [Message::Midi1ChannelVoice(address, _)] if address.group == group));
    /// ```
    #[must_use]
    pub fn from_midi1(group: MidiGroup, message: tutti_midi1::Message) -> Self {
        match message {
            tutti_midi1::Message::ChannelVoice(channel, voice) => {
                Self::Midi1ChannelVoice(Address { group, channel }, voice)
            }
            tutti_midi1::Message::System(system) => Self::System(group, system),
            tutti_midi1::Message::SysEx(chunk) => {
                let form = match (chunk.begins(), chunk.ends()) {
                    (true, true) => Form::Complete,
                    (true, false) => Form::Start,
                    (false, false) => Form::Continue,
                    (false, true) => Form::End,
                };
                Self::SysEx7(group, sysex7::Packet::of_chunk(form, chunk.bytes()))
            }
        }
    }

    /// A MIDI 1.0 channel voice message (message type `0x2`) at `address`;
    /// a bare [`MidiChannel`](tutti_midi1::MidiChannel) addresses the first Group.
    ///
    /// ```
    /// use tutti_ump::Message;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let note = Message::midi1(MidiChannel::MIN, tutti_midi1::channel_voice::ChannelVoice::note_on(NoteNumber::new(60).unwrap(), U7::new(100).unwrap()));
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
    /// a bare [`MidiChannel`](tutti_midi1::MidiChannel) addresses the first Group. A 7-bit value reaches
    /// a MIDI 2.0 field through M2-115's scaling, not by a shift.
    ///
    /// ```
    /// use tutti_ump::{Address, Message, MidiGroup};
    /// use tutti_midi1::MidiChannel;
    /// use tutti_ump::{channel_voice::BendValue, channel_voice::NoteVelocity};
    /// use tutti_midi1::channel_voice::NoteNumber;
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
