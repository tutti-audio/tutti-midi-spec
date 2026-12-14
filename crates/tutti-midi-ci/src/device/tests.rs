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
use crate::profile_configuration::id;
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
        family_code: [U7::new(1).unwrap(), U7::new(2).unwrap()],
        family_member_code: [U7::new(3).unwrap(), U7::new(4).unwrap()],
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

fn on(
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

mod discovery;
mod endpoint;
mod nak;
mod peers;
mod process;
mod profile;
mod property_exchange;
mod responder;
