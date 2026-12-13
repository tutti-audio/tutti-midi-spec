//! Helpers the tests of the zone types share.

use tutti_midi1::{MidiChannel, U7};
use tutti_midi1::{
    parameter_number::PitchBendSensitivity,
    parameter_number::{DataEntry, Rpn},
};
use tutti_ump::midi2;
use tutti_ump::midi2::ControlValue;
use tutti_ump::{Address, Group, Message, Ump};

use crate::zone::{Layout, Side};
use crate::{Mcm, MemberCount, Mpe11Zone};

/// The MPE Configuration Message of `zone` in the first Group, as ump carries it: a MIDI 2.0
/// Registered Controller of the triple the message is written to.
pub(crate) fn mcm_of(zone: Mpe11Zone) -> Ump {
    ump_of(Mcm::Configure(zone.layout()))
}

/// `mcm` as a MIDI 2.0 Registered Controller in the first Group, its count in the top 7 bits.
pub(crate) fn ump_of(mcm: Mcm) -> Ump {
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

pub(crate) const MANAGER: PitchBendSensitivity = Mpe11Zone::MANAGER_DEFAULT;
pub(crate) const MEMBER: PitchBendSensitivity = Mpe11Zone::MEMBER_DEFAULT;

pub(crate) fn ch(n: u8) -> MidiChannel {
    MidiChannel::new(n).unwrap()
}

pub(crate) fn layout(side: Side, n: u8) -> Layout {
    Layout::new(side, MemberCount::new(n).unwrap())
}

pub(crate) fn zone(side: Side, n: u8) -> Mpe11Zone {
    Mpe11Zone::from(layout(side, n))
}

pub(crate) fn ranged(
    side: Side,
    n: u8,
    manager: PitchBendSensitivity,
    member: PitchBendSensitivity,
) -> Mpe11Zone {
    zone(side, n)
        .manager_sensitivity(manager)
        .member_sensitivity(member)
}

/// The Pitch Bend Sensitivities of the Manager Channel and of the Member Channels of `zone`.
pub(crate) fn sensitivities(zone: Mpe11Zone) -> (PitchBendSensitivity, PitchBendSensitivity) {
    (
        zone.bend_sensitivity(zone.layout().manager_channel()),
        zone.bend_sensitivity(zone.layout().first_member()),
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
