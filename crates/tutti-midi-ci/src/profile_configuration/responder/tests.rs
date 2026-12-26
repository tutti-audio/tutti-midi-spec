use super::{ProfileResponder, SupportedProfilesError};
use crate::Action;
use crate::device;
use crate::header::Destination;
use crate::header::DeviceId;
use crate::header::Muid;
use crate::message;
use crate::nak;
use crate::profile_configuration::details::InquiryTarget;
use crate::profile_configuration::id;
use crate::profile_configuration::responder::SupportedProfile;
use crate::profile_configuration::responder::SupportedProfiles;
use crate::profile_configuration::rule::{Admission, Rule};
use crate::seven_bit::SevenBitData;
use crate::testing::details_inquiry_to;
use crate::testing::{OTHER, OURS, PEER, channel, header_from, sent, target_at};
use crate::{management, profile_configuration};
use alloc::sync::Arc;
use tutti_midi_testing::collected;
use tutti_midi1::MidiChannel;
use tutti_midi1::U7;
use tutti_midi1::U14;

fn own() -> Muid {
    Muid::new(OURS).unwrap()
}

fn piano() -> id::Id {
    id::Id::from_bytes([0x7E, 1, 2, 3, 4]).unwrap()
}

fn strings() -> id::Id {
    id::Id::from_bytes([0x7E, 9, 2, 3, 4]).unwrap()
}

fn one_profile() -> SupportedProfile {
    SupportedProfile::new(profile_configuration::NumberOfChannels::new(1).unwrap())
}

fn inquiry(address: DeviceId) -> message::Message {
    message::Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
        profile_configuration::Inquiry {
            header: header_from(PEER, address),
            destination: own(),
        },
    ))
}

fn set_on(address: DeviceId, channels: u16, profile: id::Id) -> message::Message {
    message::Message::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
        profile_configuration::SetProfileOn {
            header: header_from(PEER, (target_at(address, channels)).address()),
            channels: Some((target_at(address, channels)).channels()),
            destination: own(),
            profile,
        },
    ))
}

fn set_off(address: DeviceId, profile: id::Id) -> message::Message {
    message::Message::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
        profile_configuration::SetProfileOff {
            header: header_from(PEER, address),
            destination: own(),
            profile,
        },
    ))
}

fn responder(offer: &SupportedProfiles) -> ProfileResponder {
    let mut responder = ProfileResponder::default();
    let _ = collected(|out| responder.offer(own(), offer, &[], out));
    responder
}

/// What a Report says: its state, address, Profile and count.
fn reports(
    actions: &[Action<device::Event>],
) -> Vec<(
    profile_configuration::State,
    DeviceId,
    id::Id,
    profile_configuration::NumberOfChannels,
)> {
    sent(actions)
        .into_iter()
        .filter_map(|message| match message {
            message::Message::ProfileConfiguration(
                profile_configuration::Message::EnabledReport(
                    profile_configuration::EnabledReport {
                        header,
                        profile,
                        channels,
                    },
                ),
            ) => Some((
                profile_configuration::State::Enabled,
                header.device_id,
                *profile,
                (*channels)?,
            )),
            message::Message::ProfileConfiguration(
                profile_configuration::Message::DisabledReport(
                    profile_configuration::DisabledReport {
                        header,
                        profile,
                        channels,
                    },
                ),
            ) => Some((
                profile_configuration::State::Disabled,
                header.device_id,
                *profile,
                (*channels)?,
            )),
            _ => None,
        })
        .collect()
}

fn lists_of(message: &message::Message) -> (DeviceId, Vec<id::Id>, Vec<id::Id>) {
    let message::Message::ProfileConfiguration(profile_configuration::Message::Reply(
        profile_configuration::Reply {
            header, profiles, ..
        },
    )) = message
    else {
        panic!("a Reply, got {message:?}");
    };
    (
        header.device_id,
        profiles.enabled().to_vec(),
        profiles.disabled().to_vec(),
    )
}

/// Spec: m2-102/2.4#4, m2-102/2.4#11, m2-102/2.4#12
#[test]
fn an_inquiry_on_the_function_block_is_answered_with_channels_then_the_group_then_the_function_block()
 {
    let offer = SupportedProfiles::try_from(vec![
        (DeviceId::FunctionBlock, strings(), one_profile()),
        (
            DeviceId::Group,
            piano(),
            one_profile().enabled(profile_configuration::NumberOfChannels::new(1).unwrap()),
        ),
        (channel(5), piano(), one_profile()),
        (
            channel(2),
            piano(),
            one_profile().enabled(profile_configuration::NumberOfChannels::new(1).unwrap()),
        ),
        (channel(2), strings(), one_profile()),
    ])
    .unwrap();
    let mut responder = responder(&offer);
    let actions =
        collected(|out| responder.on_message(own(), &inquiry(DeviceId::FunctionBlock), out));
    let replies: Vec<_> = sent(&actions).into_iter().map(lists_of).collect();
    assert_eq!(
        replies,
        [
            (channel(2), vec![piano()], vec![strings()]),
            (channel(5), vec![], vec![piano()]),
            (DeviceId::Group, vec![piano()], vec![]),
            (DeviceId::FunctionBlock, vec![], vec![strings()]),
        ]
    );
    for message in sent(&actions) {
        assert_eq!(message.header().source, own());
        assert_eq!(
            message.destination(),
            Destination::Muid(Muid::new(PEER).unwrap())
        );
    }
}

