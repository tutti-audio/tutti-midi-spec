use super::testing::{SOURCE_MUID, decoded_message, header, not_understood};
use crate::ack;
use crate::discovery::Categories;
use crate::discovery::DiscoveryData;
use crate::discovery::ReceivableMaximumSysExMessageSize;
use crate::discovery::ReplyData;
use crate::header::Destination;
use crate::header::DeviceId;
use crate::header::Header;
use crate::header::Muid;
use crate::management;
use crate::management::StatusMessage;
use crate::management::endpoint;
use crate::message;
use crate::message::Decoded;
use crate::message::MESSAGE_FORMAT_VERSION;
use crate::message::NotUnderstood;
use crate::message::is_property_exchange;
use crate::message::is_set_profile_on;
use crate::nak;
use crate::profile_configuration;
use crate::property_exchange::ChunkNumber;
use crate::property_exchange::RequestId;
use crate::timeout;
use tutti_midi_testing::payload;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_midi1::device_inquiry::SoftwareRevisionLevel;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::Group;
use tutti_ump::function_block::MidiCiVersion;
use tutti_ump::stream::ProductInstanceId;
use tutti_units::OutOfRange;

/// Spec: m2-101/3.3#1
#[test]
fn muid_refuses_the_reserved_range_and_the_broadcast_value() {
    assert_eq!(Muid::new(0).map(Muid::get), Some(0));
    assert_eq!(Muid::new(0x0FFF_FEFF).map(Muid::get), Some(0x0FFF_FEFF));
    // The reserved range, both ends, and the broadcast value (§3.3).
    for raw in [0x0FFF_FF00, 0x0FFF_FF01, 0x0FFF_FFFE, Muid::BROADCAST_RAW] {
        assert_eq!(Muid::new(raw), None, "{raw:#x}");
        assert_eq!(Muid::try_from(raw), Err(OutOfRange::<Muid>(raw)));
    }
    // Past 28 bits.
    assert_eq!(Muid::new(0x1000_0000), None);
    assert_eq!(Muid::new(u32::MAX), None);
    assert_eq!(u32::from(Muid::new(0x0123_4567).unwrap()), 0x0123_4567);
    assert_eq!(Muid::try_from(7).map(Muid::get), Ok(7));
}

#[test]
fn muid_round_trips_through_wire_bytes() {
    for raw in [0u32, 1, 0x0123_4567, 0x0FFF_FEFF] {
        let m = Muid::new(raw).unwrap();
        assert_eq!(Muid::from_le_bytes(m.to_le_bytes()), Some(m));
    }
    // Least significant seven bits first.
    assert_eq!(
        Muid::new(0x0123_4567).unwrap().to_le_bytes(),
        [0x67, 0x0A, 0x0D, 0x09]
    );
    // A byte with its top bit set, and the reserved range, are not a MUID.
    assert_eq!(Muid::from_le_bytes([0x80, 0, 0, 0]), None);
    assert_eq!(Muid::from_le_bytes([0x7F, 0x7F, 0x7F, 0x7F]), None);
    assert_eq!(Muid::from_le_bytes([0x00, 0x7E, 0x7F, 0x7F]), None);
}

fn sample_body() -> DiscoveryData {
    DiscoveryData::new(
        IdentityReply {
            manufacturer: ManufacturerId::new([0, 0x21, 0x09]).unwrap(),
            family_code: U14::from_le_bytes([0x34, 0x24]).unwrap(),
            family_member_code: U14::from_le_bytes([0x55, 0x00]).unwrap(),
            software_revision_level: SoftwareRevisionLevel::from(
                [1, 2, 3, 4].map(|raw| U7::new(raw).unwrap()),
            ),
        },
        Categories::PROFILE_CONFIGURATION,
        ReceivableMaximumSysExMessageSize::new(512).unwrap(),
    )
}

fn sample() -> DiscoveryData {
    sample_body()
}

fn sample_reply() -> ReplyData {
    let body = sample_body();
    ReplyData::new(
        body.identity,
        body.categories,
        body.receivable_maximum_sysex_message_size,
    )
}

