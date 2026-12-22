//! The MIDI 1.0 data format (MIDI 1.0 Detailed Specification, Data Format: Status Bytes, Running
//! Status and Data Bytes): the bytes of one message, the System Exclusive message between SOX
//! `0xF0` and EOX `0xF7`, and the reader of a byte stream.
//!
//! [`channel_voice::Message::to_bytes`] and [`system::Message::to_bytes`] write a message;
//! [`system_exclusive`] puts a System Exclusive payload between `0xF0` and `0xF7`. [`Parser`]
//! reads the bytes back, one at a time, into [`Message`]s.

use core::iter::FusedIterator;
use core::slice;

use crate::channel_voice::{self, NoteNumber};
use crate::control_change::ControllerNumber;
use crate::sysex::Byte;
use crate::system::{self, Common, QuarterFrame, RealTime};
use crate::{Message, MidiChannel, U7, U14};

/// The bytes of one MIDI 1.0 message: a status byte and up to two data bytes (MIDI 1.0 Detailed
/// Specification, Data Format, Table I).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bytes {
    bytes: [u8; 3],
    len: u8,
}

impl Bytes {
    const fn one_byte(status: u8) -> Self {
        Self {
            bytes: [status, 0, 0],
            len: 1,
        }
    }

    const fn two_bytes(status: u8, d1: u8) -> Self {
        Self {
            bytes: [status, d1, 0],
            len: 2,
        }
    }

    const fn three_bytes(status: u8, d1: u8, d2: u8) -> Self {
        Self {
            bytes: [status, d1, d2],
            len: 3,
        }
    }

    /// The message's bytes, 1 to 3 of them.
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        self.bytes.split_at(usize::from(self.len)).0
    }

    /// The bytes with zeros after the last data byte: the form of a host event
    /// with a fixed three-byte field.
    #[must_use]
    pub const fn padded(self) -> [u8; 3] {
        self.bytes
    }
}

impl channel_voice::Message {
    /// How many data bytes follow a channel voice `status` byte: one for a
    /// Program Change (`C0`..`CF`) or Channel Pressure (`D0`..`DF`), two for
    /// the rest of `80`..`EF`. `None` for a data byte (top bit clear) and for
    /// a system status (`F0`..`FF`), which is not a channel voice message.
    #[must_use]
    pub const fn data_len(status: u8) -> Option<u8> {
        match status {
            0x80..=0xEF => Some(data_bytes(status)),
            _ => None,
        }
    }

    /// The message on `channel` as MIDI 1.0 bytes.
    #[must_use]
    pub fn to_bytes(self, channel: MidiChannel) -> Bytes {
        let c = channel.get();
        match self {
            Self::NoteOff { note, velocity } => {
                Bytes::three_bytes(0x80 | c, note.get(), velocity.get())
            }
            Self::NoteOn { note, velocity } => {
                Bytes::three_bytes(0x90 | c, note.get(), velocity.get())
            }
            Self::PolyphonicKeyPressure { note, pressure } => {
                Bytes::three_bytes(0xA0 | c, note.get(), pressure.get())
            }
            Self::ControlChange { controller, value } => {
                Bytes::three_bytes(0xB0 | c, controller.get(), value.get())
            }
            Self::ProgramChange(program) => Bytes::two_bytes(0xC0 | c, program.get()),
            Self::ChannelPressure(pressure) => Bytes::two_bytes(0xD0 | c, pressure.get()),
            Self::PitchBend(bend) => {
                Bytes::three_bytes(0xE0 | c, bend.lsb().get(), bend.msb().get())
            }
        }
    }
}

