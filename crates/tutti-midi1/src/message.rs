//! [`Message`]: one MIDI 1.0 message read from a byte stream (MIDI 1.0 Detailed Specification,
//! Table I, Summary of Status Bytes).

use crate::MidiChannel;
use crate::sysex;
use crate::{channel_voice, system};

/// One MIDI 1.0 message, as the byte-stream [`Parser`](crate::data_format::Parser) returns it.
///
/// A System Exclusive message has no length limit, so it arrives one [`sysex::Byte`] at a time.
/// The set of MIDI 1.0 messages is closed, so the enum is not `non_exhaustive`.
///
/// # Examples
///
/// A clock tick has no channel, a key press does:
///
/// ```
/// use tutti_midi1::{Message, data_format::parse_exact};
///
/// assert!(matches!(parse_exact(&[0xF8]), Some(Message::System(_))));
/// assert!(matches!(parse_exact(&[0x90, 60, 100]), Some(Message::ChannelVoice(..))));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// A message about playing, on one channel.
    ChannelVoice(MidiChannel, channel_voice::Message),
    /// A System Common or System Real Time message, which is for the whole device.
    System(system::Message),
    /// One piece of a System Exclusive message.
    SysEx(sysex::Byte),
}
