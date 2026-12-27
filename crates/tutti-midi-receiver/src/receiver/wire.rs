//! A message as it goes to a target, over either protocol.
//!
//! The chase and the report build MIDI 2.0 messages. A MIDI 1.0 target gets what each one
//! translates to, which can be several messages; a writer holds its place among them.

use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7, channel_voice};
use tutti_ump::midi2::ChannelVoice;
use tutti_ump::stream::Protocol;
use tutti_ump::translation::Translation;
use tutti_ump::{Address, Group, Message, Ump};

/// One message of a chase or a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Wire {
    Voice(ChannelVoice),
    /// A Control Change that only MIDI 1.0 has (M2-115 section 3.1): one that selects a
    /// parameter or a bank, or a Data Entry LSB by itself.
    Control(ControllerNumber, U7),
}

impl Wire {
    /// The two Control Changes that select what `msb` and `lsb` name.
    pub(super) fn selection(
        (msb_number, msb): (ControllerNumber, U7),
        (lsb_number, lsb): (ControllerNumber, U7),
    ) -> [Option<Self>; 2] {
        [
            Some(Self::Control(msb_number, msb)),
            Some(Self::Control(lsb_number, lsb)),
        ]
    }

    /// The Null Function by RPN, after which Data Entry reaches no parameter.
    pub(super) fn null_registered() -> [Option<Self>; 2] {
        Self::selection(
            (ControllerNumber::RPN_MSB, U7::MAX),
            (ControllerNumber::RPN_LSB, U7::MAX),
        )
    }

    /// The same by NRPN.
    pub(super) fn null_assignable() -> [Option<Self>; 2] {
        Self::selection(
            (ControllerNumber::NRPN_MSB, U7::MAX),
            (ControllerNumber::NRPN_LSB, U7::MAX),
        )
    }

    /// Returns packet `part` of the message over `protocol`, and whether it is the last. `None`
    /// where the protocol has no such packet: the message has no form in it.
    pub(super) fn packet(
        self,
        group: Group,
        channel: MidiChannel,
        protocol: Protocol,
        part: u8,
    ) -> Option<(Ump, bool)> {
        let address = Address { group, channel };
        match (self, protocol) {
            (Self::Voice(voice), Protocol::Midi2) => {
                (part == 0).then(|| (Message::Midi2ChannelVoice(address, voice).into(), true))
            }
            (Self::Voice(voice), Protocol::Midi1) => {
                let mut packets = Message::Midi2ChannelVoice(address, voice)
                    .to_midi1_soundfont(Translation::Default)
                    .ok()?;
                let count = packets.len();
                let at = usize::from(part);
                let packet = packets.nth(at)?;
                Some((packet.into(), at + 1 == count))
            }
            (Self::Control(controller, value), Protocol::Midi1) => (part == 0).then(|| {
                let voice = channel_voice::Message::control_change(controller, value);
                (Message::Midi1ChannelVoice(address, voice).into(), true)
            }),
            (Self::Control(..), Protocol::Midi2) => None,
        }
    }
}
