//! What an Endpoint Info declares, and a request reduced to it.

use tutti_ump::Group;
use tutti_ump::discovery::{Capabilities, Protocols};
use tutti_ump::function_block;
use tutti_ump::function_block::GroupRange;
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream;
use tutti_ump::stream::Protocol;
use tutti_ump::stream::{EndpointInfo, UmpVersion};

fn info(midi1: bool, midi2: bool, rx_jr: bool, tx_jr: bool) -> EndpointInfo {
    EndpointInfo {
        version: UmpVersion::V1_1,
        static_function_blocks: true,
        number_of_function_blocks: MaybeReserved::Value(function_block::Count::ONE),
        protocols: Protocols::from_bits(midi1, midi2),
        rx_jr,
        tx_jr,
    }
}

fn request(protocol: Protocol, rx_jr: bool, tx_jr: bool) -> stream::Configuration {
    stream::Configuration {
        protocol: MaybeReserved::Value(protocol),
        rx_jr,
        tx_jr,
    }
}

/// M2-104 §7.1.2: the M1, M2, RXJR and TXJR bits are what the Endpoint supports.
/// Spec: m2-104/7.1.2#2
#[test]
fn declared_capabilities_are_the_four_bits_of_endpoint_info() {
    assert_eq!(
        Capabilities::from_endpoint_info(&info(true, false, false, true)),
        Some(
            Capabilities::builder(Protocols::Midi1)
                .transmit_jr_timestamps(true)
                .build()
        )
    );
    assert_eq!(
        Capabilities::from_endpoint_info(&info(false, true, true, false)),
        Some(
            Capabilities::builder(Protocols::Midi2)
                .receive_jr_timestamps(true)
                .build()
        )
    );
    assert_eq!(
        Capabilities::from_endpoint_info(&info(true, true, false, false)),
        Some(Capabilities::new(Protocols::Both))
    );
    assert_eq!(
        Capabilities::from_endpoint_info(&info(false, false, true, true)),
        None
    );
}

/// M2-104 §7.1.6.1: a Sender asks for what the Endpoint Info declared: a Protocol it supports
/// and a JR direction it supports.
/// Spec: m2-104/7.1.6.1#2
#[test]
fn a_request_is_reduced_to_the_protocols_and_jr_directions_declared() {
    let both = Capabilities::builder(Protocols::Both)
        .receive_jr_timestamps(true)
        .build();
    assert_eq!(
        request(Protocol::Midi2, true, true).within(both),
        request(Protocol::Midi2, true, false)
    );
    assert_eq!(
        request(Protocol::Midi1, false, false).within(both),
        request(Protocol::Midi1, false, false)
    );
    let midi1 = Capabilities::new(Protocols::Midi1);
    assert_eq!(
        request(Protocol::Midi2, true, true).within(midi1),
        request(Protocol::Midi1, false, false)
    );
    let midi2 = Capabilities::new(Protocols::Midi2);
    assert_eq!(
        request(Protocol::Midi1, false, false).within(midi2),
        request(Protocol::Midi2, false, false)
    );
}

/// M2-104 §7.1.8: an Input or Bidirectional block receives, an Output block does not; the MIDI
/// 1.0 field restricts bandwidth only for value 2.
/// Spec: m2-104/7.1.8#2
#[test]
fn a_block_receives_by_direction() {
    let groups = GroupRange::single(Group::MIN);
    for (direction, receives) in [
        (function_block::Direction::Input, true),
        (function_block::Direction::Bidirectional, true),
        (function_block::Direction::Output, false),
    ] {
        assert_eq!(
            function_block::Block::new(direction, groups).receives(),
            receives
        );
    }
}
