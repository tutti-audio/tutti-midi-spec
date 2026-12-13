//! What an Endpoint Info declares, and a request reduced to it.

use tutti_ump::stream::{
    BlockDirection, Capabilities, EndpointInfoNotification, FunctionBlock, FunctionBlockCount,
    GroupRange, Midi1Port, Protocols, StreamConfig, UmpVersion,
};
use tutti_ump::{Field, MidiGroup, Protocol};

fn info(midi1: bool, midi2: bool, rx_jr: bool, tx_jr: bool) -> EndpointInfoNotification {
    EndpointInfoNotification {
        version: UmpVersion::V1_1,
        static_function_blocks: true,
        function_blocks: Field::Value(FunctionBlockCount::ONE),
        midi2,
        midi1,
        rx_jr,
        tx_jr,
    }
}

fn request(protocol: Protocol, rx_jr: bool, tx_jr: bool) -> StreamConfig {
    StreamConfig {
        protocol: Field::Value(protocol),
        rx_jr,
        tx_jr,
    }
}

/// M2-104 §7.1.2: the M1, M2, RXJR and TXJR bits are what the Endpoint supports.
/// Spec: m2-104/7.1.2#2
#[test]
fn declared_capabilities_are_the_four_bits_of_endpoint_info() {
    assert_eq!(
        Capabilities::declared(&info(true, false, false, true)),
        Some(Capabilities::new(Protocols::Midi1).sending_jr(true))
    );
    assert_eq!(
        Capabilities::declared(&info(false, true, true, false)),
        Some(Capabilities::new(Protocols::Midi2).receiving_jr(true))
    );
    assert_eq!(
        Capabilities::declared(&info(true, true, false, false)),
        Some(Capabilities::new(Protocols::Both))
    );
    assert_eq!(
        Capabilities::declared(&info(false, false, true, true)),
        None
    );
}

/// M2-104 §7.1.6.1: a Sender asks for what the Endpoint Info declared: a Protocol it supports
/// and a JR direction it supports.
/// Spec: m2-104/7.1.6.1#2
#[test]
fn a_request_is_reduced_to_the_protocols_and_jr_directions_declared() {
    let both = Capabilities::new(Protocols::Both).receiving_jr(true);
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
fn a_block_receives_by_direction_and_restricts_by_its_midi1_field() {
    let groups = GroupRange::single(MidiGroup::MIN);
    for (direction, receives) in [
        (BlockDirection::Input, true),
        (BlockDirection::Bidirectional, true),
        (BlockDirection::Output, false),
    ] {
        assert_eq!(FunctionBlock::new(direction, groups).receives(), receives);
    }
    assert!(Midi1Port::Restricted.is_restricted());
    assert!(!Midi1Port::Unrestricted.is_restricted());
    assert!(!Midi1Port::No.is_restricted());
}
