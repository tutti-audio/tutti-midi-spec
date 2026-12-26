//! The reader of a MIDI 1.0 byte stream.

use tutti_midi1::data_format::{Parser, cuts_system_exclusive};
use tutti_midi1::sysex::Byte;
use tutti_midi1::{Message as Midi1, U7};

use crate::Form;
use crate::{Address, Group, Message, sysex7};

/// The System Exclusive data kept back until a packet is full or the message ends.
#[derive(Clone, Copy, Debug)]
struct Run {
    bytes: [U7; sysex7::Packet::CAPACITY],
    len: usize,
    /// A packet that begins the message has gone out.
    started: bool,
}

impl Run {
    const EMPTY: Self = Self {
        bytes: [U7::MIN; sysex7::Packet::CAPACITY],
        len: 0,
        started: false,
    };

    /// Takes a data byte; the packet it pushes out when the sequence is full: a seventh byte shows
    /// the message is longer than one packet, so the sequence goes out as a `Start` or a
    /// `Continue`.
    fn push(&mut self, byte: U7) -> Option<sysex7::Packet> {
        let full = (self.len == sysex7::Packet::CAPACITY).then(|| {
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

/// Turns the bytes from one MIDI 1.0 port into [`Message`]s.
///
/// MIDI 1.0 has no Groups, so you say which [`Group`] the port is. The reader handles the byte
/// stream's shortcuts for you: *running status* (a repeated first byte left out) and clock bytes
/// in the middle of another message. It never allocates.
///
/// # Examples
///
/// Two key presses, the second using running status:
///
/// ```
/// use tutti_ump::byte_stream::Reader;
/// use tutti_ump::{Group, Message};
///
/// let group = Group::new(2).unwrap();
/// let mut reader = Reader::new(group);
/// let mut messages: Vec<Message> = Vec::new();
/// reader.push_all(&[0x90, 60, 100, 64, 100], |message| messages.push(message));
///
/// assert_eq!(messages.len(), 2);
/// assert!(matches!(messages[0], Message::Midi1ChannelVoice(address, _) if address.group == group));
/// ```
///
/// # System Exclusive
///
/// A System Exclusive message becomes SysEx7 packets of up to six data bytes. Six or fewer give
/// one `Complete` packet. More give a `Start`, a `Continue` for each further six, and an `End`
/// with the rest, which comes out at the closing `0xF7`.
///
/// If another status byte (other than a clock byte) or a second `0xF0` interrupts it, the reader
/// ends it with what it has. Then it reads the new message. It keeps at most six data bytes back.
///
/// # Byte types
///
/// Note and controller messages become message type `0x2`, and System messages type `0x1`
/// (M2-104 section 6.2, MIDI 1.0 Byte Stream Ports).
#[derive(Clone, Debug)]
pub struct Reader {
    group: Group,
    parser: Parser,
    /// The System Exclusive message being grouped, when one is open.
    open: Option<Run>,
}

impl Reader {
    /// Creates a reader for the port that is `group`, with no message in progress.
    ///
    /// See the example on [`Reader`].
    #[must_use]
    pub const fn new(group: Group) -> Self {
        Self {
            group,
            parser: Parser::new(),
            open: None,
        }
    }

    /// Reads one byte and gives `out` each message it completes.
    ///
    /// A byte gives zero, one or two messages. It gives two when it interrupts a System Exclusive
    /// message: the end of that one, then the new one.
    ///
    /// # Examples
    ///
    /// A key press is complete only at its third byte:
    ///
    /// ```
    /// use tutti_ump::byte_stream::Reader;
    /// use tutti_ump::{Group, Message};
    ///
    /// let mut reader = Reader::new(Group::MIN);
    /// let mut out: Vec<Message> = Vec::new();
    /// reader.push(0x90, |message| out.push(message));
    /// reader.push(60, |message| out.push(message));
    /// assert!(out.is_empty());
    /// reader.push(100, |message| out.push(message));
    /// assert_eq!(out.len(), 1);
    /// ```
    pub fn push(&mut self, byte: u8, mut out: impl FnMut(Message)) {
        let group = self.group;
        if cuts_system_exclusive(byte)
            && let Some(run) = self.open.take()
        {
            out(Message::SysEx7(group, run.finish()));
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
        out(message);
    }

    /// Reads `bytes` in order, as [`push`](Self::push) for each. See the example on [`Reader`].
    pub fn push_all(&mut self, bytes: &[u8], mut out: impl FnMut(Message)) {
        for &byte in bytes {
            self.push(byte, &mut out);
        }
    }

    /// Ends the note or controller message being read and forgets running status.
    ///
    /// Use it when your system delivers one message at a time. A System Exclusive message in
    /// progress is not ended: [`reset`](Self::reset) discards it.
    ///
    /// # Examples
    ///
    /// Without the first byte, the next two mean nothing:
    ///
    /// ```
    /// use tutti_ump::byte_stream::Reader;
    /// use tutti_ump::{Group, Message};
    ///
    /// let mut reader = Reader::new(Group::MIN);
    /// let mut out: Vec<Message> = Vec::new();
    /// reader.push_all(&[0x90, 60, 100], |message| out.push(message));
    /// reader.end_of_message();
    /// reader.push_all(&[64, 100], |message| out.push(message));
    /// assert_eq!(out.len(), 1);
    /// ```
    pub fn end_of_message(&mut self) {
        self.parser.end_of_message();
    }

    /// Discards everything in progress, including a System Exclusive message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::byte_stream::Reader;
    /// use tutti_ump::{Group, Message};
    ///
    /// let mut reader = Reader::new(Group::MIN);
    /// let mut out: Vec<Message> = Vec::new();
    /// reader.push_all(&[0xF0, 0x7E], |message| out.push(message));
    /// reader.reset();
    /// reader.push(0xF7, |message| out.push(message));
    /// assert!(out.is_empty());
    /// ```
    pub fn reset(&mut self) {
        self.parser.reset();
        self.open = None;
    }
}

/// Reads one MIDI 1.0 message from the start of `bytes` and puts it on `group`.
///
/// Use it when a system hands you one message at a time, perhaps padded with zeros: bytes after
/// the message are ignored. For a stream, use a [`Reader`].
///
/// Returns `None` if `bytes` do not start a complete message, or start a System Exclusive one.
///
/// # Examples
///
/// ```
/// use tutti_ump::byte_stream::parse_exact;
/// use tutti_ump::{Group, Message};
///
/// let padded = parse_exact(Group::MIN, &[0x90, 60, 100, 0]);
/// assert!(matches!(padded, Some(Message::Midi1ChannelVoice(..))));
/// // The velocity byte is missing.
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
