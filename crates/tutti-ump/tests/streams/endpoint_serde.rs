//! An Endpoint is stored as the arguments of its builder and read back through the builder, so
//! a document the builder refuses is refused. Run with `--features serde`.
#![cfg(feature = "serde")]

use serde_json::{Value, json};
use tutti_ump::Group;
use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
use tutti_ump::function_block;
use tutti_ump::function_block::MidiCiVersion;
use tutti_ump::function_block::{GroupRange, GroupsSpanned, Midi1Bandwidth, UserInterfaceHint};
use tutti_ump::stream::Protocol;
use tutti_ump::stream::{EndpointName, FunctionBlockName};

fn endpoint() -> Endpoint {
    let groups = GroupRange::new(Group::MIN, GroupsSpanned::new(4).unwrap()).unwrap();
    let port = function_block::Builder::midi1_port(
        function_block::Direction::Output,
        Group::new(5).unwrap(),
        Midi1Bandwidth::Restricted,
    )
    .user_interface_hint(UserInterfaceHint::Sender)
    .midi_ci(MidiCiVersion::new(2).unwrap())
    .name(FunctionBlockName::new("Out").unwrap());
    Endpoint::builder(
        Capabilities::builder(Protocols::Both)
            .receive_jr_timestamps(true)
            .build(),
        Protocol::Midi2,
    )
    .name(EndpointName::new("Piano").unwrap())
    .block(function_block::Block::new(
        function_block::Direction::Input,
        groups,
    ))
    .block(port)
    .build()
    .unwrap()
}

fn read(document: &Value) -> Result<Endpoint, serde_json::Error> {
    serde_json::from_value(document.clone())
}

#[test]
fn an_endpoint_reads_back_as_it_was_written() {
    let document = serde_json::to_value(endpoint()).unwrap();
    assert_eq!(read(&document).unwrap(), endpoint());
}

#[test]
fn a_document_the_builder_refuses_is_refused() {
    let document = serde_json::to_value(endpoint()).unwrap();

    let mut midi1_only = document.clone();
    midi1_only["capabilities"] = json!({"protocols": "Midi1", "rx_jr": false, "tx_jr": false});
    assert!(
        read(&midi1_only).is_err(),
        "Protocol 2 beyond the capabilities"
    );

    let mut jr = document.clone();
    jr["tx_jr"] = json!(true);
    assert!(read(&jr).is_err(), "TXJR beyond the capabilities");

    let mut many = document.clone();
    let block = many["blocks"][0].clone();
    many["blocks"] = Value::Array(vec![block; 33]);
    assert!(read(&many).is_err(), "a 33rd block");

    let mut inactive = document.clone();
    inactive["static_function_blocks"] = json!(true);
    inactive["blocks"][0]["active"] = json!(false);
    assert!(
        read(&inactive).is_err(),
        "an inactive block of a static Endpoint"
    );

    let mut port = document.clone();
    port["blocks"][1]["groups"]["span"] = json!(2);
    assert!(read(&port).is_err(), "a MIDI 1.0 Port over two Groups");

    let mut past = document.clone();
    past["blocks"][0]["groups"] = json!({"first": 15, "span": 2});
    assert!(read(&past).is_err(), "Groups past Group 16");

    let mut hint = document.clone();
    hint["blocks"][1]["user_interface_hint"] = json!("Receiver");
    assert!(
        read(&hint).is_err(),
        "an Output block that is primarily a Receiver"
    );
}