#[test]
fn an_inquiry_ends_with_an_empty_function_block_reply_when_it_has_no_profiles_there() {
    let offer = SupportedProfiles::try_from(vec![(channel(0), piano(), one_profile())]).unwrap();
    let mut responder = responder(&offer);
    let actions =
        collected(|out| responder.on_message(own(), &inquiry(DeviceId::FunctionBlock), out));
    let replies: Vec<_> = sent(&actions).into_iter().map(lists_of).collect();
    assert_eq!(
        replies,
        [
            (channel(0), vec![], vec![piano()]),
            (DeviceId::FunctionBlock, vec![], vec![]),
        ]
    );
}

#[test]
fn an_inquiry_on_one_channel_is_answered_with_that_channel_only() {
    let offer = SupportedProfiles::try_from(vec![
        (channel(0), piano(), one_profile()),
        (channel(1), strings(), one_profile()),
    ])
    .unwrap();
    let mut responder = responder(&offer);
    let actions = collected(|out| responder.on_message(own(), &inquiry(channel(1)), out));
    let replies: Vec<_> = sent(&actions).into_iter().map(lists_of).collect();
    assert_eq!(replies, [(channel(1), vec![], vec![strings()])]);
}

/// Table 13: Level 0x7F is "Highest Possible"; the receiver
/// enables all the features of the Profile it supports.
///
/// Spec: m2-102/3.2#1, m2-102/3.2#9
#[test]
fn a_set_on_at_level_7f_enables_the_highest_level_offered_and_reports_that_one() {
    let level = |level| id::Id::from_bytes([0x7E, 1, 2, 3, level]).unwrap();
    let offer = SupportedProfiles::try_from(vec![
        (channel(3), level(0x01), one_profile()),
        (channel(3), level(0x03), one_profile()),
        (channel(3), level(0x02), one_profile()),
        (channel(3), strings(), one_profile()),
    ])
    .unwrap();
    let mut responder = responder(&offer);
    let actions =
        collected(|out| responder.on_message(own(), &set_on(channel(3), 1, level(0x7F)), out));
    assert_eq!(
        reports(&actions),
        [(
            profile_configuration::State::Enabled,
            channel(3),
            level(0x03),
            profile_configuration::NumberOfChannels::new(1).unwrap()
        )]
    );
    // Another Level of the Profile stays disabled.
    assert_eq!(
        responder
            .table
            .get(channel(3), level(0x02))
            .map(profile_configuration::initiator::Entry::state),
        Some(profile_configuration::State::Disabled)
    );
    // A Profile with no Level offered is refused with the asked Id in the NAK.
    let missing = id::Id::from_bytes([0x7E, 5, 2, 3, 0x7F]).unwrap();
    let actions =
        collected(|out| responder.on_message(own(), &set_on(channel(3), 1, missing), out));
    let [message::Message::Management(management::Message::Nak(management::Nak { nak, .. }))] =
        sent(&actions)[..]
    else {
        panic!("a NAK");
    };
    assert_eq!(nak.status, nak::Status::ProfileNotSupported);
    assert!(nak.names_profile(missing));
}

/// Spec: m2-102/2.6#1, m2-102/2.6#2, m2-102/2.7#2, m2-101/7.10#1, m2-101/7.11#1, m2-102/2.7#1
#[test]
fn set_on_and_set_off_are_reported_to_everyone_with_the_channels_and_tell_the_app() {
    let offer = SupportedProfiles::try_from(vec![(
        channel(3),
        piano(),
        SupportedProfile::new(profile_configuration::NumberOfChannels::new(4).unwrap()),
    )])
    .unwrap();
    let mut responder = responder(&offer);

    let on = collected(|out| responder.on_message(own(), &set_on(channel(3), 4, piano()), out));
    assert_eq!(
        reports(&on),
        [(
            profile_configuration::State::Enabled,
            channel(3),
            piano(),
            profile_configuration::NumberOfChannels::new(4).unwrap()
        )]
    );
    let [
        message::Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
            profile_configuration::EnabledReport { header, .. },
        )),
    ] = sent(&on)[..]
    else {
        panic!("one Report");
    };
    assert_eq!(header.source, own());
    assert_eq!(sent(&on)[0].destination(), Destination::Broadcast);
    assert_eq!(
        on[1],
        Action::Event(device::Event::SetProfile {
            peer: Muid::new(PEER).unwrap(),
            profile: piano(),
            destination: target_at(channel(3), 4),
            state: profile_configuration::State::Enabled,
        })
    );
    assert_eq!(
        responder
            .table
            .get(channel(3), piano())
            .map(profile_configuration::initiator::Entry::state),
        Some(profile_configuration::State::Enabled)
    );

    let off = collected(|out| responder.on_message(own(), &set_off(channel(3), piano()), out));
    assert_eq!(
        reports(&off),
        [(
            profile_configuration::State::Disabled,
            channel(3),
            piano(),
            profile_configuration::NumberOfChannels::new(4).unwrap()
        )]
    );
    assert_eq!(sent(&off)[0].destination(), Destination::Broadcast);
    assert!(matches!(
        off[1],
        Action::Event(device::Event::SetProfile {
            state: profile_configuration::State::Disabled,
            ..
        })
    ));
}

