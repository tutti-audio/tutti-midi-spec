//! System Exclusive events: data a manufacturer defines (SMF 1.0 section 2.2).

use alloc::boxed::Box;
use tutti_midi1::U7;

#[cfg(doc)]
use super::read::{BuildError, Change};

/// One System Exclusive event in a file (SMF 1.0 section 3.2).
///
/// System Exclusive carries a manufacturer's own data, such as a synthesizer's sounds. On the wire
/// a message starts with the byte `F0` and ends with `F7`.
///
/// Most are [`Complete`](Self::Complete): leave the `F7` out, the writer adds it. A long one can be
/// split into a [`FirstPacket`](Self::FirstPacket) and [`Escape`](Self::Escape) events, the last
/// ending in `F7`, with no other MIDI event between ([`BuildError::SysExInterrupted`],
/// [`BuildError::SysExNotEnded`]).
///
/// Bytes inside a message are 7-bit, below 128. A file whose `F0` event holds a larger byte is read
/// as an [`Escape`](Self::Escape) of the bytes it sends
/// ([`read::Change::SysExEscaped`](super::read::Change::SysExEscaped)).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// A whole message: the bytes between `F0` and `F7`.
    Complete(Box<[U7]>),
    /// The start of a split message: the bytes after `F0`.
    FirstPacket(Box<[U7]>),
    /// Bytes to send as they are (an SMF `F7` event).
    ///
    /// This continues a split message, or carries arbitrary bytes. The file does not say which.
    Escape(Box<[u8]>),
}

impl Event {
    /// Creates a complete message from its bytes.
    ///
    /// Leave out the `F0` and the `F7`. Returns `None` if any byte is 128 or more.
    ///
    /// # Examples
    ///
    /// The message that switches a synthesizer to General MIDI:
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

    /// Creates the first part of a split message.
    ///
    /// Returns `None` if any byte is 128 or more. The `F7` that ends the message goes in the last
    /// part.
    ///
    /// # Examples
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
