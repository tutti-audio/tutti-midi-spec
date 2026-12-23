//! Helpers for testing code that uses this crate: fixed MUIDs and headers, and functions
//! that build the messages a test feeds a [`Device`](crate::device::Device) or an
//! initiator.
//!
//! This module exists only under the `testing` feature, which a dev-dependency turns on.

#![allow(
    clippy::missing_panics_doc,
    reason = "a fixture panics on a value its test got wrong"
)]

use crate::Action;
use crate::ack;
use crate::device;
use crate::discovery::ReceivableMaximumSysExMessageSize;
use crate::header::DeviceId;
use crate::header::Header;
use crate::header::Muid;
use crate::management;
use crate::management::StatusDetails;
use crate::management::StatusMessage;
use crate::message;
use crate::message::Decoded;
use crate::message::NotUnderstood;
use crate::nak;
use crate::profile_configuration;
use crate::profile_configuration::details::InquiryTarget;
use crate::profile_configuration::id;
use crate::profile_configuration::responder::SupportedProfiles;
use crate::timeout;
use alloc::vec;
use alloc::vec::Vec;
use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::{Instant, sysex7};

/// The reply timeout the helpers here give an initiator: 3 seconds. M2-101 gives no value, so
/// this one is the tests' choice.
pub const REPLY_TIMEOUT: core::time::Duration = core::time::Duration::from_secs(3);

/// The number of peers a test device holds: 256. M2-101 gives no limit, so this one is the
/// tests' choice.
pub const MAX_PEERS: usize = 256;

/// The source MUID of the messages built here.
pub const SOURCE_MUID: u32 = 0x0123_4567;
/// The destination MUID of the messages built here.
pub const DESTINATION_MUID: u32 = 0x0007_7777;
/// The MUID of the device under test, in a test with a peer.
pub const OURS: u32 = 0x0100_0001;
/// The MUID of the peer of the device under test.
pub const PEER: u32 = 0x0200_0002;
/// The MUID of a third device, neither [`OURS`] nor [`PEER`].
pub const OTHER: u32 = 0x0300_0003;

/// Returns the Profile target at `address` that uses `channels` Channels. A Group or a
/// Function Block has no Channel count, so `channels` is ignored there (M2-101 §7.8 note).
pub fn target_at(address: DeviceId, channels: u16) -> profile_configuration::Destination {
    match address {
        DeviceId::Channel(channel) => profile_configuration::Destination::Channel {
            channel,
            channels: profile_configuration::NumberOfChannels::new(channels).unwrap(),
        },
        DeviceId::Group => profile_configuration::Destination::Group,
        DeviceId::FunctionBlock => profile_configuration::Destination::FunctionBlock,
    }
}

/// Returns a header from the MUID `source` on the Device ID `address`.
pub fn header_from(source: u32, address: DeviceId) -> Header {
    Header {
        device_id: address,
        ..Header::new(Muid::new(source).unwrap())
    }
}

/// Returns a header from [`SOURCE_MUID`] on the Device ID `address`.
pub fn header_on(address: DeviceId) -> Header {
    header_from(SOURCE_MUID, address)
}

/// Returns a header from [`SOURCE_MUID`] to the Function Block.
pub fn header() -> Header {
    Header::new(Muid::new(SOURCE_MUID).unwrap())
}

/// Returns the four wire bytes of the destination MUID [`DESTINATION_MUID`].
pub fn destination_bytes() -> [u8; 4] {
    Muid::new(DESTINATION_MUID).unwrap().to_le_bytes()
}

/// Returns the 13 preamble bytes of a Message Format Version 2 message from [`SOURCE_MUID`]:
/// `7E <device_id> 0D <sub_id2> 02 <source> <destination>`.
pub fn preamble(device_id: u8, sub: u8, destination: [u8; 4]) -> Vec<u8> {
    let mut bytes = vec![0x7E, device_id, 0x0D, sub, 0x02];
    bytes.extend(Muid::new(SOURCE_MUID).unwrap().to_le_bytes());
    bytes.extend(destination);
    bytes
}

/// Returns the Device ID of MIDI Channel `n`, counting from 0.
pub fn channel(n: u8) -> DeviceId {
    DeviceId::Channel(MidiChannel::new(n).unwrap())
}

/// Decodes `payload` and returns the message, panicking if it is not one.
pub fn decoded_message(payload: sysex7::Payload<'_>) -> message::Message {
    match message::Message::decode(payload) {
        Decoded::Message(message) => message,
        other => panic!("expected a message, got {other:?}"),
    }
}

/// Decodes `payload` and returns the [`NotUnderstood`], panicking if it is anything else.
pub fn not_understood(payload: sysex7::Payload<'_>) -> NotUnderstood {
    match message::Message::decode(payload) {
        Decoded::NotUnderstood(unread) => unread,
        other => panic!("expected an NotUnderstood, got {other:?}"),
    }
}

