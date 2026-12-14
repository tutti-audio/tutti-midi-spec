use super::*;
use crate::Action;
use crate::header::DeviceId;
use crate::header::Header;
use crate::message;
use crate::message::Decoded;
use crate::profile_configuration;
use crate::profile_configuration::initiator::Change;
use crate::profile_configuration::initiator::Event;
use crate::profile_configuration::initiator::Reply;
use crate::profile_configuration::initiator::Request;
use tutti_ump::Instant;

/// Spec: m2-102/2.4#5, m2-102/2.4#6, m2-102/2.4#7, m2-102/2.4#8
#[test]
fn the_reports_update_the_table_and_say_what_changed() {
    let (mut i, _, _) = start();
    let p = profile(7);
    let changed = |address, change| {
        Action::Event(Event::Changed {
            address,
            profile: p,
            change,
        })
    };

    // Added (§7.4): newly supported, disabled.
    let added = Decoded::Message(message::Message::ProfileConfiguration(
        profile_configuration::Message::AddedReport(profile_configuration::AddedReport {
            header: header_from(PEER, channel(1)),
            profile: p,
        }),
    ));
    assert_eq!(
        collected(|out| i.on_message(&added, Instant::from_micros(0), out)),
        [changed(channel(1), Change::Added)]
    );
    assert_eq!(
        state(&i, channel(1), p),
        Some(profile_configuration::State::Disabled)
    );
    // The same Report again changes nothing.
    assert!(collected(|out| i.on_message(&added, Instant::from_micros(0), out)).is_empty());

    // Enabled (§7.10), with its Channel count.
    assert_eq!(
        collected(|out| i.on_message(&enabled(channel(1), p, 3), Instant::from_micros(0), out)),
        [changed(channel(1), Change::Enabled)]
    );
    let entry = *i.table().get(channel(1), p).unwrap();
    assert_eq!(
        (entry.state(), entry.channels()),
        (
            profile_configuration::State::Enabled,
            Some(profile_configuration::NumberOfChannels::new(3).unwrap())
        )
    );
    assert!(
        collected(|out| i.on_message(&enabled(channel(1), p, 3), Instant::from_micros(0), out))
            .is_empty()
    );
    // An Added Report of an enabled Profile does not disable it.
    assert!(collected(|out| i.on_message(&added, Instant::from_micros(0), out)).is_empty());
    assert_eq!(
        state(&i, channel(1), p),
        Some(profile_configuration::State::Enabled)
    );

    // Disabled (§7.11).
    assert_eq!(
        collected(|out| i.on_message(&disabled(channel(1), p, 3), Instant::from_micros(0), out)),
        [changed(channel(1), Change::Disabled)]
    );
    assert_eq!(
        state(&i, channel(1), p),
        Some(profile_configuration::State::Disabled)
    );

    // Removed (§7.5).
    let removed = Decoded::Message(message::Message::ProfileConfiguration(
        profile_configuration::Message::RemovedReport(profile_configuration::RemovedReport {
            header: header_from(PEER, channel(1)),
            profile: p,
        }),
    ));
    assert_eq!(
        collected(|out| i.on_message(&removed, Instant::from_micros(0), out)),
        [changed(channel(1), Change::Removed)]
    );
    assert_eq!(state(&i, channel(1), p), None);
    assert!(i.table().is_empty());
    // A Profile that is not there cannot be removed again.
    assert!(collected(|out| i.on_message(&removed, Instant::from_micros(0), out)).is_empty());
}

#[test]
fn a_report_of_a_profile_the_table_lacks_adds_it() {
    let (mut i, _, _) = start();
    collected(|out| {
        i.on_message(
            &enabled(DeviceId::Group, profile(1), 0),
            Instant::from_micros(0),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &disabled(DeviceId::Group, profile(2), 0),
            Instant::from_micros(0),
            out,
        )
    });
    assert_eq!(
        state(&i, DeviceId::Group, profile(1)),
        Some(profile_configuration::State::Enabled)
    );
    assert_eq!(
        state(&i, DeviceId::Group, profile(2)),
        Some(profile_configuration::State::Disabled)
    );
}

#[test]
fn a_report_from_another_source_is_not_this_peers() {
    let (mut i, _, _) = start();
    let other = Decoded::Message(message::Message::ProfileConfiguration(
        profile_configuration::Message::EnabledReport(profile_configuration::EnabledReport {
            header: header_from(OTHER, (target_at(channel(0), 1)).address()),
            channels: Some((target_at(channel(0), 1)).channels()),
            profile: profile(1),
        }),
    ));
    assert!(collected(|out| i.on_message(&other, Instant::from_micros(0), out)).is_empty());
    assert!(i.table().is_empty());
}

#[test]
fn a_report_at_one_address_leaves_the_same_profile_at_another_alone() {
    let (mut i, _, _) = start();
    collected(|out| {
        i.on_message(
            &reply(channel(0), &[], &[profile(1)]),
            Instant::from_micros(0),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &reply(channel(1), &[], &[profile(1)]),
            Instant::from_micros(0),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &enabled(channel(0), profile(1), 1),
            Instant::from_micros(0),
            out,
        )
    });
    assert_eq!(
        state(&i, channel(0), profile(1)),
        Some(profile_configuration::State::Enabled)
    );
    assert_eq!(
        state(&i, channel(1), profile(1)),
        Some(profile_configuration::State::Disabled)
    );
}

/// Spec: m2-101/5.3#4
#[test]
fn a_version_1_peers_report_has_no_channel_count() {
    let (mut i, _, now) = start();
    let target = profile_configuration::Destination::Channel {
        channel: MidiChannel::new(0).unwrap(),
        channels: profile_configuration::NumberOfChannels::new(1).unwrap(),
    };
    collected(|out| i.set_profile_on(target, profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    let actions =
        collected(|out| {
            i.on_message(
                &Decoded::Message(message::Message::ProfileConfiguration(
                    profile_configuration::Message::EnabledReport(
                        profile_configuration::EnabledReport {
                            header: Header {
                                message_format_version:
                                    tutti_ump::function_block::MidiCiVersion::new(1).unwrap(),
                                ..header_from(PEER, channel(0))
                            },
                            channels: None,
                            profile: profile(1),
                        },
                    ),
                )),
                now,
                out,
            )
        });
    assert_eq!(
        i.table().get(channel(0), profile(1)).unwrap().channels(),
        None
    );
    // The answer to the request carries none either.
    assert!(actions.contains(&Action::Event(Event::Resolved {
        request: Request::SetProfileOn {
            destination: target,
            profile: profile(1)
        },
        result: Ok(Reply::Report {
            state: profile_configuration::State::Enabled,
            channels: None,
        }),
    })));
}
