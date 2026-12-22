//! A MIDI 1.0 byte stream into UMPs and back (M2-104 section 6.2, "MIDI 1.0 Byte Stream Ports"):
//! [`Reader`] turns the bytes of a port into [`Message`](crate::Message)s on a Group, [`Writer`]
//! turns UMPs back into bytes, and [`parse_exact`] reads bytes that hold exactly the messages they
//! carry.
//!
//! The translation between MIDI 1.0 and MIDI 2.0 messages (Appendix D) is
//! [`translation`](crate::translation). The MIDI 1.0 bytes themselves are read and written
//! by [`crate::midi1::data_format`].

mod reader;
mod writer;

use crate::sysex7;
pub use reader::{Reader, parse_exact};
pub use writer::{Wire, Writer};

use crate::Form;
use crate::midi2::Bank;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::data_format::{Bytes, SystemExclusive, system_exclusive};

// ---- Bank and SysEx7 framing ----------------------------------------------------

impl Bank {
    /// The two Control Changes that select the bank before a Program Change
    /// (M2-104 Appendix D): CC 0 carries the MSB, CC 32 the LSB.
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

    /// The bytes of [`messages`](Self::messages) on `channel`.
    #[must_use]
    pub fn to_bytes(self, channel: MidiChannel) -> [Bytes; 2] {
        self.messages().map(|message| message.to_bytes(channel))
    }
}

impl sysex7::Packet {
    /// The whole message with its delimiters, for a packet that is one
    /// (`Complete`); `None` for a packet that is a part of a longer one.
    #[must_use]
    pub fn framed(&self) -> Option<SystemExclusive<'_, u8>> {
        (self.form() == Form::Complete).then(|| system_exclusive(self.bytes()))
    }
}

#[cfg(test)]
mod tests;
