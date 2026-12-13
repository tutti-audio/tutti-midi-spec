use super::super::testing::{OTHER, OURS, PEER, header_from, sent, target_at};
use super::super::{
    ChunkNo, ChunkPosition, ChunkTotal, DataControl, PeCapabilities, PeChunk, PeRequestId,
    ProcessFeatures, ReportScope, SUB_ID2_MESSAGE_REPORT_INQUIRY,
    SUB_ID2_PROCESS_CAPABILITIES_INQUIRY, SimultaneousRequests,
};
use super::super::{
    InquiryTarget, ProfileFormat, ProfileId, ProfileLists, ProfileSpecificData, ProfileTarget,
    SevenBitData,
};
use super::super::{ProfileState, StatusMessage};
use super::super::{Unread, UnreadReason};
use super::*;
use crate::Action;
use crate::ReplyVersion2;
use crate::StatusCode;
use crate::management;
use tutti_midi_testing::collected;
use tutti_midi_testing::payload;
use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;
use tutti_ump::function_block;

use tutti_midi1::U14;
use tutti_midi1::U28;
use tutti_midi1::identity::SoftwareRevision;
use tutti_units::Losses;

fn identity() -> DeviceIdentity {
    DeviceIdentity {
        manufacturer: ManufacturerId::try_from([
            U7::new(0).unwrap(),
            U7::new(0x21).unwrap(),
            U7::new(0x09).unwrap(),
        ])
        .unwrap(),
        family: [U7::new(1).unwrap(), U7::new(2).unwrap()],
        model: [U7::new(3).unwrap(), U7::new(4).unwrap()],
        revision: SoftwareRevision::from([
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
) -> (CiDevice<impl FnMut() -> u32>, Vec<Action<CiEvent>>, Instant) {
    device_with(draws, |builder| builder)
}

/// A device built with the options `tweak` sets.
fn device_with(
    draws: impl IntoIterator<Item = u32>,
    tweak: impl FnOnce(CiDeviceBuilder) -> CiDeviceBuilder,
) -> (CiDevice<impl FnMut() -> u32>, Vec<Action<CiEvent>>, Instant) {
    let now = Instant::now();
    let mut queue = draws.into_iter();
    let mut counter = 0x0400_0000u32;
    let entropy = move || {
        queue.next().unwrap_or_else(|| {
            counter += 1;
            counter
        })
    };
    let mut actions = Vec::new();
    let device = tweak(CiDevice::builder(
        identity(),
        MaxSysexSize::new(512).unwrap(),
    ))
    .start(entropy, now, &mut actions);
    (device, actions, now)
}

fn body() -> DeviceBody {
    DeviceBody::new(
        identity(),
        CiCategories::empty(),
        MaxSysexSize::new(128).unwrap(),
    )
}

fn reply(from: u32, destination: u32, block: Option<u8>) -> Decoded {
    Decoded::Message(CiMessage::Management(management::Message::DiscoveryReply(
        management::DiscoveryReply {
            device_id: CiDeviceId::FunctionBlock,
            source: Muid::new(from).unwrap(),
            destination: Muid::new(destination).unwrap(),
            data: ReplyData {
                body: body(),
                version_2: Some(ReplyVersion2 {
                    output_path_id: U7::new(0).unwrap(),
                    function_block: block.map(|b| function_block::Id::new(b).unwrap()),
                }),
            },
        },
    )))
}

fn discovery(from: u32, path: u8) -> Decoded {
    Decoded::Message(CiMessage::Management(management::Message::Discovery(
        management::Discovery {
            device_id: CiDeviceId::FunctionBlock,
            source: Muid::new(from).unwrap(),
            data: DiscoveryData {
                body: body(),
                output_path_id: Some(U7::new(path).unwrap()),
            },
        },
    )))
}

fn invalidate(from: u32, target: u32) -> Decoded {
    Decoded::Message(CiMessage::Management(management::Message::InvalidateMuid(
        management::InvalidateMuid {
            header: CiHeader::new(Muid::new(from).unwrap()),
            target: Muid::new(target).unwrap(),
        },
    )))
}

fn on(
    device_id: CiDeviceId,
    source: u32,
    destination: u32,
    message: impl FnOnce(CiHeader, Muid) -> CiMessage,
) -> Decoded {
    let mut header = CiHeader::new(Muid::new(source).unwrap());
    header.device_id = device_id;
    Decoded::Message(message(header, Muid::new(destination).unwrap()))
}

fn piano() -> ProfileId {
    ProfileId::from_bytes([0x7E, 1, 2, 3, 4]).unwrap()
}

mod discovery;
mod endpoint;
mod nak;
mod peers;
mod process;
mod profile;
mod property_exchange;
mod responder;
