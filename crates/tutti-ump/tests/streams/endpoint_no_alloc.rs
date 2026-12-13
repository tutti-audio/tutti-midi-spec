//! An Endpoint answers, announces, changes and is read without allocating, in the largest case M2-104
//! section 7.1 allows.

use assert_no_alloc::assert_no_alloc;
use tutti_ump::discovery;
use tutti_ump::discovery::{Capabilities, Endpoint, Protocols, Replies, Response};
use tutti_ump::function_block;
use tutti_ump::function_block::{GroupRange, GroupsSpanned};
use tutti_ump::stream;
use tutti_ump::stream::Protocol;
use tutti_ump::stream::{FunctionBlockName, EndpointDiscovery, Stream};
use tutti_ump::{Message, Group, Ump};

fn largest() -> Endpoint {
    let groups = GroupRange::new(Group::MIN, GroupsSpanned::MIN).unwrap();
    let name = FunctionBlockName::new(&"k".repeat(91)).unwrap();
    let mut builder = Endpoint::builder(Capabilities::new(Protocols::Both), Protocol::Midi1);
    for _ in 0..32 {
        builder = builder.block(
            function_block::Builder::new(function_block::Direction::Input, groups).name(name),
        );
    }
    builder.build().unwrap()
}

/// A Function Block Discovery of block `0xFF` with `i` and `n` (word 0 of Figure 20).
fn discovery() -> Stream {
    let Ok(Message::Stream(stream)) = Ump::masked([0xF010_FF03, 0, 0, 0]).decode() else {
        unreachable!()
    };
    stream
}

#[test]
fn the_largest_answer_allocates_nothing() {
    let mut endpoint = largest();
    let stream = discovery();
    let mut packets = 0;
    assert_no_alloc(|| {
        let Some(Response::Discovery(replies)) = endpoint.respond(stream) else {
            unreachable!()
        };
        assert_eq!(replies.len(), Replies::MAX);
        for _ in replies {
            packets += 1;
        }
    });
    assert_eq!(packets, 256);
}

#[test]
fn a_change_allocates_nothing() {
    let mut endpoint = largest();
    let groups = GroupRange::new(Group::MIN, GroupsSpanned::MIN).unwrap();
    let block = function_block::Builder::new(function_block::Direction::Output, groups)
        .name(FunctionBlockName::new(&"z".repeat(91)).unwrap())
        .build()
        .unwrap();
    let id = function_block::Number::new(31).unwrap();
    let mut packets = 0;
    assert_no_alloc(|| {
        let replies = endpoint
            .change(discovery::Change::Block(id, block))
            .unwrap();
        packets = replies.count();
    });
    // The Info and the 7 packets of the name.
    assert_eq!(packets, 8);
}

#[test]
fn reading_the_largest_endpoint_allocates_nothing() {
    let mut endpoint = largest();
    let all = Stream::EndpointDiscovery(EndpointDiscovery {
        version: stream::UmpVersion::V1_1,
        filter: stream::DiscoveryFilter {
            endpoint_info: true,
            device_identity: false,
            endpoint_name: false,
            product_instance_id: false,
            stream_configuration: true,
        },
    });
    let mut packets: Vec<Ump> = endpoint.respond(all).into_iter().flatten().collect();
    packets.extend(endpoint.respond(discovery()).into_iter().flatten());
    let streams: Vec<Stream> = packets
        .into_iter()
        .map(|packet| match packet.decode() {
            Ok(Message::Stream(stream)) => stream,
            _ => unreachable!(),
        })
        .collect();
    let mut reader = discovery::Reader::new();
    assert_no_alloc(|| {
        for stream in &streams {
            reader.push(*stream);
        }
    });
    assert_eq!(reader.dropped(), tutti_units::Losses::ZERO);
    assert_eq!(reader.endpoint().unwrap(), endpoint);
}
