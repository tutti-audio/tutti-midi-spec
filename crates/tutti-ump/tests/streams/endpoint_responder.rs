//! The Endpoint's replies, built from sentences of M2-104 section 7.1 and checked against packet
//! words written out by hand from Figures 13 to 23. Nothing here calls the codec to produce an
//! expected value: the expected words are literals.

use crate::common::endpoint::{
    block_number, blocks, capabilities, fixture, group, identity, named, range, span, stream,
};
use tutti_midi1::U14;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::Ump;
use tutti_ump::discovery;
use tutti_ump::discovery::{
    Capabilities, ChangeError, Endpoint, Notification, Protocols, Replies, Response,
};
use tutti_ump::function_block;
use tutti_ump::function_block::MidiCiVersion;
use tutti_ump::function_block::{GroupRange, Midi1Bandwidth, UserInterfaceHint};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::reserved::Reserved;
use tutti_ump::stream::Protocol;
use tutti_ump::{
    stream::BlockFilter, stream::BlockSelect, stream::DiscoveryFilter, stream::EndpointName,
    stream::FunctionBlockName, stream::ProductInstanceId, stream::UmpVersion,
};

/// The packets the Endpoint answers to the message of `words`.
fn ask(endpoint: &mut Endpoint, words: [u32; 4]) -> Vec<Ump> {
    endpoint
        .respond(stream(words))
        .into_iter()
        .flatten()
        .collect()
}

/// An Endpoint Discovery of UMP 1.1 with the Filter bitmap `bits`.
fn discovery(bits: u32) -> [u32; 4] {
    [0xF000_0101, bits, 0, 0]
}

const ASK_INFO: u32 = 0x01;
const ASK_IDENTITY: u32 = 0x02;
const ASK_NAME: u32 = 0x04;
const ASK_INSTANCE_ID: u32 = 0x08;
const ASK_CONFIGURATION: u32 = 0x10;

/// The Function Block Discovery of block `number` with the Filter bits `bits` (`i`: 1, `n`: 2).
fn block_discovery(number: u32, bits: u32) -> [u32; 4] {
    [0xF010_0000 | (number << 8) | bits, 0, 0, 0]
}

/// The text bytes of packets whose text starts at byte `offset` of the packet.
fn text(packets: &[Ump], offset: usize) -> Vec<u8> {
    packets
        .iter()
        .flat_map(|packet| {
            packet
                .words()
                .iter()
                .flat_map(|word| word.to_be_bytes())
                .skip(offset)
        })
        .collect()
}

/// The reserved raw of a field.
/// The first word of each Function Block Name packet without its first text byte.
fn name_heads(packets: &[Ump]) -> Vec<u32> {
    first_words(packets)
        .iter()
        .map(|head| head & 0xFFFF_FF00)
        .collect()
}

fn reserved_field<T>(field: MaybeReserved<T>) -> Reserved {
    match field {
        MaybeReserved::Reserved(reserved) => reserved,
        MaybeReserved::Value(_) => panic!("a defined value"),
    }
}

fn padded(bytes: &[u8], len: usize) -> Vec<u8> {
    let mut padded = bytes.to_vec();
    padded.resize(len, 0);
    padded
}

/// The first word of each packet.
fn first_words(packets: &[Ump]) -> Vec<u32> {
    packets.iter().map(|packet| packet.words()[0]).collect()
}

// ---- Replies to Endpoint Discovery (7.1.1, 7.1.2, 7.1.6.3) ----------------------------------

/// "Each bit set will result in an individual reply." (7.1.1) The Filter bitmap's `e`, `d`, `n`,
/// `i` and `s` bits are each answered by the notification of status 0x01, 0x02, 0x03, 0x04
/// and 0x06.
/// Spec: m2-104/7.1.1#2
#[test]
fn each_filter_bit_set_has_its_own_reply() {
    let mut endpoint = fixture();
    assert_eq!(
        ask(&mut endpoint, discovery(ASK_INFO)),
        [Ump::masked([0xF001_0101, 0x0300_0303, 0, 0])]
    );
    assert_eq!(
        ask(&mut endpoint, discovery(ASK_IDENTITY)),
        [Ump::masked([
            0xF002_0000,
            0x0000_206B,
            0x0102_0304,
            0x0506_0708
        ])]
    );
    assert_eq!(
        ask(&mut endpoint, discovery(ASK_NAME)),
        [Ump::masked([0xF003_5069, 0x616E_6F00, 0, 0])]
    );
    assert_eq!(
        ask(&mut endpoint, discovery(ASK_INSTANCE_ID)),
        [Ump::masked([0xF004_4142, 0x3132_0000, 0, 0])]
    );
    assert_eq!(
        ask(&mut endpoint, discovery(ASK_CONFIGURATION)),
        [Ump::masked([0xF006_0100, 0, 0, 0])]
    );
}

/// "The Receiver replies 1) with an Endpoint Info Notification ... and 2) with a Stream
/// Configuration Notification" (7.1.6.1 step 1): the Endpoint Info comes first. A Filter with no
/// bit set asks for nothing, and the answer is empty.
/// Spec: m2-104/7.1.6.1#2
#[test]
fn endpoint_info_precedes_stream_configuration() {
    let mut endpoint = fixture();
    assert_eq!(
        ask(&mut endpoint, discovery(ASK_CONFIGURATION | ASK_INFO)),
        [
            Ump::masked([0xF001_0101, 0x0300_0303, 0, 0]),
            Ump::masked([0xF006_0100, 0, 0, 0])
        ]
    );
    assert!(matches!(
        endpoint.respond(stream(discovery(0))),
        Some(Response::Discovery(replies)) if replies.len() == 0
    ));
}

