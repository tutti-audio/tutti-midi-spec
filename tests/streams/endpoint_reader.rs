//! The EndpointReader reads the notifications of M2-104 section 7.1.2 to 7.1.9 back into the
//! Endpoint that wrote them, and counts what it refuses.

use crate::common::endpoint::{blocks, caps, fixture, id, identity, stream};
use tutti_ump::stream::{
    BlockDirection, DiscoveryFilter, Endpoint, EndpointError, EndpointReader, FunctionBlock, Heard,
    NotComplete, Replies, Stream, UmpVersion,
};
use tutti_ump::{Field, Message, Protocol, Ump};
use tutti_units::Losses;

fn feed(reader: &mut EndpointReader, packets: impl IntoIterator<Item = Ump>) -> Vec<Heard> {
    packets
        .into_iter()
        .filter_map(|packet| match packet.decode() {
            Ok(Message::Stream(stream)) => reader.push(stream),
            other => panic!("not a Stream message: {other:?}"),
        })
        .collect()
}

fn feed_words(reader: &mut EndpointReader, words: [u32; 4]) -> Option<Heard> {
    reader.push(stream(words))
}

fn everything() -> DiscoveryFilter {
    DiscoveryFilter {
        endpoint_info: true,
        device_identity: true,
        endpoint_name: true,
        product_instance_id: true,
        stream_configuration: true,
    }
}

/// What a peer answers to a Discovery of everything.
fn answers(endpoint: &mut Endpoint) -> Vec<Ump> {
    let all = Stream::FunctionBlockDiscovery {
        block: Field::from_raw(0xFF),
        filter: tutti_ump::stream::BlockFilter {
            info: true,
            name: true,
        },
    };
    let asked = Stream::EndpointDiscovery {
        version: UmpVersion::V1_1,
        filter: everything(),
    };
    let mut packets: Vec<Ump> = endpoint.respond(asked).into_iter().collect();
    packets.extend(endpoint.respond(all));
    packets
}

/// The messages 7.1.2 to 7.1.9 define are the Endpoint's wire form: what a peer answers to a
/// Discovery of everything reads back as the Endpoint it was, whatever it was.
/// Spec: m2-104/7.1.2#1
#[test]
fn the_replies_of_an_endpoint_read_back_as_that_endpoint() {
    let mut endpoint = fixture();
    let mut reader = EndpointReader::new();
    feed(&mut reader, answers(&mut endpoint));
    assert_eq!(reader.endpoint().unwrap(), endpoint);
    assert_eq!(reader.dropped(), Losses::ZERO);

    // After a Request: Protocol 2 with JR, and a static Endpoint of long names.
    let mut endpoint = Endpoint::builder(caps(), Protocol::Midi2)
        .receiving_jr(true)
        .sending_jr(true)
        .static_blocks()
        .name(tutti_ump::stream::EndpointName::new(&"p".repeat(98)).unwrap())
        .instance_id(tutti_ump::stream::ProductInstanceId::new(&"7".repeat(42)).unwrap())
        .identity(identity())
        .block(blocks()[0].name(tutti_ump::stream::BlockName::new(&"b".repeat(91)).unwrap()))
        .unwrap()
        .block(blocks()[1])
        .unwrap()
        .build()
        .unwrap();
    let mut reader = EndpointReader::new();
    feed(&mut reader, answers(&mut endpoint));
    assert_eq!(reader.endpoint().unwrap(), endpoint);
}

/// The largest Endpoint, 32 blocks with 91-byte names, reads back whole.
/// Spec: m2-104/6.1.1#2
#[test]
fn an_endpoint_of_32_named_blocks_reads_back() {
    let name = tutti_ump::stream::BlockName::new(&"k".repeat(91)).unwrap();
    let mut builder = Endpoint::builder(caps(), Protocol::Midi1);
    for _ in 0..32 {
        builder = builder.block(blocks()[0].name(name)).unwrap();
    }
    let mut endpoint = builder.build().unwrap();
    let packets = answers(&mut endpoint);
    assert_eq!(packets.len(), 2 + 256);
    let mut reader = EndpointReader::new();
    feed(&mut reader, packets);
    assert_eq!(reader.endpoint().unwrap(), endpoint);
}