/// Spec: m2-102/2.6#5, m2-102/2.7#3, m2-102/2.7#6, m2-101/7.10#4, m2-101/7.11#4
#[test]
fn a_fixed_profile_answers_with_the_state_it_keeps_and_tells_no_one() {
    let offer = SupportedProfiles::try_from(vec![
        (channel(0), piano(), one_profile().fixed()),
        (
            channel(1),
            strings(),
            one_profile()
                .enabled(profile_configuration::NumberOfChannels::new(1).unwrap())
                .fixed(),
        ),
    ])
    .unwrap();
    let mut responder = responder(&offer);

    let on = collected(|out| responder.on_message(own(), &set_on(channel(0), 1, piano()), out));
    assert_eq!(
        reports(&on),
        [(
            profile_configuration::State::Disabled,
            channel(0),
            piano(),
            profile_configuration::NumberOfChannels::new(1).unwrap()
        )]
    );
    assert_eq!(on.len(), 1, "no switch to tell");
    let off = collected(|out| responder.on_message(own(), &set_off(channel(1), strings()), out));
    assert_eq!(
        reports(&off),
        [(
            profile_configuration::State::Enabled,
            channel(1),
            strings(),
            profile_configuration::NumberOfChannels::new(1).unwrap()
        )]
    );
    assert_eq!(off.len(), 1);
    assert_eq!(
        responder
            .table
            .get(channel(0), piano())
            .map(profile_configuration::initiator::Entry::state),
        Some(profile_configuration::State::Disabled)
    );
}

/// Spec: m2-102/2.6#6, m2-102/2.7#7
#[test]
fn a_profile_not_offered_at_that_address_is_nakked_with_its_id() {
    let offer = SupportedProfiles::try_from(vec![(channel(0), piano(), one_profile())]).unwrap();
    let mut responder = responder(&offer);
    for (sub, message) in [
        (0x22u8, set_on(channel(1), 1, piano())),
        (0x22, set_on(channel(0), 1, strings())),
        (0x23, set_off(channel(1), piano())),
    ] {
        let actions = collected(|out| responder.on_message(own(), &message, out));
        let [
            message::Message::Management(management::Message::Nak(management::Nak {
                header,
                destination,
                nak,
            })),
        ] = sent(&actions)[..]
        else {
            panic!("a NAK, got {actions:?}");
        };
        assert_eq!(*destination, Muid::new(PEER).unwrap());
        assert_eq!(header.device_id, message.header().device_id);
        assert_eq!(nak.original_transaction_sub_id2.get(), sub);
        assert_eq!(nak.status, nak::Status::ProfileNotSupported);
        let wanted = match &message {
            message::Message::ProfileConfiguration(
                profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
                    profile,
                    ..
                }),
            )
            | message::Message::ProfileConfiguration(
                profile_configuration::Message::SetProfileOff(
                    profile_configuration::SetProfileOff { profile, .. },
                ),
            ) => *profile,
            _ => unreachable!(),
        };
        assert_eq!(nak.details.get().map(|b| b.get()), wanted.to_bytes());
    }
}

/// Spec: m2-102/2.5.1#4
#[test]
fn a_set_on_for_more_channels_than_the_maximum_is_refused_with_the_state_kept() {
    let offer = SupportedProfiles::try_from(vec![(
        channel(0),
        piano(),
        SupportedProfile::new(profile_configuration::NumberOfChannels::new(4).unwrap()),
    )])
    .unwrap();
    let mut responder = responder(&offer);
    let actions =
        collected(|out| responder.on_message(own(), &set_on(channel(0), 5, piano()), out));
    assert_eq!(
        reports(&actions),
        [(
            profile_configuration::State::Disabled,
            channel(0),
            piano(),
            profile_configuration::NumberOfChannels::new(4).unwrap()
        )]
    );
    assert_eq!(actions.len(), 1);
    let at_max = collected(|out| responder.on_message(own(), &set_on(channel(0), 4, piano()), out));
    assert_eq!(
        reports(&at_max),
        [(
            profile_configuration::State::Enabled,
            channel(0),
            piano(),
            profile_configuration::NumberOfChannels::new(4).unwrap()
        )]
    );
}