/// Figure 13: the Endpoint Info Notification holds `S` in bit 31 of word 1, the number of Function
/// Blocks in bits 30 to 24, then `M2`, `M1`, `RXJR` and `TXJR` (bits 9, 8, 1 and 0); word 0 holds
/// UMP version major 1 and minor 1.
/// Spec: m2-104/7.1.2#3
#[test]
fn endpoint_info_holds_the_declared_capabilities_and_count() {
    // Static, 3 blocks, M2 and M1 and both JR directions.
    let mut builder = Endpoint::builder(capabilities(), Protocol::Midi1).static_function_blocks();
    for block in blocks() {
        builder = builder.block(block);
    }
    let mut endpoint = builder.build().unwrap();
    assert_eq!(
        ask(&mut endpoint, discovery(ASK_INFO)),
        [Ump::masked([0xF001_0101, 0x8300_0303, 0, 0])]
    );

    // MIDI 2.0 only, receive JR only, no blocks.
    let caps = Capabilities::builder(Protocols::Midi2)
        .receive_jr_timestamps(true)
        .build();
    let mut endpoint = Endpoint::builder(caps, Protocol::Midi2).build().unwrap();
    assert_eq!(
        ask(&mut endpoint, discovery(ASK_INFO)),
        [Ump::masked([0xF001_0101, 0x0000_0202, 0, 0])]
    );

    // MIDI 1.0 only, send JR only.
    let caps = Capabilities::builder(Protocols::Midi1)
        .transmit_jr_timestamps(true)
        .build();
    let mut endpoint = Endpoint::builder(caps, Protocol::Midi1).build().unwrap();
    assert_eq!(
        ask(&mut endpoint, discovery(ASK_INFO)),
        [Ump::masked([0xF001_0101, 0x0000_0101, 0, 0])]
    );
}

fn name_endpoint(name: &str) -> Endpoint {
    Endpoint::builder(capabilities(), Protocol::Midi1)
        .name(EndpointName::new(name).unwrap())
        .build()
        .unwrap()
}

/// "The name shall not be any longer than 98 bytes in size, either in a Complete message (if less
/// than 15 bytes) (Form = 0x0) or comprised of one Start UMP (Form = 0x1), up to five optional
/// Continue UMPs (Form = 0x2) and an End UMP (Form = 0x3). If the name ends in the middle of a UMP,
/// then the remaining data bytes shall be set to 0x00." (7.1.4) A packet holds 14 bytes.
/// Spec: m2-104/7.1.4#3, m2-104/7.1.4#4, m2-104/7.1.4#2
#[test]
fn an_endpoint_name_is_complete_or_start_continue_end() {
    let name = |bytes: usize| "n".repeat(bytes);

    let packets = ask(&mut name_endpoint(&name(14)), discovery(ASK_NAME));
    assert_eq!(first_words(&packets)[0] >> 16, 0xF003);
    assert_eq!(packets.len(), 1);

    let packets = ask(&mut name_endpoint(&name(15)), discovery(ASK_NAME));
    assert_eq!(
        first_words(&packets)
            .iter()
            .map(|w| w >> 16)
            .collect::<Vec<_>>(),
        [0xF403, 0xFC03]
    );
    assert_eq!(text(&packets, 2), padded(name(15).as_bytes(), 28));

    let packets = ask(&mut name_endpoint(&name(98)), discovery(ASK_NAME));
    assert_eq!(
        first_words(&packets)
            .iter()
            .map(|w| w >> 16)
            .collect::<Vec<_>>(),
        [0xF403, 0xF803, 0xF803, 0xF803, 0xF803, 0xF803, 0xFC03]
    );
    // 98 bytes fill 7 packets of 14 bytes: the End has no padding.
    assert_eq!(text(&packets, 2), name(98).as_bytes());

    // An empty name is a name: one Complete of zeros.
    let packets = ask(&mut name_endpoint(""), discovery(ASK_NAME));
    assert_eq!(packets, [Ump::masked([0xF003_0000, 0, 0, 0])]);
}

/// "Product Instance Id shall not be any longer than 42 bytes in size, either in a Complete message
/// (if less than 15 bytes) (Form = 0x0) or comprised of a Start message (Form = 0x1), a single
/// Continue message (Form = 0x2) if needed, and an End message (Form = 0x3)." (7.1.5)
/// Spec: m2-104/7.1.5#4, m2-104/7.1.5#5
#[test]
fn a_product_instance_id_is_complete_or_start_continue_end() {
    let id = "7".repeat(42);
    let mut endpoint = Endpoint::builder(capabilities(), Protocol::Midi1)
        .product_instance_id(ProductInstanceId::new(&id).unwrap())
        .build()
        .unwrap();
    let packets = ask(&mut endpoint, discovery(ASK_INSTANCE_ID));
    assert_eq!(
        first_words(&packets)
            .iter()
            .map(|w| w >> 16)
            .collect::<Vec<_>>(),
        [0xF404, 0xF804, 0xFC04]
    );
    assert_eq!(text(&packets, 2), id.as_bytes());
}

/// "The name shall not be any longer than 91 bytes in size, either in a Complete message (if less
/// than 14 bytes) ... or comprised of a Start, up to five optional Continue messages and an End
/// message." (7.1.9) A Function Block Name packet holds 13 bytes after the block number.
/// Spec: m2-104/7.1.9#4
#[test]
fn a_block_name_is_complete_or_start_continue_end() {
    let name = "b".repeat(91);
    let block = named(
        function_block::Block::new(function_block::Direction::Input, range(0, 1)),
        FunctionBlockName::new(&name).unwrap(),
    );
    let mut endpoint = Endpoint::builder(capabilities(), Protocol::Midi1)
        .block(block)
        .build()
        .unwrap();
    let packets = ask(&mut endpoint, block_discovery(0, 2));
    assert_eq!(
        name_heads(&packets),
        [
            0xF412_0000,
            0xF812_0000,
            0xF812_0000,
            0xF812_0000,
            0xF812_0000,
            0xF812_0000,
            0xFC12_0000
        ]
    );
    assert_eq!(text(&packets, 3), name.as_bytes());
}

/// "A UMP Endpoint may send a Device Identity Notification ... when it receives an Endpoint
/// Discovery message where the Filter field bitmap 'd' bit set" (7.1.3, and the same of 'n' and 'i'
/// in 7.1.4 and 7.1.5): an Endpoint that declares none of the three has none to send, and the other
/// bits are still answered.
/// Spec: m2-104/7.1.3#1
#[test]
fn a_part_the_endpoint_does_not_declare_is_not_sent() {
    let mut endpoint = Endpoint::builder(capabilities(), Protocol::Midi1)
        .build()
        .unwrap();
    assert_eq!(
        ask(
            &mut endpoint,
            discovery(ASK_INFO | ASK_IDENTITY | ASK_NAME | ASK_INSTANCE_ID | ASK_CONFIGURATION)
        ),
        [
            Ump::masked([0xF001_0101, 0x0000_0303, 0, 0]),
            Ump::masked([0xF006_0100, 0, 0, 0])
        ]
    );
}

