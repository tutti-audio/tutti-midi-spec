use tutti_midi1::{MidiChannel, U7};
use tutti_ump::{Message, Ump};

use super::Meta;
#[cfg(doc)]
use super::ReadRepair;
#[cfg(doc)]
use crate::smf::BuildError;

/// A System Exclusive event in an SMF (SMF 1.0 section 3.2).
///
/// A short message is [`Complete`](Self::Complete); you leave out the closing
/// `F7`, which the writer adds. A long message can be split into a
/// [`Start`](Self::Start) followed by [`Escape`](Self::Escape) events, the last
/// ending with `F7`, with no other MIDI event between them
/// ([`BuildError::SysExInterrupted`], [`BuildError::SysExNotEnded`]).
///
/// Bytes inside a message are 7-bit: [`complete`](Self::complete) and
/// [`start`](Self::start) return `None` if any byte is 128 or more, and `F0`
/// and `F7` are not part of the data. A file whose `F0` event holds a byte of
/// 128 or more is read as an [`Escape`](Self::Escape) of the bytes it transmits
/// ([`ReadRepair::SysExEscaped`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SysEx {
    /// A whole message: the bytes between the `F0` and the `F7`, which is not
    /// part of them.
    Complete(Box<[U7]>),
    /// The first packet of a divided message: the bytes after the `F0`.
    Start(Box<[U7]>),
    /// The continuation of a split message, or arbitrary bytes to transmit (an
    /// SMF `F7` event). The file format does not tell the two apart, so neither
    /// does this crate: it holds exactly the bytes to send.
    Escape(Box<[u8]>),
}

impl SysEx {
    /// Returns a complete message of `bytes`, or `None` if any byte is 128 or
    /// more. Leave out the closing `F7`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::SysEx;
    ///
    /// assert!(SysEx::complete(&[0x7E, 0x7F, 0x09, 0x01]).is_some());
    /// assert!(SysEx::complete(&[0x80]).is_none());
    /// ```
    #[must_use]
    pub fn complete(bytes: &[u8]) -> Option<Self> {
        seven_bit(bytes).map(Self::Complete)
    }

    /// Returns the first packet of a split message of `bytes`, or `None` if
    /// any byte is 128 or more. The `F7` that ends the message is in its last
    /// packet.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::SysEx;
    ///
    /// assert!(SysEx::start(&[0x43, 0x12]).is_some());
    /// assert!(SysEx::start(&[0xF7]).is_none());
    /// ```
    #[must_use]
    pub fn start(bytes: &[u8]) -> Option<Self> {
        seven_bit(bytes).map(Self::Start)
    }
}

/// `bytes` as 7-bit data, `None` if any is 128 or more.
pub(crate) fn seven_bit(bytes: &[u8]) -> Option<Box<[U7]>> {
    bytes.iter().map(|&b| U7::new(b)).collect()
}

/// One event in an SMF track: a MIDI 1.0 channel message, a System Exclusive
/// message or a meta event.
///
/// An SMF event has no Group, unlike a UMP packet.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// A MIDI 1.0 channel voice message on `channel`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::Event;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::{ChannelVoice, NoteNumber};
    ///
    /// let message = ChannelVoice::note_on(NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// let event = Event::Midi { channel: MidiChannel::MIN, message };
    /// assert!(matches!(event, Event::Midi { channel, .. } if channel == MidiChannel::MIN));
    /// ```
    Midi {
        /// The channel the status byte names.
        channel: MidiChannel,
        /// The message.
        message: tutti_midi1::channel_voice::ChannelVoice,
    },
    /// A System Exclusive event of any length.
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
