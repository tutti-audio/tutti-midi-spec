//! The reader of a MIDI 1.0 byte stream on a Group.

use tutti_midi1::data_format::Parser;
use tutti_midi1::sysex::Byte;
use tutti_midi1::{Message as Midi1, U7};

use crate::Form;
use crate::{Address, Group, Message, sysex7};

/// The most data bytes of a SysEx7 packet (M2-104 section 7.7).
const PACKET: usize = 6;

/// The System Exclusive data kept back until a packet is full or the message ends.
#[derive(Clone, Copy, Debug)]
struct Run {
    bytes: [U7; PACKET],
    len: usize,
    /// A packet that begins the message has gone out.
    started: bool,
}

impl Run {
    const EMPTY: Self = Self {
        bytes: [U7::MIN; PACKET],
        len: 0,
        started: false,
    };

    /// Takes a data byte; the packet it pushes out when the run is full: a seventh byte shows
    /// the message is longer than one packet, so the run goes out as a `Start` or a `Continue`.
    fn push(&mut self, byte: U7) -> Option<sysex7::Packet> {
        let full = (self.len == PACKET).then(|| {
            let form = if self.started {
                Form::Continue
            } else {
                Form::Start
            };
            self.started = true;
            self.len = 0;
            sysex7::Packet::from_chunk(form, &self.bytes[..])
        });
        self.bytes[self.len] = byte;
        self.len += 1;
        full
    }

    /// The last packet, at the `0xF7`: a `Complete` when none went out before it.
    fn finish(self) -> sysex7::Packet {
        let form = if self.started {
            Form::End
        } else {
            Form::Complete
        };
        sysex7::Packet::from_chunk(form, &self.bytes[..self.len])
    }
}

/// Converts a MIDI 1.0 byte stream from one port into [`Message`]s on a Group you choose.
///
/// M2-104 section 6.2 (MIDI 1.0 Byte Stream Ports).
///
/// MIDI 1.0 has no Group (a stream is one cable), so you give the reader the Group of the
/// port the bytes came in on. Running status and real-time bytes inside a message are
/// handled for you. Channel voice messages become message type `0x2`, System messages type
/// `0x1`, and a System Exclusive message becomes SysEx7 packets (type `0x3`) of up to six
/// data bytes: a `Complete` packet when it has six or fewer, otherwise a `Start`, a `Continue`
/// for each six after, and an `End` with the rest, which goes out at the `0xF7`. If a System
/// Exclusive message is interrupted by another status byte (other than a real-time byte) or
/// by another `0xF0`, the reader ends it with the bytes received so far (an `End`, or a
/// `Complete` when no packet went out yet) and then reads the new message.
///
/// The reader holds at most six bytes and never allocates.
///
/// ```
/// use tutti_ump::byte_stream::Reader;
/// use tutti_ump::{Message, Group};
///
/// let group = Group::new(2).unwrap();
/// let mut reader = Reader::new(group);
/// let mut note_on: Vec<Message> = Vec::new();
/// reader.push_all(&[0x90, 60, 100], &mut note_on);
/// assert!(matches!(note_on[..], [Message::Midi1ChannelVoice(address, _)] if address.group == group));
/// ```
#[derive(Clone, Debug)]
pub struct Reader {
    group: Group,
    parser: Parser,
    /// The System Exclusive message being grouped, when one is open.
    open: Option<Run>,
}

impl Reader {
    /// A reader of the port on `group`, with nothing open.
    #[must_use]
    pub const fn new(group: Group) -> Self {
        Self {
            group,
            parser: Parser::new(),
            open: None,
        }
    }

    /// Reads one byte and appends any messages it completes to `out`.
    ///
    /// A byte yields zero, one, or two messages: two when it interrupts a System Exclusive
    /// message (the `End` of the interrupted message, then the new one).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::byte_stream::Reader;
    /// use tutti_ump::{Message, Group};
    ///
    /// let mut reader = Reader::new(Group::MIN);
    /// let mut out: Vec<Message> = Vec::new();
    /// reader.push(0x90, &mut out);
    /// reader.push(60, &mut out);
    /// assert!(out.is_empty());
    /// reader.push(100, &mut out);
    /// assert_eq!(out.len(), 1);
    /// ```
    pub fn push(&mut self, byte: u8, out: &mut impl Extend<Message>) {
        let group = self.group;
        if ends_sysex(byte)
            && let Some(run) = self.open.take()
        {
            out.extend([Message::SysEx7(group, run.finish())]);
        }
        let Some(message) = self.parser.push(byte) else {
            return;
        };
        let message = match message {
            Midi1::SysEx(Byte::Start) => {
                self.open = Some(Run::EMPTY);
                return;
            }
            Midi1::SysEx(Byte::Data(data)) => {
                let Some(packet) = self.open.as_mut().and_then(|run| run.push(data)) else {
                    return;
                };
                Message::SysEx7(group, packet)
            }
            Midi1::SysEx(Byte::End) => {
                let Some(run) = self.open.take() else {
                    return;
                };
                Message::SysEx7(group, run.finish())
            }
            Midi1::System(system) => Message::System(group, system),
            Midi1::ChannelVoice(channel, voice) => {
                Message::Midi1ChannelVoice(Address { group, channel }, voice)
            }
        };
        out.extend([message]);
    }

    /// Reads `bytes` in order and appends the messages they complete to `out`.
    pub fn push_all(&mut self, bytes: &[u8], out: &mut impl Extend<Message>) {
        for &byte in bytes {
            self.push(byte, out);
        }
    }

    /// Ends the channel message being read and forgets running status.
    ///
    /// Use it when your transport delivers one message at a time, such as an operating
    /// system's MIDI event. A System Exclusive message in progress is not ended; call
    /// [`reset`](Self::reset) for that.
    pub fn end_of_message(&mut self) {
        self.parser.end_of_message();
    }

    /// Discards all partial state, including a System Exclusive message in progress.
    pub fn reset(&mut self) {
        self.parser.reset();
        self.open = None;
    }
}

/// A status byte that ends a System Exclusive message: any but a real-time one, which may sit
/// inside it, and `0xF7`, which is its own end (MIDI 1.0, System Exclusive).
const fn ends_sysex(byte: u8) -> bool {
    matches!(byte, 0x80..=0xF6)
}

/// Reads a single MIDI 1.0 message from the start of `bytes` and places it on `group`.
///
/// Returns `None` if `bytes` do not start a complete message, or if they start a System
/// Exclusive message (use [`Reader`] for those). Bytes after the message are ignored, so a
/// fixed-size host event padded with zeros is one message.
///
/// # Examples
///
/// ```
/// use tutti_ump::byte_stream::parse_exact;
/// use tutti_ump::{Message, Group};
///
/// let note_on = parse_exact(Group::MIN, &[0x90, 60, 100, 0]);
/// assert!(matches!(note_on, Some(Message::Midi1ChannelVoice(..))));
/// assert_eq!(parse_exact(Group::MIN, &[0x90, 60]), None);
/// ```
#[must_use]
pub fn parse_exact(group: Group, bytes: &[u8]) -> Option<Message> {
    match tutti_midi1::data_format::parse_exact(bytes)? {
        Midi1::ChannelVoice(channel, voice) => Some(Message::Midi1ChannelVoice(
            Address { group, channel },
            voice,
        )),
        Midi1::System(system) => Some(Message::System(group, system)),
        Midi1::SysEx(_) => None,
    }
}