/// "If the received version is higher than the Device's supported version, the Device shall only
/// process the fields defined for its supported version and shall ignore any appended fields and
/// any reserved values and bits. If the received version is lower than the Device's supported
/// version, the Device shall only process the fields, values, and bits defined in the received
/// version of UMP." (7.1.1) UMP 1.0 defines no Stream message, so a Discovery of 1.0 or 0.0 is
/// not answered.
/// Spec: m2-104/7.1.1#3, m2-104/5#1, m2-104/7.1.1#4
#[test]
fn an_endpoint_discovery_of_a_lower_version_is_not_answered() {
    let mut endpoint = fixture();
    for version in [0x0101, 0x0200, 0x0201, 0x0301] {
        let words = [0xF000_0000 | version, ASK_INFO | ASK_CONFIGURATION, 0, 0];
        assert_eq!(ask(&mut endpoint, words).len(), 2, "{version:#x}");
    }
    for version in [0x0100, 0x0000, 0x0001] {
        let words = [0xF000_0000 | version, ASK_INFO | ASK_CONFIGURATION, 0, 0];
        assert!(endpoint.respond(stream(words)).is_none(), "{version:#x}");
    }
}

/// A Discovery of a higher version is read by the fields of 1.1, and "any reserved values and bits"
/// are ignored (7.1.1): the reserved bits set in a Filter bitmap ask for nothing, and a message that
/// sets only them is answered with nothing.
/// Spec: m2-104/7.1.1#3
#[test]
fn reserved_filter_bits_of_a_discovery_are_ignored() {
    let mut endpoint = fixture();
    let words = [0xF000_0201, 0xFFFF_FFE1, 0xFFFF_FFFF, 0xFFFF_FFFF];
    assert_eq!(
        ask(&mut endpoint, words),
        [Ump::masked([0xF001_0101, 0x0300_0303, 0, 0])]
    );
    let words = [0xF000_0101, 0xFFFF_FFE0, 0, 0];
    assert!(matches!(
        endpoint.respond(stream(words)),
        Some(Response::Discovery(replies)) if replies.len() == 0
    ));
}

/// "For this revision of the specification, set UMP Version Major to 0x01 and UMP Minor to 0x01."
/// (7.1.2) Whatever version the asker declares, the Endpoint Info says 1.1.
#[test]
fn the_endpoints_own_info_says_version_1_1() {
    assert_eq!(Endpoint::VERSION, UmpVersion::V1_1);
    let mut endpoint = fixture();
    for version in [0x0101, 0x0200, 0x0903] {
        let words = [0xF000_0000 | version, ASK_INFO, 0, 0];
        assert_eq!(first_words(&ask(&mut endpoint, words)), [0xF001_0101]);
    }
}

// ---- Stream Configuration (7.1.6.1 to 7.1.6.3) ----------------------------------------------

fn configured(response: Option<Response<'_>>) -> (Notification, Vec<Ump>) {
    let Some(Response::Configuration {
        notification,
        replies,
    }) = response
    else {
        panic!("not a Stream Configuration answer");
    };
    (notification, replies.collect())
}

/// "If a Stream Configuration Request message was sent the Receiver replies with a Stream
/// Configuration Notification message to confirm the requested configuration." (7.1.6.1 step 3)
/// A request for MIDI 2.0 with both JR directions of an Endpoint that supports them is granted.
/// Spec: m2-104/7.1.6.1#6
#[test]
fn a_supported_configuration_is_granted() {
    let mut endpoint = fixture();
    let (notification, replies) = configured(endpoint.respond(stream([0xF005_0203, 0, 0, 0])));
    assert!(
        matches!(notification, Notification::Confirmed(requested) if requested == endpoint.configuration())
    );
    assert_eq!(replies, [Ump::masked([0xF006_0203, 0, 0, 0])]);
    assert_eq!(
        endpoint.configuration().protocol,
        MaybeReserved::Value(Protocol::Midi2)
    );
    assert!(endpoint.configuration().rx_jr && endpoint.configuration().tx_jr);
}

/// "If the Receiver is unable to change some or all parts of the configuration, the Receiver
/// replies with its current configuration." (7.1.6.1 step 3) An Endpoint that supports MIDI 1.0
/// only answers a request for MIDI 2.0 with Protocol 1.
/// Spec: m2-104/7.1.6.1#6
#[test]
fn an_unsupported_protocol_keeps_the_current_one() {
    let caps = Capabilities::new(Protocols::Midi1);
    let mut endpoint = Endpoint::builder(caps, Protocol::Midi1).build().unwrap();
    let (notification, replies) = configured(endpoint.respond(stream([0xF005_0200, 0, 0, 0])));
    let Notification::Current { requested, current } = notification else {
        panic!("confirmed");
    };
    assert_eq!(requested.protocol, MaybeReserved::Value(Protocol::Midi2));
    assert_eq!(current.protocol, MaybeReserved::Value(Protocol::Midi1));
    assert_eq!(replies, [Ump::masked([0xF006_0100, 0, 0, 0])]);
}

/// A part the Endpoint cannot take keeps its value while the parts it can take are applied:
/// RXJR is "supported" by the `RXJR` capability bit (7.1.2) and an Endpoint without it stays off
/// while a TXJR it supports is granted in the same request.
/// Spec: m2-104/7.1.6.1#6
#[test]
fn each_part_of_a_request_is_taken_or_kept() {
    let caps = Capabilities::builder(Protocols::Both)
        .transmit_jr_timestamps(true)
        .build();
    let mut endpoint = Endpoint::builder(caps, Protocol::Midi1).build().unwrap();
    // Protocol 2, RXJR and TXJR.
    let (notification, replies) = configured(endpoint.respond(stream([0xF005_0203, 0, 0, 0])));
    assert!(matches!(notification, Notification::Current { .. }));
    // Protocol 2 confirmed, RXJR not, TXJR confirmed.
    assert_eq!(replies, [Ump::masked([0xF006_0201, 0, 0, 0])]);
}