/// A broadcast Invalidate MUID with the target `5`, as bytes.
fn invalidate() -> Vec<u8> {
    message::Message::Management(management::Message::InvalidateMuid(
        management::InvalidateMuid {
            header: header(),
            target: Muid::new(5).unwrap(),
        },
    ))
    .encode()
    .as_bytes()
    .to_vec()
}

#[test]
fn invalidate_muid_round_trips() {
    let message = message::Message::Management(management::Message::InvalidateMuid(
        management::InvalidateMuid {
            header: header(),
            target: Muid::new(0x0ABC_DEF0 & 0x0FFF_FFFF).unwrap(),
        },
    ));
    let bytes = message.encode();
    assert_eq!(
        &bytes.as_bytes()[..5],
        [0x7E, 0x7F, 0x0D, 0x7E, MESSAGE_FORMAT_VERSION.get()],
        "§5.2.1 Table 5"
    );
    assert_eq!(&bytes.as_bytes()[9..13], [0x7F; 4], "broadcast destination");
    assert_eq!(decoded_message(payload(bytes.as_bytes())), message);
}

#[test]
fn a_reply_keeps_the_device_it_goes_to() {
    let message = message::Message::Management(management::Message::Nak(management::Nak {
        header: header(),
        destination: Muid::new(0x0042_4242).unwrap(),
        nak: StatusMessage::new(U7::new(0x20).unwrap(), nak::Status::MessageNotSupported),
    }));
    let bytes = message.encode();
    assert_eq!(
        &bytes.as_bytes()[9..13],
        Muid::new(0x0042_4242).unwrap().to_le_bytes()
    );
    assert_eq!(decoded_message(payload(bytes.as_bytes())), message);
    assert_eq!(
        message.destination(),
        Destination::Muid(Muid::new(0x0042_4242).unwrap())
    );
}

#[test]
fn non_ci_sysex_is_not_ci() {
    // Not `7E <id> 0D ...`: a manufacturer message, a different Universal
    // SysEx sub-ID#1, and a message too short for the preamble.
    assert_eq!(
        message::Message::decode(payload(&[0x01, 0x02, 0x03])),
        Decoded::NotCi
    );
    let mut other = invalidate();
    other[2] = 0x06;
    assert_eq!(message::Message::decode(payload(&other)), Decoded::NotCi);
    assert_eq!(
        message::Message::decode(payload(&invalidate()[..12])),
        Decoded::NotCi
    );
}

// §5.3 and §5.11: a device owes a NAK to a message it does not understand, so a
// message that is not read keeps the header it was addressed by. This is the
// NotUnderstood of a sub-ID#2 no message uses (0x3E), a kind this codec does not model.
#[test]
fn a_message_that_is_not_read_keeps_its_header() {
    let mut bytes = invalidate();
    bytes[1] = 0x03; // Device ID: channel 4
    bytes[3] = 0x3E; // no message
    bytes[4] = 0x01;
    let got = not_understood(payload(&bytes));
    assert_eq!(
        got,
        NotUnderstood {
            device_id: 0x03,
            sub_id2: U7::new(0x3E).unwrap(),
            message_format_version: 0x01,
            source: Some(Muid::new(SOURCE_MUID).unwrap()),
            destination: Some(Destination::Broadcast),
            reason: message::Reason::MessageNotSupported,
        }
    );
    // The NAK is addressed to the sender, from `own`, on the same Device ID,
    // naming the message, with the message-not-supported status (Table 16 0x01).
    let reply = got
        .nak(Muid::new(0x77).unwrap())
        .expect("the sender is known");
    assert_eq!(
        reply,
        message::Message::Management(management::Message::Nak(management::Nak {
            header: Header {
                device_id: DeviceId::Channel(MidiChannel::new(3).unwrap()),
                message_format_version: MESSAGE_FORMAT_VERSION,
                source: Muid::new(0x77).unwrap(),
            },
            destination: Muid::new(SOURCE_MUID).unwrap(),
            nak: StatusMessage::new(U7::new(0x3E).unwrap(), nak::Status::MessageNotSupported),
        }))
    );
    assert_eq!(decoded_message(payload(reply.encode().as_bytes())), reply);
}

