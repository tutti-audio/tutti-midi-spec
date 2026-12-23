use super::*;
use crate::Action;
use crate::ack;
use crate::device::Device;
use crate::discovery::ReceivableMaximumSysExMessageSize;
use crate::header::DeviceId;
use crate::header::Muid;
use crate::management;
use crate::management::InquiryError;
use crate::management::StatusDetails;
use crate::management::StatusMessage;
use crate::message;
use crate::message::Decoded;
use crate::profile_configuration::details::InquiryTarget;
use crate::profile_configuration::initiator::Event;
use crate::profile_configuration::initiator::Initiator;
use crate::profile_configuration::initiator::Reply;
use crate::testing::MAX_PEERS;
use crate::timeout;
use std::time::Duration;
use tutti_ump::Instant;

// §5.10, Table 14: Timeout Wait, Status Data in multiples of 100 ms, added to
// the time left (M2-103 §12.2.1).
#[test]
fn a_timeout_wait_adds_its_time_to_a_sets_deadline() {
    let (mut i, now) = initiator_with_profiles();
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
    // 50 x 100 ms = 5 s, added to the 3 s the set had.
    assert!(
        collected(|out| i.on_message(
            &wait_with(
                DeviceId::Group,
                profile_configuration::SetProfileOn::SUB_ID_2,
                50,
                profile(1).to_bytes()
            ),
            now,
            out
        ))
        .is_empty()
    );
    assert_eq!(
        i.deadline(),
        Some(now + REPLY_TIMEOUT + Duration::from_secs(5))
    );
    // Not timed out at 3 s, nor at 4 s, and the Report still resolves it.
    assert!(collected(|out| i.on_timeout(now + REPLY_TIMEOUT, out)).is_empty());
    let at_4s = now + Duration::from_secs(4);
    assert!(collected(|out| i.on_timeout(at_4s, out)).is_empty());
    let actions = collected(|out| i.on_message(&enabled(DeviceId::Group, profile(1), 0), now, out));
    assert!(matches!(
        actions.last(),
        Some(Action::Event(Event::Resolved {
            result: Ok(Reply::Report { .. }),
            ..
        }))
    ));
}

#[test]
fn a_timeout_wait_that_is_not_for_the_set_extends_nothing() {
    let (mut i, now) = initiator_with_profiles();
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
    let before = i.deadline();
    for ack in [
        // Another Profile, another address, another message, another source, another destination.
        wait_with(
            DeviceId::Group,
            profile_configuration::SetProfileOn::SUB_ID_2,
            100,
            profile(2).to_bytes(),
        ),
        wait_with(
            channel(0),
            profile_configuration::SetProfileOn::SUB_ID_2,
            100,
            profile(1).to_bytes(),
        ),
        wait_with(
            DeviceId::Group,
            profile_configuration::SetProfileOff::SUB_ID_2,
            100,
            profile(1).to_bytes(),
        ),
        Decoded::Message(message::Message::Management(management::Message::Ack(
            management::Ack {
                header: header_from(OTHER, DeviceId::Group),
                destination: Muid::new(OURS).unwrap(),
                ack: StatusMessage::new(
                    U7::new(0x22).unwrap(),
                    ack::Status::TimeoutWait(timeout::Wait::new(100).unwrap()),
                )
                .details(StatusDetails::profile(profile(1))),
            },
        ))),
        Decoded::Message(message::Message::Management(management::Message::Ack(
            management::Ack {
                header: header_from(PEER, DeviceId::Group),
                destination: Muid::new(OTHER).unwrap(),
                ack: StatusMessage::new(
                    U7::new(0x22).unwrap(),
                    ack::Status::TimeoutWait(timeout::Wait::new(100).unwrap()),
                )
                .details(StatusDetails::profile(profile(1))),
            },
        ))),
    ] {
        assert!(collected(|out| i.on_message(&ack, now, out)).is_empty());
        assert_eq!(i.deadline(), before);
    }
}

#[test]
fn a_zero_wait_changes_nothing_and_each_wait_adds_its_own() {
    // Table 14: the time to wait is 0 to 12.7 seconds, added to the time left
    // (M2-103 §12.2.1): more time, never less.
    let (mut i, now) = initiator_with_profiles();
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
    let before = i.deadline().unwrap();
    collected(|out| {
        i.on_message(
            &wait_with(
                DeviceId::Group,
                profile_configuration::SetProfileOn::SUB_ID_2,
                0,
                profile(1).to_bytes(),
            ),
            now,
            out,
        )
    });
    assert_eq!(i.deadline(), Some(before));
    for _ in 0..2 {
        collected(|out| {
            i.on_message(
                &wait_with(
                    DeviceId::Group,
                    profile_configuration::SetProfileOn::SUB_ID_2,
                    5,
                    profile(1).to_bytes(),
                ),
                now,
                out,
            )
        });
    }
    assert_eq!(i.deadline(), Some(before + Duration::from_secs(1)));
}

#[test]
fn a_success_ack_does_not_end_a_set() {
    // The answer to a Set is the Report (§7.10, M2-102 §2.6), not an ACK 0x00.
    let (mut i, now) = initiator_with_profiles();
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
    let ack = Decoded::Message(message::Message::Management(management::Message::Ack(
        management::Ack {
            header: header_from(PEER, DeviceId::Group),
            destination: Muid::new(OURS).unwrap(),
            ack: StatusMessage::new(U7::new(0x22).unwrap(), ack::Status::Ack)
                .details(StatusDetails::profile(profile(1))),
        },
    )));
    assert!(collected(|out| i.on_message(&ack, now, out)).is_empty());
    assert_eq!(i.deadline(), Some(now + REPLY_TIMEOUT));
}

