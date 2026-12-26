use crate::device;
use crate::device::Device;
use crate::discovery::Categories;
use crate::discovery::DiscoveryData;
use crate::discovery::ReceivableMaximumSysExMessageSize;
use crate::discovery::ReplyData;
use crate::header::DeviceId;
use crate::header::Header;
use crate::header::Muid;
use crate::message::Decoded;
use crate::profile_configuration::NumberOfChannels;
use crate::profile_configuration::id;
use crate::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
use tutti_ump::Instant;

use super::*;
use crate::Action;
use crate::discovery::ReplyVersion2;
use crate::management;
use crate::management::StatusCode;
use crate::testing::{MAX_PEERS, OTHER, OURS, PEER, header_from, sent, target_at};
use tutti_midi_testing::collected;
use tutti_midi_testing::payload;
use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;
use tutti_ump::function_block;

use tutti_midi1::U14;
use tutti_midi1::data_types::U28;
use tutti_midi1::device_inquiry::SoftwareRevisionLevel;
use tutti_units::Losses;

fn identity() -> IdentityReply {
    IdentityReply {
        manufacturer: ManufacturerId::try_from([
            U7::new(0).unwrap(),
            U7::new(0x21).unwrap(),
            U7::new(0x09).unwrap(),
        ])
        .unwrap(),
        family_code: U14::from_le_bytes([1, 2]).unwrap(),
        family_member_code: U14::from_le_bytes([3, 4]).unwrap(),
        software_revision_level: SoftwareRevisionLevel::from([
            U7::new(5).unwrap(),
            U7::new(6).unwrap(),
            U7::new(7).unwrap(),
            U7::new(8).unwrap(),
        ]),
    }
}

/// A device whose entropy is `draws`, then a counter that never repeats.
fn device(
    draws: impl IntoIterator<Item = u32>,
) -> (
    Device<impl FnMut() -> u32>,
    Vec<Action<device::Event>>,
    Instant,
) {
    device_with(draws, MAX_PEERS, |builder| builder)
}

/// A device built with the options `tweak` sets.
fn device_with(
    draws: impl IntoIterator<Item = u32>,
    max_peers: usize,
    tweak: impl FnOnce(Builder) -> Builder,
) -> (
    Device<impl FnMut() -> u32>,
    Vec<Action<device::Event>>,
    Instant,
) {
    let now = Instant::from_micros(0);
    let mut queue = draws.into_iter();
    let mut counter = 0x0400_0000u32;
    let entropy = move || {
        queue.next().unwrap_or_else(|| {
            counter += 1;
            counter
        })
    };
    let mut actions = Vec::new();
    let device = tweak(Device::builder(
        identity(),
        ReceivableMaximumSysExMessageSize::new(512).unwrap(),
        max_peers,
    ))
    .start(entropy, now, &mut actions);
    (device, actions, now)
}

fn body() -> DiscoveryData {
    DiscoveryData::new(
        identity(),
        Categories::empty(),
        ReceivableMaximumSysExMessageSize::new(128).unwrap(),
    )
}

fn reply(from: u32, destination: u32, block: Option<u8>) -> Decoded {
    Decoded::Message(message::Message::Management(
        management::Message::ReplyToDiscovery(management::ReplyToDiscovery {
            header: Header::new(Muid::new(from).unwrap()),
            destination: Muid::new(destination).unwrap(),
            data: ReplyData {
                version_2: Some(ReplyVersion2 {
                    output_path_id: U7::new(0).unwrap(),
                    function_block: block.map(|b| function_block::Number::new(b).unwrap()),
                }),
                ..ReplyData::new(
                    body().identity,
                    body().categories,
                    body().receivable_maximum_sysex_message_size,
                )
            },
        }),
    ))
}

fn discovery(from: u32, path: u8) -> Decoded {
    Decoded::Message(message::Message::Management(
        management::Message::Discovery(management::Discovery {
            header: Header::new(Muid::new(from).unwrap()),
            data: DiscoveryData {
                output_path_id: Some(U7::new(path).unwrap()),
                ..body()
            },
        }),
    ))
}

fn invalidate(from: u32, target: u32) -> Decoded {
    Decoded::Message(message::Message::Management(
        management::Message::InvalidateMuid(management::InvalidateMuid {
            header: Header::new(Muid::new(from).unwrap()),
            target: Muid::new(target).unwrap(),
        }),
    ))
}