/// Returns a NAK from [`PEER`] to [`OURS`], on the Device ID `address`, for a message with
/// sub-ID#2 `original`, with `status` and the five `details` bytes.
pub fn nak_with(address: DeviceId, original: U7, status: nak::Status, details: [u8; 5]) -> Decoded {
    Decoded::Message(message::Message::Management(management::Message::Nak(
        management::Nak {
            header: header_from(PEER, address),
            destination: Muid::new(OURS).unwrap(),
            nak: StatusMessage::new(original, status).details(StatusDetails::from(
                details.map(|raw| U7::new(raw).unwrap()),
            )),
        },
    )))
}

/// Returns a NAK from [`PEER`] to [`OURS`], on the Device ID `address`, for a message with
/// sub-ID#2 `original`, with `status` and zero details.
pub fn nak(address: DeviceId, original: U7, status: nak::Status) -> Decoded {
    nak_with(address, original, status, [0; 5])
}

/// Returns a Timeout Wait ACK from [`PEER`] to [`OURS`], on the Device ID `address`, for a
/// message with sub-ID#2 `original`. It asks for `tenths` tenths of a second more and
/// carries the five `details` bytes.
pub fn wait_with(address: DeviceId, original: U7, tenths: u8, details: [u8; 5]) -> Decoded {
    Decoded::Message(message::Message::Management(management::Message::Ack(
        management::Ack {
            header: header_from(PEER, address),
            destination: Muid::new(OURS).unwrap(),
            ack: StatusMessage::new(
                original,
                ack::Status::TimeoutWait(timeout::Wait::new(tenths).unwrap()),
            )
            .details(StatusDetails::from(
                details.map(|raw| U7::new(raw).unwrap()),
            )),
        },
    )))
}

/// Returns a Timeout Wait ACK from [`PEER`] to [`OURS`], on the Device ID `address`, for a
/// message with sub-ID#2 `original`. It asks for `tenths` tenths of a second more and
/// carries zero details.
pub fn wait(address: DeviceId, original: U7, tenths: u8) -> Decoded {
    wait_with(address, original, tenths, [0; 5])
}

/// Returns the messages to send among `actions`, in order.
pub fn sent<E>(actions: &[Action<E>]) -> Vec<&message::Message> {
    actions.iter().filter_map(Action::message).collect()
}

/// Returns a Standard Defined Profile Id: bank `0x31`, number `0x00`, version `0x01`, level `0x01`.
pub fn standard_profile() -> id::Id {
    id::Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap()
}

/// Returns the table of a new initiator after the peer reports `profile` enabled (or
/// disabled, if `enabled` is `false`) at `address` on one Channel.
pub fn profile_table(
    address: DeviceId,
    profile: id::Id,
    enabled: bool,
) -> profile_configuration::initiator::Table {
    let mut peer = profile_configuration::initiator::Initiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        REPLY_TIMEOUT,
        Instant::from_micros(0),
        &mut Vec::new(),
    );
    let header = header_from(PEER, address);
    let target = target_at(address, 1);
    peer.on_message(
        &Decoded::Message(if enabled {
            message::Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
                profile_configuration::EnabledReport {
                    header,
                    profile,
                    channels: Some(target.channels()),
                },
            ))
        } else {
            message::Message::ProfileConfiguration(profile_configuration::Message::DisabledReport(
                profile_configuration::DisabledReport {
                    header,
                    profile,
                    channels: Some(target.channels()),
                },
            ))
        }),
        Instant::from_micros(0),
        &mut Vec::new(),
    );
    peer.table().clone()
}

/// A [`Device`](crate::device::Device) of the MUID [`OURS`], made at time zero.
///
/// # Panics
///
/// Never: every fixed value here is in range.
#[must_use]
pub fn device() -> device::Device<impl FnMut() -> u32> {
    let identity = IdentityReply {
        manufacturer: ManufacturerId::try_from([U7::MIN, U7::MAX, U7::MIN])
            .expect("a three byte Manufacturer Id"),
        family_code: U14::MIN,
        family_member_code: U14::MIN,
        software_revision_level: SoftwareRevisionLevel::from([U7::MIN; 4]),
    };
    let size = ReceivableMaximumSysExMessageSize::new(512).expect("128 or more");
    let mut draws = OURS;
    let entropy = move || core::mem::replace(&mut draws, OTHER);
    device::Device::builder(identity, size, MAX_PEERS).start(
        entropy,
        Instant::from_micros(0),
        &mut Vec::new(),
    )
}

/// What a [`Device`](crate::device::Device) of the MUID [`OURS`] that offers `offer` does on a
/// Profile Details Inquiry from [`PEER`] for `target` of `profile` at `address`.
///
/// # Panics
///
/// Never: every fixed value here is in range.
#[must_use]
pub fn details_inquiry_to(
    offer: &SupportedProfiles,
    address: DeviceId,
    profile: id::Id,
    target: InquiryTarget,
) -> Vec<Action<device::Event>> {
    let now = Instant::from_micros(0);
    let mut device = device();
    let mut actions = Vec::new();
    device.set_supported_profiles(offer, &mut actions);
    actions.clear();
    let inquiry = message::Message::ProfileConfiguration(
        profile_configuration::Message::DetailsInquiry(profile_configuration::DetailsInquiry {
            header: header_from(PEER, address),
            destination: device.muid(),
            profile,
            target,
        }),
    );
    device.on_message(&Decoded::Message(inquiry), now, &mut actions);
    actions
}
