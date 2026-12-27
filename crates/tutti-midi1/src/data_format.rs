//! Turning messages into bytes, and bytes back into messages.
//!
//! This is the MIDI 1.0 data format (Data Format: Status Bytes, Running Status and Data Bytes). The
//! first byte of a message is its *status* byte, with the top bit set, and *data* bytes follow with
//! the top bit clear.
//!
//! To write, call `to_bytes` on a [`channel_voice::Message`] or a [`system::Message`], or wrap a
//! System Exclusive payload with [`system_exclusive`]. To read, feed bytes to a [`Parser`].

use core::iter::FusedIterator;
use core::slice;
use core::time::Duration;

use crate::channel_voice::{self, NoteNumber};
use crate::control_change::ControllerNumber;
use crate::sysex::Byte;
use crate::system::{self, Common, QuarterFrame, RealTime};
use crate::{Message, MidiChannel, U7, U14};

/// The bytes of one message: a status byte and up to two data bytes (Data Format, Table I).
///
/// # Examples
///
/// ```
/// use tutti_midi1::system::{Message, RealTime};
///
/// let tick = Message::RealTime(RealTime::TimingClock).to_bytes();
/// assert_eq!(tick.as_slice(), [0xF8]);
/// assert_eq!(tick.padded(), [0xF8, 0, 0]);
/// ```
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

    /// Returns the message's bytes, 1 to 3 of them.
    ///
    /// See [`Bytes`] for an example.
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        self.bytes.split_at(usize::from(self.len)).0
    }

    /// Returns three bytes, with zeros after the last data byte.
    ///
    /// This is what a plug-in host's fixed three-byte event field takes. See [`Bytes`] for an
    /// example.
    #[must_use]
    pub const fn padded(self) -> [u8; 3] {
        self.bytes
    }
}

impl channel_voice::Message {
    /// Returns how many data bytes follow a Channel Voice status byte.
    ///
    /// It is one for Program Change (`C0` to `CF`) and Channel Pressure (`D0` to `DF`), and two for
    /// the rest of `80` to `EF`. It is `None` for a data byte and for a system status (`F0` to
    /// `FF`).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_voice::Message;
    ///
    /// assert_eq!(Message::data_len(0x90), Some(2));
    /// assert_eq!(Message::data_len(0xC0), Some(1));
    /// assert_eq!(Message::data_len(0xF8), None);
    /// assert_eq!(Message::data_len(60), None);
    /// ```
    #[must_use]
    pub const fn data_len(status: u8) -> Option<u8> {
        match status {
            0x80..=0xEF => Some(data_bytes(status)),
            _ => None,
        }
    }

    /// Returns the message on `channel` as MIDI 1.0 bytes.
    ///
    /// # Examples
    ///
    /// Pitch wheel at the centre, on the first channel:
    ///
    /// ```
    /// use tutti_midi1::{MidiChannel, U14, channel_voice::Message};
    ///
    /// let bend = Message::PitchBend(U14::CENTER);
    /// assert_eq!(bend.to_bytes(MidiChannel::MIN).as_slice(), [0xE0, 0x00, 0x40]);
    /// ```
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
    /// Returns the message as MIDI 1.0 bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U7, system::{Common, Message}};
    ///
    /// let song = Message::Common(Common::SongSelect(U7::new(3).unwrap()));
    /// assert_eq!(song.to_bytes().as_slice(), [0xF3, 3]);
    /// ```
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

/// An iterator over the bytes of a System Exclusive message.
///
/// It yields the start byte `0xF0` (SOX), the payload, then the end byte `0xF7` (EOX) (MIDI 1.0
/// Detailed Specification, Table VII). Created by [`system_exclusive`].
#[derive(Clone, Debug)]
pub struct SystemExclusive<'a, B> {
    payload: slice::Iter<'a, B>,
    next: Frame,
}

/// Returns `payload` wrapped between the start byte `0xF0` and the end byte `0xF7`.
///
/// # Examples
///
/// The bytes of the General MIDI System On message, without its device id:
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

/// Returns how long `bytes` bytes take to leave a MIDI 1.0 DIN port: 320 microseconds each.
///
/// The port sends 31250 bits a second, and a byte takes ten of them: a start bit, eight data bits
/// and a stop bit (MIDI 1.0, Hardware). Use it to wait long enough for a System Exclusive message
/// to go out. A USB or network port is faster, and nothing here says how much. A time too long to
/// count stops at the largest one.
///
/// # Examples
///
/// A Note On is three bytes:
///
/// ```
/// use core::time::Duration;
/// use tutti_midi1::data_format::wire_duration;
///
/// assert_eq!(wire_duration(3), Duration::from_micros(960));
/// ```
#[must_use]
pub const fn wire_duration(bytes: usize) -> Duration {
    Duration::from_micros((bytes as u64).saturating_mul(320))
}

/// Returns the index of the first byte that is not a data byte, or `None` if all are 7-bit.
///
/// # Examples
///
/// ```
/// use tutti_midi1::data_format::first_non_seven_bit;
///
/// assert_eq!(first_non_seven_bit(&[1, 2, 0x80]), Some(2));
/// assert_eq!(first_non_seven_bit(&[1, 2]), None);
/// ```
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