/// A notification that repeats a reading changes nothing, and one that changes it says what.
/// Spec: m2-104/7.1.2#1
#[test]
fn only_a_changed_reading_is_heard() {
    let mut reader = EndpointReader::new();
    assert_eq!(
        feed_words(&mut reader, [0xF001_0101, 0x0300_0303, 0, 0]),
        Some(Heard::Info)
    );
    assert_eq!(
        feed_words(&mut reader, [0xF001_0101, 0x0300_0303, 0, 0]),
        None
    );
    assert_eq!(
        feed_words(&mut reader, [0xF001_0101, 0x0300_0301, 0, 0]),
        Some(Heard::Info)
    );
    assert_eq!(
        feed_words(&mut reader, [0xF006_0100, 0, 0, 0]),
        Some(Heard::Configuration)
    );
    assert_eq!(feed_words(&mut reader, [0xF006_0100, 0, 0, 0]), None);
    // A Name of "ab" and then of "ac".
    assert_eq!(
        feed_words(&mut reader, [0xF003_6162, 0, 0, 0]),
        Some(Heard::Name)
    );
    assert_eq!(feed_words(&mut reader, [0xF003_6162, 0, 0, 0]), None);
    assert_eq!(
        feed_words(&mut reader, [0xF003_6163, 0, 0, 0]),
        Some(Heard::Name)
    );
    assert_eq!(
        feed_words(&mut reader, [0xF004_3132, 0, 0, 0]),
        Some(Heard::InstanceId)
    );
    assert_eq!(
        feed_words(
            &mut reader,
            [0xF002_0000, 0x0000_206B, 0x0102_0304, 0x0506_0708]
        ),
        Some(Heard::Identity)
    );
    assert_eq!(reader.name().unwrap().as_str(), "ac");
    assert_eq!(reader.instance_id().unwrap().as_str(), "12");
    // A Discovery is no notification.
    assert_eq!(feed_words(&mut reader, [0xF000_0101, 0x1F, 0, 0]), None);
}

/// "Number of Function Blocks (0-32) ... 0x21-0x7F = Reserved" (7.1.2): an Endpoint Info that
/// declares 33 blocks is refused and counted, and reads as none.
/// Spec: m2-104/7.1.2#2
#[test]
fn a_reserved_block_count_is_refused_and_counted() {
    let mut reader = EndpointReader::new();
    assert_eq!(
        feed_words(&mut reader, [0xF001_0101, 0x2100_0303, 0, 0]),
        None
    );
    assert_eq!(reader.info(), None);
    assert_eq!(reader.dropped(), Losses::lost(1));
    assert_eq!(reader.endpoint().unwrap_err(), NotComplete::MissingInfo);
}

/// "Each Function Block is assigned a number, from 0 through NFB-1" (7.1.2): a Function Block Info
/// or Name of a number at or past the declared count, or a reserved one, is refused and counted.
/// Spec: m2-104/7.1.2#2
#[test]
fn a_block_past_the_declared_count_is_refused_and_counted() {
    let mut reader = EndpointReader::new();
    feed_words(&mut reader, [0xF001_0101, 0x0300_0303, 0, 0]);
    // Block 3 of 3, block 40 (reserved).
    assert_eq!(
        feed_words(&mut reader, [0xF011_8303, 0x0004_0000, 0, 0]),
        None
    );
    assert_eq!(
        feed_words(&mut reader, [0xF011_A803, 0x0004_0000, 0, 0]),
        None
    );
    assert_eq!(reader.dropped(), Losses::lost(2));
    // Block 3's name.
    assert_eq!(feed_words(&mut reader, [0xF012_0361, 0, 0, 0]), None);
    assert_eq!(reader.dropped(), Losses::lost(3));
    // Block 2 is one the Endpoint has.
    assert_eq!(
        feed_words(&mut reader, [0xF011_8201, 0x0802_0000, 0, 0]),
        Some(Heard::Block(id(2)))
    );
    assert_eq!(reader.dropped(), Losses::lost(3));
}

/// An Endpoint Info read after Function Block Infos leaves the blocks past its count out, counted
/// once each.
/// Spec: m2-104/7.1.2#2
#[test]
fn an_info_heard_late_discards_the_blocks_past_its_count() {
    let mut reader = EndpointReader::new();
    for number in 0..5u32 {
        let info = [0xF011_8001 | (number << 8), 0x0001_0000, 0, 0];
        assert_eq!(
            feed_words(&mut reader, info),
            Some(Heard::Block(id(number as u8)))
        );
    }
    // A name of block 4 as well.
    assert_eq!(
        feed_words(&mut reader, [0xF012_0461, 0, 0, 0]),
        Some(Heard::BlockName(id(4)))
    );
    assert_eq!(
        feed_words(&mut reader, [0xF001_0101, 0x0300_0303, 0, 0]),
        Some(Heard::Info)
    );
    // Blocks 3 and 4, each once, whatever it held.
    assert_eq!(reader.dropped(), Losses::lost(2));
    assert!(reader.block_info(id(2)).is_some());
    assert!(reader.block_info(id(3)).is_none());
    assert!(reader.block_name(id(4)).is_none());
}

