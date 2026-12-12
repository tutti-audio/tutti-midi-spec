//! Helpers the tests of the zone types share.

use tutti_ump::{Address, ControlValue, Message, MidiChannel, MidiGroup, Rpn, Ump, Voice2};

use crate::{MemberCount, Mpe11Zone, Mpe11Zones, MpeZone, PitchBendSensitivity};

/// The MPE Configuration Message of `zone` in the first Group.
pub(crate) fn mcm_of(zone: Mpe11Zone) -> Ump {
    let zones = Some(Mpe11Zones::single(zone));
    Mpe11Zones::configuration(None, zones, MidiGroup::MIN)
        .next()
        .unwrap()
}

pub(crate) const MANAGER: PitchBendSensitivity = PitchBendSensitivity::MPE_MANAGER_DEFAULT;
pub(crate) const MEMBER: PitchBendSensitivity = PitchBendSensitivity::MPE_MEMBER_DEFAULT;

pub(crate) fn ch(n: u8) -> MidiChannel {
    MidiChannel::new(n).unwrap()
}

pub(crate) fn zone(z: MpeZone, n: u8) -> Mpe11Zone {
    ranged(
        z,
        n,
        PitchBendSensitivity::MPE_MANAGER_DEFAULT,
        PitchBendSensitivity::MPE_MEMBER_DEFAULT,
    )
}

pub(crate) fn ranged(
    z: MpeZone,
    n: u8,
    manager: PitchBendSensitivity,
    member: PitchBendSensitivity,
) -> Mpe11Zone {
    Mpe11Zone::new(z, MemberCount::new(n).unwrap(), manager, member)
}

pub(crate) fn registered(channel: MidiChannel, rpn: Rpn, value: u32) -> Ump {
    Message::Midi2(
        Address {
            group: MidiGroup::MIN,
            channel,
        },
        Voice2::Registered {
            controller: rpn,
            value: ControlValue::new(value),
        },
    )
    .into()
}
