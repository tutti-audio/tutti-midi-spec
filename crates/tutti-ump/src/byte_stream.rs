//! Converting between MIDI 1.0 byte streams and UMP packets, and between MIDI 1.0 and
//! MIDI 2.0 messages.
//!
//! - [`Reader`] turns MIDI 1.0 bytes from a port into [`Message`](crate::Message)s on a Group.
//! - [`Message::to_midi1`](crate::Message::to_midi1) turns a message into MIDI 1.0 messages.
//! - [`Message::to_midi2`](crate::Message::to_midi2) and
//!   `crate::midi2::ChannelVoice::try_from` convert one MIDI 1.0 channel voice message to
//!   MIDI 2.0.
//! - [`Translator`] converts a whole stream of MIDI 1.0 packets to MIDI 2.0, combining Control
//!   Change sequences such as RPN/NRPN and Bank Select into single messages.
//!
//! These follow M2-104 Appendix D and M2-115. The MIDI 1.0 bytes themselves are read and
//! written by [`crate::midi1::data_format`].

mod reader;
mod translation;
mod translator;

use crate::sysex7;
pub use reader::{Reader, parse_exact};
pub use translation::{
    ExtremeValues, IgnoredInMidi2Error, NoMidi1FormError, is_ignored_by_midi2_receivers,
};
pub use translator::Translator;

use crate::Form;
use crate::channel_voice::Bank;
use tutti_midi1::channel_voice;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::data_format::{Bytes, SystemExclusive, system_exclusive};
use tutti_midi1::{MidiChannel, U7};

// ---- Bank and SysEx7 framing ----------------------------------------------------

impl Bank {
    /// The two Control Changes that select the bank before a Program Change
    /// (M2-104 Appendix D): CC 0 carries the MSB, CC 32 the LSB.
    #[must_use]
    pub fn to_bytes(self, channel: MidiChannel) -> [Bytes; 2] {
        let control_change = |controller: ControllerNumber, value: U7| {
            channel_voice::Message::control_change(controller, value).to_bytes(channel)
        };
        [
            control_change(ControllerNumber::BANK_SELECT, self.msb),
            control_change(ControllerNumber::BANK_SELECT_LSB, self.lsb),
        ]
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
