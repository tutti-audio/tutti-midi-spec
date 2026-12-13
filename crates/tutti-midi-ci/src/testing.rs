//! Fixtures the tests of the CI modules and of the crates over them share; built for ci's own
//! tests and by the `testing` feature, which no normal dependency turns on.

#![allow(
    clippy::missing_panics_doc,
    reason = "a fixture panics on a value its test got wrong"
)]

use crate::{management, profile_configuration};
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::{Instant, sysex7};

use {
    super::{
        AckStatus, Action, Decoded, Muid, NakStatus, ProfileId, StatusDetails, StatusMessage,
        TimeoutWait, Unread,
    },
    crate::{
        header::{DeviceId, Header},
        message, profile, profile_initiator,
    },
};

/// How long an Initiator of a test waits on its peer: the figure is the test's, as M2-101 gives none.
pub const REPLY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// How many peers the Device of a test holds: the figure is the test's, as M2-101 gives none.
pub const MAX_PEERS: usize = 256;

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
pub fn target_at(address: DeviceId, channels: u16) -> profile::Target {
    match address {
        DeviceId::Channel(channel) => profile::Target::Channel {
            channel,
            channels: profile::Channels::new(channels).unwrap(),
        },
        DeviceId::Group => profile::Target::Group,
        DeviceId::FunctionBlock => profile::Target::FunctionBlock,
    }
}

/// A header from `source`, on `address`.
pub fn header_from(source: u32, address: DeviceId) -> Header {
    Header {
        device_id: address,
        ..Header::new(Muid::new(source).unwrap())
    }
}

/// A header from [`SRC`], on `address`.
pub fn header_on(address: DeviceId) -> Header {
    header_from(SRC, address)
}

/// A header from [`SRC`] to the Function Block.
pub fn header() -> Header {
    Header::new(Muid::new(SRC).unwrap())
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
pub fn channel(n: u8) -> DeviceId {
    DeviceId::Channel(MidiChannel::new(n).unwrap())
}

/// The message `payload` decodes to.
pub fn decoded(payload: sysex7::Payload<'_>) -> message::Message {
    match message::Message::decode(payload) {
        Decoded::Message(message) => message,
        other => panic!("expected a message, got {other:?}"),
    }
}

/// The [`Unread`] `payload` decodes to.
pub fn unread(payload: sysex7::Payload<'_>) -> Unread {
    match message::Message::decode(payload) {
        Decoded::Unread(unread) => unread,
        other => panic!("expected an Unread, got {other:?}"),
    }
}

/// A NAK from [`PEER`] to [`OURS`] of `original`, on `address`, with
/// `details`.
pub fn nak_with(address: DeviceId, original: U7, status: NakStatus, details: [u8; 5]) -> Decoded {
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

/// A NAK from [`PEER`] to [`OURS`] of `original`, on `address`.
pub fn nak(address: DeviceId, original: U7, status: NakStatus) -> Decoded {
    nak_with(address, original, status, [0; 5])
}

/// A Timeout Wait ACK from [`PEER`] to [`OURS`] of `original`, on `address`,
/// asking `tenths` of a second more, with `details`.
pub fn wait_with(address: DeviceId, original: U7, tenths: u8, details: [u8; 5]) -> Decoded {
    Decoded::Message(message::Message::Management(management::Message::Ack(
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
pub fn wait(address: DeviceId, original: U7, tenths: u8) -> Decoded {
    wait_with(address, original, tenths, [0; 5])
}

/// The messages among `actions`, in order.
pub fn sent<E>(actions: &[Action<E>]) -> Vec<&message::Message> {
    actions.iter().filter_map(Action::message).collect()
}

/// A Standard Defined Profile Id: bank `0x31`, number `0x00`, version `0x01`, level `0x01`.
pub fn standard_profile() -> ProfileId {
    ProfileId::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap()
}

/// The table of a fresh Initiator after `profile` is reported enabled or
/// disabled at `address` by the peer, on one channel.
pub fn profile_table(
    address: DeviceId,
    profile: ProfileId,
    enabled: bool,
) -> profile_initiator::Table {
    let mut peer = profile_initiator::Initiator::new(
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
