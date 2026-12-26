//! Reading and writing the bytes of a MIDI 1.0 port.
//!
//! Older gear sends MIDI as a stream of bytes. [`Reader`] turns those bytes into
//! [`Message`](crate::Message)s, [`Writer`] turns packets back into bytes, and [`parse_exact`]
//! reads bytes that hold exactly one message (M2-104 section 6.2, "MIDI 1.0 Byte Stream Ports").
//!
//! Turning MIDI 1.0 messages into MIDI 2.0 ones is a separate step, in
//! [`translation`](crate::translation). The bytes themselves are defined by
//! [`crate::midi1::data_format`].

mod reader;
mod writer;

use crate::sysex7;
pub use reader::{Reader, parse_exact};
pub use writer::{Pushed, Wire, Writer};

use crate::Form;
use crate::midi2::Bank;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::data_format::{Bytes, SystemExclusive, system_exclusive};

// ---- Bank and SysEx7 framing ----------------------------------------------------

impl Bank {
    /// Returns the two controller messages that select this bank before a Program Change.
    ///
    /// A *bank* is a set of up to 128 sounds. Controller 0 carries the high half of its number and
    /// controller 32 the low half (M2-104 Appendix D). See [`to_bytes`](Self::to_bytes) for an
    /// example.
    #[must_use]
    pub const fn messages(self) -> [channel_voice::Message; 2] {
        [
            channel_voice::Message::ControlChange {
                controller: ControllerNumber::BANK_SELECT,
                value: self.msb,
            },
            channel_voice::Message::ControlChange {
                controller: ControllerNumber::BANK_SELECT_LSB,
                value: self.lsb,
            },
        ]
    }

    /// Returns the MIDI 1.0 bytes of [`messages`](Self::messages) on `channel`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::midi2::Bank;
    ///
    /// let bank = Bank { msb: U7::new(1).unwrap(), lsb: U7::new(2).unwrap() };
    /// let [high, low] = bank.to_bytes(MidiChannel::MIN);
    /// assert_eq!(high.as_slice(), [0xB0, 0, 1]);
    /// assert_eq!(low.as_slice(), [0xB0, 32, 2]);
    /// ```
    #[must_use]
    pub fn to_bytes(self, channel: MidiChannel) -> [Bytes; 2] {
        self.messages().map(|message| message.to_bytes(channel))
    }
}

impl sysex7::Packet {
    /// Returns the MIDI 1.0 bytes of a message that fits in this one packet.
    ///
    /// They start with `0xF0` and end with `0xF7`. Returns `None` for a packet that is only part of
    /// a longer message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex7::Packet;
    /// use tutti_ump::Form;
    ///
    /// let whole = Packet::new(Form::Complete, &[0x7E, 0x09]).unwrap();
    /// assert!(whole.framed().unwrap().eq([0xF0, 0x7E, 0x09, 0xF7]));
    ///
    /// let start = Packet::new(Form::Start, &[0x7E]).unwrap();
    /// assert!(start.framed().is_none());
    /// ```
    #[must_use]
    pub fn framed(&self) -> Option<SystemExclusive<'_, u8>> {
        (self.form() == Form::Complete).then(|| system_exclusive(self.bytes()))
    }
}

#[cfg(test)]
mod tests;