// §5.3: a message whose Message Format Version has reserved bits set is
// answered with a NAK (error code 0x02); §5.4: the NAK uses the receiver's own
// Message Format Version and Status Code 0x02.
/// Spec: m2-101/5.3#7, m2-101/5.2.1#4
#[test]
fn reserved_version_bits_are_nakked_with_0x02_in_the_receivers_version() {
    for version in [0x20, 0x40, 0x60, 0x7F] {
        let mut bytes = invalidate();
        bytes[4] = version;
        let got = not_understood(payload(&bytes));
        assert_eq!(
            got.reason,
            message::Reason::ReservedVersionBits,
            "{version:#x}"
        );
        assert_eq!(
            got.message_format_version, version,
            "the version as sent is kept"
        );
        let message::Message::Management(management::Message::Nak(management::Nak {
            header,
            nak,
            ..
        })) = got.nak(Muid::new(9).unwrap()).unwrap()
        else {
            panic!("a NAK")
        };
        assert_eq!(nak.status, nak::Status::VersionNotSupported);
        assert_eq!(header.message_format_version, MESSAGE_FORMAT_VERSION);
    }
}

// §5.4: Message Format Version 0x00 is deprecated.
/// Spec: m2-101/5.4#3, m2-101/5.4#2
#[test]
fn version_zero_is_refused() {
    let mut bytes = invalidate();
    bytes[4] = 0x00;
    assert_eq!(
        not_understood(payload(&bytes)).reason,
        message::Reason::DeprecatedVersion
    );
}

// §5.3: a device that receives a version higher than its own processes only the
// fields of its own version and ignores any appended ones: a version the reserved bits do not
// forbid is read, with what it appended.
/// Spec: m2-101/5.3#5, m2-101/5.4#6, m2-101/5.4.1#1, m2-101/5.4.1#2
#[test]
fn a_higher_version_is_read_and_its_appended_fields_ignored() {
    let mut bytes = invalidate();
    bytes[4] = 0x05;
    bytes.extend_from_slice(&[0x11, 0x22]);
    let message::Message::Management(management::Message::InvalidateMuid(
        management::InvalidateMuid { header, target },
    )) = decoded_message(payload(&bytes))
    else {
        panic!("Invalidate MUID")
    };
    assert_eq!(
        header.message_format_version,
        MidiCiVersion::new(5).unwrap()
    );
    assert_eq!(target, Muid::new(5).unwrap());
}

// §3.2.1 Table 5: Device IDs 0x10 to 0x7D are reserved.
#[test]
fn a_reserved_device_id_is_refused() {
    for id in [0x10, 0x11, 0x40, 0x7D] {
        let mut bytes = invalidate();
        bytes[1] = id;
        let got = not_understood(payload(&bytes));
        assert_eq!(got.reason, message::Reason::ReservedDeviceId, "{id:#x}");
        // The NAK still goes out, on the Function Block.
        let message::Message::Management(management::Message::Nak(management::Nak {
            header,
            nak,
            ..
        })) = got.nak(Muid::new(9).unwrap()).unwrap()
        else {
            panic!("a NAK")
        };
        assert_eq!(header.device_id, DeviceId::FunctionBlock);
        assert_eq!(nak.status, nak::Status::Malformed);
    }
    let mut bytes = invalidate();
    bytes[1] = 0x7F;
    let message::Message::Management(management::Message::InvalidateMuid(
        management::InvalidateMuid { header, .. },
    )) = decoded_message(payload(&bytes))
    else {
        panic!("Invalidate MUID")
    };
    assert_eq!(header.device_id, DeviceId::FunctionBlock);
}

