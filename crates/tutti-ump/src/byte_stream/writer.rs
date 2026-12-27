//! The writer of a MIDI 1.0 byte stream from packets.

use alloc::boxed::Box;

use tutti_midi1::data_format::{Bytes, system_exclusive};
use tutti_midi1::{MidiChannel, channel_voice, system};
use tutti_units::Losses;

use crate::assembler::Step;
use crate::sysex7::{Assembler, Payload};
use crate::utility::Utility;
use crate::{Form, Message, MessageType, Ump};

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

/// What [`Writer::push`] did with one packet: what to send, and what will never be sent.
///
/// The packets are counted so that whoever fails to send [`wire`](Self::wire) knows how many it
/// has lost: `packets`. A System Exclusive message the writer gave up counts once in
/// [`lost`](Self::lost) and its packets in [`abandoned_packets`](Self::abandoned_packets).
///
/// # Examples
///
/// A writer with room for four data bytes is given a message of eight:
///
/// ```
/// use tutti_ump::byte_stream::{Wire, Writer};
/// use tutti_ump::tutti_units::Losses;
/// use tutti_ump::Ump;
///
/// let mut writer = Writer::new(4);
/// let start = writer.push(Ump::masked([0x3014_0102, 0x0304_0000, 0, 0]));
/// assert_eq!((start.lost, start.abandoned_packets), (Losses::ZERO, 0));
///
/// // The fifth byte does not fit: the message goes, with both of its packets.
/// let end = writer.push(Ump::masked([0x3032_0506, 0, 0, 0]));
/// assert_eq!(end.wire, Wire::Nothing);
/// assert_eq!((end.lost, end.abandoned_packets), (Losses::lost(1), 2));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use = "`wire` is what to send"]
pub struct Pushed<'a> {
    /// What to send.
    pub wire: Wire<'a>,
    /// How many packets [`wire`](Self::wire) was made from: 0 for [`Wire::Nothing`].
    pub packets: usize,
    /// How many System Exclusive messages this packet lost.
    pub lost: Losses,
    /// How many System Exclusive packets this call gave up: they will never be sent. It counts
    /// this packet if it was not used, and those of an unfinished message it ended.
    pub abandoned_packets: usize,
}

impl Pushed<'_> {
    /// Returns the packets taken for sending that will never be sent: those given up
    /// ([`abandoned_packets`](Self::abandoned_packets)) and, where the port `refused`
    /// [`wire`](Self::wire), those it was made from ([`packets`](Self::packets)).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::byte_stream::Writer;
    /// use tutti_ump::tutti_units::Losses;
    /// use tutti_ump::Ump;
    ///
    /// let mut writer = Writer::new(128);
    /// let pushed = writer.push(Ump::masked([0x2091_3C64, 0, 0, 0]));
    /// assert_eq!(pushed.not_sent(false), Losses::ZERO);
    /// assert_eq!(pushed.not_sent(true), Losses::lost(1));
    /// ```
    #[must_use]
    pub fn not_sent(&self, refused: bool) -> Losses {
        let made_of = if refused { self.packets } else { 0 };
        Losses::lost((self.abandoned_packets + made_of) as u64)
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
/// assert!(writer.push(note_on).wire.bytes().eq([0x91, 0x3C, 0x64]));
///
/// let sysex = Ump::masked([0x3002_7E09, 0, 0, 0]);
/// assert!(writer.push(sysex).wire.bytes().eq([0xF0, 0x7E, 0x09, 0xF7]));
///
/// // A MIDI 2.0 key press has no MIDI 1.0 bytes.
/// let midi2 = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
/// assert_eq!(writer.push(midi2).wire, Wire::Nothing);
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

    /// Takes one packet and returns what to send for it, and what it lost. See the examples on
    /// [`Writer`] and [`Pushed`].
    pub fn push(&mut self, ump: Ump) -> Pushed<'_> {
        let open = self.assembler.open_packets();
        let losses = self.assembler.losses();
        let step = self.assembler.take(ump);
        let still_open = self.assembler.open_packets();
        let lost = self.assembler.losses().saturating_sub(losses);

        let sysex = ump.message_type() == MessageType::SysEx7;
        let (packets, wire) = match step {
            Step::Complete(done) => {
                // A `Complete` packet is a message by itself; an `End` completes the open one,
                // which is all that was open: the writer has room for one message.
                let complete = matches!(
                    ump.decode(),
                    Ok(Message::SysEx7(_, packet)) if packet.form() == Form::Complete
                );
                let packets = if complete { 1 } else { open - still_open + 1 };
                (packets, Wire::SysEx(self.assembler.completed(done)))
            }
            Step::Consumed => (0, Wire::Nothing),
            Step::Ignored => match ump.decode() {
                Ok(Message::Midi1ChannelVoice(address, message)) => {
                    (1, Wire::ChannelVoice(address.channel, message))
                }
                Ok(Message::System(_, message)) => (1, Wire::System(message)),
                _ => (0, Wire::Nothing),
            },
        };
        // Every System Exclusive packet is sent, still open, or given up.
        let used = if sysex { packets } else { 0 };
        let abandoned_packets = open + usize::from(sysex) - still_open - used;
        Pushed {
            wire,
            packets,
            lost,
            abandoned_packets,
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
