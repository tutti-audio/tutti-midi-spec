//! `ControlValue` and `BendValue`: the 32-bit data word of a MIDI 2.0 message,
//! whose whole range is the raw.

use core::cmp::Ordering;
use tutti_midi1::MidiChannel;
use tutti_midi1::{channel_voice::NoteNumber, control_change::ControllerNumber};
use tutti_ump::function_block;
use tutti_ump::midi2;
use tutti_ump::stream::{EndpointDiscovery, FunctionBlockDiscovery, Stream, UmpVersion};
use tutti_ump::{Address, Group, Message, Ump};
use tutti_ump::{midi2::BendValue, midi2::ControlValue};

/// The Pitch Bend data word is `0x8000_0000` at the centre (M2-104 section
/// 7.4.11), the lowest bend is 0 and the highest is `0xFFFF_FFFF`.
#[test]
fn the_bend_centre_is_the_middle_of_the_word() {
    assert_eq!(BendValue::MIN.get(), 0);
    assert_eq!(BendValue::CENTER.get(), 0x8000_0000);
    assert_eq!(BendValue::MAX.get(), u32::MAX);
    let word = |bend| {
        Ump::from(Message::Midi2ChannelVoice(
            MidiChannel::MIN.into(),
            midi2::ChannelVoice::PitchBend(bend),
        ))
        .words()[1]
    };
    assert_eq!(word(BendValue::CENTER), 0x8000_0000);
}

/// A 32-bit controller value is the whole data word of a Control Change (M2-104
/// section 7.4.6), and every `u32` is one: nothing is refused or clamped.
#[test]
fn every_word_is_a_control_value() {
    for raw in [0, 1, 0x7FFF_FFFF, 0x8000_0000, u32::MAX] {
        let packet = Ump::from(Message::Midi2ChannelVoice(
            MidiChannel::MIN.into(),
            midi2::ChannelVoice::ControlChange {
                controller: ControllerNumber::CHANNEL_VOLUME,
                value: ControlValue::new(raw),
            },
        ));
        assert_eq!(packet.words()[1], raw);
        let Ok(Message::Midi2ChannelVoice(_, midi2::ChannelVoice::ControlChange { value, .. })) =
            packet.decode()
        else {
            panic!("a Control Change decodes as one");
        };
        assert_eq!(u32::from(value), raw);
    }
    assert_eq!(ControlValue::CENTER.get(), 0x8000_0000);
}

/// A Per-Note Pitch Bend carries a bend, not a controller value (M2-104 section
/// 7.4.7): it decodes into a `BendValue`.
#[test]
fn a_per_note_bend_decodes_to_a_bend() {
    let packet = Ump::from(Message::Midi2ChannelVoice(
        MidiChannel::MIN.into(),
        midi2::ChannelVoice::PerNotePitchBend {
            note: NoteNumber::new(60).unwrap(),
            value: BendValue::new(0x9000_0000),
        },
    ));
    let Ok(Message::Midi2ChannelVoice(_, midi2::ChannelVoice::PerNotePitchBend { value, .. })) =
        packet.decode()
    else {
        panic!("a Per-Note Pitch Bend decodes as one");
    };
    assert_eq!(value, BendValue::new(0x9000_0000));
}

/// A Function Block Discovery for one block names a block number from 0 to 31
/// (M2-104 section 7.1.7); the number is a checked type, so a request for
/// another one cannot be written, and `0xFF` is the request for all.
/// Spec: m2-104/7.1.7#1
#[test]
fn a_block_request_names_a_number_from_0_to_31() {
    use tutti_ump::stream::{BlockFilter, BlockSelect, Stream};
    assert!(function_block::Number::new(31).is_some());
    assert!(function_block::Number::new(32).is_none());
    assert!(function_block::Number::new(0xFF).is_none());
    for n in [0u8, 17, 31] {
        let request = Ump::from(Message::Stream(Stream::FunctionBlockDiscovery(
            FunctionBlockDiscovery {
                block: BlockSelect::One(function_block::Number::new(n).unwrap()).into(),
                filter: BlockFilter {
                    info: true,
                    name: false,
                },
            },
        )));
        assert_eq!(request.words()[0] >> 8 & 0xFF, u32::from(n));
    }
}

/// An Endpoint Discovery's version compares with the receiver's own as the
/// spec orders versions (M2-104 §7.1.1, Table 5): the major decides, and the
/// minor only between equal majors, so a newer received version is one with a
/// higher major, or the same major and a higher minor.
/// Spec: m2-104/7.1.1#2
#[test]
fn a_received_version_compares_with_the_receivers_own() {
    let own = UmpVersion::V1_1;
    let received =
        |major: u32, minor: u32| match Ump::masked([0xF000_0000 | major << 8 | minor, 0, 0, 0])
            .decode()
        {
            Ok(Message::Stream(Stream::EndpointDiscovery(EndpointDiscovery {
                version, ..
            }))) => version,
            other => panic!("{other:?}"),
        };
    for (major, minor, relation) in [
        (1, 1, Ordering::Equal),
        (1, 2, Ordering::Greater),
        (1, 255, Ordering::Greater),
        (2, 0, Ordering::Greater),
        (2, 255, Ordering::Greater),
        (1, 0, Ordering::Less),
        (0, 255, Ordering::Less),
        (0, 0, Ordering::Less),
    ] {
        assert_eq!(
            received(major, minor).cmp(&own),
            relation,
            "{major}.{minor} against 1.1"
        );
    }
}