/// Spec: m2-102/2.4#25, m2-101/1.3#2, m2-101/7.6#1, m2-101/7.6#3, m2-101/7.6#5, m2-102/2.4#20,
/// m2-102/2.4#21, m2-102/2.4#22
#[test]
fn details_name_the_channels_in_use_and_the_maximum() {
    let offer = SupportedProfiles::try_from(vec![(
        channel(0),
        piano(),
        SupportedProfile::new(profile_configuration::NumberOfChannels::new(6).unwrap()),
    )])
    .unwrap();
    let mut responder = responder(&offer);
    let ask = || {
        message::Message::ProfileConfiguration(profile_configuration::Message::DetailsInquiry(
            profile_configuration::DetailsInquiry {
                header: header_from(PEER, channel(0)),
                destination: own(),
                profile: piano(),
                target: InquiryTarget::NUMBER_OF_CHANNELS,
            },
        ))
    };
    let detail = |actions: &[Action<device::Event>]| {
        let [
            message::Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
                profile_configuration::DetailsReply { data, target, .. },
            )),
        ] = sent(actions)[..]
        else {
            panic!("a Details Reply, got {actions:?}");
        };
        assert_eq!(*target, InquiryTarget::NUMBER_OF_CHANNELS);
        data.as_number_of_midi_channels().unwrap()
    };
    let before = detail(&collected(|out| responder.on_message(own(), &ask(), out)));
    assert_eq!((before.in_use.get(), before.maximum.get()), (0, 6));
    let _ = collected(|out| responder.on_message(own(), &set_on(channel(0), 3, piano()), out));
    let after = detail(&collected(|out| responder.on_message(own(), &ask(), out)));
    assert_eq!((after.in_use.get(), after.maximum.get()), (3, 6));
}

#[test]
fn a_message_for_another_device_is_not_answered() {
    let offer = SupportedProfiles::try_from(vec![(channel(0), piano(), one_profile())]).unwrap();
    let mut responder = responder(&offer);
    let to_other = message::Message::ProfileConfiguration(
        profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
            header: header_from(PEER, (target_at(channel(0), 1)).address()),
            channels: Some((target_at(channel(0), 1)).channels()),
            destination: Muid::new(OTHER).unwrap(),
            profile: piano(),
        }),
    );
    assert!(collected(|out| responder.on_message(own(), &to_other, out)).is_empty());
}

/// Spec: m2-101/7.4#3, m2-102/2.4#16, m2-101/7.4#1, m2-102/2.4#14
#[test]
fn an_added_profile_that_is_enabled_is_followed_at_once_by_its_enabled_report() {
    let mut responder = ProfileResponder::default();
    let offer = SupportedProfiles::try_from(vec![
        (
            channel(1),
            piano(),
            one_profile().enabled(profile_configuration::NumberOfChannels::new(1).unwrap()),
        ),
        (channel(2), strings(), one_profile()),
    ])
    .unwrap();
    let actions = collected(|out| responder.offer(own(), &offer, &[], out));
    let kinds: Vec<_> = sent(&actions)
        .into_iter()
        .map(|m| (m.sub_id2(), m.header().device_id))
        .collect();
    assert_eq!(
        kinds,
        [
            (profile_configuration::AddedReport::SUB_ID_2, channel(1)),
            (profile_configuration::EnabledReport::SUB_ID_2, channel(1)),
            (profile_configuration::AddedReport::SUB_ID_2, channel(2)),
        ]
    );
    assert!(
        sent(&actions)
            .iter()
            .all(|m| m.destination() == Destination::Broadcast)
    );
}

/// Spec: m2-102/2.4#19, m2-102/2.7#2, m2-101/7.5#1, m2-101/7.5#3, m2-102/2.4#17
#[test]
fn removing_an_enabled_profile_sends_disabled_before_removed() {
    let offer = SupportedProfiles::try_from(vec![
        (
            channel(1),
            piano(),
            one_profile().enabled(profile_configuration::NumberOfChannels::new(1).unwrap()),
        ),
        (channel(2), strings(), one_profile()),
    ])
    .unwrap();
    let mut responder = responder(&offer);
    let actions = collected(|out| responder.offer(own(), &SupportedProfiles::default(), &[], out));
    let kinds: Vec<_> = sent(&actions)
        .into_iter()
        .map(|m| (m.sub_id2(), m.header().device_id))
        .collect();
    assert_eq!(
        kinds,
        [
            (profile_configuration::DisabledReport::SUB_ID_2, channel(1)),
            (profile_configuration::RemovedReport::SUB_ID_2, channel(1)),
            (profile_configuration::RemovedReport::SUB_ID_2, channel(2)),
        ]
    );
    assert!(responder.table.is_empty());
}

/// Spec: m2-102/2.6#3, m2-102/2.7#4, m2-101/7.10#2, m2-101/7.10#3, m2-101/7.11#2, m2-101/7.11#3,
/// m2-102/2.6#4, m2-102/2.7#5
#[test]
fn the_app_switching_a_profile_is_reported_like_a_peer_switch() {
    let offer = SupportedProfiles::try_from(vec![(channel(1), piano(), one_profile())]).unwrap();
    let mut responder = responder(&offer);
    let on = collected(|out| {
        responder.offer(
            own(),
            &SupportedProfiles::try_from(vec![(
                channel(1),
                piano(),
                one_profile().enabled(profile_configuration::NumberOfChannels::new(1).unwrap()),
            )])
            .unwrap(),
            &[],
            out,
        )
    });
    assert_eq!(
        reports(&on),
        [(
            profile_configuration::State::Enabled,
            channel(1),
            piano(),
            profile_configuration::NumberOfChannels::new(1).unwrap()
        )]
    );
    let off = collected(|out| responder.offer(own(), &offer, &[], out));
    assert_eq!(
        reports(&off),
        [(
            profile_configuration::State::Disabled,
            channel(1),
            piano(),
            profile_configuration::NumberOfChannels::new(1).unwrap()
        )]
    );
}

