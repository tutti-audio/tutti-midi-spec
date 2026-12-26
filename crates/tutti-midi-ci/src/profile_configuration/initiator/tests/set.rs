use super::*;
use crate::Action;
use crate::header::DeviceId;
use crate::header::Muid;
use crate::management::InquiryError;
use crate::management::StatusDetails;
use crate::management::StatusMessage;
use crate::message;
use crate::message::Decoded;
use crate::nak;
use crate::profile_configuration::id;
use crate::profile_configuration::initiator::Event;
use crate::profile_configuration::initiator::Reply;
use crate::profile_configuration::initiator::Request;
use crate::profile_configuration::initiator::RequestError;
use crate::timeout;
use crate::{management, profile_configuration};
use std::time::Duration;

/// Spec: m2-101/7.8#1
#[test]
fn set_on_a_channel_sends_the_request_with_its_channel_count() {
    let (mut i, _, now) = start();
    let target = profile_configuration::Destination::Channel {
        channel: MidiChannel::new(6).unwrap(),
        channels: profile_configuration::NumberOfChannels::new(7).unwrap(),
    };
    let actions = collected(|out| i.set_profile_on(target, profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    let [
        Action::Send(message::Message::ProfileConfiguration(
            profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
                header,
                destination,
                channels: sent,
                profile: p,
            }),
        )),
    ] = &actions[..]
    else {
        panic!("a Set On, got {actions:?}");
    };
    assert_eq!(
        (header.source, *destination, *p),
        (
            Muid::new(OURS).unwrap(),
            Muid::new(PEER).unwrap(),
            profile(1)
        )
    );
    assert_eq!(
        (header.device_id, *sent),
        (target.address(), Some(target.channels()))
    );
}

/// Spec: m2-101/7.8#1, m2-102/2.3.3#1
#[test]
fn set_on_a_group_or_function_block_asks_for_zero_channels() {
    // §7.8: a Group or Function Block address sets Number Channels Requested to 0x0000.
    for (target, address) in [
        (profile_configuration::Destination::Group, DeviceId::Group),
        (
            profile_configuration::Destination::FunctionBlock,
            DeviceId::FunctionBlock,
        ),
    ] {
        let (mut i, _, now) = start();
        let actions = collected(|out| i.set_profile_on(target, profile(1), now, out))
            .map(|((), v)| v)
            .unwrap();
        let [
            Action::Send(message::Message::ProfileConfiguration(
                profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
                    header,
                    channels,
                    ..
                }),
            )),
        ] = &actions[..]
        else {
            panic!("a Set On");
        };
        assert_eq!(header.device_id, address);
        assert!(channels.is_some_and(profile_configuration::NumberOfChannels::is_by_address));
    }
}

