//! What an Endpoint builder offers that cannot refuse: blocks declared by count, the
//! widened build, and the Protocol an Endpoint is in (M2-104 section 7.1.2).

use tutti_ump::MidiGroup;
use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
use tutti_ump::function_block;
use tutti_ump::function_block::{GroupRange, GroupSpan};
use tutti_ump::reserved::Field;
use tutti_ump::stream::Protocol;

fn block(direction: function_block::Direction) -> function_block::Block {
    function_block::Block::new(direction, GroupRange::single(MidiGroup::MIN))
}

/// An Endpoint is in one Protocol, M1 or M2 (§7.1.6.2), and reports it as the Notification.
/// Spec: m2-104/7.1.6.2#1
#[test]
fn an_endpoint_reports_the_protocol_it_started_in() {
    for protocol in [Protocol::Midi1, Protocol::Midi2] {
        let endpoint = Endpoint::builder(Capabilities::new(Protocols::Both), protocol)
            .build()
            .unwrap();
        assert_eq!(endpoint.protocol(), protocol);
        assert_eq!(endpoint.active().protocol, Field::Value(protocol));
    }
}

/// A Function Block is numbered by position, 0 to 31 (§7.1.8), and a count of up to 32 declares
/// that many, so declaring by count cannot exceed the limit.
/// Spec: m2-104/6.1.1#1
#[test]
fn blocks_by_count_number_each_block_by_position_up_to_the_most() {
    let endpoint = Endpoint::builder(Capabilities::new(Protocols::Both), Protocol::Midi2)
        .blocks(function_block::Count::MAX, |id| {
            let group = MidiGroup::new(id.get() % 16).unwrap();
            function_block::Block::new(function_block::Direction::Input, GroupRange::single(group))
        })
        .build()
        .unwrap();
    assert_eq!(endpoint.block_count(), function_block::Count::MAX);
    assert_eq!(endpoint.blocks().len(), 32);
    for index in 0..32 {
        let id = function_block::Id::new(index).unwrap();
        let group = endpoint.block(id).unwrap().groups().first();
        assert_eq!(group.get(), index % 16, "block {index}");
    }
}

/// Declaring by count replaces the blocks appended before: the Endpoint has exactly `count`.
/// Spec: m2-104/7.1.2#1
#[test]
fn blocks_by_count_replace_the_appended_ones() {
    let endpoint = Endpoint::builder(Capabilities::new(Protocols::Midi1), Protocol::Midi1)
        .block(block(function_block::Direction::Input))
        .block(block(function_block::Direction::Input))
        .blocks(function_block::Count::ONE, |_| {
            block(function_block::Direction::Output)
        })
        .build()
        .unwrap();
    assert_eq!(endpoint.block_count().get(), 1);
    assert_eq!(
        endpoint.blocks(),
        [block(function_block::Direction::Output)]
    );

    let none = Endpoint::builder(Capabilities::new(Protocols::Midi1), Protocol::Midi1)
        .block(block(function_block::Direction::Input))
        .blocks(function_block::Count::MIN, |_| {
            block(function_block::Direction::Input)
        })
        .build()
        .unwrap();
    assert_eq!(none.block_count().get(), 0);
}

/// A Group span is 1 to 16 Groups, and from Group 1 it never passes Group 16.
/// Spec: m2-104/7.1.8#1
#[test]
fn a_range_from_group_1_covers_the_span_up_to_group_16() {
    for n in 1..=16 {
        let span = GroupSpan::new(n).unwrap();
        let range = GroupRange::from_group_1(span);
        assert_eq!(range.first(), MidiGroup::MIN);
        assert_eq!(range.span(), span);
        assert_eq!(GroupRange::new(MidiGroup::MIN, span), Some(range));
    }
}