#[test]
fn an_equal_offer_sends_nothing() {
    let offer = SupportedProfiles::try_from(vec![(
        channel(1),
        piano(),
        one_profile().enabled(profile_configuration::NumberOfChannels::new(1).unwrap()),
    )])
    .unwrap();
    let mut responder = responder(&offer);
    assert!(collected(|out| responder.offer(own(), &offer.clone(), &[], out)).is_empty());
}

#[test]
fn an_entry_left_equal_keeps_the_peers_switch_and_a_changed_one_drops_it() {
    let offer = SupportedProfiles::try_from(vec![
        (channel(1), piano(), one_profile()),
        (channel(2), strings(), one_profile()),
    ])
    .unwrap();
    let mut responder = responder(&offer);
    let _ = collected(|out| responder.on_message(own(), &set_on(channel(1), 1, piano()), out));
    let _ = collected(|out| responder.on_message(own(), &set_on(channel(2), 1, strings()), out));

    // Strings changes its cap; piano is left as it was.
    let changed = SupportedProfiles::try_from(vec![
        (channel(1), piano(), one_profile()),
        (
            channel(2),
            strings(),
            SupportedProfile::new(profile_configuration::NumberOfChannels::new(2).unwrap()),
        ),
    ])
    .unwrap();
    let actions = collected(|out| responder.offer(own(), &changed, &[], out));
    assert_eq!(
        reports(&actions),
        [(
            profile_configuration::State::Disabled,
            channel(2),
            strings(),
            profile_configuration::NumberOfChannels::new(1).unwrap()
        )],
        "strings goes back to the app's value, and only strings is reported"
    );
    let state = |at, p| {
        responder
            .table
            .get(at, p)
            .map(profile_configuration::initiator::Entry::state)
    };
    assert_eq!(
        state(channel(1), piano()),
        Some(profile_configuration::State::Enabled)
    );
    assert_eq!(
        state(channel(2), strings()),
        Some(profile_configuration::State::Disabled)
    );
}

#[test]
fn a_peer_switch_tells_the_app_with_the_channel_it_switched() {
    let offer = SupportedProfiles::try_from(vec![(
        channel(0),
        piano(),
        SupportedProfile::new(profile_configuration::NumberOfChannels::new(2).unwrap()),
    )])
    .unwrap();
    let mut responder = responder(&offer);
    let actions =
        collected(|out| responder.on_message(own(), &set_on(channel(0), 2, piano()), out));
    assert!(actions.contains(&Action::Event(device::Event::SetProfile {
        peer: Muid::new(PEER).unwrap(),
        profile: piano(),
        destination: profile_configuration::Destination::Channel {
            channel: MidiChannel::new(0).unwrap(),
            channels: profile_configuration::NumberOfChannels::new(2).unwrap(),
        },
        state: profile_configuration::State::Enabled,
    })));
}

/// Spec: m2-102/2.5.1#4
#[test]
fn an_offer_refuses_an_entry_enabled_with_more_channels_than_its_maximum() {
    let entry = SupportedProfile::new(profile_configuration::NumberOfChannels::new(4).unwrap())
        .enabled(profile_configuration::NumberOfChannels::new(5).unwrap());
    assert_eq!(
        SupportedProfiles::try_from(vec![(channel(0), piano(), entry)]),
        Err(SupportedProfilesError::OverMaximum {
            enabled: profile_configuration::NumberOfChannels::new(5).unwrap(),
            max: profile_configuration::NumberOfChannels::new(4).unwrap(),
        })
    );
    assert!(
        SupportedProfiles::try_from(vec![(
            channel(0),
            piano(),
            entry.enabled(profile_configuration::NumberOfChannels::new(4).unwrap())
        )])
        .is_ok()
    );
}

#[test]
fn a_group_or_function_block_entry_has_no_count_so_counts_never_tell_entries_apart() {
    for address in [DeviceId::Group, DeviceId::FunctionBlock] {
        let a = SupportedProfiles::try_from(vec![(
            address,
            piano(),
            SupportedProfile::new(profile_configuration::NumberOfChannels::new(9).unwrap())
                .enabled(profile_configuration::NumberOfChannels::new(7).unwrap()),
        )])
        .unwrap();
        let b = SupportedProfiles::try_from(vec![(
            address,
            piano(),
            SupportedProfile::new(profile_configuration::NumberOfChannels::new(0).unwrap())
                .enabled(profile_configuration::NumberOfChannels::new(0).unwrap()),
        )])
        .unwrap();
        assert_eq!(a, b, "{address:?}");
        let mut responder = responder(&a);
        assert!(collected(|out| responder.offer(own(), &b, &[], out)).is_empty());
    }
}

