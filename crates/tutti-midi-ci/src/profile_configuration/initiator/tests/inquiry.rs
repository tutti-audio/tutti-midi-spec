use super::*;
use crate::Action;
use crate::header::DeviceId;
use crate::header::Muid;
use crate::management::InquiryError;
use crate::management::StatusMessage;
use crate::message;
use crate::message::Decoded;
use crate::nak;
use crate::profile_configuration::details::InquiryTarget;
use crate::profile_configuration::initiator::{Event, RequestError};
use crate::{management, profile_configuration};
use std::time::Duration;
use tutti_ump::Instant;
use tutti_ump::function_block::MidiCiVersion;

/// Spec: m2-101/7.2#1, m2-101/2.2#2, m2-101/2.2#4, m2-101/4.2#1
#[test]
fn it_starts_with_a_profile_inquiry_to_the_function_block_from_us_to_the_peer() {
    // M2-102 §2.4: an Inquiry to 0x7F asks for every Profile.
    let (initiator, actions, now) = start();
    let [
        Action::Send(message::Message::ProfileConfiguration(
            profile_configuration::Message::Inquiry(profile_configuration::Inquiry {
                header,
                destination,
            }),
        )),
    ] = &actions[..]
    else {
        panic!("one Inquiry, got {actions:?}");
    };
    assert_eq!(header.device_id, DeviceId::FunctionBlock);
    assert_eq!(header.source, Muid::new(OURS).unwrap());
    assert_eq!(*destination, Muid::new(PEER).unwrap());
    assert_eq!(initiator.deadline(), Some(now + REPLY_TIMEOUT));
    assert!(!initiator.has_reply_to_profile_inquiry());
}

#[test]
fn the_set_is_complete_at_the_final_reply_on_7f_and_not_before() {
    // M2-102 §2.4: Channels first, then Groups, then a final reply on address 0x7F.
    let (mut i, _, _) = start();
    assert!(
        collected(|out| i.on_message(
            &reply(channel(0), &[profile(1)], &[]),
            Instant::from_micros(0),
            out
        ))
        .is_empty()
    );
    assert!(
        collected(|out| i.on_message(
            &reply(DeviceId::Group, &[], &[profile(2)]),
            Instant::from_micros(0),
            out
        ))
        .is_empty()
    );
    assert!(!i.has_reply_to_profile_inquiry());
    let actions = collected(|out| {
        i.on_message(
            &reply(DeviceId::FunctionBlock, &[profile(3)], &[]),
            Instant::from_micros(0),
            out,
        )
    });
    assert_eq!(actions, [Action::Event(Event::Inquiry(Ok(())))]);
    assert!(i.has_reply_to_profile_inquiry());
    assert_eq!(i.deadline(), None);
    assert_eq!(
        i.table().addresses().collect::<Vec<_>>(),
        [channel(0), DeviceId::Group, DeviceId::FunctionBlock]
    );
}

/// Spec: m2-101/7.3#2, m2-102/2.1#1, m2-102/2.4#2
#[test]
fn the_enabled_list_is_enabled_and_the_disabled_list_disabled() {
    let (mut i, _, _) = start();
    collected(|out| {
        i.on_message(
            &reply(channel(4), &[profile(1)], &[profile(2)]),
            Instant::from_micros(0),
            out,
        )
    });
    assert_eq!(
        state(&i, channel(4), profile(1)),
        Some(profile_configuration::State::Enabled)
    );
    assert_eq!(
        state(&i, channel(4), profile(2)),
        Some(profile_configuration::State::Disabled)
    );
    assert_eq!(state(&i, channel(5), profile(1)), None);
    // A Reply carries no Channel count.
    assert_eq!(
        i.table().get(channel(4), profile(1)).unwrap().channels(),
        None
    );
}

#[test]
fn a_final_reply_with_no_profiles_ends_the_inquiry_and_prunes_the_silent_addresses() {
    // M2-102 §2.4: the empty 0x7F reply shows that no further replies will
    // follow, so an address that did not reply this round has no Profiles now.
    let (mut i, _, now) = start();
    collected(|out| i.on_message(&reply(channel(0), &[profile(1)], &[]), now, out));
    collected(|out| i.on_message(&reply(DeviceId::FunctionBlock, &[], &[]), now, out));
    assert!(i.has_reply_to_profile_inquiry());
    assert_eq!(i.table().addresses().count(), 1);
    // A second inquiry: channel 0 is not heard again, so the final Reply drops it.
    let later = now + Duration::from_secs(60);
    collected(|out| i.inquire_profiles(later, out));
    assert!(
        i.table().get(channel(0), profile(1)).is_some(),
        "kept until the final Reply"
    );
    assert!(
        !i.has_reply_to_profile_inquiry(),
        "the table is partly replaced while an inquiry waits"
    );
    collected(|out| i.on_message(&reply(DeviceId::FunctionBlock, &[], &[]), now, out));
    assert!(i.table().is_empty());
}

