use tutti_ump::{Message, MidiChannel, U7, Ump, Voice1};

use super::Meta;
#[cfg(doc)]
use super::ReadRepair;
#[cfg(doc)]
use crate::TracksError;

/// An SMF `F0` System Exclusive event (SMF 1.0 section 3: a message always
/// ends with `F7`, so the reader knows it has read all of it; a divided
/// message's last packet ends with it).
///
/// A whole message is [`Complete`](Self::Complete), whose `F7` the writer
/// adds. A divided one is a [`Start`](Self::Start) and then `F7`
/// [`Escape`](SmfEvent::Escape) events, the last ending in `F7`, with no
/// channel message or other `F0` event between ([`TracksError::SysExInterrupted`],
/// [`TracksError::SysExNotEnded`]).
///
/// The payload is 7-bit: `F0` and `F7` are not part of it, and a byte of 128 or
/// more is a status byte, so none can be built ([`complete`](Self::complete),
/// [`start`](Self::start)). A packet that ends in `F7` is a whole message on the
/// wire, so a `Start` never does. A file whose `F0` event holds an 8-bit byte
/// is read as an [`Escape`](SmfEvent::Escape) of the bytes it transmits
/// ([`ReadRepair::SysExEscaped`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SysEx {
    /// A whole message: the bytes between the `F0` and the `F7`, which is not
    /// part of them.
    Complete(Box<[U7]>),
    /// The first packet of a divided message: the bytes after the `F0`.
    Start(Box<[U7]>),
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

    /// The payload.
    #[must_use]
    pub fn data(&self) -> &[U7] {
        let (Self::Complete(data) | Self::Start(data)) = self;
        data
    }
}

/// `bytes` as 7-bit data, `None` if any is 128 or more.
pub(crate) fn seven_bit(bytes: &[u8]) -> Option<Box<[U7]>> {
    bytes.iter().map(|&b| U7::new(b)).collect()
}

/// One event of an SMF track: what a Standard MIDI File holds, so a Group or a
/// packet is not writable.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SmfEvent {
    /// A MIDI 1.0 channel voice message on `channel`.
    Channel {
        /// The channel the status byte names.
        channel: MidiChannel,
        /// The message.
        message: Voice1,
    },
    /// An SMF `F0` System Exclusive event: a whole message or the first packet
    /// of a divided one. Any length, unlike a packet.
    SysEx(SysEx),
    /// An SMF `F7` event: the continuation of a divided System Exclusive
    /// message (its last packet ends in `F7`), or an escape sequence of
    /// arbitrary bytes. Distinct from [`SysEx`](Self::SysEx) because the file
    /// distinguishes them.
    Escape(Box<[u8]>),
    /// An SMF meta event.
    Meta(Meta),
}

impl From<Meta> for SmfEvent {
    fn from(meta: Meta) -> Self {
        Self::Meta(meta)
    }
}

impl SmfEvent {
    /// The packet a channel message plays as (MIDI 1.0 on the first Group),
    /// for an event that is one.
    #[must_use]
    pub fn packet(&self) -> Option<Ump> {
        match self {
            Self::Channel { channel, message } => Some(channel_packet(*channel, *message)),
            _ => None,
        }
    }
}

/// The MIDI 1.0 packet of `message` on `channel` of the first Group.
pub(crate) fn channel_packet(channel: MidiChannel, message: Voice1) -> Ump {
    Message::midi1(channel, message).into()
}