#[test]
fn a_disabled_entry_keeps_the_channels_it_last_used() {
    let on = SupportedProfile::new(profile_configuration::NumberOfChannels::new(8).unwrap())
        .enabled(profile_configuration::NumberOfChannels::new(3).unwrap());
    let offer = |entry| SupportedProfiles::try_from(vec![(channel(0), piano(), entry)]).unwrap();
    let mut responder = responder(&offer(on));
    let off = collected(|out| {
        responder.offer(
            own(),
            &offer(SupportedProfile::new(
                profile_configuration::NumberOfChannels::new(8).unwrap(),
            )),
            &[],
            out,
        )
    });
    assert_eq!(
        reports(&off),
        [(
            profile_configuration::State::Disabled,
            channel(0),
            piano(),
            profile_configuration::NumberOfChannels::new(3).unwrap()
        )]
    );
    // A Set On naming no Channels takes the last count, not the maximum.
    let again = collected(|out| responder.on_message(own(), &set_on(channel(0), 0, piano()), out));
    assert_eq!(
        reports(&again),
        [(
            profile_configuration::State::Enabled,
            channel(0),
            piano(),
            profile_configuration::NumberOfChannels::new(3).unwrap()
        )]
    );
}

#[test]
fn an_inquiry_target_that_is_not_the_number_of_channels_is_nakked() {
    // M2-102 §2.5 defines one Registered target, and the Profile Specific ones belong to the
    // Profile's own specification, which defines none for an offered Profile: the spec says
    // nothing of an undefined target, so it is a generic NAK with the Profile Id.
    let offer = SupportedProfiles::try_from(vec![(channel(0), piano(), one_profile())]).unwrap();
    let mut responder = responder(&offer);
    for target in [
        InquiryTarget::new(tutti_midi1::U7::new(0x01).unwrap()),
        InquiryTarget::new(tutti_midi1::U7::new(0x40).unwrap()),
    ] {
        let actions = collected(|out| {
            responder.on_message(
                own(),
                &message::Message::ProfileConfiguration(
                    profile_configuration::Message::DetailsInquiry(
                        profile_configuration::DetailsInquiry {
                            header: header_from(PEER, channel(0)),
                            destination: own(),
                            profile: piano(),
                            target,
                        },
                    ),
                ),
                out,
            )
        });
        let [message::Message::Management(management::Message::Nak(management::Nak { nak, .. }))] =
            sent(&actions)[..]
        else {
            panic!("a NAK, got {actions:?}");
        };
        assert_eq!(nak.status, nak::Status::Nak);
        assert_eq!(nak.details.get().map(|b| b.get()), piano().to_bytes());
    }
}

#[test]
fn a_channel_entry_needs_at_least_one_channel_but_a_group_entry_has_none() {
    let zero = profile_configuration::NumberOfChannels::new(0).unwrap();
    let offer = |address, entry| SupportedProfiles::try_from(vec![(address, piano(), entry)]);
    // The count is the Manager plus Members: 0 on a Channel is neither a maximum nor an
    // enabled count.
    assert_eq!(
        offer(channel(0), SupportedProfile::new(zero)),
        Err(SupportedProfilesError::NoChannels)
    );
    assert_eq!(
        offer(
            channel(0),
            SupportedProfile::new(profile_configuration::NumberOfChannels::new(2).unwrap())
                .enabled(zero)
        ),
        Err(SupportedProfilesError::NoChannels)
    );
    assert!(offer(DeviceId::Group, SupportedProfile::new(zero).enabled(zero)).is_ok());
    assert!(
        offer(
            channel(0),
            one_profile().enabled(profile_configuration::NumberOfChannels::new(1).unwrap())
        )
        .is_ok()
    );
}

/// M2-102 §2.4: a list of the Reply counts its Ids in two 7-bit bytes, so an address holds at
/// most `profile_configuration::List::MAX_LEN` Profiles and the offer refuses the next by name.
#[test]
fn an_address_holds_at_most_a_lists_count_of_profiles() {
    let entry = SupportedProfile::new(profile_configuration::NumberOfChannels::new(1).unwrap());
    let profile_id = |n: usize| {
        id::Id::from_bytes([
            0x7E,
            (n >> 14) as u8,
            ((n >> 7) & 0x7F) as u8,
            (n & 0x7F) as u8,
            1,
        ])
        .unwrap()
    };
    let supporting = |count: usize| {
        SupportedProfiles::try_from(
            (0..count)
                .map(|n| (channel(0), profile_id(n), entry))
                .collect::<Vec<_>>(),
        )
    };
    assert!(supporting(profile_configuration::List::MAX_LEN).is_ok());
    assert_eq!(
        supporting(profile_configuration::List::MAX_LEN + 1),
        Err(SupportedProfilesError::TooManyProfiles {
            address: channel(0)
        })
    );
}