/// Turning a JR direction off needs no capability: a request for JR off is granted from JR on.
/// Spec: m2-104/7.1.6.1#6
#[test]
fn turning_jr_off_is_always_granted() {
    let mut endpoint = fixture();
    let _ = ask(&mut endpoint, [0xF005_0203, 0, 0, 0]);
    let (notification, replies) = configured(endpoint.respond(stream([0xF005_0200, 0, 0, 0])));
    assert!(matches!(notification, Notification::Confirmed(_)));
    assert_eq!(replies, [Ump::masked([0xF006_0200, 0, 0, 0])]);
}

/// "A UMP Endpoint shall send a Stream Configuration Notification ... As a reply to a Stream
/// Configuration Request message." (7.1.6.3) A request with a reserved Protocol ("All other values
/// are reserved", 7.1.6.2) is answered with the current configuration, without an earlier
/// Discovery and without the `s` bit.
/// Spec: m2-104/7.1.6.3#2
#[test]
fn a_request_with_a_reserved_protocol_is_answered_with_the_current_one() {
    let mut endpoint = fixture();
    let (notification, replies) = configured(endpoint.respond(stream([0xF005_0300, 0, 0, 0])));
    assert!(matches!(notification, Notification::Current { .. }));
    assert_eq!(replies, [Ump::masked([0xF006_0100, 0, 0, 0])]);
}

/// A later Discovery with the `s` bit reports the configuration the Request left (7.1.6.3: "the
/// current Protocol and JR Timestamps").
/// Spec: m2-104/7.1.6.3#2
#[test]
fn a_later_discovery_reports_the_configuration_a_request_left() {
    let mut endpoint = fixture();
    let _ = ask(&mut endpoint, [0xF005_0202, 0, 0, 0]);
    assert_eq!(
        ask(&mut endpoint, discovery(ASK_CONFIGURATION)),
        [Ump::masked([0xF006_0202, 0, 0, 0])]
    );
}

// ---- Function Block Discovery (7.1.7 to 7.1.9) ----------------------------------------------

/// Figure 22: the Function Block Info Notification holds the active bit (word 0 bit 15), the number
/// (bits 14 to 8), the hint (bits 5 and 4), MIDI 1.0 (bits 3 and 2) and direction (bits 1 and 0),
/// then First Group, Groups Spanned, MIDI-CI Message Version/Format and the SysEx 8 stream count in
/// the four bytes of word 1.
/// Spec: m2-104/7.1.8#4
#[test]
fn a_block_info_carries_every_field_of_the_block() {
    let mut endpoint = fixture();
    assert_eq!(
        ask(&mut endpoint, block_discovery(1, 1)),
        [Ump::masked([0xF011_812A, 0x0501_0204, 0, 0])]
    );
    assert_eq!(
        ask(&mut endpoint, block_discovery(0, 1)),
        [Ump::masked([0xF011_8003, 0x0004_0000, 0, 0])]
    );
}

/// "If the Function Block Discovery message has the Function Block Number field set to 0xFF, then
/// the reply shall be one Function Block Info Notification message per Function Block." (7.1.8)
/// Spec: m2-104/7.1.8#1, m2-104/7.1.8#2, m2-104/1.4#1, m2-104/6.1#1, m2-104/6.1.1#3
#[test]
fn a_discovery_of_all_blocks_answers_one_info_per_block_in_number_order() {
    let mut endpoint = fixture();
    assert_eq!(
        ask(&mut endpoint, block_discovery(0xFF, 1)),
        [
            Ump::masked([0xF011_8003, 0x0004_0000, 0, 0]),
            Ump::masked([0xF011_812A, 0x0501_0204, 0, 0]),
            Ump::masked([0xF011_8201, 0x0802_0000, 0, 0]),
        ]
    );
}

/// "If the Function Block Discovery message has the Function Block Number field set to 0xFF, then
/// the reply shall be one Function Block Name Notification message per Function Block." (7.1.9)
/// A block with no name answers an empty one: a Complete message of zero bytes.
/// Spec: m2-104/7.1.9#1, m2-104/7.1.9#2
#[test]
fn a_discovery_of_all_names_answers_one_name_per_block() {
    let mut endpoint = fixture();
    assert_eq!(
        ask(&mut endpoint, block_discovery(0xFF, 2)),
        [
            Ump::masked([0xF012_0000, 0, 0, 0]),
            Ump::masked([0xF012_014F, 0x7574_0000, 0, 0]),
            Ump::masked([0xF012_0200, 0, 0, 0]),
        ]
    );
    // Both: every Info, then every Name.
    assert_eq!(
        first_words(&ask(&mut endpoint, block_discovery(0xFF, 3))),
        [
            0xF011_8003,
            0xF011_812A,
            0xF011_8201,
            0xF012_0000,
            0xF012_014F,
            0xF012_0200
        ]
    );
}

/// 32 blocks of 91-byte names, a Discovery of `0xFF` with `i` and `n`: 32 Infos and 32 names of
/// 7 packets, 256 packets, which is `Replies::MAX`.
/// Spec: m2-104/7.1.9#1
#[test]
fn the_largest_answer_is_256_packets() {
    let name = FunctionBlockName::new(&"k".repeat(91)).unwrap();
    let mut builder = Endpoint::builder(capabilities(), Protocol::Midi1);
    for _ in 0..32 {
        builder = builder.block(named(
            function_block::Block::new(function_block::Direction::Input, range(0, 1)),
            name,
        ));
    }
    let mut endpoint = builder.build().unwrap();
    let Some(Response::Discovery(replies)) = endpoint.respond(stream(block_discovery(0xFF, 3)))
    else {
        panic!("not answered");
    };
    assert_eq!(Replies::MAX, 256);
    assert_eq!(replies.len(), 256);
    let packets: Vec<Ump> = replies.collect();
    assert_eq!(packets.len(), 256);
    // 32 Infos, block numbers 0 to 31.
    for (number, packet) in packets[..32].iter().enumerate() {
        assert_eq!(packet.words()[0], 0xF011_8000 | ((number as u32) << 8) | 1);
    }
    // Then each block's name: Start, 5 Continue, End.
    for (number, names) in packets[32..].chunks(7).enumerate() {
        let number = (number as u32) << 8;
        let expected = [
            0xF412_0000,
            0xF812_0000,
            0xF812_0000,
            0xF812_0000,
            0xF812_0000,
            0xF812_0000,
            0xFC12_0000,
        ]
        .map(|head| head | number);
        assert_eq!(name_heads(names), expected);
        assert_eq!(text(names, 3), "k".repeat(91).as_bytes());
    }
}

