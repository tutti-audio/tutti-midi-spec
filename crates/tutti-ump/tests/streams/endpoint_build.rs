//! What an Endpoint builder offers that cannot refuse: blocks declared by count, the
//! widened build, and the Protocol an Endpoint is in (M2-104 section 7.1.2).

use tutti_ump::Group;
use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
use tutti_ump::function_block;
use tutti_ump::function_block::{GroupRange, GroupsSpanned};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;

fn block(direction: function_block::Direction) -> function_block::Block {
    function_block::Block::new(direction, GroupRange::single(Group::MIN))
}

/// An Endpoint is in one Protocol, M1 or M2 (§7.1.6.2), and reports it as the Notification.
/// Spec: m2-104/7.1.6.2#1
#[test]
fn an_endpoint_reports_the_protocol_it_started_in() {
    for protocol in [Protocol::Midi1, Protocol::Midi2] {
        let endpoint = Endpoint::builder(Capabilities::new(Protocols::Both), protocol)
            .build()
            .unwrap();
        assert_eq!(
            endpoint.configuration().protocol,
            MaybeReserved::Value(protocol)
        );
    }
}

/// A Function Block is numbered by position, 0 to 31 (§7.1.8), and a count of up to 32 declares
/// that many, so declaring by count cannot exceed the limit.
/// Spec: m2-104/6.1.1#1
#[test]
fn blocks_by_count_number_each_block_by_position_up_to_the_most() {
    let endpoint = Endpoint::builder(Capabilities::new(Protocols::Both), Protocol::Midi2)
        .blocks(function_block::Count::MAX, |id| {
            let group = Group::new(id.get() % 16).unwrap();
            function_block::Block::new(function_block::Direction::Input, GroupRange::single(group))
        })
        .build()
        .unwrap();
    assert_eq!(
        endpoint.number_of_function_blocks(),
        function_block::Count::MAX
    );
    assert_eq!(endpoint.blocks().len(), 32);
    for index in 0..32 {
        let id = function_block::Number::new(index).unwrap();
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
    assert_eq!(endpoint.number_of_function_blocks().get(), 1);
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
    assert_eq!(none.number_of_function_blocks().get(), 0);
}

/// A Group span is 1 to 16 Groups, and from Group 1 it never passes Group 16.
/// Spec: m2-104/7.1.8#1
#[test]
fn a_range_from_the_first_group_covers_the_span_up_to_group_16() {
    for n in 1..=16 {
        let span = GroupsSpanned::new(n).unwrap();
        let range = GroupRange::new(Group::MIN, span).unwrap();
        assert_eq!(range.first(), Group::MIN);
        assert_eq!(range.span(), span);
    }
}

/// What an Endpoint says of itself in one struct is what it answers a Discovery with (M2-104
/// sections 7.1.2, 7.1.8 and 7.1.9).
#[test]
fn the_info_of_an_endpoint_is_what_it_announces() {
    use tutti_ump::function_block::{Block, Builder, Direction, GroupRange};
    use tutti_ump::stream::{
        BlockFilter, BlockSelect, DiscoveryFilter, FunctionBlockName, Protocol, Stream,
    };
    use tutti_ump::{Group, Message, discovery};

    let range = GroupRange::single(Group::MIN);
    let named =
        Builder::new(Direction::Output, range).name(FunctionBlockName::new("Keys").unwrap());
    let endpoint = discovery::Endpoint::builder(
        discovery::Capabilities::new(discovery::Protocols::Both),
        Protocol::Midi2,
    )
    .block(named.build().unwrap())
    .block(Block::new(Direction::Input, range))
    .build()
    .unwrap();

    assert_eq!(endpoint.protocol(), Protocol::Midi2);
    let filter = DiscoveryFilter {
        endpoint_info: true,
        device_identity: false,
        endpoint_name: false,
        product_instance_id: false,
        stream_configuration: false,
    };
    let blocks = BlockFilter {
        info: true,
        name: false,
    };
    let sent: Vec<Stream> = endpoint
        .announce(filter, Some((BlockSelect::All, blocks)))
        .filter_map(|ump| match ump.decode() {
            Ok(Message::Stream(stream)) => Some(stream),
            _ => None,
        })
        .collect();
    assert!(sent.contains(&Stream::EndpointInfo(endpoint.endpoint_info())));
    let infos: Vec<_> = endpoint.function_block_infos().collect();
    assert_eq!(infos.len(), 2);
    for block in &infos {
        assert!(sent.contains(&Stream::FunctionBlockInfo(block.info)));
    }
    assert_eq!(infos[0].name.as_deref(), Some("Keys"));
    assert_eq!(infos[1].name, None);
}

/// The Groups spanned end at the last Group of any block, whatever the order of the blocks, and
/// there are none without a block.
#[test]
fn the_groups_spanned_end_with_the_last_group_of_any_block() {
    let range = |first, span| {
        GroupRange::new(
            Group::new(first).unwrap(),
            GroupsSpanned::new(span).unwrap(),
        )
        .unwrap()
    };
    let spanned = |ranges: &[GroupRange]| {
        let mut builder = Endpoint::builder(Capabilities::new(Protocols::Midi2), Protocol::Midi2);
        for &groups in ranges {
            builder = builder.block(function_block::Block::new(
                function_block::Direction::Input,
                groups,
            ));
        }
        builder
            .build()
            .unwrap()
            .groups_spanned()
            .map(GroupsSpanned::get)
    };
    assert_eq!(spanned(&[]), None);
    assert_eq!(spanned(&[range(0, 1)]), Some(1));
    assert_eq!(spanned(&[range(8, 2), range(0, 3)]), Some(10));
    assert_eq!(spanned(&[range(15, 1)]), Some(16));
}
