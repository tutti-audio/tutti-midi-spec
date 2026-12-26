//! The writer of a MIDI 1.0 byte stream from packets.

use alloc::boxed::Box;

use tutti_midi1::data_format::{Bytes, system_exclusive};
use tutti_midi1::{MidiChannel, channel_voice, system};
use tutti_units::Losses;

use crate::assembler::Step;
use crate::sysex7::{Assembler, Payload};
use crate::utility::Utility;
use crate::{Message, MessageType, Ump};

impl Ump {
    /// Returns `true` if this packet can be sent on a MIDI 1.0 byte stream (M2-104 section 6.2).
    ///
    /// That holds for System, MIDI 1.0 note and controller, and SysEx7 packets, and for the Utility
    /// NOOP, which sends no bytes. MIDI 2.0 and the other types must be translated first.
    ///
    /// Apart from the NOOP only the type is read, so a packet of these types that does not decode
    /// is `true`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Ump;
    ///
    /// assert!(Ump::masked([0x2090_3C64, 0, 0, 0]).has_byte_stream_form());
    /// assert!(!Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]).has_byte_stream_form());
    /// ```
    #[must_use]
    pub fn has_byte_stream_form(self) -> bool {
        match self.message_type() {
            MessageType::System | MessageType::Midi1ChannelVoice | MessageType::SysEx7 => true,
            MessageType::Utility => matches!(self.decode(), Ok(Message::Utility(Utility::Noop))),
            _ => false,
        }
    }
}

/// What one packet puts on a MIDI 1.0 byte stream, from [`Writer::push`].
///
/// [`bytes`](Self::bytes) gives the bytes to send.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wire<'a> {
    /// A note or controller message and its channel.
    ChannelVoice(MidiChannel, channel_voice::Message),
    /// A clock, start, stop or other System message.
    System(system::Message),
    /// A whole System Exclusive message, without its `0xF0` and `0xF7`.
    SysEx(Payload<'a>),
    /// Nothing to send.
    ///
    /// The packet was a NOOP, part of a System Exclusive message that is not yet whole or was
    /// dropped, or has no MIDI 1.0 form.
    Nothing,
}

impl<'a> Wire<'a> {
    /// Returns the bytes to send, with `0xF0` and `0xF7` around a System Exclusive message.
    ///
    /// Every message has its status byte: running status is not used. See the example on
    /// [`Writer`].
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

/// Turns packets into the bytes of a MIDI 1.0 port: the reverse of [`Reader`](super::Reader).
///
/// It joins SysEx7 packets back into one System Exclusive message. A byte stream has no Groups,
/// so a packet's Group matters only for that joining, one message at a time.
///
/// It does not convert MIDI 2.0: see [`translation`](crate::translation). It allocates once,
/// when you make it (M2-104 section 6.2).
///
/// # Examples
///
/// ```
/// use tutti_ump::byte_stream::{Wire, Writer};
/// use tutti_ump::Ump;
///
/// let mut writer = Writer::new(128);
///
/// // A MIDI 1.0 key press on the second channel.
/// let note_on = Ump::masked([0x2091_3C64, 0, 0, 0]);
/// assert!(writer.push(note_on).bytes().eq([0x91, 0x3C, 0x64]));
///
/// let sysex = Ump::masked([0x3002_7E09, 0, 0, 0]);
/// assert!(writer.push(sysex).bytes().eq([0xF0, 0x7E, 0x09, 0xF7]));
///
/// // A MIDI 2.0 key press has no MIDI 1.0 bytes.
/// let midi2 = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
/// assert_eq!(writer.push(midi2), Wire::Nothing);
/// ```
#[derive(Debug)]
pub struct Writer {
    assembler: Assembler<Box<[u8]>>,
}

impl Writer {
    /// Creates a writer for System Exclusive messages of up to `sysex_capacity` data bytes.
    ///
    /// The `0xF0` and `0xF7` do not count. A longer message is dropped whole and counted in
    /// [`losses`](Self::losses).
    ///
    /// See the example on [`Writer`].
    #[must_use]
    pub fn new(sysex_capacity: usize) -> Self {
        Self {
            assembler: Assembler::with_single_message(
                alloc::vec![0; sysex_capacity].into_boxed_slice(),
            ),
        }
    }

    /// Takes one packet and returns what to send for it. See the example on [`Writer`].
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

    /// Returns how many packets of an unfinished System Exclusive message have been taken.
    ///
    /// They are lost if the stream ends here. See [`Assembler::open_packets`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::byte_stream::Writer;
    /// use tutti_ump::Ump;
    ///
    /// let mut writer = Writer::new(128);
    /// // The first packet of a System Exclusive message.
    /// writer.push(Ump::masked([0x3012_7E09, 0, 0, 0]));
    /// assert_eq!(writer.open_packets(), 1);
    /// ```
    #[must_use]
    pub fn open_packets(&self) -> usize {
        self.assembler.open_packets()
    }

    /// Returns how many System Exclusive messages were lost, as too long or broken.
    ///
    /// See [`Assembler::losses`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::byte_stream::Writer;
    /// use tutti_ump::tutti_units::Losses;
    /// use tutti_ump::Ump;
    ///
    /// let mut writer = Writer::new(1);
    /// // Two data bytes do not fit.
    /// writer.push(Ump::masked([0x3002_7E09, 0, 0, 0]));
    /// assert_eq!(writer.losses(), Losses::lost(1));
    /// ```
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.assembler.losses()
    }
}
