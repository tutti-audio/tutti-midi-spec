//! The translation between MIDI 1.0 and MIDI 2.0 messages (M2-104 Appendix D, M2-115), over
//! the MIDI 1.0 bytes [`crate::midi1::wire`] reads and writes.
//!
//! The stateless translation to and from MIDI 2.0 values is `crate::midi2::ChannelVoice::try_from` and
//! [`Message::to_midi1`](crate::Message::to_midi1); the stateful translation to MIDI 2.0
//! (Appendix D.3) is [`Translator`]. The bytes of a port reach a Group through [`Reader`].

mod reader;
mod translation;
mod translator;

use crate::sysex7;
pub use reader::{Reader, parse_exact};
pub use translation::{ExtremeValues, IgnoredInMidi2Error, NoMidi1FormError, receivers_ignore};
pub use translator::Translator;

use crate::channel_voice::Bank;
use crate::sysex7::Form;
use tutti_midi1::channel_voice::ChannelVoice;
use tutti_midi1::controller::ControllerNumber;
use tutti_midi1::wire::{Bytes, Framed, frame};
use tutti_midi1::{MidiChannel, U7};

// ---- Bank and SysEx7 framing ----------------------------------------------------

impl Bank {
    /// The two Control Changes that select the bank before a Program Change
    /// (M2-104 Appendix D): CC 0 carries the MSB, CC 32 the LSB.
    #[must_use]
    pub fn to_bytes(self, channel: MidiChannel) -> [Bytes; 2] {
        let control_change = |controller: ControllerNumber, value: U7| {
            ChannelVoice::control_change(controller, value).to_bytes(channel)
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
    pub fn framed(&self) -> Option<Framed<'_, u8>> {
        (self.form() == Form::Complete).then(|| frame(self.bytes()))
    }
}

#[cfg(test)]
mod tests;