/// An address is ordered by Group, then Channel, and shows both as the
/// 1-based numbers a person reads.
#[test]
fn an_address_orders_by_group_then_channel_and_shows_one_based_numbers() {
    let address = |group: u8, channel: u8| Address {
        group: Group::new(group).unwrap(),
        channel: MidiChannel::new(channel).unwrap(),
    };
    assert!(address(0, 15) < address(1, 0));
    assert!(address(2, 3) < address(2, 4));
    assert_eq!(address(0, 9).to_string(), "1:10");
    assert_eq!(address(15, 15).to_string(), "16:16");
    let mut all: Vec<_> = (0..16)
        .flat_map(|g| (0..16).map(move |c| address(g, c)))
        .collect();
    all.reverse();
    all.sort();
    assert!(
        all.iter()
            .enumerate()
            .all(|(i, a)| *a == address((i / 16) as u8, (i % 16) as u8))
    );
}

/// A packet's `Debug` is its message type's words in hex.
#[test]
fn a_packet_debugs_as_the_words_its_message_type_uses() {
    assert_eq!(
        format!("{:?}", Ump::masked([0x4090_3C00, 0x8000_0000, 7, 7])),
        "Ump(40903C00 80000000)"
    );
    assert_eq!(
        format!("{:?}", Ump::masked([0x2090_3C64, 0, 0, 0])),
        "Ump(20903C64)"
    );
}

/// `with_bank` replaces the RPN or NRPN MSB and keeps the LSB, and `with_index` the reverse
/// (M2-104 section 7.4.7: the address is a bank and an index).
#[test]
fn a_parameter_number_replaces_one_half_and_keeps_the_other() {
    use tutti_midi1::U7;
    use tutti_midi1::{parameter_number::Nrpn, parameter_number::Rpn};
    let u7 = |v| U7::new(v).unwrap();
    assert_eq!(
        Rpn::new(u7(1), u7(2)).with_bank(u7(9)),
        Rpn::new(u7(9), u7(2))
    );
    assert_eq!(
        Rpn::new(u7(1), u7(2)).with_index(u7(9)),
        Rpn::new(u7(1), u7(9))
    );
    assert_eq!(
        Nrpn::new(u7(1), u7(2)).with_bank(u7(9)),
        Nrpn::new(u7(9), u7(2))
    );
    assert_eq!(
        Nrpn::new(u7(1), u7(2)).with_index(u7(9)),
        Nrpn::new(u7(1), u7(9))
    );
}

/// M2-104 names the Protocols "MIDI 1.0" and "MIDI 2.0" (section 3) and writes
/// the UMP version as major and minor (Table 5: 1.1); a payload type reads as
/// its bytes through `AsRef<[u8]>`.
#[test]
fn spec_text_forms_display_and_payloads_read_as_bytes() {
    use tutti_ump::Form;
    use tutti_ump::sysex7::{Message as SysEx7Message, Packet, Payload};
    use tutti_ump::sysex8;

    assert_eq!(tutti_ump::stream::Protocol::Midi1.to_string(), "MIDI 1.0");
    assert_eq!(tutti_ump::stream::Protocol::Midi2.to_string(), "MIDI 2.0");
    assert_eq!(UmpVersion::V1_1.to_string(), "1.1");
    assert_eq!(UmpVersion { major: 2, minor: 0 }.to_string(), "2.0");

    let bytes = |x: &dyn AsRef<[u8]>| x.as_ref().to_vec();
    assert_eq!(
        bytes(&Payload::try_from(&[1, 2, 3][..]).unwrap()),
        [1, 2, 3]
    );
    let message = SysEx7Message::try_from(&[0xF0, 0x7E, 0xF7][..]).unwrap();
    assert_eq!(bytes(&message), [0xF0, 0x7E, 0xF7]);
    assert_eq!(
        bytes(&Packet::new(Form::Complete, &[4, 5]).unwrap()),
        [4, 5]
    );
    let stream_id = sysex8::StreamId::new(3);
    assert_eq!(
        bytes(&sysex8::Packet::new(Form::Complete, stream_id, &[6, 7]).unwrap()),
        [6, 7]
    );
    let name = tutti_ump::stream::EndpointName::new("Piano").unwrap();
    assert_eq!(bytes(&name), b"Piano");
}
