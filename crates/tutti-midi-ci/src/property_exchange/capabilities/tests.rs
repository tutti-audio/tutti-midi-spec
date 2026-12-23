//! The Capabilities messages and the Property Exchange messages in CI (M2-101
//! §8). Each test names the property of the spec it holds.

use super::*;
use crate::header::Header;
use crate::header::Muid;
use crate::message;
use crate::message::Decoded;
use crate::message::NotUnderstood;
use crate::property_exchange;
use crate::property_exchange::SimultaneousRequests;
use crate::property_exchange::{Chunk, ChunkNumber, MessageKind, NumberOfThisChunk, RequestId};
use crate::testing::decoded_message;
use tutti_midi_testing::payload;
use tutti_ump::function_block::MidiCiVersion;

/// A Notify chunk (M2-101 Table 39): one chunk of one, Header Data of the one
/// property `status`, no Property Data.
fn notify(request_id: RequestId, status: u16) -> Chunk {
    Chunk::new(
        request_id,
        Some(ChunkNumber::FIRST),
        NumberOfThisChunk::Number(ChunkNumber::FIRST),
        format!("{{\"status\":{status}}}").into_bytes(),
        vec![],
    )
    .unwrap()
}

const PEER: u32 = 2;

fn peer() -> Muid {
    Muid::new(PEER).unwrap()
}

fn caps_inquiry(header: Header, capabilities: Capabilities) -> message::Message {
    message::Message::PropertyExchange(property_exchange::Message::CapabilitiesInquiry(
        property_exchange::CapabilitiesInquiry {
            header,
            destination: peer(),
            capabilities,
        },
    ))
}

fn caps_reply(header: Header, capabilities: Capabilities) -> message::Message {
    message::Message::PropertyExchange(property_exchange::Message::CapabilitiesReply(
        property_exchange::CapabilitiesReply {
            header,
            destination: peer(),
            capabilities,
        },
    ))
}

fn chunked(header: Header, kind: MessageKind, chunk: Chunk) -> message::Message {
    message::Message::PropertyExchange(property_exchange::Message::from_kind(
        kind,
        header,
        peer(),
        chunk,
    ))
}

fn notify_row(header: Header, chunk: Chunk) -> message::Message {
    message::Message::PropertyExchange(property_exchange::Message::Notify(
        property_exchange::Notify {
            header,
            destination: peer(),
            chunk,
        },
    ))
}

// M2-101 Table 30: Device ID 7F, sub-ID#2 0x30, the two MUIDs, the count of
// simultaneous requests, and, from Message Format Version 2, the two version
// bytes; Table 31 gives Common Rules 1.1 the version 0x00 0x00.
#[test]
fn the_capabilities_inquiry_lays_out_table_30() {
    let message = caps_inquiry(
        Header::new(Muid::new(1).unwrap()),
        Capabilities {
            simultaneous_requests: SimultaneousRequests::new(4).unwrap(),
            version: Some(Version::COMMON_RULES_1_1),
        },
    );
    assert_eq!(
        *message.encode().as_bytes(),
        [
            0x7E, 0x7F, 0x0D, 0x30, 0x02, 1, 0, 0, 0, 2, 0, 0, 0, // preamble and MUIDs
            4, 0, 0, // count, major, minor
        ]
    );
    assert_eq!(
        decoded_message(payload(message.encode().as_bytes())),
        message
    );
}

// M2-101 Table 32: the reply has the same fields, under sub-ID#2 0x31.
#[test]
fn the_capabilities_reply_lays_out_table_32() {
    let message = caps_reply(
        Header::new(Muid::new(1).unwrap()),
        Capabilities::new(SimultaneousRequests::new(127).unwrap()),
    );
    let bytes = message.encode();
    assert_eq!(bytes.as_bytes()[3], 0x31);
    assert_eq!(bytes.as_bytes()[13..], [127, 0, 0]);
    assert_eq!(decoded_message(payload(bytes.as_bytes())), message);
}

// M2-101 Tables 30 and 32: the version fields were added in Message Format
// Version 2, so a version 1 message ends after the count and its version is
// absent; §5.3 has a receiver read the fields of the version it received.
#[test]
fn a_version_1_capabilities_message_has_no_version() {
    let header = Header {
        message_format_version: MidiCiVersion::new(1).unwrap(),
        ..Header::new(Muid::new(1).unwrap())
    };
    let message = caps_reply(
        header,
        Capabilities {
            simultaneous_requests: SimultaneousRequests::new(2).unwrap(),
            version: None,
        },
    );
    let bytes = message.encode();
    assert_eq!(bytes.as_bytes().len(), 14);
    assert_eq!(bytes.as_bytes()[13], 2);
    assert_eq!(decoded_message(payload(bytes.as_bytes())), message);
}

// §5.3: fields appended by a later version are ignored.
#[test]
fn fields_a_later_version_appends_are_ignored() {
    let mut bytes = caps_reply(
        Header::new(Muid::new(1).unwrap()),
        Capabilities::new(SimultaneousRequests::new(2).unwrap()),
    )
    .encode()
    .as_bytes()
    .to_vec();
    bytes.extend([5, 6]);
    let message::Message::PropertyExchange(property_exchange::Message::CapabilitiesReply(
        property_exchange::CapabilitiesReply {
            capabilities: caps, ..
        },
    )) = decoded_message(payload(&bytes))
    else {
        panic!("not a reply");
    };
    assert_eq!(
        caps,
        Capabilities::new(SimultaneousRequests::new(2).unwrap())
    );
}