impl system::Message {
    /// The message as MIDI 1.0 bytes.
    #[must_use]
    pub fn to_bytes(self) -> Bytes {
        match self {
            Self::Common(Common::QuarterFrame(frame)) => Bytes::two_bytes(0xF1, frame.data().get()),
            Self::Common(Common::SongPositionPointer(p)) => {
                Bytes::three_bytes(0xF2, p.lsb().get(), p.msb().get())
            }
            Self::Common(Common::SongSelect(song)) => Bytes::two_bytes(0xF3, song.get()),
            Self::Common(Common::TuneRequest) => Bytes::one_byte(0xF6),
            Self::RealTime(RealTime::TimingClock) => Bytes::one_byte(0xF8),
            Self::RealTime(RealTime::Start) => Bytes::one_byte(0xFA),
            Self::RealTime(RealTime::Continue) => Bytes::one_byte(0xFB),
            Self::RealTime(RealTime::Stop) => Bytes::one_byte(0xFC),
            Self::RealTime(RealTime::ActiveSensing) => Bytes::one_byte(0xFE),
            Self::RealTime(RealTime::Reset) => Bytes::one_byte(0xFF),
        }
    }
}

/// Which byte of a System Exclusive message comes next.
#[derive(Clone, Copy, Debug)]
enum Frame {
    Start,
    Body,
    End,
    Done,
}

/// An iterator over the bytes of a System Exclusive message: SOX `0xF0`, the payload, then EOX
/// `0xF7` (MIDI 1.0 Detailed Specification, Table VII). It is an `ExactSizeIterator`.
#[derive(Clone, Debug)]
pub struct SystemExclusive<'a, B> {
    payload: slice::Iter<'a, B>,
    next: Frame,
}

/// Returns `payload` between SOX `0xF0` and EOX `0xF7`.
///
/// # Examples
///
/// ```
/// use tutti_midi1::{U7, data_format::system_exclusive};
///
/// let payload = [U7::new(0x7E).unwrap(), U7::new(0x09).unwrap()];
/// assert!(system_exclusive(&payload).eq([0xF0, 0x7E, 0x09, 0xF7]));
/// ```
#[must_use]
pub fn system_exclusive<B: Copy + Into<u8>>(payload: &[B]) -> SystemExclusive<'_, B> {
    SystemExclusive {
        payload: payload.iter(),
        next: Frame::Start,
    }
}