/// The count `len` reports falls by one with each packet.
/// Spec: m2-104/7.1.9#1
#[test]
fn the_length_of_the_replies_is_what_remains() {
    let mut endpoint = fixture();
    let Some(Response::Discovery(mut replies)) = endpoint.respond(stream(discovery(
        ASK_INFO | ASK_IDENTITY | ASK_NAME | ASK_INSTANCE_ID | ASK_CONFIGURATION,
    ))) else {
        panic!("not answered");
    };
    assert_eq!(replies.len(), 5);
    for remaining in (0..5).rev() {
        assert!(replies.next().is_some());
        assert_eq!(replies.len(), remaining);
    }
    assert!(replies.next().is_none());
}

/// A Function Block number is "from 0 through NFB-1" (7.1.2): the Endpoint has no block with a
/// number from the count to 31, and the spec has no negative reply, so it sends nothing. A reserved
/// number (0x20 to 0xFE) asks about no block.
/// Spec: m2-104/7.1.2#4
#[test]
fn a_block_the_endpoint_does_not_have_is_answered_with_nothing() {
    let mut endpoint = fixture();
    for number in [3, 31, 0x20, 0x7F, 0xFE] {
        assert!(
            matches!(
                endpoint.respond(stream(block_discovery(number, 3))),
                Some(Response::Discovery(replies)) if replies.len() == 0
            ),
            "{number:#x}"
        );
    }
}

/// "If a UMP Endpoint has one or more Function Blocks and receives a Function Block Discovery
/// message with the 'i' bit set ... " (7.1.8): with no Function Blocks there is nothing to send.
/// Spec: m2-104/7.1.8#1
#[test]
fn an_endpoint_with_no_blocks_answers_no_block_discovery() {
    let mut endpoint = Endpoint::builder(capabilities(), Protocol::Midi1)
        .build()
        .unwrap();
    assert!(ask(&mut endpoint, block_discovery(0xFF, 3)).is_empty());
    assert!(ask(&mut endpoint, block_discovery(0, 3)).is_empty());
}

/// "If the Endpoint Info Notification message has declared that its Function Blocks are static,
/// then the UMP Endpoint shall not have any inactive Function Blocks and all Function Blocks shall
/// have this bit set to high." (7.1.8) A static Endpoint's Infos carry the active bit, and one with
/// an inactive block is not built.
/// Spec: m2-104/7.1.8#4, m2-104/7.1.8#5
#[test]
fn a_static_endpoint_has_only_active_blocks() {
    let mut builder = Endpoint::builder(capabilities(), Protocol::Midi1).static_function_blocks();
    for block in blocks() {
        builder = builder.block(block);
    }
    let mut endpoint = builder.build().unwrap();
    assert_eq!(
        first_words(&ask(&mut endpoint, block_discovery(0xFF, 1))),
        [0xF011_8003, 0xF011_812A, 0xF011_8201]
    );

    let inactive =
        function_block::Builder::new(function_block::Direction::Input, range(0, 1)).active(false);
    let built = Endpoint::builder(capabilities(), Protocol::Midi1)
        .static_function_blocks()
        .block(blocks()[0])
        .block(inactive)
        .build();
    assert_eq!(
        built.unwrap_err(),
        discovery::Error::InactiveBlock(block_number(1))
    );
}

/// "A UMP Endpoint may declare up to 32 Function Blocks." (6.1.1) The 33rd is refused.
/// Spec: m2-104/6.1.1#2, m2-104/6.1.1#5, m2-104/6.1.1#6, m2-104/6.2.1.2#2, m2-104/6.2.2#1
#[test]
fn a_33rd_block_is_refused() {
    let block = blocks()[0];
    let mut builder = Endpoint::builder(capabilities(), Protocol::Midi1);
    for _ in 0..32 {
        builder = builder.block(block);
    }
    assert_eq!(
        builder.clone().block(block).build().unwrap_err(),
        discovery::Error::TooManyBlocks
    );
    assert!(builder.build().is_ok());
}

/// "If this is a MIDI 1.0 Port, then Number of Groups Spanned shall be 1." (7.1.8) A MIDI 1.0 Port
/// is built over one Group; the Groups of a range stop at Group 16 ("0x0 to 0xF", "1 (0x01) to 16
/// (0x10)").
/// Spec: m2-104/7.1.8#6, m2-104/6.2#1, m2-104/6.2#2
#[test]
fn a_port_spans_one_group_and_a_range_ends_at_group_16() {
    let port = function_block::Builder::midi1_port(
        function_block::Direction::Bidirectional,
        group(15),
        Midi1Bandwidth::Unrestricted,
    )
    .build()
    .unwrap();
    assert_eq!(port.groups(), range(15, 1));
    assert_eq!(port.midi1(), Some(Midi1Bandwidth::Unrestricted));
    assert!(GroupRange::new(group(15), span(2)).is_none());
    assert!(GroupRange::new(group(0), span(16)).is_some());
    assert!(GroupRange::new(group(1), span(16)).is_none());
}

/// "a Function Block which declares that Direction is 'Output, transmits MIDI Messages only' shall
/// not set the User Interface Hint field to declare that 'Function Block is primarily a
/// Receiver'." (7.1.8) The Input block's Sender is its conflict too.
/// Spec: m2-104/7.1.8#13, m2-104/7.1.8#7, m2-104/7.1.8#8
#[test]
fn a_ui_hint_that_conflicts_with_the_direction_is_refused() {
    let output = function_block::Builder::new(function_block::Direction::Output, range(0, 1));
    let refused = output
        .user_interface_hint(UserInterfaceHint::Receiver)
        .build()
        .unwrap_err();
    assert_eq!(
        (refused.direction, refused.hint),
        (
            function_block::Direction::Output,
            UserInterfaceHint::Receiver
        )
    );
    let input = function_block::Builder::new(function_block::Direction::Input, range(0, 1));
    assert!(
        input
            .user_interface_hint(UserInterfaceHint::Sender)
            .build()
            .is_err()
    );
    assert!(
        input
            .user_interface_hint(UserInterfaceHint::Receiver)
            .build()
            .is_ok()
    );
    assert!(
        output
            .user_interface_hint(UserInterfaceHint::Both)
            .build()
            .is_ok()
    );
    // An Endpoint refuses the conflicting block when it is built, naming it.
    let built = Endpoint::builder(capabilities(), Protocol::Midi1)
        .block(blocks()[0])
        .block(output.user_interface_hint(UserInterfaceHint::Receiver))
        .build();
    assert_eq!(
        built.unwrap_err(),
        discovery::Error::UserInterfaceHint {
            block: block_number(1),
            source: refused
        }
    );
}