#[test]
fn a_timeout_wait_for_nothing_in_flight_is_ignored() {
    let (mut i, _) = initiator_with_profiles();
    assert!(
        collected(|out| i.on_message(
            &wait_with(
                DeviceId::Group,
                profile_configuration::SetProfileOn::SUB_ID_2,
                50,
                profile(1).to_bytes()
            ),
            Instant::from_micros(0),
            out
        ))
        .is_empty()
    );
    assert!(
        collected(|out| i.on_message(
            &wait(
                DeviceId::FunctionBlock,
                profile_configuration::Inquiry::SUB_ID_2,
                50
            ),
            Instant::from_micros(0),
            out
        ))
        .is_empty()
    );
    assert_eq!(i.deadline(), None);
}

#[test]
fn a_timeout_wait_extends_a_details_request() {
    let (mut i, now) = initiator_with_profiles();
    let target = InquiryTarget::NUMBER_OF_CHANNELS;
    collected(|out| i.inquire_profile_details(channel(2), profile(1), target, now, out))
        .map(|((), v)| v)
        .unwrap();
    collected(|out| {
        i.on_message(
            &wait_with(
                channel(2),
                profile_configuration::DetailsInquiry::SUB_ID_2,
                100,
                profile(1).to_bytes(),
            ),
            now,
            out,
        )
    });
    assert_eq!(
        i.deadline(),
        Some(now + REPLY_TIMEOUT + Duration::from_secs(10))
    );
}

#[test]
fn an_inquiry_with_a_timeout_wait_outlives_the_profile_timeout() {
    let (mut i, _, now) = start();
    collected(|out| {
        i.on_message(
            &wait(
                DeviceId::FunctionBlock,
                profile_configuration::Inquiry::SUB_ID_2,
                100,
            ),
            now,
            out,
        )
    });
    assert!(collected(|out| i.on_timeout(now + REPLY_TIMEOUT, out)).is_empty());
    assert!(collected(|out| i.on_timeout(now + Duration::from_secs(9), out)).is_empty());
    // The set still completes at the final Reply, and a wait past the end is the timeout.
    let actions =
        collected(|out| i.on_message(&reply(DeviceId::FunctionBlock, &[], &[]), now, out));
    assert_eq!(actions, [Action::Event(Event::Inquiry(Ok(())))]);
    let (mut i, _, now) = start();
    collected(|out| {
        i.on_message(
            &wait(
                DeviceId::FunctionBlock,
                profile_configuration::Inquiry::SUB_ID_2,
                100,
            ),
            now,
            out,
        )
    });
    assert!(
        collected(|out| i.on_timeout(
            now + REPLY_TIMEOUT + Duration::from_secs(10) - Duration::from_micros(1),
            out
        ))
        .is_empty()
    );
    assert_eq!(
        collected(|out| i.on_timeout(now + REPLY_TIMEOUT + Duration::from_secs(10), out)),
        [Action::Event(Event::Inquiry(Err(InquiryError::Timeout)))]
    );
}

// The crate's own Responder (`Device`) has no Profiles: an Initiator's inquiry of it
// completes at the final Reply on 0x7F with nothing in the table (§7.13, M2-102 §2.4).
#[test]
fn an_inquiry_of_tuttis_own_responder_completes_with_an_empty_table() {
    let now = Instant::from_micros(0);
    let identity = tutti_midi_testing::device_identity_one_byte_manufacturer();
    let mut device = Device::builder(
        identity,
        ReceivableMaximumSysExMessageSize::new(512).unwrap(),
        MAX_PEERS,
    )
    .start(|| 0x0200_0002, now, &mut Vec::new());
    assert_eq!(device.muid(), Muid::new(PEER).unwrap());
    let mut to_device = Vec::new();
    let mut initiator = Initiator::new(
        Muid::new(OURS).unwrap(),
        device.muid(),
        REPLY_TIMEOUT,
        now,
        &mut to_device,
    );

    let mut events = Vec::new();
    for _ in 0..4 {
        if to_device.is_empty() {
            break;
        }
        let mut to_initiator = Vec::new();
        for action in to_device.drain(..) {
            let Action::Send(message) = action else {
                panic!("only sends, got {action:?}");
            };
            // Across the wire: encode, decode.
            for reply in collected(|out| {
                device.on_message(
                    &message::Message::decode(payload(message.encode().as_bytes())),
                    now,
                    out,
                )
            }) {
                if let Action::Send(reply) = reply {
                    to_initiator.push(reply);
                }
            }
        }
        for message in to_initiator {
            events.extend(collected(|out| {
                initiator.on_message(
                    &message::Message::decode(payload(message.encode().as_bytes())),
                    now,
                    out,
                )
            }));
        }
    }
    assert_eq!(events, [Action::Event(Event::Inquiry(Ok(())))]);
    assert!(initiator.has_reply_to_profile_inquiry());
    assert!(initiator.table().is_empty());
    assert_eq!(initiator.deadline(), None);
}
