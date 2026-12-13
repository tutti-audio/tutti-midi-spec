use super::*;
use crate::Action;
use crate::profile_configuration;

/// An Initiator that lists `profile(1)` disabled on Channel 2 and has asked for its
/// Number of MIDI Channels; the answer, if any, is the test's.
fn asked_for_the_maximum() -> (ProfileInitiator, Instant) {
    let (mut i, _, now) = start();
    collected(|out| i.on_message(&reply(channel(2), &[], &[profile(1)]), now, out));
    collected(|out| i.on_message(&reply(CiDeviceId::FunctionBlock, &[], &[]), now, out));
    collected(|out| {
        i.details(
            channel(2),
            profile(1),
            InquiryTarget::NUMBER_OF_CHANNELS,
            now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    (i, now)
}

fn maximum_is(max: u16) -> Decoded {
    Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileDetailsReply(
            profile_configuration::ProfileDetailsReply {
                header: from_peer(channel(2)),
                destination: Muid::new(OURS).unwrap(),
                profile: profile(1),
                target: InquiryTarget::NUMBER_OF_CHANNELS,
                data: ChannelsDetail {
                    in_use: ProfileChannels::new(0).unwrap(),
                    max: ProfileChannels::new(max).unwrap(),
                }
                .to_data(),
            },
        ),
    ))
}

/// Spec: m2-102/2.5.1#3, m2-120/3.1#1, m2-120/a.3#1
#[test]
fn set_on_asks_for_no_more_channels_than_the_declared_maximum() {
    let (mut i, now) = asked_for_the_maximum();
    // The maximum is not known yet: nothing refuses a count.
    assert!(
        collected(|out| i.set_on(target_at(channel(2), 99), profile(1), now, out))
            .map(|((), v)| v)
            .is_ok(),
        "no declared maximum yet"
    );
    collected(|out| i.on_message(&disabled(channel(2), profile(1), 0), now, out));

    let actions = collected(|out| i.on_message(&maximum_is(6), now, out));
    assert!(actions.contains(&Action::Event(ProfileEvent::Changed {
        address: channel(2),
        profile: profile(1),
        change: ProfileChange::MaxDeclared,
    })));
    assert_eq!(
        i.table()
            .get(channel(2), profile(1))
            .and_then(ProfileEntry::max),
        Some(ProfileChannels::new(6).unwrap())
    );
    assert_eq!(
        collected(|out| i.set_on(target_at(channel(2), 7), profile(1), now, out)).map(|((), v)| v),
        Err(ProfileRequestError::OverMaximum {
            requested: ProfileChannels::new(7).unwrap(),
            max: ProfileChannels::new(6).unwrap(),
        })
    );
    assert!(
        collected(|out| i.set_on(target_at(channel(2), 6), profile(1), now, out))
            .map(|((), v)| v)
            .is_ok()
    );
}

#[test]
fn a_reported_state_keeps_the_declared_maximum() {
    let (mut i, now) = asked_for_the_maximum();
    collected(|out| i.on_message(&maximum_is(6), now, out));
    collected(|out| i.on_message(&enabled(channel(2), profile(1), 3), now, out));
    assert_eq!(
        i.table()
            .get(channel(2), profile(1))
            .and_then(ProfileEntry::max),
        Some(ProfileChannels::new(6).unwrap())
    );
}

#[test]
fn the_maximum_is_asked_for_each_channel_profile_that_has_none_and_not_twice() {
    let (mut i, _, now) = start();
    collected(|out| i.on_message(&reply(channel(1), &[], &[profile(1), profile(2)]), now, out));
    collected(|out| i.on_message(&reply(CiDeviceId::Group, &[], &[profile(3)]), now, out));
    collected(|out| i.on_message(&reply(CiDeviceId::FunctionBlock, &[], &[]), now, out));
    let asked = |actions: &[Action<ProfileEvent>]| -> Vec<(CiDeviceId, ProfileId)> {
        actions
            .iter()
            .filter_map(|action| match action {
                Action::Send(CiMessage::ProfileConfiguration(
                    profile_configuration::Message::ProfileDetailsInquiry(
                        profile_configuration::ProfileDetailsInquiry {
                            header,
                            profile,
                            target,
                            ..
                        },
                    ),
                )) => {
                    assert_eq!(*target, InquiryTarget::NUMBER_OF_CHANNELS);
                    Some((header.device_id, *profile))
                }
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        asked(&collected(|out| i.inquire_details(now, out))),
        [(channel(1), profile(1)), (channel(1), profile(2))],
        "the Group's Profile has no Channel count"
    );
    assert!(
        asked(&collected(|out| i.inquire_details(now, out))).is_empty(),
        "both inquiries are waiting"
    );
}
