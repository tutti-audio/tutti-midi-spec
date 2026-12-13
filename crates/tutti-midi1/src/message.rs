//! [`Message`]: one MIDI 1.0 message read off a byte stream.

use crate::MidiChannel;
use crate::channel_voice::ChannelVoice;
use crate::sysex;
use crate::system::System;

/// One MIDI 1.0 message, as the byte-stream [`Parser`](crate::wire::Parser) yields it.
///
/// A System Exclusive message arrives a byte at a time ([`sysex::Byte`]), so the reader's state
/// is bounded. Exhaustive on purpose: MIDI 1.0's message set is closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// A Channel Voice message on a channel.
    ChannelVoice(MidiChannel, ChannelVoice),
    /// A System Common or System Real Time message.
    System(System),
    /// One byte of a System Exclusive message.
    SysEx(sysex::Byte),
}
