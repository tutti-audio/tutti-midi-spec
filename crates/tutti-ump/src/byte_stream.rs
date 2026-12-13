//! MIDI 1.0 on the wire: the bytes of one message, SysEx framing, and the
//! reader that turns a byte stream into [`Message`]s.
//!
//! Every status byte and bit position of the MIDI 1.0 wire lives here.
//! [`ChannelVoice::bytes`](tutti_midi1::channel_voice::ChannelVoice::bytes) and [`System::bytes`](tutti_midi1::system::System::bytes) write it; [`Parser`] reads it
//! one byte at a time, with bounded state and no allocation. The stateless translation
//! to and from MIDI 2.0 values is `crate::midi2::ChannelVoice::from` and [`Message::to_midi1`]; the
//! stateful translation to MIDI 2.0 (Appendix D.3) is [`Translator`].

mod translation;
mod translator;

use crate::sysex7;
pub use translation::{ExtremeValues, IgnoredInMidi2Error, NoMidi1FormError, ignored_in_midi2};
pub use translator::Translator;

use crate::channel_voice::Bank;
use crate::{Address, Form, Message, MidiGroup};
use tutti_midi1::channel_voice::ChannelVoice;
use tutti_midi1::system::System;
use tutti_midi1::wire::{Bytes, Framed, frame};
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_midi1::{channel_voice::ControllerNumber, channel_voice::NoteNumber};

// ---- Bank and SysEx7 framing ----------------------------------------------------

impl Bank {
    /// The two Control Changes that select the bank before a Program Change
    /// (M2-104 Appendix D): CC 0 carries the MSB, CC 32 the LSB.
    #[must_use]
    pub fn bytes(self, channel: MidiChannel) -> [Bytes; 2] {
        let control_change = |controller: ControllerNumber, value: U7| {
            ChannelVoice::control_change(controller, value).bytes(channel)
        };
        [
            control_change(ControllerNumber::BANK_SELECT, self.msb),
            control_change(ControllerNumber::BANK_SELECT_LSB, self.lsb),
        ]
    }
}

impl sysex7::Packet {
    /// The whole message with its delimiters, for a packet that is one
    /// (`Complete`); `None` for a packet that is a part of a longer one.
    #[must_use]
    pub fn framed(&self) -> Option<Framed<'_, u8>> {
        (self.status() == Form::Complete).then(|| frame(self.bytes()))
    }
}

// ---- bytes in ------------------------------------------------------------------

/// The SysEx payload not yet sent: up to one packet's worth, held until a
/// seventh byte or the `0xF7` says whether it is the first, a middle or the
/// last packet.
#[derive(Clone, Copy, Debug)]
struct Run {
    bytes: [u8; 6],
    len: u8,
    /// A `Start` packet has gone out.
    started: bool,
}

impl Run {
    const EMPTY: Self = Self {
        bytes: [0; 6],
        len: 0,
        started: false,
    };

    /// Takes a payload byte; the packet it pushes out when the run is full.
    fn push(&mut self, byte: u8) -> Option<sysex7::Packet> {
        let full = (self.len == 6).then(|| {
            let status = if self.started {
                Form::Continue
            } else {
                Form::Start
            };
            self.started = true;
            self.len = 0;
            sysex7::Packet::new(status, &self.bytes).ok()
        });
        self.bytes[usize::from(self.len)] = byte;
        self.len += 1;
        full.flatten()
    }

    /// The last packet, at the `0xF7`.
    fn finish(self) -> Option<sysex7::Packet> {
        let status = if self.started {
            Form::End
        } else {
            Form::Complete
        };
        sysex7::Packet::new(status, &self.bytes[..usize::from(self.len)]).ok()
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
/// - **SysEx** comes out as [`crate::sysex7::Packet`]s as its bytes arrive: `Start`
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
    group: MidiGroup,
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
/// use tutti_ump::{Message, MidiGroup};
/// use tutti_ump::byte_stream::parse_exact;
///
/// assert!(matches!(parse_exact(MidiGroup::MIN, &[0x90, 60, 100, 0]), Some(Message::Midi1ChannelVoice(..))));
/// assert_eq!(parse_exact(MidiGroup::MIN, &[0x90, 60]), None);
/// ```
#[must_use]
pub fn parse_exact(group: MidiGroup, bytes: &[u8]) -> Option<Message> {
    let (&status, data) = bytes.split_first()?;
    match status {
        0x80..=0xF3 if status != 0xF0 => {
            let data = data.get(..usize::from(data_bytes(status)))?;
            let (d1, d2) = match *data {
                [d1] => (d1, 0),
                [d1, d2] => (d1, d2),
                _ => return None,
            };
            short(group, status, d1, d2)
        }
        0xF6 => Some(Message::System(group, System::TuneRequest)),
        0xF8..=0xFF => Parser::new(group).real_time(status),
        _ => None,
    }
}

impl Parser {
    /// A parser whose messages are on `group`. MIDI 1.0 has no group: a stream
    /// is one cable, so the group is a property of the port it came in on.
    #[must_use]
    pub const fn new(group: MidiGroup) -> Self {
        Self {
            group,
            state: State::Idle,
        }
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
                State::Sysex(run) => run.finish().map(|p| Message::SysEx7(self.group, p)),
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
        Some(Message::System(self.group, system))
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
        (byte == 0xF6).then_some(Message::System(self.group, System::TuneRequest))
    }

    fn data(&mut self, byte: u8) -> Option<Message> {
        let group = self.group;
        match &mut self.state {
            State::Idle => None,
            State::Sysex(run) => run.push(byte).map(|p| Message::SysEx7(group, p)),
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
                short(group, status, d1, d2)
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
fn short(group: MidiGroup, status: u8, d1: u8, d2: u8) -> Option<Message> {
    let u7 = U7::new;
    let u14 = || Some(U14::from_halves(u7(d2)?, u7(d1)?));
    if status >= 0xF0 {
        let system = match status {
            0xF1 => System::TimeCode(u7(d1)?),
            0xF2 => System::SongPosition(u14()?),
            _ => System::SongSelect(u7(d1)?),
        };
        return Some(Message::System(group, system));
    }
    let address = Address {
        group,
        channel: MidiChannel::masked(status),
    };
    let note = || NoteNumber::new(d1);
    let voice = match status >> 4 {
        0x8 => tutti_midi1::channel_voice::ChannelVoice::NoteOff {
            note: note()?,
            velocity: u7(d2)?,
        },
        0x9 => tutti_midi1::channel_voice::ChannelVoice::NoteOn {
            note: note()?,
            velocity: u7(d2)?,
        },
        0xA => tutti_midi1::channel_voice::ChannelVoice::PolyPressure {
            note: note()?,
            pressure: u7(d2)?,
        },
        0xB => tutti_midi1::channel_voice::ChannelVoice::ControlChange {
            controller: ControllerNumber::new(d1)?,
            value: u7(d2)?,
        },
        0xC => tutti_midi1::channel_voice::ChannelVoice::ProgramChange(u7(d1)?),
        0xD => tutti_midi1::channel_voice::ChannelVoice::ChannelPressure(u7(d1)?),
        _ => tutti_midi1::channel_voice::ChannelVoice::PitchBend(u14()?),
    };
    Some(Message::Midi1ChannelVoice(address, voice))
}

#[cfg(test)]
mod tests;
