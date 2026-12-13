//! MIDI 1.0 on the wire: the bytes of one message and SysEx framing.
//!
//! Every status byte and bit position of the MIDI 1.0 wire lives here.
//! [`ChannelVoice::bytes`] and [`System::bytes`] write it; [`frame`] puts a SysEx payload between
//! `0xF0` and `0xF7`.

use core::iter::FusedIterator;
use core::slice;

use crate::MidiChannel;
use crate::channel_voice::ChannelVoice;
use crate::system::System;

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

/// How many data bytes follow a channel or system common status.
const fn data_bytes(status: u8) -> u8 {
    match status {
        0xC0..=0xDF | 0xF1 | 0xF3 => 1,
        _ => 2,
    }
}
