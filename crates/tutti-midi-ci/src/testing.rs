//! Fixtures the tests of the CI modules and of the crates over them share; built for ci's own
//! tests and by the `testing` feature, which no normal dependency turns on.

#![allow(
    clippy::missing_panics_doc,
    reason = "a fixture panics on a value its test got wrong"
)]

use crate::{management, profile_configuration};
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::sysex7;

use super::{
    AckStatus, CiAction, CiDeviceId, CiHeader, CiMessage, Decoded, Muid, NakStatus, ProcessAction,
    ProfileAction, ProfileChannels, ProfileFormat, ProfileId, ProfileInitiator, ProfileTable,
    ProfileTarget, StatusDetails, StatusMessage, TimeoutWait, Unread,
};

/// The source of the messages a test decodes.
pub const SRC: u32 = 0x0123_4567;
/// The destination of the messages a test decodes.
pub const DST: u32 = 0x0007_7777;
/// The device under test, in a test with a peer.
pub const OURS: u32 = 0x0100_0001;
/// The peer of the device under test.
pub const PEER: u32 = 0x0200_0002;
/// A third device, neither of the two.
pub const OTHER: u32 = 0x0300_0003;

/// The target at `address` that names `channels`; a Group or Function Block
/// names none (§7.8 note).
pub fn target_at(address: CiDeviceId, channels: u16) -> ProfileTarget {
    match address {
        CiDeviceId::Channel(channel) => ProfileTarget::Channel {
            channel,
            channels: ProfileChannels::new(channels).unwrap(),
        },
        CiDeviceId::Group => ProfileTarget::Group,
        CiDeviceId::FunctionBlock => ProfileTarget::FunctionBlock,
    }
}

/// A header from `source`, on `address`.
pub fn header_from(source: u32, address: CiDeviceId) -> CiHeader {
    CiHeader {
        device_id: address,
        ..CiHeader::new(Muid::new(source).unwrap())
    }
}

/// A header from [`SRC`], on `address`.
pub fn header_on(address: CiDeviceId) -> CiHeader {
    header_from(SRC, address)
}

/// A header from [`SRC`] to the Function Block.
pub fn header() -> CiHeader {
    CiHeader::new(Muid::new(SRC).unwrap())
}

/// The Destination bytes of [`DST`].
pub fn to_dst() -> [u8; 4] {
    Muid::new(DST).unwrap().to_le7()
}

/// `7E <id> 0D <sub> 02 src dst`, the preamble of a Version 2 message from
/// [`SRC`].
pub fn preamble(device_id: u8, sub: u8, destination: [u8; 4]) -> Vec<u8> {
    let mut bytes = vec![0x7E, device_id, 0x0D, sub, 0x02];
    bytes.extend(Muid::new(SRC).unwrap().to_le7());
    bytes.extend(destination);
    bytes
}

/// The Channel `n`.
pub fn channel(n: u8) -> CiDeviceId {
    CiDeviceId::Channel(MidiChannel::new(n).unwrap())
}

/// The message `payload` decodes to.
pub fn decoded(payload: sysex7::Payload<'_>) -> CiMessage {
    match CiMessage::decode(payload) {
        Decoded::Message(message) => message,
        other => panic!("expected a message, got {other:?}"),
    }
}

/// The [`Unread`] `payload` decodes to.
pub fn unread(payload: sysex7::Payload<'_>) -> Unread {
    match CiMessage::decode(payload) {
        Decoded::Unread(unread) => unread,
        other => panic!("expected an Unread, got {other:?}"),
    }
}

/// A NAK from [`PEER`] to [`OURS`] of `original`, on `address`, with
/// `details`.
pub fn nak_with(address: CiDeviceId, original: U7, status: NakStatus, details: [u8; 5]) -> Decoded {
    Decoded::Message(CiMessage::Management(management::Message::Nak(
        management::Nak {
            header: header_from(PEER, address),
            destination: Muid::new(OURS).unwrap(),
            nak: StatusMessage::new(original, status).details(StatusDetails::from(
                details.map(|raw| U7::new(raw).unwrap()),
            )),
        },
    )))
}

/// A NAK from [`PEER`] to [`OURS`] of `original`, on `address`.
pub fn nak(address: CiDeviceId, original: U7, status: NakStatus) -> Decoded {
    nak_with(address, original, status, [0; 5])
}

/// A Timeout Wait ACK from [`PEER`] to [`OURS`] of `original`, on `address`,
/// asking `tenths` of a second more, with `details`.
pub fn wait_with(address: CiDeviceId, original: U7, tenths: u8, details: [u8; 5]) -> Decoded {
    Decoded::Message(CiMessage::Management(management::Message::Ack(
        management::Ack {
            header: header_from(PEER, address),
            destination: Muid::new(OURS).unwrap(),
            ack: StatusMessage::new(
                original,
                AckStatus::TimeoutWait(TimeoutWait::new(tenths).unwrap()),
            )
            .details(StatusDetails::from(
                details.map(|raw| U7::new(raw).unwrap()),
            )),
        },
    )))
}

/// A Timeout Wait ACK from [`PEER`] to [`OURS`] of `original`, on `address`,
/// asking `tenths` of a second more.
pub fn wait(address: CiDeviceId, original: U7, tenths: u8) -> Decoded {
    wait_with(address, original, tenths, [0; 5])
}

/// An action that may carry a message to send.
pub trait Action {
    /// The message the action sends, if it sends one.
    fn message(&self) -> Option<&CiMessage>;
}

impl Action for CiAction {
    fn message(&self) -> Option<&CiMessage> {
        match self {
            Self::Send(message) => Some(message),
            _ => None,
        }
    }
}

impl Action for ProcessAction {
    fn message(&self) -> Option<&CiMessage> {
        match self {
            Self::Send(message) => Some(message),
            _ => None,
        }
    }
}

impl Action for ProfileAction {
    fn message(&self) -> Option<&CiMessage> {
        match self {
            Self::Send(message) => Some(message),
            _ => None,
        }
    }
}

/// The messages among `actions`, in order.
pub fn sent<A: Action>(actions: &[A]) -> Vec<&CiMessage> {
    actions.iter().filter_map(Action::message).collect()
}

/// A Standard Defined Profile Id: bank `0x31`, number `0x00`, version `0x01`, level `0x01`.
pub fn standard_profile() -> ProfileId {
    ProfileId::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap()
}

/// The table of a fresh Initiator after `profile` is reported enabled or
/// disabled at `address` by the peer, on one channel.
pub fn profile_table(address: CiDeviceId, profile: ProfileId, enabled: bool) -> ProfileTable {
    let mut peer = ProfileInitiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        web_time::Instant::now(),
        &mut Vec::new(),
    );
    let header = header_from(PEER, address);
    let target = target_at(address, 1);
    peer.on_message(
        &Decoded::Message(if enabled {
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileEnabled(
                profile_configuration::ProfileEnabled {
                    source: header.source,
                    format: ProfileFormat::current(target),
                    profile,
                },
            ))
        } else {
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileDisabled(
                profile_configuration::ProfileDisabled {
                    source: header.source,
                    format: ProfileFormat::current(target),
                    profile,
                },
            ))
        }),
        web_time::Instant::now(),
        &mut Vec::new(),
    );
    peer.table().clone()
}