// The count is 1 to 127 (a device supports at least the one request of §8.4),
// and the version is both bytes or neither.
#[test]
fn a_capabilities_body_of_no_requests_or_half_a_version_is_malformed() {
    let base = caps_inquiry(
        Header::new(Muid::new(1).unwrap()),
        Capabilities::new(SimultaneousRequests::new(2).unwrap()),
    )
    .encode();
    for body in [vec![], vec![0], vec![0, 0, 0], vec![2, 0]] {
        let mut bytes = base.as_bytes()[..13].to_vec();
        bytes.extend(body.clone());
        assert!(
            matches!(
                message::Message::decode(payload(&bytes)),
                Decoded::NotUnderstood(NotUnderstood {
                    reason: message::Reason::Malformed,
                    ..
                })
            ),
            "{body:?}"
        );
    }
}

// M2-101 Table 33: Request ID, Header Data length, Header Data, number of chunks,
// number of this chunk, Property Data length and Property Data, each count 14 bits.
#[test]
fn a_get_inquiry_lays_out_table_33() {
    let text = br#"{"resource":"State"}"#;
    let chunk = Chunk::new(
        RequestId::new(9).unwrap(),
        Some(ChunkNumber::FIRST),
        NumberOfThisChunk::Number(ChunkNumber::FIRST),
        text.to_vec(),
        vec![],
    )
    .unwrap();
    let message = chunked(
        Header::new(Muid::new(1).unwrap()),
        MessageKind::GET_INQUIRY,
        chunk,
    );
    let mut expected = vec![
        0x7E,
        0x7F,
        0x0D,
        0x34,
        0x02,
        1,
        0,
        0,
        0,
        2,
        0,
        0,
        0, // preamble and MUIDs
        9, // Request ID
        u8::try_from(text.len()).unwrap(),
        0,
    ];
    expected.extend(text);
    expected.extend([1, 0, 1, 0, 0, 0]); // 1 of 1, data length 0
    assert_eq!(message.encode().as_bytes().to_vec(), expected);
    assert_eq!(decoded_message(payload(&expected)), message);
}

// Each of the six chunked messages is the sub-ID#2 of its kind (§8.1).
#[test]
fn each_chunked_message_is_sent_under_its_sub_id2() {
    for sub_id2 in 0x34..=0x39u8 {
        let kind = MessageKind::from_sub_id2(U7::new(sub_id2).unwrap()).unwrap();
        let chunk = Chunk::new(
            RequestId::new(0).unwrap(),
            Some(ChunkNumber::FIRST),
            NumberOfThisChunk::Number(ChunkNumber::FIRST),
            vec![],
            vec![],
        )
        .unwrap();
        let bytes = chunked(Header::new(Muid::new(1).unwrap()), kind, chunk).encode();
        assert_eq!(bytes.as_bytes()[3], sub_id2);
    }
}

// A sub-ID#2 no message uses (0x3E) is not read; the PE messages go to one device
// (§8), so one sent to everyone is the wrong destination.
/// Spec: m2-101/3.3.3#3
#[test]
fn an_unused_sub_id2_is_unsupported_and_a_broadcast_pe_message_is_misaddressed() {
    let mut bytes = caps_inquiry(
        Header::new(Muid::new(1).unwrap()),
        Capabilities::new(SimultaneousRequests::ONE),
    )
    .encode()
    .as_bytes()
    .to_vec();
    bytes[3] = 0x3E;
    assert!(matches!(
        message::Message::decode(payload(&bytes)),
        Decoded::NotUnderstood(NotUnderstood {
            reason: message::Reason::MessageNotSupported,
            ..
        })
    ));
    bytes[3] = 0x30;
    bytes[9..13].copy_from_slice(&[0x7F; 4]);
    assert!(matches!(
        message::Message::decode(payload(&bytes)),
        Decoded::NotUnderstood(NotUnderstood {
            reason: message::Reason::WrongDestination,
            ..
        })
    ));
}

#[test]
fn the_request_count_is_a_range_checked_value() {
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};
    check_range_contract(&RangeContract {
        new: SimultaneousRequests::new,
        get: SimultaneousRequests::get,
        valid: &[1, 2, 127],
        invalid: &[0, 128, 255],
    });
}

// M2-101 Table 39: Notify has the fields of a chunk (Request ID, Header Data
// with its length, the two chunk counts, Property Data with its length) under
// sub-ID#2 0x3F, and goes to one device.
/// Spec: m2-101/3.3.3#3
#[test]
fn notify_lays_out_table_39_and_goes_to_one_device() {
    let chunk = notify(RequestId::new(5).unwrap(), 144);
    let message = notify_row(Header::new(Muid::new(1).unwrap()), chunk.clone());
    let text = br#"{"status":144}"#;
    let mut expected = vec![
        0x7E,
        0x7F,
        0x0D,
        0x3F,
        0x02,
        1,
        0,
        0,
        0,
        2,
        0,
        0,
        0, // preamble and MUIDs
        5, // Request ID
        u8::try_from(text.len()).unwrap(),
        0,
    ];
    expected.extend(text);
    expected.extend([1, 0, 1, 0, 0, 0]); // 1 of 1, data length 0
    assert_eq!(message.encode().as_bytes().to_vec(), expected);
    assert_eq!(decoded_message(payload(&expected)), message);

    // Sent to everyone, it is misaddressed, not a Notify.
    let mut broadcast = expected;
    broadcast[9..13].copy_from_slice(&[0x7F; 4]);
    assert!(matches!(
        message::Message::decode(payload(&broadcast)),
        Decoded::NotUnderstood(NotUnderstood {
            reason: message::Reason::WrongDestination,
            ..
        })
    ));
}