fn decoded_from(
    device_id: DeviceId,
    source: u32,
    destination: u32,
    message: impl FnOnce(Header, Muid) -> message::Message,
) -> Decoded {
    let mut header = Header::new(Muid::new(source).unwrap());
    header.device_id = device_id;
    Decoded::Message(message(header, Muid::new(destination).unwrap()))
}

fn piano() -> id::Id {
    id::Id::from_bytes([0x7E, 1, 2, 3, 4]).unwrap()
}

mod basics;
mod discovery;
mod endpoint;
mod nak;
mod peers;
mod process;
mod profile;
mod property_exchange;
mod responder;

/// M2-101 §5.4 p.25: a device uses the Message Format Version of its Discovery and its Reply in
/// every message, whatever version the peer's is.
///
/// Spec: m2-101/5.4#8, m2-101/5.4#9
#[test]
fn every_message_of_a_device_is_the_version_of_its_discovery() {
    let (mut device, mut actions, now) = device([OURS]);
    let version_1 = Decoded::Message(message::Message::Management(
        management::Message::Discovery(management::Discovery {
            header: Header {
                message_format_version: function_block::MidiCiVersion::new(1).unwrap(),
                ..Header::new(Muid::new(PEER).unwrap())
            },
            data: DiscoveryData {
                output_path_id: None,
                ..body()
            },
        }),
    ));
    device.on_message(&version_1, now, &mut actions);
    let inquiry = Decoded::Message(message::Message::ProfileConfiguration(
        crate::profile_configuration::Message::Inquiry(crate::profile_configuration::Inquiry {
            header: Header {
                message_format_version: function_block::MidiCiVersion::new(1).unwrap(),
                ..header_from(PEER, DeviceId::FunctionBlock)
            },
            destination: device.muid(),
        }),
    ));
    device.on_message(&inquiry, now, &mut actions);
    let versions: Vec<u8> = sent(&actions)
        .into_iter()
        .map(|m| m.encode().as_bytes()[4])
        .collect();
    assert_eq!(versions, [2, 2, 2], "{actions:?}");
}

/// M2-101 §5.6.2 p.28: the Reply to Discovery names the Function Block the device represents.
///
/// Spec: m2-101/5.6.2#1, m2-101/1.3#4, m2-101/3.1#1
#[test]
fn a_reply_to_discovery_names_the_function_block_of_the_device() {
    let block = function_block::Number::new(5).unwrap();
    for (configured, expected) in [(Some(block), Some(block)), (None, None)] {
        let (mut device, _, now) = device_with([OURS], MAX_PEERS, |builder| match configured {
            Some(number) => builder.function_block(number),
            None => builder,
        });
        let actions = collected(|out| device.on_message(&discovery(PEER, 0), now, out));
        let [message::Message::Management(management::Message::ReplyToDiscovery(reply))] =
            sent(&actions)[..]
        else {
            panic!("one Reply, got {actions:?}");
        };
        assert_eq!(reply.data.function_block(), expected);
    }
}
mod identity;

/// A device started on `entropy` that gives only `word`, however often it is asked.
fn device_stuck_at(word: u32) -> Device<impl FnMut() -> u32> {
    let mut calls = 0;
    let entropy = move || {
        calls += 1;
        assert!(calls <= 100, "the draw does not end");
        word
    };
    Device::builder(
        identity(),
        ReceivableMaximumSysExMessageSize::new(512).unwrap(),
        MAX_PEERS,
    )
    .start(entropy, Instant::from_micros(0), &mut Vec::new())
}

/// An entropy source that repeats one unusable word still gives a MUID: the first one past it
/// that the specification does not reserve (M2-101 section 3.3.3).
#[test]
fn a_stuck_entropy_source_still_gives_a_muid() {
    for word in [0x0FFF_FFFF, 0x0FFF_FF00] {
        assert_eq!(device_stuck_at(word).muid().get(), 0, "{word:#x}");
    }
}

/// A collision with a source stuck at a usable word gives the next MUID, not the one in use.
#[test]
fn a_collision_with_a_stuck_entropy_source_gives_another_muid() {
    let mut device = device_stuck_at(0x1234);
    assert_eq!(device.muid().get(), 0x1234);
    device.on_message(
        &discovery(0x1234, 0),
        Instant::from_micros(0),
        &mut Vec::new(),
    );
    assert_eq!(device.muid().get(), 0x1235);
}
