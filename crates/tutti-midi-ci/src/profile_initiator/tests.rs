use crate::Action;
use crate::profile_configuration;
use std::time::Duration;
use tutti_midi_testing::collected;
use tutti_midi_testing::payload;
use tutti_midi1::{MidiChannel, U7};
use web_time::Instant;

use super::super::testing::{
    OTHER, OURS, PEER, channel, header_from, nak_with, target_at, wait, wait_with,
};
use super::super::*;

fn profile(n: u8) -> ProfileId {
    ProfileId::from_bytes([0x7E, n, 0, 1, 1]).unwrap()
}

/// Profile `n` at `level`.
fn profile_at(n: u8, level: u8) -> ProfileId {
    ProfileId::from_bytes([0x7E, n, 0, 1, level]).unwrap()
}

fn start() -> (ProfileInitiator, Vec<Action<ProfileEvent>>, Instant) {
    let now = Instant::now();
    let mut actions = Vec::new();
    let initiator = ProfileInitiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        now,
        &mut actions,
    );
    (initiator, actions, now)
}

/// An Initiator whose inquiry is over: nothing waits but what a test asks for.
fn known() -> (ProfileInitiator, Instant) {
    let (mut i, _, now) = start();
    collected(|out| i.on_message(&reply(CiDeviceId::FunctionBlock, &[], &[]), now, out));
    assert_eq!(i.deadline(), None);
    (i, now)
}

fn from_peer(address: CiDeviceId) -> CiHeader {
    header_from(PEER, address)
}

fn reply_from(
    source: u32,
    destination: u32,
    address: CiDeviceId,
    enabled: &[ProfileId],
    disabled: &[ProfileId],
) -> Decoded {
    Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileReply(profile_configuration::ProfileReply {
            header: header_from(source, address),
            destination: Muid::new(destination).unwrap(),
            profiles: ProfileLists::new(
                ProfileList::try_from(enabled.to_vec()).unwrap(),
                ProfileList::try_from(disabled.to_vec()).unwrap(),
            ),
        }),
    ))
}

fn reply(address: CiDeviceId, enabled: &[ProfileId], disabled: &[ProfileId]) -> Decoded {
    reply_from(PEER, OURS, address, enabled, disabled)
}

fn enabled(address: CiDeviceId, p: ProfileId, channels: u16) -> Decoded {
    Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileEnabled(profile_configuration::ProfileEnabled {
            source: Muid::new(PEER).unwrap(),
            format: ProfileFormat::current(target_at(address, channels)),
            profile: p,
        }),
    ))
}

fn disabled(address: CiDeviceId, p: ProfileId, channels: u16) -> Decoded {
    Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileDisabled(profile_configuration::ProfileDisabled {
            source: Muid::new(PEER).unwrap(),
            format: ProfileFormat::current(target_at(address, channels)),
            profile: p,
        }),
    ))
}

fn state(i: &ProfileInitiator, address: CiDeviceId, p: ProfileId) -> Option<ProfileState> {
    i.table().get(address, p).map(ProfileEntry::state)
}

mod details;
mod inquiry;
mod maximum;
mod reports;
mod set;
mod timeout_wait;
