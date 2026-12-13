use tutti_midi1::{MidiChannel, U7};
use tutti_ump::{Message, Ump};

use super::Meta;
#[cfg(doc)]
use super::ReadRepair;
#[cfg(doc)]
use crate::smf::BuildError;

/// An SMF System Exclusive event (SMF 1.0 section 3.2, `<sysex event>`: an
/// `F0` or an `F7` event; a message always ends with `F7`, so the reader knows
/// it has read all of it, and a divided message's last packet ends with it).
///
/// A whole message is [`Complete`](Self::Complete), whose `F7` the writer
/// adds. A divided one is a [`Start`](Self::Start) and then `F7` events
/// ([`Escape`](Self::Escape)), the last ending in `F7`, with no channel
/// message or other `F0` event between ([`BuildError::SysExInterrupted`],
/// [`BuildError::SysExNotEnded`]).
///
/// The payload is 7-bit: `F0` and `F7` are not part of it, and a byte of 128 or
/// more is a status byte, so none can be built ([`complete`](Self::complete),
/// [`start`](Self::start)). A packet that ends in `F7` is a whole message on the
/// wire, so a `Start` never does. A file whose `F0` event holds an 8-bit byte
/// is read as an [`Escape`](Self::Escape) of the bytes it transmits
/// ([`ReadRepair::SysExEscaped`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SysEx {
    /// A whole message: the bytes between the `F0` and the `F7`, which is not
    /// part of them.
    Complete(Box<[U7]>),
    /// The first packet of a divided message: the bytes after the `F0`.
    Start(Box<[U7]>),
    /// An SMF `F7` event: the continuation of a divided message (its last
    /// packet ends in `F7`), or an escape sequence of arbitrary bytes. The
    /// file does not tell them apart, so neither does this: the bytes are all
    /// the transmitter is to send.
    Escape(Box<[u8]>),
}

impl SysEx {
    /// A whole message of `bytes`, `None` if one is 128 or more.
    #[must_use]
    pub fn complete(bytes: &[u8]) -> Option<Self> {
        seven_bit(bytes).map(Self::Complete)
    }

    /// The first packet of a divided message of `bytes`, `None` if one is 128
    /// or more (the `F7` that ends the message is in its last packet).
    #[must_use]
    pub fn start(bytes: &[u8]) -> Option<Self> {
        seven_bit(bytes).map(Self::Start)
    }
}

/// `bytes` as 7-bit data, `None` if any is 128 or more.
pub(crate) fn seven_bit(bytes: &[u8]) -> Option<Box<[U7]>> {
    bytes.iter().map(|&b| U7::new(b)).collect()
}

/// One event of an SMF track: what a Standard MIDI File holds, so a Group or a
/// packet is not writable.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// A MIDI 1.0 channel voice message on `channel`.
    Midi {
        /// The channel the status byte names.
        channel: MidiChannel,
        /// The message.
        message: tutti_midi1::channel_voice::ChannelVoice,
    },
    /// An SMF System Exclusive event, `F0` or `F7`. Any length, unlike a packet.
    SysEx(SysEx),
    /// An SMF meta event.
    Meta(Meta),
}

impl From<Meta> for Event {
    fn from(meta: Meta) -> Self {
        Self::Meta(meta)
    }
}

/// The MIDI 1.0 packet of `message` on `channel` of the first Group.
pub(crate) fn channel_packet(
    channel: MidiChannel,
    message: tutti_midi1::channel_voice::ChannelVoice,
) -> Ump {
    Message::midi1(channel, message).into()
}
