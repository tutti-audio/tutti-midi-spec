//! MIDI 1.0 on the wire: the bytes of one message, SysEx framing and the reader of a byte stream.
//!
//! Every status byte and bit position of the MIDI 1.0 wire lives here.
//! [`ChannelVoice::bytes`] and [`System::bytes`] write it; [`frame`] puts a SysEx payload between
//! `0xF0` and `0xF7`. [`Parser`] reads the bytes back, one at a time, into [`Message`]s.

use core::iter::FusedIterator;
use core::slice;

use crate::channel_voice::{ChannelVoice, ControllerNumber, NoteNumber};
use crate::sysex::Chunk;
use crate::system::System;
use crate::{Message, MidiChannel, U7, U14};

/// The wire bytes of one MIDI 1.0 message: a status byte and up to two data
/// bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bytes {
    bytes: [u8; 3],
    len: u8,
}

impl Bytes {
    const fn one(status: u8) -> Self {
        Self {
            bytes: [status, 0, 0],
            len: 1,
        }
    }

    const fn two(status: u8, d1: u8) -> Self {
        Self {
            bytes: [status, d1, 0],
            len: 2,
        }
    }

    const fn three(status: u8, d1: u8, d2: u8) -> Self {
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

impl ChannelVoice {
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
    pub fn bytes(self, channel: MidiChannel) -> Bytes {
        let c = channel.get();
        match self {
            Self::NoteOff { note, velocity } => Bytes::three(0x80 | c, note.get(), velocity.get()),
            Self::NoteOn { note, velocity } => Bytes::three(0x90 | c, note.get(), velocity.get()),
            Self::PolyPressure { note, pressure } => {
                Bytes::three(0xA0 | c, note.get(), pressure.get())
            }
            Self::ControlChange { controller, value } => {
                Bytes::three(0xB0 | c, controller.get(), value.get())
            }
            Self::ProgramChange(program) => Bytes::two(0xC0 | c, program.get()),
            Self::ChannelPressure(pressure) => Bytes::two(0xD0 | c, pressure.get()),
            Self::PitchBend(bend) => Bytes::three(0xE0 | c, bend.lsb().get(), bend.msb().get()),
        }
    }
}

impl System {
    /// The message as MIDI 1.0 bytes.
    #[must_use]
    pub fn bytes(self) -> Bytes {
        match self {
            Self::TimeCode(data) => Bytes::two(0xF1, data.get()),
            Self::SongPosition(p) => Bytes::three(0xF2, p.lsb().get(), p.msb().get()),
            Self::SongSelect(song) => Bytes::two(0xF3, song.get()),
            Self::TuneRequest => Bytes::one(0xF6),
            Self::TimingClock => Bytes::one(0xF8),
            Self::Start => Bytes::one(0xFA),
            Self::Continue => Bytes::one(0xFB),
            Self::Stop => Bytes::one(0xFC),
            Self::ActiveSensing => Bytes::one(0xFE),
            Self::Reset => Bytes::one(0xFF),
        }
    }
}

/// Which byte of a framed message comes next.
#[derive(Clone, Copy, Debug)]
enum Frame {
    Start,
    Body,
    End,
    Done,
}

/// A SysEx payload with its `0xF0` and `0xF7`, as the bytes on the wire. It
/// knows its length.
#[derive(Clone, Debug)]
pub struct Framed<'a, B> {
    payload: slice::Iter<'a, B>,
    next: Frame,
}

/// `payload` between `0xF0` and `0xF7`.
#[must_use]
pub fn frame<B: Copy + Into<u8>>(payload: &[B]) -> Framed<'_, B> {
    Framed {
        payload: payload.iter(),
        next: Frame::Start,
    }
}

impl<B: Copy + Into<u8>> Iterator for Framed<'_, B> {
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

impl<B: Copy + Into<u8>> ExactSizeIterator for Framed<'_, B> {}
impl<B: Copy + Into<u8>> FusedIterator for Framed<'_, B> {}

// ---- bytes in ------------------------------------------------------------------

/// The SysEx payload not yet sent: up to one packet's worth, held until a
/// seventh byte or the `0xF7` says whether it is the first, a middle or the
/// last packet.
#[derive(Clone, Copy, Debug)]
struct Run {
    bytes: [U7; Chunk::CAPACITY],
    len: u8,
    /// A chunk that begins the message has gone out.
    started: bool,
}

impl Run {
    const EMPTY: Self = Self {
        bytes: [U7::MIN; Chunk::CAPACITY],
        len: 0,
        started: false,
    };

    /// Takes a payload byte; the packet it pushes out when the run is full.
    fn push(&mut self, byte: U7) -> Option<Chunk> {
        let full = (usize::from(self.len) == Chunk::CAPACITY).then(|| {
            let chunk = Chunk::new(&self.bytes, !self.started, false);
            self.started = true;
            self.len = 0;
            chunk
        });
        self.bytes[usize::from(self.len)] = byte;
        self.len += 1;
        full
    }

    /// The last packet, at the `0xF7`.
    fn finish(self) -> Chunk {
        Chunk::new(&self.bytes[..usize::from(self.len)], !self.started, true)
    }
}