#[test]
fn a_reply_replaces_its_address_whole() {
    let (mut i, _, now) = start();
    collected(|out| i.on_message(&reply(channel(0), &[profile(1)], &[profile(2)]), now, out));
    collected(|out| i.inquire_profiles(now, out));
    collected(|out| i.on_message(&reply(channel(0), &[], &[profile(3)]), now, out));
    assert_eq!(state(&i, channel(0), profile(1)), None);
    assert_eq!(state(&i, channel(0), profile(2)), None);
    assert_eq!(
        state(&i, channel(0), profile(3)),
        Some(profile_configuration::State::Disabled)
    );
}

#[test]
fn a_reply_from_another_muid_or_to_another_muid_is_not_ours() {
    let (mut i, _, _) = start();
    assert!(
        collected(|out| i.on_message(
            &reply_from(OTHER, OURS, DeviceId::FunctionBlock, &[profile(1)], &[]),
            Instant::from_micros(0),
            out
        ))
        .is_empty()
    );
    assert!(
        collected(|out| i.on_message(
            &reply_from(PEER, OTHER, DeviceId::FunctionBlock, &[profile(1)], &[]),
            Instant::from_micros(0),
            out
        ))
        .is_empty()
    );
    assert!(!i.has_reply_to_profile_inquiry());
    assert!(i.table().is_empty());
}

#[test]
fn a_reply_when_no_inquiry_is_waiting_changes_nothing() {
    let (mut i, _, _) = start();
    collected(|out| {
        i.on_message(
            &reply(DeviceId::FunctionBlock, &[], &[]),
            Instant::from_micros(0),
            out,
        )
    });
    let actions = collected(|out| {
        i.on_message(
            &reply(channel(0), &[profile(1)], &[]),
            Instant::from_micros(0),
            out,
        )
    });
    assert!(actions.is_empty());
    assert!(i.table().is_empty());
}

#[test]
fn an_inquiry_that_is_never_finished_times_out_and_keeps_what_it_heard() {
    let (mut i, _, now) = start();
    collected(|out| i.on_message(&reply(channel(0), &[profile(1)], &[]), now, out));
    assert!(
        collected(|out| i.on_timeout(now + REPLY_TIMEOUT - Duration::from_millis(1), out))
            .is_empty()
    );
    assert_eq!(
        collected(|out| i.on_timeout(now + REPLY_TIMEOUT, out)),
        [Action::Event(Event::Inquiry(Err(InquiryError::Timeout)))]
    );
    assert!(!i.has_reply_to_profile_inquiry());
    assert_eq!(
        state(&i, channel(0), profile(1)),
        Some(profile_configuration::State::Enabled)
    );
    assert_eq!(i.deadline(), None);
}

#[test]
fn a_nak_of_the_inquiry_ends_it() {
    let (mut i, _, _) = start();
    let refusal = Decoded::Message(message::Message::Management(management::Message::Nak(
        management::Nak {
            header: header_from(PEER, DeviceId::FunctionBlock),
            destination: Muid::new(OURS).unwrap(),
            nak: StatusMessage::new(U7::new(0x20).unwrap(), nak::Status::MessageNotSupported),
        },
    )));
    let actions = collected(|out| i.on_message(&refusal, Instant::from_micros(0), out));
    assert!(
        matches!(&actions[..], [Action::Event(Event::Inquiry(Err(InquiryError::Nak(n))) )] if n.status == nak::Status::MessageNotSupported)
    );
    assert_eq!(i.deadline(), None);
    assert!(!i.has_reply_to_profile_inquiry());
}

/// M2-101 §5.3: a message of version 2 is not sent to a version 1 device.
///
/// Spec: m2-101/5.3#2
#[test]
fn profile_details_are_not_asked_of_a_version_1_peer() {
    let (mut i, _, now) = start();
    let version_1 = MidiCiVersion::new(1).unwrap();
    let mut replied = reply(DeviceId::FunctionBlock, &[profile(1)], &[]);
    if let Decoded::Message(message::Message::ProfileConfiguration(
        profile_configuration::Message::Reply(reply),
    )) = &mut replied
    {
        reply.header.message_format_version = version_1;
    }
    collected(|out| i.on_message(&replied, now, out));
    let mut out = Vec::new();
    let refused = i.inquire_profile_details(
        channel(0),
        profile(1),
        InquiryTarget::NUMBER_OF_CHANNELS,
        now,
        &mut out,
    );
    assert_eq!(
        refused,
        Err(RequestError::PeerTooOld { version: version_1 })
    );
    i.inquire_number_of_channels(now, &mut out);
    assert!(out.is_empty());
}
