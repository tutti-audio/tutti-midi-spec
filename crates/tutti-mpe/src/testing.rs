//! Helpers the tests of the zone types share.

use tutti_midi1::MidiChannel;
use tutti_midi1::{channel_mode::PitchBendSensitivity, controller::Rpn};
use tutti_ump::channel_voice::ControlValue;
use tutti_ump::midi2;
use tutti_ump::{Address, Message, MidiGroup, Ump};

use crate::zone::Side;
use crate::{Mcm, MemberCount, Mpe11Zone};

/// The MPE Configuration Message of `zone` in the first Group.
pub(crate) fn mcm_of(zone: Mpe11Zone) -> Ump {
    Mcm::Configure {
        zone: zone.side(),
        members: zone.member_count(),
    }
    .to_ump(MidiGroup::MIN)
}

pub(crate) const MANAGER: PitchBendSensitivity = Mpe11Zone::MANAGER_DEFAULT;
pub(crate) const MEMBER: PitchBendSensitivity = Mpe11Zone::MEMBER_DEFAULT;

pub(crate) fn ch(n: u8) -> MidiChannel {
    MidiChannel::new(n).unwrap()
}

pub(crate) fn zone(z: Side, n: u8) -> Mpe11Zone {
    Mpe11Zone::new(z, MemberCount::new(n).unwrap())
}

pub(crate) fn ranged(
    z: Side,
    n: u8,
    manager: PitchBendSensitivity,
    member: PitchBendSensitivity,
) -> Mpe11Zone {
    Mpe11Zone::new(z, MemberCount::new(n).unwrap())
        .manager_range(manager)
        .member_range(member)
}

pub(crate) fn registered(channel: MidiChannel, rpn: Rpn, value: u32) -> Ump {
    Message::Midi2ChannelVoice(
        Address {
            group: MidiGroup::MIN,
            channel,
        },
        midi2::ChannelVoice::Registered {
            controller: rpn,
            value: ControlValue::new(value),
        },
    )
    .into()
}
