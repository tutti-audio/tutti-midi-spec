//! The system exclusive events of a Standard MIDI File (SMF 1.0 section 2.2,
//! "&lt;sysex event&gt;"): the [`Event`] of a complete message, a first packet or an
//! escape.

use alloc::boxed::Box;
use tutti_midi1::U7;

#[cfg(doc)]
use super::read::{BuildError, Change};

/// A System Exclusive event in an SMF (SMF 1.0 section 3.2).
///
/// A short message is [`Complete`](Self::Complete); you leave out the closing
/// `F7`, which the writer adds. A long message can be split into a
/// [`FirstPacket`](Self::FirstPacket) followed by [`Escape`](Self::Escape) events, the last
/// ending with `F7`, with no other MIDI event between them
/// ([`BuildError::SysExInterrupted`], [`BuildError::SysExNotEnded`]).
///
/// Bytes inside a message are 7-bit: [`complete`](Self::complete) and
/// [`first_packet`](Self::first_packet) return `None` if any byte is 128 or more, and `F0`
/// and `F7` are not part of the data. A file whose `F0` event holds a byte of
/// 128 or more is read as an [`Escape`](Self::Escape) of the bytes it transmits
/// ([`read::Change::SysExEscaped`](super::read::Change::SysExEscaped)).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// A whole message: the bytes between the `F0` and the `F7`, which is not
    /// part of them.
    Complete(Box<[U7]>),
    /// The first packet of a divided message: the bytes after the `F0`.
    FirstPacket(Box<[U7]>),
    /// The continuation of a split message, or arbitrary bytes to transmit (an
    /// SMF `F7` event). The file format does not tell the two apart, so neither
    /// does this crate: it holds exactly the bytes to send.
    Escape(Box<[u8]>),
}

impl Event {
    /// Returns a complete message of `bytes`, or `None` if any byte is 128 or
    /// more. Leave out the closing `F7`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::sysex;
    ///
    /// assert!(sysex::Event::complete(&[0x7E, 0x7F, 0x09, 0x01]).is_some());
    /// assert!(sysex::Event::complete(&[0x80]).is_none());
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
    /// use tutti_midi_file::smf::sysex;
    ///
    /// assert!(sysex::Event::first_packet(&[0x43, 0x12]).is_some());
    /// assert!(sysex::Event::first_packet(&[0xF7]).is_none());
    /// ```
    #[must_use]
    pub fn first_packet(bytes: &[u8]) -> Option<Self> {
        seven_bit(bytes).map(Self::FirstPacket)
    }
}

/// `bytes` as 7-bit data, `None` if any is 128 or more.
pub(crate) fn seven_bit(bytes: &[u8]) -> Option<Box<[U7]>> {
    bytes.iter().map(|&b| U7::new(b)).collect()
}