// §5.2.1 defers a message's Device ID to its table; Tables 6, 8, 9, 11 and 12
// (Discovery, its Reply, Inquiry: Endpoint, its Reply, Invalidate MUID) list `7F`
// only, so any other Device ID is a malformed message (NAK 0x41, §5.11).
#[test]
fn a_device_id_other_than_the_function_block_is_malformed_where_the_table_lists_only_7f() {
    let (source, destination) = (Muid::new(SOURCE_MUID).unwrap(), Muid::new(9).unwrap());
    let body = DiscoveryData::new(
        tutti_midi_testing::device_identity_one_byte_manufacturer(),
        Categories::PROFILE_CONFIGURATION,
        ReceivableMaximumSysExMessageSize::new(512).unwrap(),
    );
    let messages = [
        message::Message::Management(management::Message::Discovery(management::Discovery {
            header: Header::new(source),
            data: body,
        })),
        message::Message::Management(management::Message::ReplyToDiscovery(
            management::ReplyToDiscovery {
                header: Header::new(source),
                destination,
                data: ReplyData::new(
                    body.identity,
                    body.categories,
                    body.receivable_maximum_sysex_message_size,
                ),
            },
        )),
        message::Message::Management(management::Message::InvalidateMuid(
            management::InvalidateMuid {
                header: header(),
                target: destination,
            },
        )),
        message::Message::Management(management::Message::EndpointInquiry(
            management::EndpointInquiry {
                header: header(),
                destination,
                status: endpoint::Status::ProductInstanceId,
            },
        )),
        message::Message::Management(management::Message::ReplyToEndpointInformation(
            management::ReplyToEndpointInformation {
                header: header(),
                destination,
                information_data: endpoint::Information::ProductInstanceId(
                    ProductInstanceId::new("a").unwrap(),
                ),
            },
        )),
    ];
    for message in messages {
        let bytes = message.encode();
        assert_eq!(decoded_message(payload(bytes.as_bytes())), message);
        for id in (0x00..=0x0F).chain([0x7E]) {
            let mut moved = bytes.as_bytes().to_vec();
            moved[1] = id;
            let got = not_understood(payload(&moved));
            assert_eq!(
                got.reason,
                message::Reason::Malformed,
                "{message:?} at {id:#x}"
            );
            let message::Message::Management(management::Message::Nak(management::Nak {
                nak, ..
            })) = got.nak(destination).unwrap()
            else {
                panic!("a NAK")
            };
            assert_eq!(nak.status, nak::Status::Malformed);
        }
    }
}

#[test]
fn a_source_no_device_can_own_is_unread_with_nobody_to_answer() {
    // The broadcast value as the source (bytes 5 to 8) is malformed; as the
    // destination it is fine.
    let mut bytes = invalidate();
    bytes[5..9].copy_from_slice(&[0x7F; 4]);
    let got = not_understood(payload(&bytes));
    assert_eq!(got.reason, message::Reason::InvalidSourceMuid);
    assert_eq!(got.source, None);
    assert_eq!(got.nak(Muid::new(9).unwrap()), None);
    // A reserved value as the invalidated target is malformed too, but the
    // header is fine, so it can be answered.
    let mut bytes = invalidate();
    bytes[13..17].copy_from_slice(&[0x00, 0x7E, 0x7F, 0x7F]);
    let got = not_understood(payload(&bytes));
    assert_eq!(got.reason, message::Reason::Malformed);
    assert!(got.nak(Muid::new(9).unwrap()).is_some());
    // A reserved destination.
    let mut bytes = invalidate();
    bytes[9..13].copy_from_slice(&[0x00, 0x7E, 0x7F, 0x7F]);
    assert_eq!(
        not_understood(payload(&bytes)).reason,
        message::Reason::InvalidDestinationMuid
    );
}