/// The reserved values of Figure 22's fields are no block, each named: "0b00 - Reserved" for
/// Direction, "0x03 - Reserved" for MIDI 1.0, a First Group past 0xF, Groups Spanned outside 1 to
/// 16, a Function Block number past 31, a MIDI-CI version past those a message carries.
/// Spec: m2-104/7.1.8#4
#[test]
fn a_block_info_with_a_reserved_field_is_no_block() {
    let (_, block) = <(function_block::Number, function_block::Block)>::try_from(
        function_block::Info::from((block_number(1), &blocks()[1])),
    )
    .unwrap();
    assert_eq!(block, named(blocks()[1], FunctionBlockName::EMPTY));

    let valid = function_block::Info::from((block_number(1), &blocks()[1]));
    let bad_id = function_block::Info {
        number: MaybeReserved::from_raw(40),
        ..valid
    };
    let bad_direction = function_block::Info {
        direction: MaybeReserved::from_raw(0),
        ..valid
    };
    let bad_midi1 = function_block::Info {
        midi1: Some(MaybeReserved::from_raw(3)),
        ..valid
    };
    let bad_first = function_block::Info {
        first_group: MaybeReserved::from_raw(16),
        ..valid
    };
    let bad_span = function_block::Info {
        groups_spanned: MaybeReserved::from_raw(0),
        ..valid
    };
    let bad_ci = function_block::Info {
        midi_ci_version: Some(MaybeReserved::from_raw(0x40)),
        ..valid
    };
    let past = function_block::Info {
        first_group: MaybeReserved::Value(group(15)),
        groups_spanned: MaybeReserved::Value(span(2)),
        midi1: None,
        ..valid
    };
    let wide_port = function_block::Info {
        groups_spanned: MaybeReserved::Value(span(2)),
        ..valid
    };
    let cases = [
        (
            bad_id,
            function_block::Error::ReservedNumber(reserved_field(bad_id.number)),
        ),
        (
            bad_direction,
            function_block::Error::ReservedDirection(reserved_field(bad_direction.direction)),
        ),
        (
            bad_midi1,
            function_block::Error::ReservedMidi1(reserved_field(bad_midi1.midi1.unwrap())),
        ),
        (
            bad_first,
            function_block::Error::ReservedFirstGroup(reserved_field(bad_first.first_group)),
        ),
        (
            bad_span,
            function_block::Error::ReservedGroupsSpanned(reserved_field(bad_span.groups_spanned)),
        ),
        (
            bad_ci,
            function_block::Error::ReservedCiVersion(reserved_field(
                bad_ci.midi_ci_version.unwrap(),
            )),
        ),
        (past, function_block::Error::OutOfRange),
        (wide_port, function_block::Error::PortSpansGroups(2)),
    ];
    for (info, error) in cases {
        assert_eq!(
            <(function_block::Number, function_block::Block)>::try_from(info).unwrap_err(),
            error
        );
    }
    let conflict = function_block::Info {
        user_interface_hint: UserInterfaceHint::Receiver,
        ..valid
    };
    assert!(matches!(
        <(function_block::Number, function_block::Block)>::try_from(conflict),
        Err(function_block::Error::UserInterfaceHint(_))
    ));
}

/// "The MIDI-CI version ... 0x00 = none or unknown. Devices which implement this version 1.1 ...
/// shall use version = 0x01 or higher." (7.1.8) A block with no MIDI-CI writes `0x00`, and a
/// block that declares one writes it: the version is never `0x00`.
/// Spec: m2-104/7.1.8#12
#[test]
fn the_midi_ci_byte_is_zero_only_for_no_midi_ci() {
    assert!(MidiCiVersion::new(0).is_none());
    let mut endpoint = fixture();
    // Block 0 declares none: byte 1 of word 1 is zero. Block 1 declares 0x02.
    assert_eq!(
        ask(&mut endpoint, block_discovery(0, 1))[0].words()[1] >> 8 & 0xFF,
        0
    );
    assert_eq!(
        ask(&mut endpoint, block_discovery(1, 1))[0].words()[1] >> 8 & 0xFF,
        2
    );
}

// ---- The Endpoint builder ----------------------------------------------------------------

/// The starting Protocol and JR directions are within the Capabilities (7.1.2's `M1`, `M2`,
/// `RXJR`, `TXJR`).
#[test]
fn the_builder_refuses_a_start_beyond_the_capabilities() {
    let midi1 = Capabilities::new(Protocols::Midi1);
    assert_eq!(
        Endpoint::builder(midi1, Protocol::Midi2)
            .build()
            .unwrap_err(),
        discovery::Error::ProtocolNotSupported(Protocol::Midi2)
    );
    assert_eq!(
        Endpoint::builder(midi1, Protocol::Midi1)
            .rx_jr(true)
            .build()
            .unwrap_err(),
        discovery::Error::JrNotSupported {
            rx: true,
            tx: false
        }
    );
    assert_eq!(
        Endpoint::builder(
            Capabilities::builder(Protocols::Midi1)
                .receive_jr_timestamps(true)
                .build(),
            Protocol::Midi1,
        )
        .rx_jr(true)
        .tx_jr(true)
        .build()
        .unwrap_err(),
        discovery::Error::JrNotSupported {
            rx: false,
            tx: true
        }
    );
}

// ---- Changes (7.1.2, 7.1.6.3, 7.1.8, 7.1.9, 6.1.2) ----------------------------------------

