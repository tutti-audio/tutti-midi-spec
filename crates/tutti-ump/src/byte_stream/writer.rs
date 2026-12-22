//! The writer of a MIDI 1.0 byte stream from UMPs.

use alloc::boxed::Box;

use tutti_midi1::data_format::{Bytes, system_exclusive};
use tutti_midi1::{MidiChannel, channel_voice, system};
use tutti_units::Losses;

use crate::assembler::Step;
use crate::sysex7::{Assembler, Payload};
use crate::utility::Utility;
use crate::{Message, MessageType, Ump};

impl Ump {
    /// Whether this packet has a form on a MIDI 1.0 byte stream (M2-104 section 6.2): a System
    /// (type `0x1`), MIDI 1.0 Channel Voice (`0x2`) or SysEx7 (`0x3`) packet, or the Utility NOOP,
    /// which is no bytes. The other types are not translated to one. Apart from the NOOP only the
    /// type is read, so a packet of these that does not decode is `true`.
    #[must_use]
    pub fn has_byte_stream_form(self) -> bool {
        match self.message_type() {
            MessageType::System | MessageType::Midi1ChannelVoice | MessageType::SysEx7 => true,
            MessageType::Utility => matches!(self.decode(), Ok(Message::Utility(Utility::Noop))),
            _ => false,
        }
    }
}

/// What a UMP is on a MIDI 1.0 byte stream: see [`Writer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wire<'a> {
    /// A MIDI 1.0 Channel Voice message and its channel.
    ChannelVoice(MidiChannel, channel_voice::Message),
    /// A System Common or System Real Time message.
    System(system::Message),
    /// A System Exclusive message, joined from its SysEx7 packets: what is between `0xF0` and
    /// `0xF7`.
    SysEx(Payload<'a>),
    /// Nothing to send: a Utility NOOP, a packet of a System Exclusive message that is not yet
    /// whole or was dropped, or a packet with no form on a byte stream.
    Nothing,
}

impl<'a> Wire<'a> {
    /// The bytes on the wire, a status byte with each message and `0xF0` and `0xF7` around a System
    /// Exclusive one. Running status is not used.
    pub fn bytes(self) -> impl Iterator<Item = u8> + 'a {
        let (short, sysex) = match self {
            Self::ChannelVoice(channel, message) => (Some(message.to_bytes(channel)), None),
            Self::System(message) => (Some(message.to_bytes()), None),
            Self::SysEx(payload) => (None, Some(system_exclusive(payload.bytes()))),
            Self::Nothing => (None, None),
        };
        let short = short
            .into_iter()
            .flat_map(|bytes: Bytes| bytes.padded().into_iter().take(bytes.as_slice().len()));
        short.chain(sysex.into_iter().flatten())
    }
}

/// UMPs into what a MIDI 1.0 byte stream carries (M2-104 section 6.2), joining SysEx7 packets into
/// one message: the inverse of [`Reader`](super::Reader).
///
/// The Group of a packet is not used, since a byte stream has none, except that a System Exclusive
/// message is joined within its Group and one is open at a time. Nothing is translated from MIDI
/// 2.0 ([`Ump::has_byte_stream_form`] says what has a form here;
/// [`translation`](crate::translation) makes one). It allocates once, when it is made.
///
/// ```
/// use tutti_ump::Ump;
/// use tutti_ump::byte_stream::{Wire, Writer};
///
/// let mut writer = Writer::new(128);
/// let note_on = Ump::masked([0x2091_3C64, 0, 0, 0]);
/// assert!(writer.push(note_on).bytes().eq([0x91, 0x3C, 0x64]));
/// let sysex = Ump::masked([0x3002_7E09, 0, 0, 0]);
/// assert!(writer.push(sysex).bytes().eq([0xF0, 0x7E, 0x09, 0xF7]));
/// let midi2 = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
/// assert_eq!(writer.push(midi2), Wire::Nothing);
/// ```
#[derive(Debug)]
pub struct Writer {
    assembler: Assembler<Box<[u8]>>,
}

impl Writer {
    /// A writer that joins System Exclusive messages of up to `sysex_capacity` bytes between their
    /// `0xF0` and `0xF7`. A longer one is dropped whole and counted in [`dropped`](Self::dropped).
    #[must_use]
    pub fn new(sysex_capacity: usize) -> Self {
        Self {
            assembler: Assembler::with_single_message(
                alloc::vec![0; sysex_capacity].into_boxed_slice(),
            ),
        }
    }

    /// Takes `ump` and returns what it is on the wire.
    pub fn push(&mut self, ump: Ump) -> Wire<'_> {
        match self.assembler.push(ump) {
            Step::Complete(payload) => return Wire::SysEx(payload),
            Step::Consumed => return Wire::Nothing,
            Step::Ignored => {}
        }
        match ump.decode() {
            Ok(Message::Midi1ChannelVoice(address, message)) => {
                Wire::ChannelVoice(address.channel, message)
            }
            Ok(Message::System(_, message)) => Wire::System(message),
            _ => Wire::Nothing,
        }
    }

    /// The packets taken of a System Exclusive message that is not whole yet: what is lost if the
    /// stream ends here (see [`Assembler::open_packets`]).
    #[must_use]
    pub fn open_packets(&self) -> usize {
        self.assembler.open_packets()
    }

    /// The System Exclusive messages lost: longer than the capacity, or broken (see
    /// [`Assembler::dropped`]).
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.assembler.dropped()
    }
}
