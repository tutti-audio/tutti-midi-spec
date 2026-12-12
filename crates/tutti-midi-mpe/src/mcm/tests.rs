use super::*;
use crate::{Mpe11Zones, testing::*};
use tutti_ump::midi1::{ExtremeValues, Midi2Translator};
use tutti_ump::{ControllerNumber, NoteNumber, NoteVelocity, Voice1, Voice2};

/// The Ump of a MIDI 1.0 Control Change `[status, controller, value]` as the spec writes the bytes.
fn midi1(bytes: [u8; 3]) -> Ump {
    let [status, controller, value] = bytes;
    assert_eq!(status & 0xF0, 0xB0, "a Control Change");
    Message::Midi1(
        Address {
            group: MidiGroup::MIN,
            channel: MidiChannel::masked(status & 0x0F),
        },
        Voice1::ControlChange {
            controller: ControllerNumber::new(controller).unwrap(),
            value: U7::new(value).unwrap(),
        },
    )
    .into()
}

/// The MCM a run of MIDI 1.0 Control Changes ends in, through ump's Default Translation. The
/// spec's run has no CC 38 (the LSB "has no function"), so the translator is flushed, which sends
/// the Registered Controller at LSB 0.
fn read_midi1(run: &[[u8; 3]]) -> Result<Mcm, McmError> {
    let mut translator = Midi2Translator::new();
    let mut translated: Vec<Ump> = run
        .iter()
        .filter_map(|&bytes| translator.push(midi1(bytes)))
        .collect();
    translator.flush(|ump| translated.push(ump));
    assert_eq!(translated.len(), 1, "the run is one Registered Controller");
    Mcm::try_from(&translated[0])
}

/// The MIDI 1.0 bytes of `mcm`, as the Control Changes ump writes it as.
fn write_midi1(mcm: Mcm) -> Vec<[u8; 3]> {
    mcm.to_ump(MidiGroup::MIN)
        .decode()
        .unwrap()
        .to_midi1_bytes(ExtremeValues::Scaled)
        .unwrap()
        .map(|bytes| bytes.as_slice().try_into().unwrap())
        .collect()
}

fn configure(zone: MpeZone, members: u8) -> Mcm {
    Mcm::Configure {
        zone,
        members: MemberCount::new(members).unwrap(),
    }
}

/// M1-100 section 2.2.1 and Appendix B.1 to B.4: the messages the examples send, byte for byte,
/// read as the zone each configures; and what we send is those Control Changes, then the LSB of
/// Data Entry, which "has no function" and is zero.
/// Spec: m1-100/2.2.1, m1-100/b.1, m1-100/b.2, m1-100/b.3, m1-100/b.4
#[test]
fn the_examples_of_appendix_b_are_the_bytes_of_their_messages() {
    let examples = [
        // B.1: the Lower Zone with 15 Member Channels.
        ([0xB0, 0x65, 0x00], [0xB0, 0x64, 0x06], [0xB0, 0x06, 0x0F]),
        // B.2: the Lower Zone with 7, and the Upper Zone off.
        ([0xB0, 0x65, 0x00], [0xB0, 0x64, 0x06], [0xB0, 0x06, 0x07]),
        ([0xBF, 0x65, 0x00], [0xBF, 0x64, 0x06], [0xBF, 0x06, 0x00]),
        // B.3: the Upper Zone with 7.
        ([0xBF, 0x65, 0x00], [0xBF, 0x64, 0x06], [0xBF, 0x06, 0x07]),
        // B.4: the Upper Zone with 15.
        ([0xBF, 0x65, 0x00], [0xBF, 0x64, 0x06], [0xBF, 0x06, 0x0F]),
    ];
    let expected = [
        configure(MpeZone::Lower, 15),
        configure(MpeZone::Lower, 7),
        Mcm::Disable {
            zone: MpeZone::Upper,
        },
        configure(MpeZone::Upper, 7),
        configure(MpeZone::Upper, 15),
    ];
    for ((msb, lsb, data), mcm) in examples.into_iter().zip(expected) {
        assert_eq!(read_midi1(&[msb, lsb, data]), Ok(mcm), "{data:02X?}");
        let [status, ..] = msb;
        assert_eq!(
            write_midi1(mcm),
            [msb, lsb, data, [status, 0x26, 0x00]],
            "{mcm:?}"
        );
    }
}

/// "All other values are invalid and should be ignored": the same message on any channel but
/// Channel 1 and 16 is no MCM.
/// Spec: m1-100/2.2.1
#[test]
fn a_message_on_another_channel_than_a_manager_is_refused() {
    for c in 1..15 {
        let run = [[0xB0 | c, 0x65, 0], [0xB0 | c, 0x64, 6], [0xB0 | c, 6, 3]];
        assert_eq!(
            read_midi1(&run),
            Err(McmError::NotManagerChannel(ch(c))),
            "channel {c}"
        );
    }
}

