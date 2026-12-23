use crate::Action;
use crate::header::DeviceId;
use crate::header::Header;
use crate::header::Muid;
use crate::message;
use crate::message::Decoded;
use crate::profile_configuration;
use crate::profile_configuration::Lists;
use crate::profile_configuration::id;
use crate::profile_configuration::initiator::Entry;
use crate::profile_configuration::initiator::Event;
use crate::profile_configuration::initiator::Initiator;
use tutti_midi_testing::collected;
use tutti_midi_testing::payload;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::Instant;

use crate::testing::{
    OTHER, OURS, PEER, REPLY_TIMEOUT, channel, header_from, nak_with, target_at, wait, wait_with,
};

fn profile(n: u8) -> id::Id {
    id::Id::from_bytes([0x7E, n, 0, 1, 1]).unwrap()
}

/// Profile `n` at `level`.
fn profile_at(n: u8, level: u8) -> id::Id {
    id::Id::from_bytes([0x7E, n, 0, 1, level]).unwrap()
}

fn start() -> (Initiator, Vec<Action<Event>>, Instant) {
    let now = Instant::from_micros(0);
    let mut actions = Vec::new();
    let initiator = Initiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        REPLY_TIMEOUT,
        now,
        &mut actions,
    );
    (initiator, actions, now)
}

/// An Initiator whose inquiry is over: nothing waits but what a test asks for.
fn initiator_with_profiles() -> (Initiator, Instant) {
    let (mut i, _, now) = start();
    collected(|out| i.on_message(&reply(DeviceId::FunctionBlock, &[], &[]), now, out));
    assert_eq!(i.deadline(), None);
    (i, now)
}

fn from_peer(address: DeviceId) -> Header {
    header_from(PEER, address)
}

fn reply_from(
    source: u32,
    destination: u32,
    address: DeviceId,
    enabled: &[id::Id],
    disabled: &[id::Id],
) -> Decoded {
    Decoded::Message(message::Message::ProfileConfiguration(
        profile_configuration::Message::Reply(profile_configuration::Reply {
            header: header_from(source, address),
            destination: Muid::new(destination).unwrap(),
            profiles: Lists::new(
                profile_configuration::List::try_from(enabled.to_vec()).unwrap(),
                profile_configuration::List::try_from(disabled.to_vec()).unwrap(),
            ),
        }),
    ))
}

fn reply(address: DeviceId, enabled: &[id::Id], disabled: &[id::Id]) -> Decoded {
    reply_from(PEER, OURS, address, enabled, disabled)
}

fn enabled(address: DeviceId, p: id::Id, channels: u16) -> Decoded {
    Decoded::Message(message::Message::ProfileConfiguration(
        profile_configuration::Message::EnabledReport(profile_configuration::EnabledReport {
            header: header_from(PEER, (target_at(address, channels)).address()),
            channels: Some((target_at(address, channels)).channels()),
            profile: p,
        }),
    ))
}

fn disabled(address: DeviceId, p: id::Id, channels: u16) -> Decoded {
    Decoded::Message(message::Message::ProfileConfiguration(
        profile_configuration::Message::DisabledReport(profile_configuration::DisabledReport {
            header: header_from(PEER, (target_at(address, channels)).address()),
            channels: Some((target_at(address, channels)).channels()),
            profile: p,
        }),
    ))
}

fn state(i: &Initiator, address: DeviceId, p: id::Id) -> Option<profile_configuration::State> {
    i.table().get(address, p).map(Entry::state)
}

mod details;
mod inquiry;
mod maximum;
mod reports;
mod set;
mod timeout_wait;
