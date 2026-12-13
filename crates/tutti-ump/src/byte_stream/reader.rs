//! The reader of a MIDI 1.0 byte stream on a Group.

use tutti_midi1::sysex::Byte;
use tutti_midi1::system::System;
use tutti_midi1::wire::Parser;
use tutti_midi1::{Message as Midi1, U7};

use crate::{Address, Form, Message, MidiGroup, sysex7};

/// The most data bytes of a SysEx7 packet (M2-104 section 7.7).
const PACKET: usize = 6;

/// The System Exclusive data held back until a packet is full or the message ends.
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
            sysex7::Packet::of_chunk(form, &self.bytes)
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
        sysex7::Packet::of_chunk(form, &self.bytes[..self.len])
    }
}

/// Reads MIDI 1.0 bytes, one at a time, into [`Message`]s on one Group.
///
/// MIDI 1.0 has no Group: a stream is one cable, so the Group is a property of the port it came
/// in on, which the reader is built with. [`crate::midi1::wire::Parser`] reads the bytes (running
/// status, real-time bytes inside a message, stray bytes) into [`crate::midi1::Message`]s; a
/// Channel Voice message becomes message type `0x2` and a System message type `0x1`. A System
/// Exclusive message, which MIDI 1.0 delivers a byte at a time, is grouped into SysEx7 packets
/// (type `0x3`) of six data bytes: a `Complete` packet when it has six or fewer, otherwise a
/// `Start`, a `Continue` for each six after, and an `End` with the rest, which goes out at the
/// `0xF7`. A message that is cut (a status byte other than a real-time one arrives before the
/// `0xF7`, or another `0xF0`) is dropped with the bytes held back: M2-104 section 7.7.1 has the
/// next message on the Group terminate it, so the packets already out get no `End`.
///
/// It holds at most six bytes and allocates nothing.
///
/// ```
/// use tutti_ump::byte_stream::Reader;
/// use tutti_ump::{Message, MidiGroup};
///
/// let group = MidiGroup::new(2).unwrap();
/// let mut reader = Reader::new(group);
/// let note_on: Vec<Message> = reader.push_all(&[0x90, 60, 100]).collect();
/// assert!(matches!(note_on[..], [Message::Midi1ChannelVoice(address, _)] if address.group == group));
/// ```
#[derive(Clone, Debug)]
pub struct Reader {
    group: MidiGroup,
    parser: Parser,
    /// The System Exclusive message being grouped, when one is open.
    open: Option<Run>,
}

impl Reader {
    /// A reader of the port on `group`, with nothing open.
    #[must_use]
    pub const fn new(group: MidiGroup) -> Self {
        Self {
            group,
            parser: Parser::new(),
            open: None,
        }
    }

    /// Reads one byte; the message it completes, if any.
    #[must_use]
    pub fn push(&mut self, byte: u8) -> Option<Message> {
        let message = self.parser.push(byte)?;
        let group = self.group;
        match message {
            Midi1::SysEx(Byte::Start) => {
                self.open = Some(Run::EMPTY);
                None
            }
            Midi1::SysEx(Byte::Data(data)) => {
                let packet = self.open.as_mut()?.push(data)?;
                Some(Message::SysEx7(group, packet))
            }
            Midi1::SysEx(Byte::End) => {
                let run = self.open.take()?;
                Some(Message::SysEx7(group, run.finish()))
            }
            Midi1::System(system) if is_real_time(system) => Some(Message::System(group, system)),
            Midi1::System(system) => {
                self.open = None;
                Some(Message::System(group, system))
            }
            Midi1::ChannelVoice(channel, voice) => {
                self.open = None;
                Some(Message::Midi1ChannelVoice(
                    Address { group, channel },
                    voice,
                ))
            }
        }
    }

    /// The messages in `bytes`, in order.
    pub fn push_all<'a>(&'a mut self, bytes: &'a [u8]) -> impl Iterator<Item = Message> + 'a {
        bytes.iter().filter_map(|&byte| self.push(byte))
    }

    /// Ends the message being read and the running status, but not a System Exclusive message in
    /// flight: for a transport that delimits messages (a host's event, an OS packet).
    pub fn end_of_message(&mut self) {
        self.parser.end_of_message();
    }

    /// Forgets the message being read, a System Exclusive message in flight included.
    pub fn reset(&mut self) {
        self.parser.reset();
        self.open = None;
    }
}

const fn is_real_time(system: System) -> bool {
    matches!(
        system,
        System::TimingClock
            | System::Start
            | System::Continue
            | System::Stop
            | System::ActiveSensing
            | System::Reset
    )
}

/// The one message at the start of `bytes` on `group`, as
/// [`crate::midi1::wire::parse_exact`] reads it: a padded fixed-size host event is one message and
/// a System Exclusive message is none.
#[must_use]
pub fn parse_exact(group: MidiGroup, bytes: &[u8]) -> Option<Message> {
    match tutti_midi1::wire::parse_exact(bytes)? {
        Midi1::ChannelVoice(channel, voice) => Some(Message::Midi1ChannelVoice(
            Address { group, channel },
            voice,
        )),
        Midi1::System(system) => Some(Message::System(group, system)),
        Midi1::SysEx(_) => None,
    }
}
