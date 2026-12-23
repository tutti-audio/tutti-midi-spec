//! The Endpoint the Endpoint tests share.

use tutti_midi1::U14;
use tutti_midi1::{device_inquiry::IdentityReply, device_inquiry::SoftwareRevisionLevel};
use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
use tutti_ump::function_block;
use tutti_ump::function_block::{GroupRange, GroupsSpanned, Midi1Bandwidth, UserInterfaceHint};
use tutti_ump::sysex8;
use tutti_ump::{
    stream::EndpointName, stream::FunctionBlockName, stream::ProductInstanceId, stream::Stream,
};

use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;
use tutti_ump::function_block::MidiCiVersion;
use tutti_ump::stream::Protocol;
use tutti_ump::{Group, Message, Ump};

pub(crate) fn group(n: u8) -> Group {
    Group::new(n).unwrap()
}

pub(crate) fn span(n: u8) -> GroupsSpanned {
    GroupsSpanned::new(n).unwrap()
}

pub(crate) fn block_number(n: u8) -> function_block::Number {
    function_block::Number::new(n).unwrap()
}

pub(crate) fn range(first: u8, n: u8) -> GroupRange {
    GroupRange::new(group(first), span(n)).unwrap()
}

pub(crate) fn u7s<const N: usize>(bytes: [u8; N]) -> [U7; N] {
    bytes.map(|byte| U7::new(byte).unwrap())
}

pub(crate) fn capabilities() -> Capabilities {
    Capabilities::builder(Protocols::Both)
        .receive_jr_timestamps(true)
        .transmit_jr_timestamps(true)
        .build()
}

/// Block 0: bidirectional over Groups 0 to 3, unnamed. Block 1: a MIDI 1.0 Port, Output, on
/// Group 5, restricted, hint Sender, MIDI-CI 0x02, 4 SysEx 8 streams, named "Out". Block 2:
/// Input over Groups 8 and 9, unnamed.
pub(crate) fn blocks() -> [function_block::Block; 3] {
    [
        function_block::Block::new(function_block::Direction::Bidirectional, range(0, 4)),
        function_block::Builder::midi1_port(
            function_block::Direction::Output,
            group(5),
            Midi1Bandwidth::Restricted,
        )
        .user_interface_hint(UserInterfaceHint::Sender)
        .midi_ci(MidiCiVersion::new(2).unwrap())
        .max_sysex8_streams(sysex8::MaxStreams::new(4))
        .name(FunctionBlockName::new("Out").unwrap())
        .build()
        .unwrap(),
        function_block::Block::new(function_block::Direction::Input, range(8, 2)),
    ]
}

/// `block` named `name`.
pub(crate) fn named(
    block: function_block::Block,
    name: FunctionBlockName,
) -> function_block::Block {
    function_block::Builder::from(block)
        .name(name)
        .build()
        .unwrap()
}

pub(crate) fn identity() -> IdentityReply {
    IdentityReply {
        manufacturer: ManufacturerId::try_from(u7s([0x00, 0x20, 0x6B])).unwrap(),
        family_code: U14::from_le_bytes([0x01, 0x02]).unwrap(),
        family_member_code: U14::from_le_bytes([0x03, 0x04]).unwrap(),
        software_revision_level: SoftwareRevisionLevel::from(u7s([0x05, 0x06, 0x07, 0x08])),
    }
}

/// M1 and M2, RXJR and TXJR, starting in Protocol 1 with JR off, an identity, the name
/// "Piano", the instance id "AB12" and the three blocks.
pub(crate) fn fixture() -> Endpoint {
    let mut builder = Endpoint::builder(capabilities(), Protocol::Midi1)
        .identity(identity())
        .name(EndpointName::new("Piano").unwrap())
        .product_instance_id(ProductInstanceId::new("AB12").unwrap());
    for block in blocks() {
        builder = builder.block(block);
    }
    builder.build().unwrap()
}

pub(crate) fn stream(words: [u32; 4]) -> Stream {
    match Ump::masked(words).decode() {
        Ok(Message::Stream(stream)) => stream,
        other => panic!("{words:08x?} is no Stream message: {other:?}"),
    }
}