/// M2-101 §7.7.1 p.44: the reply names the Inquiry Target of the inquiry. M2-102 §2.4 p.17 and
/// §3.3: a Profile's own targets are answered with the data the Profile specification says, which
/// the offer carries; a target the offer has no data for is NAKed with Status 0x00.
///
/// Spec: m2-101/7.7.1#1, m2-102/2.4#25, m2-101/1.3#3, m2-101/7.6#2, m2-102/2.4#23
#[test]
fn a_details_inquiry_is_answered_with_the_data_the_offer_has_for_its_target() {
    let at = channel(3);
    let target = |raw| InquiryTarget::new(tutti_midi1::U7::new(raw).unwrap());
    let data = |byte| SevenBitData::<U14>::try_from(vec![byte]).unwrap();
    let offer = SupportedProfiles::try_from(vec![(at, piano(), one_profile())])
        .unwrap()
        .with_details(at, piano(), target(0x01), data(0x15))
        .unwrap()
        .with_details(at, piano(), target(0x40), data(0x22))
        .unwrap();
    for (raw, byte) in [(0x01, 0x15), (0x40, 0x22)] {
        let actions = details_inquiry_to(&offer, at, piano(), target(raw));
        let [
            message::Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
                reply,
            )),
        ] = sent(&actions)[..]
        else {
            panic!("one Reply, got {actions:?}");
        };
        assert_eq!(
            (reply.profile, reply.target, &reply.data),
            (piano(), target(raw), &data(byte))
        );
        assert_eq!(reply.header.device_id, at);
    }
    let actions = details_inquiry_to(&offer, at, piano(), target(0x02));
    assert!(
        matches!(
            sent(&actions)[..],
            [message::Message::Management(management::Message::Nak(_))]
        ),
        "{actions:?}"
    );
}

#[test]
fn details_are_refused_for_a_profile_not_offered_and_for_the_number_of_channels() {
    let at = channel(3);
    let offer = SupportedProfiles::try_from(vec![(at, piano(), one_profile())]).unwrap();
    let data = SevenBitData::<U14>::try_from(vec![1]).unwrap();
    let features = InquiryTarget::new(tutti_midi1::U7::new(0x01).unwrap());
    assert_eq!(
        offer
            .clone()
            .with_details(at, strings(), features, data.clone()),
        Err(SupportedProfilesError::NotOffered {
            address: at,
            profile: strings()
        })
    );
    assert_eq!(
        offer.with_details(at, piano(), InquiryTarget::NUMBER_OF_CHANNELS, data),
        Err(SupportedProfilesError::NumberOfChannelsDetails)
    );
}

fn set_events(actions: &[Action<device::Event>]) -> Vec<(id::Id, profile_configuration::State)> {
    actions
        .iter()
        .filter_map(|action| match action {
            Action::Event(device::Event::SetProfile { profile, state, .. }) => {
                Some((*profile, *state))
            }
            _ => None,
        })
        .collect()
}

/// Turns `.0` off for the Profile asked for.
#[derive(Debug)]
struct Instead((DeviceId, id::Id));

impl Rule for Instead {
    fn admit(
        &self,
        _: &profile_configuration::initiator::Table,
        _: DeviceId,
        _: id::Id,
        _: profile_configuration::NumberOfChannels,
    ) -> Admission {
        Admission::Replace(vec![self.0])
    }
}

/// M2-102 §2.8: a clash ends by switching over, with a Disabled Report for the old Profile
/// and then an Enabled Report for the new one.
///
/// Spec: m2-102/2.8#4
#[test]
fn a_clashing_profile_replaces_the_enabled_one() {
    let one = profile_configuration::NumberOfChannels::new(1).unwrap();
    let offer = |old: SupportedProfile| {
        SupportedProfiles::try_from(vec![
            (channel(1), piano(), old),
            (channel(1), strings(), one_profile()),
        ])
        .unwrap()
    };
    let mut peer_may = responder(&offer(one_profile().enabled(one)));
    peer_may.set_rule(Arc::new(Instead((channel(1), piano()))));
    let ask = set_on(channel(1), 1, strings());
    let actions = collected(|out| peer_may.on_message(own(), &ask, out));
    use profile_configuration::State::{Disabled, Enabled};
    let reported: Vec<_> = reports(&actions)
        .into_iter()
        .map(|(state, _, profile, _)| (profile, state))
        .collect();
    assert_eq!(reported, [(piano(), Disabled), (strings(), Enabled)]);
    assert_eq!(
        set_events(&actions),
        [(piano(), Disabled), (strings(), Enabled)]
    );

    // One the peer may not switch keeps its place, and so does the one asked for.
    let mut fixed = responder(&offer(one_profile().enabled(one).fixed()));
    fixed.set_rule(Arc::new(Instead((channel(1), piano()))));
    let actions = collected(|out| fixed.on_message(own(), &ask, out));
    let reported: Vec<_> = reports(&actions)
        .into_iter()
        .map(|(state, _, profile, _)| (profile, state))
        .collect();
    assert_eq!(reported, [(strings(), Disabled)]);
    assert_eq!(set_events(&actions), []);

    // An offer of your own must be whole: a rule that would switch refuses it.
    assert!(matches!(
        offer(one_profile().enabled(one)).admitted(&Instead((channel(1), strings()))),
        Err(SupportedProfilesError::NotAdmitted { .. })
    ));
}