// §3.3.3: the Broadcast MUID is used only for a short list of messages,
// Discovery and Invalidate MUID among them; Tables 6 and 12 give those two the
// Broadcast MUID as destination. So the other three kinds refuse it, and those
// two refuse a unicast one.
/// Spec: m2-101/3.3.3#2, m2-101/3.3.3#3
#[test]
fn the_broadcast_rule_applies_in_both_directions() {
    let mut discovery_to_one =
        message::Message::Management(management::Message::Discovery(management::Discovery {
            header: Header::new(Muid::new(SOURCE_MUID).unwrap()),
            data: sample(),
        }))
        .encode()
        .as_bytes()
        .to_vec();
    discovery_to_one[9..13].copy_from_slice(&Muid::new(7).unwrap().to_le_bytes());
    assert_eq!(
        not_understood(payload(&discovery_to_one)).reason,
        message::Reason::WrongDestination
    );

    let mut invalidate_to_one = invalidate();
    invalidate_to_one[9..13].copy_from_slice(&Muid::new(7).unwrap().to_le_bytes());
    assert_eq!(
        not_understood(payload(&invalidate_to_one)).reason,
        message::Reason::WrongDestination
    );

    for message in [
        message::Message::Management(management::Message::ReplyToDiscovery(
            management::ReplyToDiscovery {
                header: Header::new(Muid::new(SOURCE_MUID).unwrap()),
                destination: Muid::new(7).unwrap(),
                data: sample_reply(),
            },
        )),
        message::Message::Management(management::Message::Ack(management::Ack {
            header: header(),
            destination: Muid::new(7).unwrap(),
            ack: StatusMessage::new(U7::new(0x34).unwrap(), ack::Status::Ack),
        })),
        message::Message::Management(management::Message::Nak(management::Nak {
            header: header(),
            destination: Muid::new(7).unwrap(),
            nak: StatusMessage::new(U7::new(0x34).unwrap(), nak::Status::Nak),
        })),
    ] {
        let mut bytes = message.encode().as_bytes().to_vec();
        assert_eq!(decoded_message(payload(&bytes)), message);
        bytes[9..13].copy_from_slice(&[0x7F; 4]);
        assert_eq!(
            not_understood(payload(&bytes)).reason,
            message::Reason::WrongDestination,
            "{message:?}"
        );
    }
}

// An ACK or a NAK is never answered with a NAK.
#[test]
fn an_unreadable_ack_or_nak_is_not_nakked() {
    for kind in [management::Ack::SUB_ID_2, management::Nak::SUB_ID_2] {
        let mut bytes = invalidate();
        bytes[3] = kind.get();
        bytes.truncate(13); // a unicast body is missing: malformed
        bytes[9..13].copy_from_slice(&Muid::new(7).unwrap().to_le_bytes());
        bytes.extend_from_slice(&[0x01, 0x00, 0x00, 0, 0, 0, 0, 0, 0x05, 0x00]); // ml 5, no text
        let got = not_understood(payload(&bytes));
        assert_eq!(got.reason, message::Reason::Malformed);
        assert_eq!(got.nak(Muid::new(9).unwrap()), None);
    }
}

/// M2-101 Table 5: `7E` is the Group and `7F` the Function Block; each is the Device ID
/// and the Profile target of its own byte.
#[test]
fn a_group_and_a_function_block_are_the_device_id_and_profile_target_of_their_byte() {
    for (id, byte, target) in [
        (
            DeviceId::Group,
            0x7E,
            profile_configuration::Destination::Group,
        ),
        (
            DeviceId::FunctionBlock,
            0x7F,
            profile_configuration::Destination::FunctionBlock,
        ),
    ] {
        assert_eq!(id.get(), byte);
        assert_eq!(target.address(), id);
    }
}

#[test]
fn the_device_id_is_a_range_checked_value() {
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};
    let c = RangeContract {
        new: DeviceId::new,
        get: DeviceId::get,
        valid: &[0x00, 0x05, 0x0F, 0x7E, 0x7F],
        invalid: &[0x10, 0x7D, 0x80, 0xFF],
    };
    check_range_contract(&c);
}