/// Each way a packet is no MCM is its own error.
#[test]
fn a_packet_that_is_no_mcm_is_refused_by_name() {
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
    assert_eq!(Mcm::try_from(&note), Err(McmError::NotRegisteredController));
    // A MIDI 1.0 Control Change is not a Registered Controller until it is translated.
    assert_eq!(
        Mcm::try_from(&midi1([0xB0, 100, 6])),
        Err(McmError::NotRegisteredController)
    );
    // An RPN with a different address is not an MCM.
    let other = registered(ch(0), Rpn::PITCH_BEND_SENSITIVITY, 3 << 25);
    assert_eq!(
        Mcm::try_from(&other),
        Err(McmError::NotConfiguration(Rpn::PITCH_BEND_SENSITIVITY))
    );
    // The check of the address comes before the channel's.
    let elsewhere = registered(ch(4), Rpn::PITCH_BEND_SENSITIVITY, 3 << 25);
    assert_eq!(
        Mcm::try_from(&elsewhere),
        Err(McmError::NotConfiguration(Rpn::PITCH_BEND_SENSITIVITY))
    );
    let on = registered(ch(4), Rpn::MPE_CONFIGURATION, 3 << 25);
    assert_eq!(Mcm::try_from(&on), Err(McmError::NotManagerChannel(ch(4))));
}

/// A zone has at most 15 members: a larger count is refused, not clamped, so a bogus count leaves
/// the zone a receiver has alone.
/// Spec: m1-100/2.2.1
#[test]
fn a_count_of_more_than_fifteen_is_refused_not_clamped() {
    for count in [16, 100, 127] {
        let too_many = registered(ch(0), Rpn::MPE_CONFIGURATION, u32::from(count) << 25);
        assert_eq!(
            Mcm::try_from(&too_many),
            Err(McmError::TooManyMembers(U7::new(count).unwrap()))
        );
    }
}

/// An MPE Configuration Message declares its member count in the top 7 bits of the data; the 25
/// bits below are undefined and ignored (M2-104 section 7.4.7.1).
/// Spec: m2-104/7.4.7.1#5
#[test]
fn an_mcm_ignores_the_low_25_bits_of_its_data() {
    for below in [0, 1, 0x00FF_FFFF, 0x01FF_FFFF] {
        let mcm = registered(ch(0), Rpn::MPE_CONFIGURATION, 7 << 25 | below);
        assert_eq!(Mcm::try_from(&mcm), Ok(configure(MpeZone::Lower, 7)));
        let upper = registered(ch(15), Rpn::MPE_CONFIGURATION, 4 << 25 | below);
        assert_eq!(Mcm::try_from(&upper), Ok(configure(MpeZone::Upper, 4)));
    }
}

/// A message round-trips through its UMP, its words are the Registered Controller of RPN 0/6 with
/// the count in the top 7 bits, and a count of 0 disables the zone.
#[test]
fn an_mcm_round_trips_and_zero_disables() {
    for z in [MpeZone::Lower, MpeZone::Upper] {
        for n in 1..=15 {
            assert_eq!(Mcm::try_from(&mcm_of(zone(z, n))), Ok(configure(z, n)));
        }
    }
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
    let off = registered(ch(0), Rpn::MPE_CONFIGURATION, 0);
    assert_eq!(
        Mcm::try_from(&off),
        Ok(Mcm::Disable {
            zone: MpeZone::Lower
        })
    );
    assert_eq!(
        Mcm::Disable {
            zone: MpeZone::Upper
        }
        .zone(),
        MpeZone::Upper
    );
}

/// What a sender knows of a receiver decides the message: nothing known is always told, a zone
/// that is as wanted is no message, and turning a zone off is not repeated.
#[test]
fn a_message_is_sent_only_when_the_receiver_is_not_as_wanted() {
    let members = MemberCount::new(5).unwrap();
    let other = MemberCount::new(6).unwrap();
    let side = MpeZone::Lower;
    let on = Mcm::Configure {
        zone: side,
        members,
    };
    let off = Mcm::Disable { zone: side };
    assert_eq!(Mcm::between(side, Known::Unknown, Some(members)), Some(on));
    assert_eq!(Mcm::between(side, Known::Unknown, None), Some(off));
    assert_eq!(Mcm::between(side, Known::Off, Some(members)), Some(on));
    assert_eq!(Mcm::between(side, Known::Off, None), None);
    assert_eq!(
        Mcm::between(side, Known::Members(members), Some(members)),
        None
    );
    assert_eq!(
        Mcm::between(side, Known::Members(other), Some(members)),
        Some(on)
    );
    assert_eq!(Mcm::between(side, Known::Members(members), None), Some(off));
}