/// M2-101 Appendix D: the id kept for non-commercial use names no manufacturer's Profile.
///
/// Spec: m2-101/d#3
#[test]
fn a_manufacturer_profile_under_0x7c_cannot_be_offered() {
    let bytes = [0x7C, 0x00, 0x00, 0x01, 0x01];
    let profile = id::Id::from_bytes(bytes).expect("a peer's is still read");
    let refused = SupportedProfiles::try_from(vec![(channel(1), profile, one_profile())]);
    assert_eq!(
        refused,
        Err(SupportedProfilesError::NonCommercialId {
            address: channel(1),
            profile
        })
    );
}

/// M2-102 §2.5, M2-125 §7.1.2: a change of details a Profile allows to be told is sent to each
/// peer, unasked; the Number of Channels never is.
///
/// Spec: m2-125/7.1.2#2
#[test]
fn changed_details_are_sent_to_the_peers() {
    let target = InquiryTarget::new(U7::new(1).unwrap());
    let other = InquiryTarget::new(U7::new(2).unwrap());
    let data = |byte| SevenBitData::<U14>::try_from(vec![byte]).unwrap();
    let offer = |first, second| {
        SupportedProfiles::try_from(vec![(channel(1), piano(), one_profile())])
            .unwrap()
            .with_details(channel(1), piano(), target, data(first))
            .unwrap()
            .with_details(channel(1), piano(), other, data(second))
            .unwrap()
            .with_announced_details(channel(1), piano(), target)
            .unwrap()
    };
    assert_eq!(
        offer(1, 1).with_announced_details(channel(1), piano(), InquiryTarget::NUMBER_OF_CHANNELS),
        Err(SupportedProfilesError::NotOffered {
            address: channel(1),
            profile: piano()
        })
    );
    let peers = [Muid::new(PEER).unwrap(), Muid::new(OTHER).unwrap()];
    let mut responder = responder(&offer(1, 1));
    let replies = |responder: &mut ProfileResponder, next: &SupportedProfiles| {
        let actions = collected(|out| responder.offer(own(), next, &peers, out));
        sent(&actions)
            .into_iter()
            .map(|sent| match sent {
                message::Message::ProfileConfiguration(
                    profile_configuration::Message::DetailsReply(reply),
                ) => (
                    reply.destination,
                    reply.target,
                    reply.data.as_bytes().to_vec(),
                ),
                other => panic!("a Details Reply, got {other:?}"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(replies(&mut responder, &offer(1, 9)), []);
    assert_eq!(
        replies(&mut responder, &offer(5, 9)),
        peers.map(|peer| (peer, target, vec![5]))
    );
}

/// M2-102 §2.5.1: the Number of MIDI Channels is told only when asked, never as a
/// notification.
///
/// Spec: m2-102/2.5.1#2
#[test]
fn a_change_of_the_number_of_channels_sends_no_details_reply() {
    let channels = |n| profile_configuration::NumberOfChannels::new(n).unwrap();
    let offer = |in_use, max| {
        SupportedProfiles::try_from(vec![(
            channel(1),
            piano(),
            SupportedProfile::new(channels(max)).enabled(channels(in_use)),
        )])
        .unwrap()
    };
    let peers = [Muid::new(PEER).unwrap()];
    let mut responder = responder(&offer(1, 4));
    let actions = collected(|out| responder.offer(own(), &offer(2, 8), &peers, out));
    let kinds: Vec<_> = sent(&actions)
        .into_iter()
        .map(|message| message.sub_id2())
        .collect();
    assert_eq!(kinds, [profile_configuration::EnabledReport::SUB_ID_2]);
}

/// M2-101 §7.6.1: a standard Inquiry Target has one data format, whichever the Profile.
///
/// Spec: m2-101/7.6.1#1
#[test]
fn the_number_of_channels_is_told_alike_for_every_profile() {
    let channels = |n| profile_configuration::NumberOfChannels::new(n).unwrap();
    let own_maker = id::Id::from_bytes([0x41, 0x00, 0x00, 0x01, 0x01]).unwrap();
    for profile in [piano(), own_maker] {
        let offer = SupportedProfiles::try_from(vec![(
            channel(1),
            profile,
            SupportedProfile::new(channels(4)).enabled(channels(2)),
        )])
        .unwrap();
        let actions = details_inquiry_to(
            &offer,
            channel(1),
            profile,
            InquiryTarget::NUMBER_OF_CHANNELS,
        );
        let [
            message::Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
                reply,
            )),
        ] = sent(&actions)[..]
        else {
            panic!("one Details Reply, got {actions:?}");
        };
        // M2-102 Table 8: in use, then maximum, each two bytes, low first.
        assert_eq!(reply.data.as_bytes(), [2, 0, 4, 0]);
    }
}