/// Returns `true` if `byte` cuts short an open System Exclusive message.
///
/// Every status byte does, except a System Real Time byte, which may sit inside the message, and
/// `0xF7`, which ends it properly (MIDI 1.0 Detailed Specification, System Exclusive). A
/// [`Parser`] then drops the message without a [`Byte::End`].
///
/// # Examples
///
/// ```
/// use tutti_midi1::data_format::cuts_system_exclusive;
///
/// assert!(cuts_system_exclusive(0x90));
/// assert!(!cuts_system_exclusive(0xF8));
/// assert!(!cuts_system_exclusive(0xF7));
/// ```
#[must_use]
pub const fn cuts_system_exclusive(byte: u8) -> bool {
    matches!(byte, 0x80..=0xF6)
}

/// Reads MIDI 1.0 bytes, one at a time, into [`Message`]s.
///
/// Bytes from a serial port arrive in no particular pieces, so feed them as they come.
///
/// A Note On with velocity 0 is returned as a Note On; turning it into a Note Off is up to you.
///
/// # Examples
///
/// One message needs all its bytes:
///
/// ```
/// use tutti_midi1::data_format::Parser;
///
/// let mut parser = Parser::new();
/// assert!(parser.push(0x90).is_none());
/// assert!(parser.push(60).is_none());
/// assert!(parser.push(100).is_some());
/// ```
///
/// A device may leave out a repeated status byte, which MIDI calls *running status*:
///
/// ```
/// use tutti_midi1::data_format::Parser;
///
/// let mut parser = Parser::new();
/// // The second Note On has only its two data bytes.
/// assert_eq!(parser.push_all(&[0x90, 60, 100, 62, 100]).count(), 2);
/// ```
///
/// A clock byte may arrive in the middle of another message:
///
/// ```
/// use tutti_midi1::data_format::Parser;
///
/// let mut parser = Parser::new();
/// assert_eq!(parser.push_all(&[0x90, 60, 0xF8, 100]).count(), 2);
/// ```
///
/// # Running status
///
/// Running status survives data and real-time bytes, all but System Reset (`0xFF`), which ends
/// it and drops a partly read short message (MIDI 1.0 Detailed Specification p. 33). Any other
/// status byte ends it too, including a System Common message, `0xF0` and `0xF7` (Running
/// Status).
///
/// # System Exclusive
///
/// A System Exclusive message comes out a byte at a time: [`Byte::Start`], a [`Byte::Data`] for
/// each data byte, and [`Byte::End`]. No buffer is needed and there is no length limit.
///
/// A status byte other than real-time or `0xF7` cuts the message: no `End` comes, and you get the
/// new message instead. A second `0xF0` yields another `Start`.
///
/// # Stray bytes
///
/// A data byte with no status, an undefined status and a lone `0xF7` produce nothing.
#[derive(Clone, Debug)]
pub struct Parser {
    state: State,
}

/// Returns the one message at the start of `bytes`.
///
/// Use it when each message comes in its own field, as in a CLAP, VST2 or VST3 MIDI event. The
/// status byte says how many bytes count, and any after them are ignored.
///
/// Returns `None` for a System Exclusive or undefined status, a message cut short, or a data byte
/// with its top bit set.
///
/// For a stream of bytes use [`Parser`]: fed a padded field, [`push`](Parser::push) would read the
/// zeros as running status data.
///
/// # Examples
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
    /// Creates a parser with nothing read.
    ///
    /// MIDI 1.0 has no group: one stream is one cable, so a group belongs to the port it came in
    /// on.
    ///
    /// # Examples
    ///
    /// See [`Parser`].
    #[must_use]
    pub const fn new() -> Self {
        Self { state: State::Idle }
    }

    /// Forgets a partly read short message and the running status.
    ///
    /// A System Exclusive message stays open. Call it when your source gives one whole message at a
    /// time, so that a missing data byte cannot join the next message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_format::Parser;
    ///
    /// let mut parser = Parser::new();
    /// assert!(parser.push_all(&[0x90, 60]).next().is_none());
    /// parser.end_of_message();
    /// assert!(parser.push(100).is_none());
    /// ```
    pub fn end_of_message(&mut self) {
        if matches!(self.state, State::Short { .. }) {
            self.state = State::Idle;
        }
    }

    /// Forgets everything read so far, including an open System Exclusive message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_format::Parser;
    ///
    /// let mut parser = Parser::new();
    /// assert!(parser.push(0xF0).is_some());
    /// parser.reset();
    /// assert!(parser.push(1).is_none());
    /// ```
    pub fn reset(&mut self) {
        self.state = State::Idle;
    }

    /// Reads one byte, and returns the message it completes, if any.
    ///
    /// See [`Parser`](Parser#examples) for an example.
    #[must_use]
    pub fn push(&mut self, byte: u8) -> Option<Message> {
        match byte {
            0x00..=0x7F => self.data(byte),
            0xFF => {
                self.end_of_message();
                self.real_time(byte)
            }
            0xF8..=0xFE => self.real_time(byte),
            0xF7 => match core::mem::replace(&mut self.state, State::Idle) {
                State::Sysex => Some(Message::SysEx(Byte::End)),
                State::Idle | State::Short { .. } => None,
            },
            _ => self.status(byte),
        }
    }

    /// Reads every byte of `bytes`, returning an iterator over the messages they complete.
    ///
    /// The bytes are read as the iterator is used. See [`Parser`](Parser#examples) for an example.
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