fn changed(endpoint: &mut Endpoint, change: discovery::Change) -> Vec<Ump> {
    endpoint.change(change).unwrap().collect()
}

/// "A UMP Endpoint should send an Endpoint Info Notification when any property in this message has
/// changed" (7.1.2) and "shall send a Stream Configuration Notification ... when any property in
/// this message has changed" (7.1.6.3): a Capabilities change that removes the Protocol the Endpoint
/// is in sends the Info, then the configuration, which names the Protocol that remains and no JR.
/// Spec: m2-104/7.1.2#1, m2-104/7.1.6.3#2, m2-104/7.1.2#2
#[test]
fn losing_the_active_protocol_notifies_info_then_configuration() {
    let mut endpoint = fixture();
    let _ = ask(&mut endpoint, [0xF005_0203, 0, 0, 0]);
    let midi1 = Capabilities::new(Protocols::Midi1);
    assert_eq!(
        changed(&mut endpoint, discovery::Change::Capabilities(midi1)),
        [
            Ump::masked([0xF001_0101, 0x0300_0100, 0, 0]),
            Ump::masked([0xF006_0100, 0, 0, 0])
        ]
    );
    assert_eq!(endpoint.capabilities(), midi1);
}

/// A change that leaves the value as it was has nothing to notify.
/// Spec: m2-104/7.1.2#1
#[test]
fn a_change_to_the_stored_value_notifies_nothing() {
    let mut endpoint = fixture();
    assert!(
        changed(
            &mut endpoint,
            discovery::Change::Capabilities(capabilities())
        )
        .is_empty()
    );
    assert!(
        changed(
            &mut endpoint,
            discovery::Change::Active(active(Protocol::Midi1, false, false))
        )
        .is_empty()
    );
    assert!(changed(&mut endpoint, discovery::Change::Identity(identity())).is_empty());
    assert!(
        changed(
            &mut endpoint,
            discovery::Change::Name(EndpointName::new("Piano").unwrap())
        )
        .is_empty()
    );
    assert!(
        changed(
            &mut endpoint,
            discovery::Change::ProductInstanceId(ProductInstanceId::new("AB12").unwrap())
        )
        .is_empty()
    );
    assert!(
        changed(
            &mut endpoint,
            discovery::Change::Block(block_number(1), blocks()[1])
        )
        .is_empty()
    );
}

fn active(protocol: Protocol, rx_jr: bool, tx_jr: bool) -> tutti_ump::stream::Configuration {
    tutti_ump::stream::Configuration {
        protocol: MaybeReserved::Value(protocol),
        rx_jr,
        tx_jr,
    }
}

/// "shall send a Stream Configuration Notification ... as a notification when any property in this
/// message has changed" (7.1.6.3): an active change sends it, and one beyond the Capabilities is
/// refused with nothing changed.
/// Spec: m2-104/7.1.6.3#2
#[test]
fn an_active_change_notifies_the_configuration() {
    let mut endpoint = fixture();
    assert_eq!(
        changed(
            &mut endpoint,
            discovery::Change::Active(active(Protocol::Midi2, true, false))
        ),
        [Ump::masked([0xF006_0202, 0, 0, 0])]
    );
    let midi1 = Capabilities::builder(Protocols::Midi1)
        .receive_jr_timestamps(true)
        .build();
    let mut endpoint = Endpoint::builder(midi1, Protocol::Midi1).build().unwrap();
    let before = endpoint.clone();
    assert_eq!(
        endpoint
            .change(discovery::Change::Active(active(
                Protocol::Midi2,
                false,
                false
            )))
            .unwrap_err(),
        ChangeError::ProtocolNotSupported(MaybeReserved::Value(Protocol::Midi2))
    );
    assert_eq!(
        endpoint
            .change(discovery::Change::Active(active(
                Protocol::Midi1,
                true,
                true
            )))
            .unwrap_err(),
        ChangeError::JrNotSupported {
            rx: false,
            tx: true
        }
    );
    // A reserved Protocol is read as sent, and no Capabilities support it.
    let reserved = MaybeReserved::<Protocol>::from_raw(3);
    assert_eq!(
        endpoint
            .change(discovery::Change::Active(
                tutti_ump::stream::Configuration {
                    protocol: reserved,
                    rx_jr: false,
                    tx_jr: false,
                }
            ))
            .unwrap_err(),
        ChangeError::ProtocolNotSupported(reserved)
    );
    assert_eq!(endpoint, before);
}

/// "may send a Device Identity Notification at any time" (7.1.3), "an Endpoint Name Notification
/// message at any time" (7.1.4): a new identity, name or instance id is notified.
/// Spec: m2-104/7.1.3#1, m2-104/7.1.4#1, m2-104/7.1.5#3
#[test]
fn a_new_identity_name_or_instance_id_is_notified() {
    let mut endpoint = fixture();
    let name = EndpointName::new("Organ").unwrap();
    assert_eq!(
        changed(&mut endpoint, discovery::Change::Name(name)),
        [Ump::masked([0xF003_4F72, 0x6761_6E00, 0, 0])]
    );
    let id = ProductInstanceId::new("Z9").unwrap();
    assert_eq!(
        changed(&mut endpoint, discovery::Change::ProductInstanceId(id)),
        [Ump::masked([0xF004_5A39, 0, 0, 0])]
    );
    let other = IdentityReply {
        family_code: U14::from_le_bytes([0x09, 0x0A]).unwrap(),
        ..identity()
    };
    assert_eq!(
        changed(&mut endpoint, discovery::Change::Identity(other)),
        [Ump::masked([
            0xF002_0000,
            0x0000_206B,
            0x090A_0304,
            0x0506_0708
        ])]
    );
}