/// The ranged values of the CI messages keep the range-checked contract at
/// each edge of their spec range.
#[test]
fn the_ci_ranged_values_keep_the_range_contract() {
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};
    check_range_contract(&RangeContract {
        new: Muid::new,
        get: Muid::get,
        valid: &[0, 1, 0x0FFF_FEFF],
        invalid: &[0x0FFF_FF00, 0x0FFF_FFFF, 0x1000_0000, u32::MAX],
    });
    check_range_contract(&RangeContract {
        new: ReceivableMaximumSysExMessageSize::new,
        get: ReceivableMaximumSysExMessageSize::get,
        valid: &[128, 512, 0x0FFF_FFFF],
        invalid: &[0, 127, 0x1000_0000],
    });
    check_range_contract(&RangeContract {
        new: timeout::Wait::new,
        get: timeout::Wait::get,
        valid: &[0, 1, 127],
        invalid: &[128, 255],
    });
    check_range_contract(&RangeContract {
        new: RequestId::new,
        get: RequestId::get,
        valid: &[0, 127],
        invalid: &[128, 255],
    });
    check_range_contract(&RangeContract {
        new: ChunkNumber::new,
        get: ChunkNumber::get,
        valid: &[1, 0x3FFF],
        invalid: &[0, 0x4000],
    });
    check_range_contract(&RangeContract {
        new: profile_configuration::NumberOfChannels::new,
        get: profile_configuration::NumberOfChannels::get,
        valid: &[0, 1, 0x3FFF],
        invalid: &[0x4000, u16::MAX],
    });
}

fn long_message() -> message::Message {
    message::Message::Management(management::Message::ReplyToDiscovery(
        management::ReplyToDiscovery {
            header: Header::new(Muid::new(SOURCE_MUID).unwrap()),
            destination: Muid::new(2).unwrap(),
            data: sample_reply(),
        },
    ))
}

/// M2-104 section 7.7: the payload as SysEx7 packets of six bytes, a Start,
/// Continues and an End; reassembled they are the payload.
#[test]
fn packets_carry_the_payload_in_sysex7_packets() {
    use tutti_ump::Form;
    use tutti_ump::{Group, Message};
    let message = long_message();
    let payload = message.encode();
    let packets: Vec<_> = payload.packets(Group::new(3).unwrap()).collect();
    assert_eq!(packets.len(), payload.as_bytes().len().div_ceil(6));
    let mut bytes = Vec::new();
    for (i, ump) in packets.iter().enumerate() {
        let Ok(Message::SysEx7(group, packet)) = ump.decode() else {
            panic!("not a SysEx7 packet: {ump:?}")
        };
        assert_eq!(group, Group::new(3).unwrap());
        let want = match (i, packets.len()) {
            (0, 1) => Form::Complete,
            (0, _) => Form::Start,
            (i, n) if i + 1 == n => Form::End,
            _ => Form::Continue,
        };
        assert_eq!(packet.form(), want);
        bytes.extend_from_slice(packet.bytes());
    }
    assert_eq!(bytes, *payload.as_bytes());
}

#[test]
fn the_muid_is_a_range_checked_value() {
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};
    check_range_contract(&RangeContract {
        new: Muid::new,
        get: Muid::get,
        valid: &[0, 1, 0x0FFF_FEFF],
        invalid: &[
            0x0FFF_FF00,
            0x0FFF_FFFE,
            Muid::BROADCAST_RAW,
            0x1000_0000,
            u32::MAX,
        ],
    });
}

/// M2-101 Appendix E: Property Exchange messages are Sub-ID#2 `30` to `3F` under
/// Universal Non-Real Time and Sub-ID#1 `0D`, on any Device ID; Set Profile On
/// is `22`.
#[test]
fn the_preamble_tells_property_exchange_and_set_profile_on() {
    let message = |device: u8, sub_id1: u8, sub_id2: u8| [0x7E, device, sub_id1, sub_id2, 0x02];
    for device in [0x00, 0x0F, 0x7E, 0x7F] {
        for sub_id2 in 0x30..=0x3F {
            assert!(is_property_exchange(payload(&message(
                device, 0x0D, sub_id2
            ))));
            assert!(!is_set_profile_on(payload(&message(device, 0x0D, sub_id2))));
        }
        assert!(is_set_profile_on(payload(&message(device, 0x0D, 0x22))));
        assert!(!is_property_exchange(payload(&message(device, 0x0D, 0x22))));
    }
    // The edges of the range, another Sub-ID#1, Real Time, and too short.
    assert!(!is_property_exchange(payload(&message(0x7F, 0x0D, 0x2F))));
    assert!(!is_property_exchange(payload(&message(0x7F, 0x0D, 0x40))));
    assert!(!is_property_exchange(payload(&message(0x7F, 0x0C, 0x34))));
    assert!(!is_set_profile_on(payload(&message(0x7F, 0x0C, 0x22))));
    let mut real_time = message(0x7F, 0x0D, 0x34);
    real_time[0] = 0x7F;
    assert!(!is_property_exchange(payload(&real_time)));
    assert!(!is_set_profile_on(payload(&[0x7E, 0x7F, 0x0D])));
    assert!(!is_property_exchange(payload(&[])));
    // Only the preamble is read: a first packet's data can stop at it.
    assert!(is_property_exchange(payload(&[0x7E, 0x7F, 0x0D, 0x34])));
    assert!(is_set_profile_on(payload(&[0x7E, 0x7F, 0x0D, 0x22])));
}

