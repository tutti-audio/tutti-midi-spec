//! Helpers the tests of the zone types share.

use tutti_midi1::{MidiChannel, U7};
use tutti_midi1::{
    parameter_number::PitchBendSensitivity,
    parameter_number::{DataEntry, Rpn},
};
use tutti_ump::midi2;
use tutti_ump::midi2::ControlValue;
use tutti_ump::{Address, Group, Message, Ump};

use crate::Zone;
use crate::mcm;
use crate::zone::{Configuration, Kind, MemberCount};

/// The MPE Configuration Message of `zone` in the first Group, as ump carries it: a MIDI 2.0
/// Registered Controller of the triple the message is written to.
pub(crate) fn mcm_of(zone: Zone) -> Ump {
    ump_of(mcm::Message::Configure(zone.configuration()))
}

/// `mcm` as a MIDI 2.0 Registered Controller in the first Group, its count in the top 7 bits.
pub(crate) fn ump_of(mcm: mcm::Message) -> Ump {
    let (channel, parameter, data) = <(MidiChannel, Rpn, DataEntry)>::from(mcm);
    Message::Midi2ChannelVoice(
        Address {
            group: Group::MIN,
            channel,
        },
        midi2::ChannelVoice::RegisteredController {
            controller: parameter,
            value: data.into(),
        },
    )
    .into()
}

/// The triple a Registered Controller of ump carries: the count is the data's MSB and the bits
/// below it are ignored (M2-104 section 7.4.7.1).
pub(crate) fn triple_of(ump: &Ump) -> Option<(MidiChannel, Rpn, DataEntry)> {
    let Message::Midi2ChannelVoice(
        address,
        midi2::ChannelVoice::RegisteredController { controller, value },
    ) = ump.decode().ok()?
    else {
        return None;
    };
    Some((
        address.channel,
        controller,
        DataEntry::new(value.to_u7(), U7::MIN),
    ))
}

pub(crate) const MANAGER: PitchBendSensitivity = Zone::MANAGER_CHANNEL_DEFAULT;
pub(crate) const MEMBER: PitchBendSensitivity = Zone::MEMBER_CHANNEL_DEFAULT;

pub(crate) fn channel(n: u8) -> MidiChannel {
    MidiChannel::new(n).unwrap()
}

pub(crate) fn configuration(kind: Kind, n: u8) -> Configuration {
    Configuration::new(kind, MemberCount::new(n).unwrap())
}

pub(crate) fn zone(kind: Kind, n: u8) -> Zone {
    Zone::from(configuration(kind, n))
}

pub(crate) fn ranged(
    kind: Kind,
    n: u8,
    manager: PitchBendSensitivity,
    member: PitchBendSensitivity,
) -> Zone {
    zone(kind, n)
        .with_manager_channel_pitch_bend_sensitivity(manager)
        .with_member_channel_pitch_bend_sensitivity(member)
}

/// The Pitch Bend Sensitivities of the Manager Channel and of the Member Channels of `zone`.
pub(crate) fn sensitivities(zone: Zone) -> (PitchBendSensitivity, PitchBendSensitivity) {
    (
        zone.pitch_bend_sensitivity(zone.configuration().manager_channel()),
        zone.pitch_bend_sensitivity(zone.configuration().lowest_member_channel()),
    )
}

pub(crate) fn registered(channel: MidiChannel, rpn: Rpn, value: u32) -> Ump {
    Message::Midi2ChannelVoice(
        Address {
            group: Group::MIN,
            channel,
        },
        midi2::ChannelVoice::RegisteredController {
            controller: rpn,
            value: ControlValue::new(value),
        },
    )
    .into()
}