/// "the reply shall be one Function Block Name Notification message per Function Block" (7.1.9),
/// each block's packets naming it: the names of two blocks interleaved read independently.
/// Spec: m2-104/7.1.9#1
#[test]
fn the_names_of_two_blocks_interleaved_read_independently() {
    let mut reader = EndpointReader::new();
    feed_words(&mut reader, [0xF001_0101, 0x0300_0303, 0, 0]);
    // Block 0: 13 'a' in the Start, "cd" in the End. Block 1: 13 'w', then "yz".
    let heard: Vec<Option<Heard>> = [
        [0xF412_0061, 0x6161_6161, 0x6161_6161, 0x6161_6161],
        [0xF412_0177, 0x7777_7777, 0x7777_7777, 0x7777_7777],
        [0xFC12_0063, 0x6400_0000, 0, 0],
        [0xFC12_0179, 0x7A00_0000, 0, 0],
    ]
    .map(|words| feed_words(&mut reader, words))
    .to_vec();
    assert_eq!(
        heard,
        [
            None,
            None,
            Some(Heard::BlockName(id(0))),
            Some(Heard::BlockName(id(1)))
        ]
    );
    assert_eq!(
        reader.block_name(id(0)).unwrap().as_str(),
        "aaaaaaaaaaaaacd"
    );
    assert_eq!(
        reader.block_name(id(1)).unwrap().as_str(),
        "wwwwwwwwwwwwwyz"
    );
}

/// "If the name ends in the middle of a UMP, then the remaining data bytes shall be set to 0x00"
/// (7.1.4): a name whose Start was missed is lost, and counted in `dropped`.
/// Spec: m2-104/7.1.4#4
#[test]
fn a_name_that_lost_its_start_is_counted() {
    let mut reader = EndpointReader::new();
    assert_eq!(feed_words(&mut reader, [0xFC03_6162, 0, 0, 0]), None);
    assert_eq!(reader.dropped(), Losses::lost(1));
    assert_eq!(reader.name(), None);
}

fn read(info: [u32; 4], configuration: [u32; 4]) -> EndpointReader {
    let mut reader = EndpointReader::new();
    feed_words(&mut reader, info);
    feed_words(&mut reader, configuration);
    reader
}

/// What the Endpoint is missing or has invalid, named.
/// Spec: m2-104/7.1.6.2#4
#[test]
fn an_endpoint_that_is_not_complete_names_what_is_missing() {
    let info = [0xF001_0101, 0x0100_0303, 0, 0];
    let configuration = [0xF006_0100, 0, 0, 0];
    let block = [0xF011_8003, 0x0004_0000, 0, 0];

    assert_eq!(
        EndpointReader::new().endpoint().unwrap_err(),
        NotComplete::MissingInfo
    );
    let mut reader = EndpointReader::new();
    feed_words(&mut reader, info);
    assert_eq!(
        reader.endpoint().unwrap_err(),
        NotComplete::MissingConfiguration
    );
    feed_words(&mut reader, configuration);
    assert_eq!(
        reader.endpoint().unwrap_err(),
        NotComplete::MissingBlock(id(0))
    );
    feed_words(&mut reader, block);
    assert_eq!(reader.endpoint().unwrap().block_count().get(), 1);

    // Neither Protocol (M1 and M2 clear).
    let reader = read([0xF001_0101, 0x0000_0003, 0, 0], configuration);
    assert_eq!(reader.endpoint().unwrap_err(), NotComplete::NoProtocol);

    // A reserved Protocol (0x03).
    let reader = read([0xF001_0101, 0x0000_0303, 0, 0], [0xF006_0300, 0, 0, 0]);
    assert!(matches!(
        reader.endpoint().unwrap_err(),
        NotComplete::ReservedProtocol(reserved) if reserved.get() == 3
    ));

    // A block with the reserved Direction 0b00 is kept as read and named.
    let mut reader = read(info, configuration);
    feed_words(&mut reader, [0xF011_8000, 0x0004_0000, 0, 0]);
    assert!(matches!(
        reader.endpoint().unwrap_err(),
        NotComplete::InvalidBlock { id: bad, .. } if bad == id(0)
    ));
    assert!(reader.block_info(id(0)).is_some());

    // A static Endpoint with an inactive block, and an active Protocol beyond the Capabilities.
    let mut reader = read([0xF001_0101, 0x8100_0303, 0, 0], configuration);
    feed_words(&mut reader, [0xF011_0003, 0x0004_0000, 0, 0]);
    assert_eq!(
        reader.endpoint().unwrap_err(),
        NotComplete::Invalid(EndpointError::InactiveInStatic(id(0)))
    );
    let reader = read([0xF001_0101, 0x0000_0100, 0, 0], [0xF006_0200, 0, 0, 0]);
    assert_eq!(
        reader.endpoint().unwrap_err(),
        NotComplete::Invalid(EndpointError::ProtocolNotSupported(Protocol::Midi2))
    );
}

/// The block a reader holds is the block the Endpoint wrote.
/// Spec: m2-104/7.1.8#4
#[test]
fn a_block_read_back_is_the_block_written() {
    let mut reader = EndpointReader::new();
    feed_words(&mut reader, [0xF001_0101, 0x0300_0303, 0, 0]);
    feed_words(&mut reader, [0xF011_812A, 0x0501_0204, 0, 0]);
    let held = reader.block_info(id(1)).unwrap();
    let (number, block) = FunctionBlock::from_info(held).unwrap();
    assert_eq!(number, id(1));
    assert_eq!(block.direction(), BlockDirection::Output);
    assert_eq!(block, blocks()[1].name(tutti_ump::stream::BlockName::EMPTY));
    assert_eq!(Replies::MAX, 256);
}
