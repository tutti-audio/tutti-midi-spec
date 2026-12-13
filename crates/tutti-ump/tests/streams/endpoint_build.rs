//! What an Endpoint builder offers that cannot refuse: blocks declared by count, the
//! widened build, and the Protocol an Endpoint is in (M2-104 section 7.1.2).

use tutti_ump::stream::{
    BlockDirection, Capabilities, Endpoint, FunctionBlock, FunctionBlockCount, FunctionBlockId,
    GroupRange, GroupSpan, Protocols,
};
use tutti_ump::{Field, MidiGroup, Protocol};

fn block(direction: BlockDirection) -> FunctionBlock {
    FunctionBlock::new(direction, GroupRange::single(MidiGroup::MIN))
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
        .blocks(FunctionBlockCount::MAX, |id| {
            let group = MidiGroup::new(id.get() % 16).unwrap();
            FunctionBlock::new(BlockDirection::Input, GroupRange::single(group))
        })
        .build()
        .unwrap();
    assert_eq!(endpoint.block_count(), FunctionBlockCount::MAX);
    assert_eq!(endpoint.blocks().len(), 32);
    for index in 0..32 {
        let id = FunctionBlockId::new(index).unwrap();
        let group = endpoint.block(id).unwrap().groups().first();
        assert_eq!(group.get(), index % 16, "block {index}");
    }
}

/// Declaring by count replaces the blocks appended before: the Endpoint has exactly `count`.
/// Spec: m2-104/7.1.2#1
#[test]
fn blocks_by_count_replace_the_appended_ones() {
    let endpoint = Endpoint::builder(Capabilities::new(Protocols::Midi1), Protocol::Midi1)
        .block(block(BlockDirection::Input))
        .unwrap()
        .block(block(BlockDirection::Input))
        .unwrap()
        .blocks(FunctionBlockCount::ONE, |_| block(BlockDirection::Output))
        .build()
        .unwrap();
    assert_eq!(endpoint.block_count().get(), 1);
    assert_eq!(endpoint.blocks(), [block(BlockDirection::Output)]);

    let none = Endpoint::builder(Capabilities::new(Protocols::Midi1), Protocol::Midi1)
        .block(block(BlockDirection::Input))
        .unwrap()
        .blocks(FunctionBlockCount::MIN, |_| unreachable!())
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

/// An Endpoint is in a Protocol it supports and uses only the JR directions it supports
/// (§7.1.2, §7.1.6): a widened build supports what is in use, and keeps what it already did.
/// Spec: m2-104/7.1.2#2
#[test]
fn a_widened_build_supports_the_protocol_and_jr_in_use() {
    let endpoint = Endpoint::builder(
        Capabilities::new(Protocols::Midi1).sending_jr(true),
        Protocol::Midi2,
    )
    .receiving_jr(true)
    .sending_jr(true)
    .build_widening();
    let caps = endpoint.capabilities();
    assert_eq!(caps.protocols(), Protocols::Both);
    assert!(caps.receives_jr() && caps.sends_jr());
    assert_eq!(endpoint.protocol(), Protocol::Midi2);
    assert!(endpoint.active().rx_jr && endpoint.active().tx_jr);

    let kept =
        Endpoint::builder(Capabilities::new(Protocols::Midi2), Protocol::Midi2).build_widening();
    assert_eq!(kept.capabilities(), Capabilities::new(Protocols::Midi2));
}

/// Static Function Blocks have none inactive (§7.1.2's `S` bit), so a widened build of
/// blocks with an inactive one declares them not static, and keeps them static otherwise.
/// Spec: m2-104/7.1.2#3
#[test]
fn a_widened_build_is_static_only_without_an_inactive_block() {
    let build = |active| {
        Endpoint::builder(Capabilities::new(Protocols::Both), Protocol::Midi1)
            .static_blocks()
            .block(block(BlockDirection::Input))
            .unwrap()
            .block(block(BlockDirection::Output).active(active))
            .unwrap()
            .build_widening()
    };
    assert!(build(true).is_static());
    let loose = build(false);
    assert!(!loose.is_static());
    assert_eq!(loose.block_count().get(), 2);
}