#[test]
fn set_on_resolves_on_the_enabled_report_of_that_profile_at_that_address() {
    let (mut i, now) = initiator_with_profiles();
    let target = profile_configuration::Destination::Channel {
        channel: MidiChannel::new(0).unwrap(),
        channels: profile_configuration::NumberOfChannels::new(2).unwrap(),
    };
    collected(|out| i.set_profile_on(target, profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    let request = Request::SetProfileOn {
        destination: target,
        profile: profile(1),
    };
    // Another Profile, and the same Profile at another address, are not the answer.
    let actions = collected(|out| i.on_message(&enabled(channel(0), profile(2), 2), now, out));
    assert!(
        actions
            .iter()
            .all(|a| !matches!(a, Action::Event(Event::Resolved { .. })))
    );
    let actions = collected(|out| i.on_message(&enabled(channel(1), profile(1), 2), now, out));
    assert!(
        actions
            .iter()
            .all(|a| !matches!(a, Action::Event(Event::Resolved { .. })))
    );
    // The Report is.
    let actions = collected(|out| i.on_message(&enabled(channel(0), profile(1), 2), now, out));
    assert!(actions.contains(&Action::Event(Event::Resolved {
        request,
        result: Ok(Reply::Report {
            state: profile_configuration::State::Enabled,
            channels: Some(profile_configuration::NumberOfChannels::new(2).unwrap()),
        }),
    })));
    assert_eq!(i.deadline(), None);
}

/// Table 13: Level 0x7F is "Highest Possible".
///
/// Spec: m2-102/3.2#1
#[test]
fn a_set_on_at_the_highest_level_resolves_on_the_report_of_any_level_of_that_profile() {
    let (mut i, now) = initiator_with_profiles();
    let target = profile_configuration::Destination::Channel {
        channel: MidiChannel::new(0).unwrap(),
        channels: profile_configuration::NumberOfChannels::new(2).unwrap(),
    };
    let id::Id::Standard(base) = profile(1) else {
        panic!("a Standard Defined Profile");
    };
    let requested = id::Id::Standard(base.with_highest_possible_level());
    let actions = collected(|out| i.set_profile_on(target, requested, now, out))
        .map(|((), v)| v)
        .unwrap();
    let [
        Action::Send(message::Message::ProfileConfiguration(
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
            .all(|a| !matches!(a, Action::Event(Event::Resolved { .. })))
    );
    // A Level of the requested Profile is.
    let actions =
        collected(|out| i.on_message(&enabled(channel(0), profile_at(1, 2), 2), now, out));
    assert!(actions.iter().any(|a| matches!(
        a,
        Action::Event(Event::Resolved {
            result: Ok(Reply::Report {
                state: profile_configuration::State::Enabled,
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
    collected(|out| {
        i.set_profile_on(
            profile_configuration::Destination::Group,
            profile(1),
            now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    let actions =
        collected(|out| i.on_message(&disabled(DeviceId::Group, profile(1), 0), now, out));
    assert!(actions.contains(&Action::Event(Event::Resolved {
        request: Request::SetProfileOn {
            destination: profile_configuration::Destination::Group,
            profile: profile(1)
        },
        result: Ok(Reply::Report {
            state: profile_configuration::State::Disabled,
            channels: Some(profile_configuration::NumberOfChannels::BY_ADDRESS),
        }),
    })));
}

#[test]
fn set_off_resolves_on_the_disabled_report_or_the_enabled_one_if_the_peer_could_not() {
    for (report, state) in [
        (
            disabled(channel(3), profile(1), 1),
            profile_configuration::State::Disabled,
        ),
        (
            enabled(channel(3), profile(1), 1),
            profile_configuration::State::Enabled,
        ),
    ] {
        let (mut i, _, now) = start();
        let actions = collected(|out| i.set_profile_off(channel(3), profile(1), now, out))
            .map(|((), v)| v)
            .unwrap();
        let [
            Action::Send(message::Message::ProfileConfiguration(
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
        assert!(actions.contains(&Action::Event(Event::Resolved {
            request: Request::SetProfileOff {
                device_id: channel(3),
                profile: profile(1)
            },
            result: Ok(Reply::Report {
                state,
                channels: Some(profile_configuration::NumberOfChannels::new(1).unwrap()),
            }),
        })));
    }
}

#[test]
fn a_report_from_another_muid_does_not_resolve_a_request() {
    let (mut i, _, now) = start();
    collected(|out| i.set_profile_off(channel(0), profile(1), now, out))
        .map(|((), v)| v)
        .unwrap();
    let other = Decoded::Message(message::Message::ProfileConfiguration(
        profile_configuration::Message::DisabledReport(profile_configuration::DisabledReport {
            header: header_from(OTHER, (target_at(channel(0), 1)).address()),
            channels: Some((target_at(channel(0), 1)).channels()),
            profile: profile(1),
        }),
    ));
    assert!(collected(|out| i.on_message(&other, now, out)).is_empty());
    assert!(i.deadline().is_some());
}

/// Spec: m2-101/5.11.2#1
#[test]
fn a_nak_of_a_set_resolves_it_as_refused_whatever_its_status() {
    for status in [
        nak::Status::ProfileNotSupported,
        nak::Status::Busy(timeout::Wait::new(30).unwrap()),
    ] {
        let (mut i, now) = initiator_with_profiles();
        collected(|out| {
            i.set_profile_on(
                profile_configuration::Destination::FunctionBlock,
                profile(1),
                now,
                out,
            )
        })
        .map(|((), v)| v)
        .unwrap();
        let actions = collected(|out| {
            i.on_message(
                &nak_with(
                    DeviceId::FunctionBlock,
                    profile_configuration::SetProfileOn::SUB_ID_2,
                    status,
                    profile(1).to_bytes(),
                ),
                now,
                out,
            )
        });
        let [
            Action::Event(Event::Resolved {
                request,
                result: Err(InquiryError::Nak(n)),
            }),
        ] = &actions[..]
        else {
            panic!("refused, got {actions:?}");
        };
        assert_eq!(
            *request,
            Request::SetProfileOn {
                destination: profile_configuration::Destination::FunctionBlock,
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
    collected(|out| {
        i.set_profile_on(
            profile_configuration::Destination::Group,
            profile(1),
            now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    // The details name another Profile; the original message is a Set Off; another address.
    for refusal in [
        nak_with(
            DeviceId::Group,
            profile_configuration::SetProfileOn::SUB_ID_2,
            nak::Status::ProfileNotSupported,
            profile(2).to_bytes(),
        ),
        nak_with(
            DeviceId::Group,
            profile_configuration::SetProfileOff::SUB_ID_2,
            nak::Status::ProfileNotSupported,
            profile(1).to_bytes(),
        ),
        nak_with(
            channel(0),
            profile_configuration::SetProfileOn::SUB_ID_2,
            nak::Status::ProfileNotSupported,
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
    collected(|out| {
        i.set_profile_on(
            profile_configuration::Destination::Group,
            profile(1),
            now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    let foreign = Decoded::Message(message::Message::Management(management::Message::Nak(
        management::Nak {
            header: header_from(OTHER, DeviceId::Group),
            destination: Muid::new(OURS).unwrap(),
            nak: StatusMessage::new(U7::new(0x22).unwrap(), nak::Status::ProfileNotSupported)
                .details(StatusDetails::profile(profile(1))),
        },
    )));
    assert!(collected(|out| i.on_message(&foreign, now, out)).is_empty());
}

#[test]
fn a_request_with_no_answer_times_out() {
    let (mut i, _, now) = start();
    let later = now + Duration::from_secs(10);
    collected(|out| i.on_message(&reply(DeviceId::FunctionBlock, &[], &[]), now, out));
    collected(|out| {
        i.set_profile_on(
            profile_configuration::Destination::Group,
            profile(1),
            later,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    assert_eq!(i.deadline(), Some(later + REPLY_TIMEOUT));
    assert!(collected(|out| i.on_timeout(later, out)).is_empty());
    assert_eq!(
        collected(|out| i.on_timeout(later + REPLY_TIMEOUT, out)),
        [Action::Event(Event::Resolved {
            request: Request::SetProfileOn {
                destination: profile_configuration::Destination::Group,
                profile: profile(1)
            },
            result: Err(InquiryError::Timeout),
        })]
    );
}

#[test]
fn the_same_set_cannot_be_asked_twice_at_once() {
    let (mut i, _, now) = start();
    collected(|out| {
        i.set_profile_on(
            profile_configuration::Destination::Group,
            profile(1),
            now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    assert_eq!(
        collected(|out| i.set_profile_on(
            profile_configuration::Destination::Group,
            profile(1),
            now,
            out
        ))
        .map(|((), v)| v),
        Err(RequestError::AlreadyPending)
    );
    assert_eq!(
        collected(|out| i.set_profile_off(DeviceId::Group, profile(1), now, out)).map(|((), v)| v),
        Err(RequestError::AlreadyPending)
    );
    // Another Profile or address is a request of its own.
    assert!(
        collected(|out| i.set_profile_on(
            profile_configuration::Destination::Group,
            profile(2),
            now,
            out
        ))
        .map(|((), v)| v)
        .is_ok()
    );
    assert!(
        collected(|out| i.set_profile_off(channel(0), profile(1), now, out))
            .map(|((), v)| v)
            .is_ok()
    );
    // And once it ends the same one can be requested again.
    collected(|out| i.on_message(&enabled(DeviceId::Group, profile(1), 0), now, out));
    assert!(
        collected(|out| i.set_profile_on(
            profile_configuration::Destination::Group,
            profile(1),
            now,
            out
        ))
        .map(|((), v)| v)
        .is_ok()
    );
}