/// What the parser is reading.
#[derive(Clone, Copy, Debug)]
enum State {
    /// Between messages, with no running status.
    Idle,
    /// A channel or system common message: its status and the data bytes read
    /// so far. A channel message stays open once complete, which is running
    /// status.
    Short {
        status: u8,
        data: [u8; 2],
        have: u8,
    },
    Sysex(Run),
}

/// Reads MIDI 1.0 bytes, one at a time, into [`Message`]s.
///
/// - **Running status** survives data and real-time bytes and ends at any other
///   status byte, so a system common message, `0xF0` and `0xF7` cancel it
///   (MIDI 1.0 detailed specification, table of running status rules).
/// - **Real-time bytes** (`0xF8..=0xFF`) come out at once, wherever they sit,
///   and touch nothing else: not a message half read, not a SysEx in flight.
/// - **SysEx** comes out as [`Chunk`]s as its bytes arrive: a chunk that begins it
///   once a seventh byte shows the message is longer than a packet, `Continue`
///   for each six after, and `End` (or `Complete` for a short message) at the
///   `0xF7`. A status byte other than a real-time one or `0xF7` ends the
///   message with no `End`: M2-104 section 7.7.1 says the next message on the
///   group terminates it, and the receiver of the packets drops the open one.
/// - **Stray bytes** (a data byte with no status, an undefined status, a lone
///   `0xF7`) produce nothing.
///
/// A Note On at velocity 0 is a Note On here; reading it as a Note Off is
/// translation's.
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
/// use tutti_midi1::wire::parse_exact;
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
        0xF6 => Some(Message::System(System::TuneRequest)),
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

    /// Ends the message being read and the running status, but not a SysEx in
    /// flight: for a transport that delimits messages (a host's event, an
    /// OS packet), where a short message does not continue past its delimiter.
    pub fn end_of_message(&mut self) {
        if matches!(self.state, State::Short { .. }) {
            self.state = State::Idle;
        }
    }

    /// Forgets the message being read, a SysEx in flight included.
    pub fn reset(&mut self) {
        self.state = State::Idle;
    }

    /// Reads one byte; the message it completes, if any.
    #[must_use]
    pub fn push(&mut self, byte: u8) -> Option<Message> {
        match byte {
            0x00..=0x7F => self.data(byte),
            0xF8..=0xFF => self.real_time(byte),
            0xF7 => match core::mem::replace(&mut self.state, State::Idle) {
                State::Sysex(run) => Some(Message::SysEx(run.finish())),
                State::Idle | State::Short { .. } => None,
            },
            _ => self.status(byte),
        }
    }

    /// The messages in `bytes`, in order.
    pub fn push_all<'a>(&'a mut self, bytes: &'a [u8]) -> impl Iterator<Item = Message> + 'a {
        bytes.iter().filter_map(|&b| self.push(b))
    }

    fn real_time(&self, byte: u8) -> Option<Message> {
        let system = match byte {
            0xF8 => System::TimingClock,
            0xFA => System::Start,
            0xFB => System::Continue,
            0xFC => System::Stop,
            0xFE => System::ActiveSensing,
            0xFF => System::Reset,
            _ => return None,
        };
        Some(Message::System(system))
    }

    /// A status byte other than `0xF7` and real-time: what was open is dropped.
    fn status(&mut self, byte: u8) -> Option<Message> {
        self.state = match byte {
            0xF0 => State::Sysex(Run::EMPTY),
            0xF4..=0xF6 => State::Idle,
            _ => State::Short {
                status: byte,
                data: [0; 2],
                have: 0,
            },
        };
        (byte == 0xF6).then_some(Message::System(System::TuneRequest))
    }

    fn data(&mut self, byte: u8) -> Option<Message> {
        match &mut self.state {
            State::Idle => None,
            State::Sysex(run) => run.push(U7::masked(byte)).map(Message::SysEx),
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
    let u14 = || Some(U14::from_halves(u7(d2)?, u7(d1)?));
    if status >= 0xF0 {
        let system = match status {
            0xF1 => System::TimeCode(u7(d1)?),
            0xF2 => System::SongPosition(u14()?),
            _ => System::SongSelect(u7(d1)?),
        };
        return Some(Message::System(system));
    }
    let channel = MidiChannel::masked(status);
    let note = || NoteNumber::new(d1);
    let voice = match status >> 4 {
        0x8 => ChannelVoice::NoteOff {
            note: note()?,
            velocity: u7(d2)?,
        },
        0x9 => ChannelVoice::NoteOn {
            note: note()?,
            velocity: u7(d2)?,
        },
        0xA => ChannelVoice::PolyPressure {
            note: note()?,
            pressure: u7(d2)?,
        },
        0xB => ChannelVoice::ControlChange {
            controller: ControllerNumber::new(d1)?,
            value: u7(d2)?,
        },
        0xC => ChannelVoice::ProgramChange(u7(d1)?),
        0xD => ChannelVoice::ChannelPressure(u7(d1)?),
        _ => ChannelVoice::PitchBend(u14()?),
    };
    Some(Message::ChannelVoice(channel, voice))
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}
