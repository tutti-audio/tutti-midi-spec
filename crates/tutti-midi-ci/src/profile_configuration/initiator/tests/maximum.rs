use super::*;
use crate::Action;
use crate::header::DeviceId;
use crate::header::Muid;
use crate::message;
use crate::message::Decoded;
use crate::profile_configuration;
use crate::profile_configuration::details;
use crate::profile_configuration::details::InquiryTarget;
use crate::profile_configuration::id;
use crate::profile_configuration::initiator::Change;
use crate::profile_configuration::initiator::Entry;
use crate::profile_configuration::initiator::Event;
use crate::profile_configuration::initiator::Initiator;
use crate::profile_configuration::initiator::RequestError;
use tutti_ump::Instant;

/// An Initiator that lists `profile(1)` disabled on Channel 2 and has inquired for its
/// Number of MIDI profile_configuration::NumberOfChannels; the answer, if any, is the test's.
fn asked_for_the_maximum() -> (Initiator, Instant) {
    let (mut i, _, now) = start();
    collected(|out| i.on_message(&reply(channel(2), &[], &[profile(1)]), now, out));
    collected(|out| i.on_message(&reply(DeviceId::FunctionBlock, &[], &[]), now, out));
    collected(|out| {
        i.inquire_profile_details(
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
    Decoded::Message(message::Message::ProfileConfiguration(
        profile_configuration::Message::DetailsReply(profile_configuration::DetailsReply {
            header: from_peer(channel(2)),
            destination: Muid::new(OURS).unwrap(),
            profile: profile(1),
            target: InquiryTarget::NUMBER_OF_CHANNELS,
            data: details::NumberOfMidiChannels {
                in_use: profile_configuration::NumberOfChannels::new(0).unwrap(),
                maximum: profile_configuration::NumberOfChannels::new(max).unwrap(),
            }
            .to_data(),
        }),
    ))
}

/// Spec: m2-102/2.5.1#3, m2-120/3.1#1, m2-120/a.3#1, m2-101/7.6#4, m2-102/2.3.4#1
#[test]
fn set_on_asks_for_no_more_channels_than_the_declared_maximum() {
    let (mut i, now) = asked_for_the_maximum();
    // The maximum is not known yet: nothing refuses a count.
    assert!(
        collected(|out| i.set_profile_on(target_at(channel(2), 99), profile(1), now, out))
            .map(|((), v)| v)
            .is_ok(),
        "no declared maximum yet"
    );
    collected(|out| i.on_message(&disabled(channel(2), profile(1), 0), now, out));

    let actions = collected(|out| i.on_message(&maximum_is(6), now, out));
    assert!(actions.contains(&Action::Event(Event::Changed {
        address: channel(2),
        profile: profile(1),
        change: Change::MaximumNumberOfChannels,
    })));
    assert_eq!(
        i.table().get(channel(2), profile(1)).and_then(Entry::max),
        Some(profile_configuration::NumberOfChannels::new(6).unwrap())
    );
    assert_eq!(
        collected(|out| i.set_profile_on(target_at(channel(2), 7), profile(1), now, out))
            .map(|((), v)| v),
        Err(RequestError::OverMaximum {
            requested: profile_configuration::NumberOfChannels::new(7).unwrap(),
            max: profile_configuration::NumberOfChannels::new(6).unwrap(),
        })
    );
    assert!(
        collected(|out| i.set_profile_on(target_at(channel(2), 6), profile(1), now, out))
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
        i.table().get(channel(2), profile(1)).and_then(Entry::max),
        Some(profile_configuration::NumberOfChannels::new(6).unwrap())
    );
}

#[test]
fn the_maximum_is_asked_for_each_channel_profile_that_has_none_and_not_twice() {
    let (mut i, _, now) = start();
    collected(|out| i.on_message(&reply(channel(1), &[], &[profile(1), profile(2)]), now, out));
    collected(|out| i.on_message(&reply(DeviceId::Group, &[], &[profile(3)]), now, out));
    collected(|out| i.on_message(&reply(DeviceId::FunctionBlock, &[], &[]), now, out));
    let inquired = |actions: &[Action<Event>]| -> Vec<(DeviceId, id::Id)> {
        actions
            .iter()
            .filter_map(|action| match action {
                Action::Send(message::Message::ProfileConfiguration(
                    profile_configuration::Message::DetailsInquiry(
                        profile_configuration::DetailsInquiry {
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
        inquired(&collected(|out| i.inquire_number_of_channels(now, out))),
        [(channel(1), profile(1)), (channel(1), profile(2))],
        "the Group's Profile has no Channel count"
    );
    assert!(
        inquired(&collected(|out| i.inquire_number_of_channels(now, out))).is_empty(),
        "both inquiries are waiting"
    );
}
