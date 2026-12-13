use super::*;
use crate::Action;
use crate::{management, profile_configuration};

/// Spec: m2-101/7.8#1
#[test]
fn set_on_a_channel_sends_the_request_with_its_channel_count() {
    let (mut i, _, now) = start();
    let target = ProfileTarget::Channel {
        channel: MidiChannel::new(6).unwrap(),
        channels: ProfileChannels::new(7).unwrap(),
    };
    let actions = collected(|out| i.set_on(target, profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    let [
        Action::Send(CiMessage::ProfileConfiguration(
            profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
                source,
                destination,
                format: sent,
                profile: p,
                ..
            }),
        )),
    ] = &actions[..]
    else {
        panic!("a Set On, got {actions:?}");
    };
    assert_eq!(
        (*source, *destination, *p),
        (
            Muid::new(OURS).unwrap(),
            Muid::new(PEER).unwrap(),
            profile(1)
        )
    );
    assert_eq!(*sent, ProfileFormat::current(target));
}

/// Spec: m2-101/7.8#1
#[test]
fn set_on_a_group_or_function_block_asks_for_zero_channels() {
    // §7.8: a Group or Function Block address sets Number Channels Requested to 0x0000.
    for (target, address) in [
        (ProfileTarget::Group, CiDeviceId::Group),
        (ProfileTarget::FunctionBlock, CiDeviceId::FunctionBlock),
    ] {
        let (mut i, _, now) = start();
        let actions = collected(|out| i.set_on(target, profile(1), now, out))
            .map(|((), v)| v)
            .unwrap();
        let [
            Action::Send(CiMessage::ProfileConfiguration(
                profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
                    format: sent,
                    ..
                }),
            )),
        ] = &actions[..]
        else {
            panic!("a Set On");
        };
        assert_eq!(sent.address(), address);
        assert!(sent.channels().is_some_and(ProfileChannels::is_by_address));
    }
}

#[test]
fn set_on_resolves_on_the_enabled_report_of_that_profile_at_that_address() {
    let (mut i, now) = known();
    let target = ProfileTarget::Channel {
        channel: MidiChannel::new(0).unwrap(),
        channels: ProfileChannels::new(2).unwrap(),
    };
    collected(|out| i.set_on(target, profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    let request = ProfileRequest::SetOn {
        address: channel(0),
        profile: profile(1),
    };
    // Another Profile, and the same Profile at another address, are not the answer.
    let actions = collected(|out| i.on_message(&enabled(channel(0), profile(2), 2), now, out));
    assert!(
        actions
            .iter()
            .all(|a| !matches!(a, Action::Event(ProfileEvent::Resolved { .. })))
    );
    let actions = collected(|out| i.on_message(&enabled(channel(1), profile(1), 2), now, out));
    assert!(
        actions
            .iter()
            .all(|a| !matches!(a, Action::Event(ProfileEvent::Resolved { .. })))
    );
    // The Report is.
    let actions = collected(|out| i.on_message(&enabled(channel(0), profile(1), 2), now, out));
    assert!(actions.contains(&Action::Event(ProfileEvent::Resolved {
        request,
        result: Ok(ProfileOutcome::Reported {
            state: ProfileState::Enabled,
            channels: Some(ProfileChannels::new(2).unwrap()),
        }),
    })));
    assert_eq!(i.deadline(), None);
}

/// Spec: m2-102/3.2#1 (Table 13: Level 0x7F is "Highest Possible")
#[test]
fn a_set_on_at_the_highest_level_resolves_on_the_report_of_any_level_of_that_profile() {
    let (mut i, now) = known();
    let target = ProfileTarget::Channel {
        channel: MidiChannel::new(0).unwrap(),
        channels: ProfileChannels::new(2).unwrap(),
    };
    let ProfileId::Standard(base) = profile(1) else {
        panic!("a Standard Defined Profile");
    };
    let asked = ProfileId::Standard(base.at_highest_level());
    let actions = collected(|out| i.set_on(target, asked, now, out))
        .map(|((), v)| v)
        .unwrap();
    let [
        Action::Send(CiMessage::ProfileConfiguration(
            profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
                profile,
                ..
            }),
        )),
    ] = &actions[..]
    else {
        panic!("one Set Profile On");
    };
    assert_eq!(profile.to_bytes(), [0x7E, 1, 0, 1, 0x7F]);
    // Another Profile is not the answer.
    let actions =
        collected(|out| i.on_message(&enabled(channel(0), profile_at(2, 3), 2), now, out));
    assert!(
        actions
            .iter()
            .all(|a| !matches!(a, Action::Event(ProfileEvent::Resolved { .. })))
    );
    // A Level of the asked Profile is.
    let actions =
        collected(|out| i.on_message(&enabled(channel(0), profile_at(1, 2), 2), now, out));
    assert!(actions.iter().any(|a| matches!(
        a,
        Action::Event(ProfileEvent::Resolved {
            result: Ok(ProfileOutcome::Reported {
                state: ProfileState::Enabled,
                ..
            }),
            ..
        })
    )));
}

