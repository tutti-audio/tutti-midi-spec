//! [`Message`]: one MIDI 1.0 message read off a byte stream (MIDI 1.0 Detailed Specification,
//! Table I, Summary of Status Bytes).

use crate::MidiChannel;
use crate::sysex;
use crate::{channel_voice, system};

/// A MIDI 1.0 message (Table I), as the byte-stream [`Parser`](crate::data_format::Parser) returns it: a Channel
/// Voice message with its channel, a System Common or Real Time message, or one byte of a System
/// Exclusive message. System Exclusive messages arrive in pieces ([`sysex::Byte`]) because they
/// have no length limit. The enum is not `non_exhaustive`: the MIDI 1.0 message set is closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// A Channel Voice message on a channel.
    ChannelVoice(MidiChannel, channel_voice::Message),
    /// A System Common or System Real Time message.
    System(system::Message),
    /// One byte of a System Exclusive message.
    SysEx(sysex::Byte),
}