impl<B: Copy + Into<u8>> Iterator for SystemExclusive<'_, B> {
    type Item = u8;

    fn next(&mut self) -> Option<u8> {
        loop {
            match self.next {
                Frame::Start => {
                    self.next = Frame::Body;
                    return Some(0xF0);
                }
                Frame::Body => match self.payload.next() {
                    Some(&byte) => return Some(byte.into()),
                    None => self.next = Frame::End,
                },
                Frame::End => {
                    self.next = Frame::Done;
                    return Some(0xF7);
                }
                Frame::Done => return None,
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let delimiters = match self.next {
            Frame::Start => 2,
            Frame::Body | Frame::End => 1,
            Frame::Done => 0,
        };
        let n = delimiters + self.payload.len();
        (n, Some(n))
    }
}

impl<B: Copy + Into<u8>> ExactSizeIterator for SystemExclusive<'_, B> {}
impl<B: Copy + Into<u8>> FusedIterator for SystemExclusive<'_, B> {}

// ---- bytes in ------------------------------------------------------------------

/// What the parser is reading.
#[derive(Clone, Copy, Debug)]
enum State {
    /// Between messages, with no running status.
    Idle,
    /// A channel or system common message: its status and the data bytes read
    /// so far. A channel message stays open once complete, which is running
    /// status.
    Short { status: u8, data: [u8; 2], have: u8 },
    /// Between `0xF0` and `0xF7`.
    Sysex,
}

/// Returns the index of the first byte of `bytes` that is not a data byte (its top bit is set), or
/// `None` if every byte is 7-bit.
#[must_use]
pub const fn first_non_seven_bit(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    while at < bytes.len() {
        if U7::has_top_bit(bytes[at]) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// Whether `byte` cuts short a System Exclusive message that is open: every status byte but a
/// System Real Time one, which may sit inside the message, and `0xF7`, which is its proper end
/// (MIDI 1.0 Detailed Specification, System Exclusive). [`Parser`] then drops the message without
/// a [`Byte::End`].
#[must_use]
pub const fn cuts_system_exclusive(byte: u8) -> bool {
    matches!(byte, 0x80..=0xF6)
}

/// Reads MIDI 1.0 bytes, one at a time, into [`Message`]s.
///
/// - **Running status** survives data and real-time bytes and ends at any other
///   status byte, so a system common message, `0xF0` and `0xF7` cancel it
///   (MIDI 1.0 Detailed Specification, Running Status).
/// - **System Real Time bytes** (`0xF8..=0xFF`) can arrive in the middle of any other message;
///   the parser returns them immediately and keeps reading the message they interrupted.
/// - **SysEx** comes out a byte at a time: [`Byte::Start`] at `0xF0`, a [`Byte::Data`] for
///   each data byte and [`Byte::End`] at `0xF7`, with no buffer and no length bound. A status
///   byte other than a real-time one or `0xF7` ends the message with no `End`: the reader
///   forgets it and yields the status byte's own message, if it is one, which is how the
///   consumer learns the message was cut (a `0xF0` while one is open yields another `Start`).
/// - **Stray bytes** (a data byte with no status, an undefined status, a lone
///   `0xF7`) produce nothing.
///
/// A Note On with velocity 0 is returned as a Note On; turning it into a Note Off is up to the
/// caller.
///
/// # Examples
///
/// ```
/// use tutti_midi1::data_format::Parser;
///
/// let mut parser = Parser::new();
/// // Running status: the second Note On repeats the status byte of the first.
/// let bytes = [0x90, 60, 100, 62, 100];
/// assert_eq!(parser.push_all(&bytes).count(), 2);
/// ```
#[derive(Clone, Debug)]
pub struct Parser {
    state: State,
}

/// The one message at the start of `bytes`: the status byte says how many
/// bytes count, and any after them (the padding of a fixed three-byte
/// field, as a CLAP, VST2 or VST3 MIDI event has) are ignored. `None` for a
/// SysEx or undefined status, a message cut short, or a data byte with its
/// top bit set.
///
/// Stateless, so a free function: [`Parser`] is the stream reader, and a
/// padded field fed to its [`push`](Parser::push) would be read as
/// running status data.
///
/// ```
/// use tutti_midi1::Message;
/// use tutti_midi1::data_format::parse_exact;
///
/// assert!(matches!(parse_exact(&[0x90, 60, 100, 0]), Some(Message::ChannelVoice(..))));
/// assert_eq!(parse_exact(&[0x90, 60]), None);
/// ```
#[must_use]
pub fn parse_exact(bytes: &[u8]) -> Option<Message> {
    let (&status, data) = bytes.split_first()?;
    match status {
        0x80..=0xF3 if status != 0xF0 => {
            let data = data.get(..usize::from(data_bytes(status)))?;
            let (d1, d2) = match *data {
                [d1] => (d1, 0),
                [d1, d2] => (d1, d2),
                _ => return None,
            };
            short(status, d1, d2)
        }
        0xF6 => Some(Message::System(system::Message::Common(
            Common::TuneRequest,
        ))),
        0xF8..=0xFF => Parser::new().real_time(status),
        _ => None,
    }
}

impl Parser {
    /// A parser with nothing open. MIDI 1.0 has no group: a stream is one cable, so a group is
    /// a property of the port it came in on, which the reader of the port adds.
    #[must_use]
    pub const fn new() -> Self {
        Self { state: State::Idle }
    }

    /// Discards a partly read short message and the running status, but keeps a System Exclusive
    /// message open. Call it when your source hands over one whole message at a time, such as a
    /// plug-in host event, so that a missing data byte cannot attach to the next message.
    pub fn end_of_message(&mut self) {
        if matches!(self.state, State::Short { .. }) {
            self.state = State::Idle;
        }
    }

    /// Discards everything the parser has read so far, including an open System Exclusive message.
    pub fn reset(&mut self) {
        self.state = State::Idle;
    }

    /// Feeds one byte to the parser. Returns the message that byte completes, if any.
    #[must_use]
    pub fn push(&mut self, byte: u8) -> Option<Message> {
        match byte {
            0x00..=0x7F => self.data(byte),
            0xF8..=0xFF => self.real_time(byte),
            0xF7 => match core::mem::replace(&mut self.state, State::Idle) {
                State::Sysex => Some(Message::SysEx(Byte::End)),
                State::Idle | State::Short { .. } => None,
            },
            _ => self.status(byte),
        }
    }

    /// Feeds every byte of `bytes` to the parser and returns an iterator over the messages they
    /// complete.
    pub fn push_all<'a>(&'a mut self, bytes: &'a [u8]) -> impl Iterator<Item = Message> + 'a {
        bytes.iter().filter_map(|&b| self.push(b))
    }

    fn real_time(&self, byte: u8) -> Option<Message> {
        let system = match byte {
            0xF8 => system::Message::RealTime(RealTime::TimingClock),
            0xFA => system::Message::RealTime(RealTime::Start),
            0xFB => system::Message::RealTime(RealTime::Continue),
            0xFC => system::Message::RealTime(RealTime::Stop),
            0xFE => system::Message::RealTime(RealTime::ActiveSensing),
            0xFF => system::Message::RealTime(RealTime::Reset),
            _ => return None,
        };
        Some(Message::System(system))
    }

    /// A status byte other than `0xF7` and real-time: what was open is dropped.
    fn status(&mut self, byte: u8) -> Option<Message> {
        self.state = match byte {
            0xF0 => State::Sysex,
            0xF4..=0xF6 => State::Idle,
            _ => State::Short {
                status: byte,
                data: [0; 2],
                have: 0,
            },
        };
        match byte {
            0xF0 => Some(Message::SysEx(Byte::Start)),
            0xF6 => Some(Message::System(system::Message::Common(
                Common::TuneRequest,
            ))),
            _ => None,
        }
    }

    fn data(&mut self, byte: u8) -> Option<Message> {
        match &mut self.state {
            State::Idle => None,
            State::Sysex => Some(Message::SysEx(Byte::Data(U7::masked(byte)))),
            State::Short { status, data, have } => {
                data[usize::from(*have)] = byte;
                *have += 1;
                let status = *status;
                if *have < data_bytes(status) {
                    return None;
                }
                *have = 0;
                let [d1, d2] = *data;
                if status >= 0xF0 {
                    self.state = State::Idle;
                }
                short(status, d1, d2)
            }
        }
    }
}

/// How many data bytes follow a channel or system common status.
const fn data_bytes(status: u8) -> u8 {
    match status {
        0xC0..=0xDF | 0xF1 | 0xF3 => 1,
        _ => 2,
    }
}

/// The message of a status byte and its data bytes; `d2` is unused by a
/// one-byte message.
fn short(status: u8, d1: u8, d2: u8) -> Option<Message> {
    let u7 = U7::new;
    let u14 = || Some(U14::from_msb_lsb(u7(d2)?, u7(d1)?));
    if status >= 0xF0 {
        let system = match status {
            0xF1 => Common::QuarterFrame(QuarterFrame::from_data(u7(d1)?)),
            0xF2 => Common::SongPositionPointer(u14()?),
            _ => Common::SongSelect(u7(d1)?),
        };
        return Some(Message::System(system::Message::Common(system)));
    }
    let channel = MidiChannel::masked(status);
    let note = || NoteNumber::new(d1);
    let voice = match status >> 4 {
        0x8 => channel_voice::Message::NoteOff {
            note: note()?,
            velocity: u7(d2)?,
        },
        0x9 => channel_voice::Message::NoteOn {
            note: note()?,
            velocity: u7(d2)?,
        },
        0xA => channel_voice::Message::PolyphonicKeyPressure {
            note: note()?,
            pressure: u7(d2)?,
        },
        0xB => channel_voice::Message::ControlChange {
            controller: ControllerNumber::new(d1)?,
            value: u7(d2)?,
        },
        0xC => channel_voice::Message::ProgramChange(u7(d1)?),
        0xD => channel_voice::Message::ChannelPressure(u7(d1)?),
        _ => channel_voice::Message::PitchBend(u14()?),
    };
    Some(Message::ChannelVoice(channel, voice))
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}