/// "A UMP Endpoint which has not declared that its Function Blocks are static should send a
/// Function Block Info Notification when any property in this message has changed" (7.1.8), and
/// "may also send out a Function Block Name Notification at any time if the Endpoint Info
/// Notification message has not declared that its Function Blocks are static" (7.1.9): the Info
/// follows a property change, the Name a name change, neither follows an equal block. The number of
/// blocks never changes (7.1.2), but a block "may change" its active state.
/// Spec: m2-104/7.1.2#4, m2-104/7.1.2#5, m2-104/7.1.8#3, m2-104/7.1.9#3
#[test]
fn a_dynamic_endpoints_block_change_notifies_info_and_name() {
    let mut endpoint = fixture();
    // The hint changes: Info only.
    let both = function_block::Builder::from(blocks()[1])
        .user_interface_hint(UserInterfaceHint::Both)
        .build()
        .unwrap();
    assert_eq!(
        changed(
            &mut endpoint,
            discovery::Change::Block(block_number(1), both)
        ),
        [Ump::masked([0xF011_813A, 0x0501_0204, 0, 0])]
    );
    // The name changes: Name only.
    let renamed = named(both, FunctionBlockName::new("In").unwrap());
    assert_eq!(
        changed(
            &mut endpoint,
            discovery::Change::Block(block_number(1), renamed)
        ),
        [Ump::masked([0xF012_0149, 0x6E00_0000, 0, 0])]
    );
    // The block goes inactive: Info with the active bit low.
    assert_eq!(
        changed(
            &mut endpoint,
            discovery::Change::Block(
                block_number(1),
                function_block::Builder::from(renamed)
                    .active(false)
                    .build()
                    .unwrap()
            )
        ),
        [Ump::masked([0xF011_013A, 0x0501_0204, 0, 0])]
    );
    // A block that is not there.
    assert_eq!(
        endpoint
            .change(discovery::Change::Block(block_number(3), blocks()[0]))
            .unwrap_err(),
        ChangeError::NoSuchBlock(block_number(3))
    );
    assert_eq!(
        endpoint.number_of_function_blocks(),
        function_block::Count::new(3).unwrap()
    );
}

/// "If this bit is set high, the UMP Endpoint shall not change any of the properties of its
/// Function Blocks after initial discovery." (7.1.2, the `S` bit) A static Endpoint refuses a
/// different block and changes nothing; an equal one is accepted and notifies nothing.
/// Spec: m2-104/7.1.2#3
#[test]
fn a_static_endpoint_refuses_a_block_change() {
    let mut builder = Endpoint::builder(capabilities(), Protocol::Midi1).static_function_blocks();
    for block in blocks() {
        builder = builder.block(block);
    }
    let mut endpoint = builder.build().unwrap();
    let before = endpoint.clone();
    assert_eq!(
        endpoint
            .change(discovery::Change::Block(block_number(0), blocks()[2]))
            .unwrap_err(),
        ChangeError::StaticBlocks
    );
    assert_eq!(endpoint, before);
    assert!(
        changed(
            &mut endpoint,
            discovery::Change::Block(block_number(2), blocks()[2])
        )
        .is_empty()
    );
}

/// Announcing sends what a Discovery would ask for without one: the Function Block Info "at any
/// time" and the Endpoint Name when the caller wants them, with no state change.
/// Spec: m2-104/7.1.4#1
#[test]
fn an_announcement_sends_the_asked_parts_without_a_discovery() {
    let endpoint = fixture();
    let filter = DiscoveryFilter {
        endpoint_info: false,
        device_identity: false,
        endpoint_name: true,
        product_instance_id: false,
        stream_configuration: false,
    };
    let blocks = Some((
        BlockSelect::One(block_number(2)),
        BlockFilter {
            info: true,
            name: false,
        },
    ));
    let packets: Vec<Ump> = endpoint.announce(filter, blocks).collect();
    assert_eq!(
        packets,
        [
            Ump::masked([0xF003_5069, 0x616E_6F00, 0, 0]),
            Ump::masked([0xF011_8201, 0x0802_0000, 0, 0])
        ]
    );
}

/// **A packet that is no Stream message is ignored, and a Discovery in a packet is answered as
/// the Stream message it decodes to.**
/// Spec: m2-104/7.1.1#1
#[test]
fn respond_takes_a_packet_and_ignores_one_that_is_no_stream_message() {
    let mut endpoint = fixture();
    let note_on = Ump::masked([0x2090_3C64, 0, 0, 0]);
    assert!(endpoint.respond(note_on).is_none());
    let discovery = Ump::masked([0xF000_0101, 0x1F, 0, 0]);
    let from_packet: Vec<Ump> = match endpoint.respond(discovery) {
        Some(Response::Discovery(replies)) => replies.into_iter().collect(),
        other => panic!("{other:?}"),
    };
    assert_eq!(from_packet.len(), 5);
}

/// Text that ends inside a packet leaves zeros after it, and only the last packet of the text, an
/// End or a Complete, has any.
/// Spec: m2-104/7.1.5#7, m2-104/7.1.5#8
#[test]
fn a_product_instance_id_is_zero_filled_in_its_last_packet_only() {
    // 14 bytes a packet.
    for length in [1, 15, 29] {
        let id = "7".repeat(length);
        let mut endpoint = Endpoint::builder(capabilities(), Protocol::Midi1)
            .product_instance_id(ProductInstanceId::new(&id).unwrap())
            .build()
            .unwrap();
        let packets = ask(&mut endpoint, discovery(ASK_INSTANCE_ID));
        let form = first_words(&packets).last().unwrap() >> 26 & 0x3;
        assert_eq!(form, if length <= 14 { 0 } else { 3 });
        assert_eq!(
            text(&packets, 2),
            padded(id.as_bytes(), length.div_ceil(14) * 14),
            "{length} bytes"
        );
    }
}

/// The same of a Function Block Name, whose packets hold 13 bytes of it.
/// Spec: m2-104/7.1.9#6, m2-104/7.1.9#7
#[test]
fn a_block_name_is_zero_filled_in_its_last_packet_only() {
    for length in [1, 14, 27] {
        let name = "b".repeat(length);
        let block = named(
            function_block::Block::new(function_block::Direction::Input, range(0, 1)),
            FunctionBlockName::new(&name).unwrap(),
        );
        let mut endpoint = Endpoint::builder(capabilities(), Protocol::Midi1)
            .block(block)
            .build()
            .unwrap();
        let packets = ask(&mut endpoint, block_discovery(0, 2));
        let form = first_words(&packets).last().unwrap() >> 26 & 0x3;
        assert_eq!(form, if length <= 13 { 0 } else { 3 });
        assert_eq!(
            text(&packets, 3),
            padded(name.as_bytes(), length.div_ceil(13) * 13),
            "{length} bytes"
        );
    }
}