#[test]
fn set_on_answered_by_a_disabled_report_is_the_peer_unable_to_comply() {
    // M2-102 §2.6: the device replies with a Profile Disabled Report.
    let (mut i, _, now) = start();
    collected(|out| i.set_on(ProfileTarget::Group, profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    let actions =
        collected(|out| i.on_message(&disabled(CiDeviceId::Group, profile(1), 0), now, out));
    assert!(actions.contains(&Action::Event(ProfileEvent::Resolved {
        request: ProfileRequest::SetOn {
            address: CiDeviceId::Group,
            profile: profile(1)
        },
        result: Ok(ProfileOutcome::Reported {
            state: ProfileState::Disabled,
            channels: Some(ProfileChannels::BY_ADDRESS),
        }),
    })));
}

#[test]
fn set_off_resolves_on_the_disabled_report_or_the_enabled_one_if_the_peer_could_not() {
    for (report, state) in [
        (disabled(channel(3), profile(1), 1), ProfileState::Disabled),
        (enabled(channel(3), profile(1), 1), ProfileState::Enabled),
    ] {
        let (mut i, _, now) = start();
        let actions = collected(|out| i.set_off(channel(3), profile(1), now, out))
            .map(|((), v)| v)
            .unwrap();
        let [
            Action::Send(CiMessage::ProfileConfiguration(
                profile_configuration::Message::SetProfileOff(
                    profile_configuration::SetProfileOff {
                        header, profile: p, ..
                    },
                ),
            )),
        ] = &actions[..]
        else {
            panic!("a Set Off");
        };
        assert_eq!((header.device_id, *p), (channel(3), profile(1)));
        let actions = collected(|out| i.on_message(&report, now, out));
        assert!(actions.contains(&Action::Event(ProfileEvent::Resolved {
            request: ProfileRequest::SetOff {
                address: channel(3),
                profile: profile(1)
            },
            result: Ok(ProfileOutcome::Reported {
                state,
                channels: Some(ProfileChannels::new(1).unwrap()),
            }),
        })));
    }
}

#[test]
fn a_report_from_another_muid_does_not_resolve_a_request() {
    let (mut i, _, now) = start();
    collected(|out| i.set_off(channel(0), profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    let other = Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileDisabled(profile_configuration::ProfileDisabled {
            source: Muid::new(OTHER).unwrap(),
            format: ProfileFormat::current(target_at(channel(0), 1)),
            profile: profile(1),
        }),
    ));
    assert!(collected(|out| i.on_message(&other, now, out)).is_empty());
    assert!(i.deadline().is_some());
}

#[test]
fn a_nak_of_a_set_resolves_it_as_refused_whatever_its_status() {
    for status in [
        NakStatus::ProfileNotSupported,
        NakStatus::Busy(TimeoutWait::new(30).unwrap()),
    ] {
        let (mut i, now) = known();
        collected(|out| i.set_on(ProfileTarget::FunctionBlock, profile(1), now, out))
            .map(|((), v)| v)
            .unwrap();
        let actions = collected(|out| {
            i.on_message(
                &nak_with(
                    CiDeviceId::FunctionBlock,
                    SUB_ID2_SET_PROFILE_ON,
                    status,
                    profile(1).to_bytes(),
                ),
                now,
                out,
            )
        });
        let [
            Action::Event(ProfileEvent::Resolved {
                request,
                result: Err(InquiryError::Refused(n)),
            }),
        ] = &actions[..]
        else {
            panic!("refused, got {actions:?}");
        };
        assert_eq!(
            *request,
            ProfileRequest::SetOn {
                address: CiDeviceId::FunctionBlock,
                profile: profile(1)
            }
        );
        assert_eq!(n.status, status);
        assert_eq!(i.deadline(), None);
    }
}

#[test]
fn a_nak_for_another_profile_or_another_message_resolves_nothing() {
    let (mut i, _, now) = start();
    collected(|out| i.set_on(ProfileTarget::Group, profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    // The details name another Profile; the original message is a Set Off; another address.
    for refusal in [
        nak_with(
            CiDeviceId::Group,
            SUB_ID2_SET_PROFILE_ON,
            NakStatus::ProfileNotSupported,
            profile(2).to_bytes(),
        ),
        nak_with(
            CiDeviceId::Group,
            SUB_ID2_SET_PROFILE_OFF,
            NakStatus::ProfileNotSupported,
            profile(1).to_bytes(),
        ),
        nak_with(
            channel(0),
            SUB_ID2_SET_PROFILE_ON,
            NakStatus::ProfileNotSupported,
            profile(1).to_bytes(),
        ),
    ] {
        assert!(collected(|out| i.on_message(&refusal, now, out)).is_empty());
    }
    assert!(i.deadline().is_some());
}

#[test]
fn a_nak_from_another_muid_resolves_nothing() {
    let (mut i, _, now) = start();
    collected(|out| i.set_on(ProfileTarget::Group, profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    let foreign = Decoded::Message(CiMessage::Management(management::Message::Nak(
        management::Nak {
            header: header_from(OTHER, CiDeviceId::Group),
            destination: Muid::new(OURS).unwrap(),
            nak: StatusMessage::new(U7::new(0x22).unwrap(), NakStatus::ProfileNotSupported)
                .details(StatusDetails::profile(profile(1))),
        },
    )));
    assert!(collected(|out| i.on_message(&foreign, now, out)).is_empty());
}

#[test]
fn a_request_with_no_answer_times_out() {
    let (mut i, _, now) = start();
    let later = now + Duration::from_secs(10);
    collected(|out| i.on_message(&reply(CiDeviceId::FunctionBlock, &[], &[]), now, out));
    collected(|out| i.set_on(ProfileTarget::Group, profile(1), later, out))
        .map(|((), v)| v)
        .unwrap();
    assert_eq!(i.deadline(), Some(later + PEER_REPLY_TIMEOUT));
    assert!(collected(|out| i.on_timeout(later, out)).is_empty());
    assert_eq!(
        collected(|out| i.on_timeout(later + PEER_REPLY_TIMEOUT, out)),
        [Action::Event(ProfileEvent::Resolved {
            request: ProfileRequest::SetOn {
                address: CiDeviceId::Group,
                profile: profile(1)
            },
            result: Err(InquiryError::TimedOut),
        })]
    );
}

#[test]
fn the_same_set_cannot_be_asked_twice_at_once() {
    let (mut i, _, now) = start();
    collected(|out| i.set_on(ProfileTarget::Group, profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    assert_eq!(
        collected(|out| i.set_on(ProfileTarget::Group, profile(1), now, out)).map(|((), v)| v),
        Err(ProfileRequestError::AlreadyAsking)
    );
    assert_eq!(
        collected(|out| i.set_off(CiDeviceId::Group, profile(1), now, out)).map(|((), v)| v),
        Err(ProfileRequestError::AlreadyAsking)
    );
    // Another Profile or address is a request of its own.
    assert!(
        collected(|out| i.set_on(ProfileTarget::Group, profile(2), now, out))
            .map(|((), v)| v)
            .is_ok()
    );
    assert!(
        collected(|out| i.set_off(channel(0), profile(1), now, out))
            .map(|((), v)| v)
            .is_ok()
    );
    // And once it ends the same one can be asked again.
    collected(|out| i.on_message(&enabled(CiDeviceId::Group, profile(1), 0), now, out));
    assert!(
        collected(|out| i.set_on(ProfileTarget::Group, profile(1), now, out))
            .map(|((), v)| v)
            .is_ok()
    );
}
