use super::*;
use crate::{Mpe11Zones, testing::*};
use tutti_ump::{NoteNumber, NoteVelocity, Voice2};

#[test]
fn a_packet_that_is_no_mcm_is_refused() {
    let note: Ump = Message::Midi2(
        Address {
            group: MidiGroup::MIN,
            channel: ch(0),
        },
        Voice2::NoteOn {
            note: NoteNumber::new(60).unwrap(),
            velocity: NoteVelocity::new(0x8000),
            attribute: tutti_ump::Attribute::None,
        },
    )
    .into();
    assert_eq!(Mcm::try_from(&note), Err(McmError));
    // An RPN with a different address is not an MCM.
    let other = registered(ch(0), Rpn::PITCH_BEND_SENSITIVITY, 3 << 25);
    assert_eq!(Mcm::try_from(&other), Err(McmError));
    // A MIDI 1.0 Control Change on the MCM's channel is not one either.
    let cc: Ump = Message::Midi1(
        Address {
            group: MidiGroup::MIN,
            channel: ch(0),
        },
        tutti_ump::Voice1::ControlChange {
            controller: tutti_ump::ControllerNumber::RPN_LSB,
            value: U7::new(6).unwrap(),
        },
    )
    .into();
    assert_eq!(Mcm::try_from(&cc), Err(McmError));
}

#[test]
fn an_out_of_range_mcm_is_refused() {
    // RP-053 puts the MCM on Ch1 or Ch16 only; RPN 0x00/0x06 elsewhere is
    // ordinary parameter traffic and must not be read as configuration.
    for c in 1..15 {
        let on = registered(ch(c), Rpn::MPE_CONFIGURATION, 3 << 25);
        assert_eq!(Mcm::try_from(&on), Err(McmError), "channel {c}");
    }
    // A zone has at most 15 member channels: rejected, not clamped, so a bogus
    // count leaves the existing zone alone.
    let too_many = registered(ch(0), Rpn::MPE_CONFIGURATION, 100 << 25);
    assert_eq!(Mcm::try_from(&too_many), Err(McmError));
    let sixteen = registered(ch(15), Rpn::MPE_CONFIGURATION, 16 << 25);
    assert_eq!(Mcm::try_from(&sixteen), Err(McmError));
}

/// An MPE Configuration Message declares its member count in the top 7 bits
/// of the data; the 25 bits below are undefined and ignored (M2-104 section
/// 7.4.7.1).
/// Spec: m2-104/7.4.7.1#5
#[test]
fn an_mcm_ignores_the_low_25_bits_of_its_data() {
    for below in [0, 1, 0x00FF_FFFF, 0x01FF_FFFF] {
        let mcm = registered(ch(0), Rpn::MPE_CONFIGURATION, 7 << 25 | below);
        assert_eq!(
            Mcm::try_from(&mcm),
            Ok(Mcm::Configure {
                zone: MpeZone::Lower,
                members: MemberCount::new(7).unwrap()
            })
        );
        let upper = registered(ch(15), Rpn::MPE_CONFIGURATION, 4 << 25 | below);
        assert_eq!(
            Mcm::try_from(&upper),
            Ok(Mcm::Configure {
                zone: MpeZone::Upper,
                members: MemberCount::new(4).unwrap()
            })
        );
    }
}

#[test]
fn an_mcm_round_trips_and_zero_disables() {
    for z in [MpeZone::Lower, MpeZone::Upper] {
        for n in 1..=15 {
            assert_eq!(
                Mcm::try_from(&mcm_of(zone(z, n))),
                Ok(Mcm::Configure {
                    zone: z,
                    members: MemberCount::new(n).unwrap()
                })
            );
        }
    }
    // Word values from RP-053 / M2-104 section 7.4.7: Registered Controller
    // bank 0 index 6 on the manager channel, the count in the top 7 bits.
    assert_eq!(
        mcm_of(zone(MpeZone::Lower, 7)),
        Ump([0x4020_0006, 7 << 25, 0, 0])
    );
    assert_eq!(
        mcm_of(zone(MpeZone::Upper, 4)),
        Ump([0x402F_0006, 4 << 25, 0, 0])
    );
    // The message names its Group, and a zone that goes has a count of 0.
    let group = MidiGroup::new(5).unwrap();
    let upper = Mpe11Zones::single(zone(MpeZone::Upper, 4));
    assert_eq!(
        Mpe11Zones::configuration(Some(upper), None, group).collect::<Vec<_>>(),
        [Ump([0x452F_0006, 0, 0, 0])]
    );
    // Zero members: the zone is disabled, not a zone.
    let off = registered(ch(0), Rpn::MPE_CONFIGURATION, 0);
    assert_eq!(
        Mcm::try_from(&off),
        Ok(Mcm::Disable {
            zone: MpeZone::Lower
        })
    );
}
