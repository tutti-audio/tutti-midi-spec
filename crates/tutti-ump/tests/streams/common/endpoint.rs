//! The Endpoint the Endpoint tests share.

use tutti_ump::stream::{
    BlockDirection, BlockName, Capabilities, DeviceIdentity, Endpoint, EndpointName, FunctionBlock,
    FunctionBlockBuilder, FunctionBlockId, GroupRange, GroupSpan, Midi1Bandwidth,
    ProductInstanceId, Protocols, SoftwareRevision, Stream, UiHint,
};
use tutti_ump::sysex::Sysex8StreamCount;
use tutti_ump::{CiVersion, ManufacturerId, Message, MidiGroup, Protocol, U7, Ump};

pub(crate) fn group(n: u8) -> MidiGroup {
    MidiGroup::new(n).unwrap()
}

pub(crate) fn span(n: u8) -> GroupSpan {
    GroupSpan::new(n).unwrap()
}

pub(crate) fn id(n: u8) -> FunctionBlockId {
    FunctionBlockId::new(n).unwrap()
}

pub(crate) fn range(first: u8, n: u8) -> GroupRange {
    GroupRange::new(group(first), span(n)).unwrap()
}

pub(crate) fn u7s<const N: usize>(bytes: [u8; N]) -> [U7; N] {
    bytes.map(|byte| U7::new(byte).unwrap())
}

pub(crate) fn caps() -> Capabilities {
    Capabilities::new(Protocols::Both)
        .receiving_jr(true)
        .sending_jr(true)
}

/// Block 0: bidirectional over Groups 0 to 3, unnamed. Block 1: a MIDI 1.0 Port, Output, on
/// Group 5, restricted, hint Sender, MIDI-CI 0x02, 4 SysEx 8 streams, named "Out". Block 2:
/// Input over Groups 8 and 9, unnamed.
pub(crate) fn blocks() -> [FunctionBlock; 3] {
    [
        FunctionBlock::new(BlockDirection::Bidirectional, range(0, 4)),
        FunctionBlockBuilder::midi1_port(
            BlockDirection::Output,
            group(5),
            Midi1Bandwidth::Restricted,
        )
        .ui_hint(UiHint::Sender)
        .midi_ci(CiVersion::new(2).unwrap())
        .max_sysex8_streams(Sysex8StreamCount::new(4))
        .name(BlockName::new("Out").unwrap())
        .build()
        .unwrap(),
        FunctionBlock::new(BlockDirection::Input, range(8, 2)),
    ]
}

/// `block` named `name`.
pub(crate) fn named(block: FunctionBlock, name: BlockName) -> FunctionBlock {
    FunctionBlockBuilder::from(block)
        .name(name)
        .build()
        .unwrap()
}

pub(crate) fn identity() -> DeviceIdentity {
    DeviceIdentity {
        manufacturer: ManufacturerId::try_from(u7s([0x00, 0x20, 0x6B])).unwrap(),
        family: u7s([0x01, 0x02]),
        model: u7s([0x03, 0x04]),
        revision: SoftwareRevision::from(u7s([0x05, 0x06, 0x07, 0x08])),
    }
}

/// M1 and M2, RXJR and TXJR, starting in Protocol 1 with JR off, an identity, the name
/// "Piano", the instance id "AB12" and the three blocks.
pub(crate) fn fixture() -> Endpoint {
    let mut builder = Endpoint::builder(caps(), Protocol::Midi1)
        .identity(identity())
        .name(EndpointName::new("Piano").unwrap())
        .instance_id(ProductInstanceId::new("AB12").unwrap());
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