/// A payload byte of 128 or more is a codec fault, never sent short: M2-104 §7.7 SysEx7
/// carries 7-bit bytes only.
#[test]
#[should_panic(expected = "seven-bit")]
fn a_payload_that_is_not_seven_bit_is_never_built() {
    let _ = crate::message::Payload::new(vec![0x01, 0x80, 0x02]);
}

/// A payload of seven-bit bytes is one `Complete` packet up to six bytes.
#[test]
fn a_short_payload_is_one_complete_packet() {
    let payload = crate::message::Payload::new(vec![0x01, 0x7F]);
    assert_eq!(payload.packets(Group::new(3).unwrap()).count(), 1);
}

/// M2-101 §5.4: every message of Message Format Version 1 is read, though later versions added
/// fields to several of them. The bodies are those of M2-101 v1.1.
///
/// Spec: m2-101/5.4#4
#[test]
fn every_version_1_message_is_read() {
    let bytes = |device_id: u8, sub: u8, broadcast: bool, body: &[u8]| {
        let mut bytes = vec![0x7E, device_id, 0x0D, sub, 0x01, 1, 0, 0, 0];
        bytes.extend(if broadcast { [0x7F; 4] } else { [2, 0, 0, 0] });
        bytes.extend_from_slice(body);
        bytes
    };
    // Manufacturer, family, model, revision, categories, largest SysEx.
    let discovery = [0x7D, 0, 0, 1, 0, 2, 0, 1, 2, 3, 4, 0x0C, 0, 4, 0, 0];
    let id = [0x7E, 0x31, 0x00, 0x01, 0x01];
    let mut listed = vec![1, 0];
    listed.extend(id);
    listed.extend([0, 0]);
    let mut specific = id.to_vec();
    specific.extend([1, 0, 0, 0, 0x55]);
    // Request id 1, no header, chunk 1 of 1, no data.
    let chunk = [1, 0, 0, 1, 0, 1, 0, 0, 0];
    let mut messages = vec![
        bytes(0x7F, 0x70, true, &discovery),
        bytes(0x7F, 0x71, false, &discovery),
        bytes(0x7F, 0x7E, true, &[9, 0, 0, 0]),
        bytes(0x7F, 0x7F, false, &[]),
        bytes(0x7F, 0x20, false, &[]),
        bytes(0x7F, 0x21, false, &listed),
        bytes(0x00, 0x22, false, &id),
        bytes(0x00, 0x23, false, &id),
        bytes(0x00, 0x24, true, &id),
        bytes(0x00, 0x25, true, &id),
        bytes(0x00, 0x2F, false, &specific),
        bytes(0x7F, 0x30, false, &[4]),
        bytes(0x7F, 0x31, false, &[4]),
    ];
    messages.extend(
        [0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3F].map(|sub| bytes(0x7F, sub, false, &chunk)),
    );
    for message in messages {
        let decoded = message::Message::decode(payload(&message));
        let Decoded::Message(read) = decoded else {
            panic!("{message:02X?}: {decoded:?}");
        };
        assert_eq!(read.sub_id2().get(), message[3]);
        assert_eq!(read.header().message_format_version.get(), 1);
    }
}
