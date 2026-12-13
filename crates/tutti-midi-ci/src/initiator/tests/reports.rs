use super::*;
use crate::Action;
use crate::profile_configuration;

/// Spec: m2-102/2.4#5, m2-102/2.4#6, m2-102/2.4#7, m2-102/2.4#8
#[test]
fn the_reports_update_the_table_and_say_what_changed() {
    let (mut i, _, _) = start();
    let p = profile(7);
    let changed = |address, change| {
        Action::Event(ProfileEvent::Changed {
            address,
            profile: p,
            change,
        })
    };

    // Added (§7.4): newly supported, disabled.
    let added = Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileAdded(profile_configuration::ProfileAdded {
            header: header_from(PEER, channel(1)),
            profile: p,
        }),
    ));
    assert_eq!(
        collected(|out| i.on_message(&added, Instant::now(), out)),
        [changed(channel(1), ProfileChange::Added)]
    );
    assert_eq!(state(&i, channel(1), p), Some(ProfileState::Disabled));
    // The same Report again changes nothing.
    assert!(collected(|out| i.on_message(&added, Instant::now(), out)).is_empty());

    // Enabled (§7.10), with its Channel count.
    assert_eq!(
        collected(|out| i.on_message(&enabled(channel(1), p, 3), Instant::now(), out)),
        [changed(channel(1), ProfileChange::Enabled)]
    );
    let entry = *i.table().get(channel(1), p).unwrap();
    assert_eq!(
        (entry.state(), entry.channels()),
        (
            ProfileState::Enabled,
            Some(ProfileChannels::new(3).unwrap())
        )
    );
    assert!(
        collected(|out| i.on_message(&enabled(channel(1), p, 3), Instant::now(), out)).is_empty()
    );
    // An Added Report of an enabled Profile does not disable it.
    assert!(collected(|out| i.on_message(&added, Instant::now(), out)).is_empty());
    assert_eq!(state(&i, channel(1), p), Some(ProfileState::Enabled));

    // Disabled (§7.11).
    assert_eq!(
        collected(|out| i.on_message(&disabled(channel(1), p, 3), Instant::now(), out)),
        [changed(channel(1), ProfileChange::Disabled)]
    );
    assert_eq!(state(&i, channel(1), p), Some(ProfileState::Disabled));

    // Removed (§7.5).
    let removed = Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileRemoved(profile_configuration::ProfileRemoved {
            header: header_from(PEER, channel(1)),
            profile: p,
        }),
    ));
    assert_eq!(
        collected(|out| i.on_message(&removed, Instant::now(), out)),
        [changed(channel(1), ProfileChange::Removed)]
    );
    assert_eq!(state(&i, channel(1), p), None);
    assert!(i.table().is_empty());
    // A Profile that is not there cannot be removed again.
    assert!(collected(|out| i.on_message(&removed, Instant::now(), out)).is_empty());
}

#[test]
fn a_report_of_a_profile_the_table_lacks_adds_it() {
    let (mut i, _, _) = start();
    collected(|out| {
        i.on_message(
            &enabled(CiDeviceId::Group, profile(1), 0),
            Instant::now(),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &disabled(CiDeviceId::Group, profile(2), 0),
            Instant::now(),
            out,
        )
    });
    assert_eq!(
        state(&i, CiDeviceId::Group, profile(1)),
        Some(ProfileState::Enabled)
    );
    assert_eq!(
        state(&i, CiDeviceId::Group, profile(2)),
        Some(ProfileState::Disabled)
    );
}

#[test]
fn a_report_from_another_source_is_not_this_peers() {
    let (mut i, _, _) = start();
    let other = Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileEnabled(profile_configuration::ProfileEnabled {
            source: Muid::new(OTHER).unwrap(),
            format: ProfileFormat::current(target_at(channel(0), 1)),
            profile: profile(1),
        }),
    ));
    assert!(collected(|out| i.on_message(&other, Instant::now(), out)).is_empty());
    assert!(i.table().is_empty());
}

#[test]
fn a_report_at_one_address_leaves_the_same_profile_at_another_alone() {
    let (mut i, _, _) = start();
    collected(|out| i.on_message(&reply(channel(0), &[], &[profile(1)]), Instant::now(), out));
    collected(|out| i.on_message(&reply(channel(1), &[], &[profile(1)]), Instant::now(), out));
    collected(|out| i.on_message(&enabled(channel(0), profile(1), 1), Instant::now(), out));
    assert_eq!(
        state(&i, channel(0), profile(1)),
        Some(ProfileState::Enabled)
    );
    assert_eq!(
        state(&i, channel(1), profile(1)),
        Some(ProfileState::Disabled)
    );
}

/// Spec: m2-101/5.3#4
#[test]
fn a_version_1_peers_report_has_no_channel_count() {
    let (mut i, _, now) = start();
    let target = ProfileTarget::Channel {
        channel: MidiChannel::new(0).unwrap(),
        channels: ProfileChannels::new(1).unwrap(),
    };
    collected(|out| i.set_on(target, profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    let actions = collected(|out| {
        i.on_message(
            &Decoded::Message(CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileEnabled(
                    profile_configuration::ProfileEnabled {
                        source: Muid::new(PEER).unwrap(),
                        format: ProfileFormat::Version1 {
                            address: channel(0),
                        },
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
    assert!(actions.contains(&Action::Event(ProfileEvent::Resolved {
        request: ProfileRequest::SetOn {
            address: channel(0),
            profile: profile(1)
        },
        result: Ok(ProfileOutcome::Reported {
            state: ProfileState::Enabled,
            channels: None,
        }),
    })));
}
