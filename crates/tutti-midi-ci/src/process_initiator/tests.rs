use crate::Action;
use crate::header::DeviceId;
use crate::header::Header;
use crate::process_inquiry;
use crate::property_exchange::Party;
use std::time::Duration;
use tutti_midi_testing::collected;
use web_time::Instant;

use tutti_midi1::MidiChannel;

use super::super::testing::{OTHER, OURS, PEER, header_from, nak, sent, wait};
use super::super::*;

fn start() -> (ProcessInitiator, Vec<Action<ProcessEvent>>, Instant) {
    let now = Instant::now();
    let mut actions = Vec::new();
    let initiator = ProcessInitiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        now,
        &mut actions,
    );
    (initiator, actions, now)
}

fn features_reply(features: ProcessFeatures) -> Decoded {
    Decoded::Message(message::Message::ProcessInquiry(
        process_inquiry::Message::CapabilitiesReply(process_inquiry::CapabilitiesReply {
            header: Header::new(Muid::new(PEER).unwrap()),
            destination: Muid::new(OURS).unwrap(),
            features,
        }),
    ))
}

fn begin(scope: ReportScope) -> Decoded {
    Decoded::Message(message::Message::ProcessInquiry(
        process_inquiry::Message::MessageReportReply(process_inquiry::MessageReportReply {
            header: Header {
                device_id: scope.address(),
                ..Header::new(Muid::new(PEER).unwrap())
            },
            destination: Muid::new(OURS).unwrap(),
            scope,
        }),
    ))
}

fn end(address: DeviceId) -> Decoded {
    Decoded::Message(message::Message::ProcessInquiry(
        process_inquiry::Message::MessageReportEnd(process_inquiry::MessageReportEnd {
            header: header_from(PEER, address),
            destination: Muid::new(OURS).unwrap(),
        }),
    ))
}

/// Every kind of message the address may be asked for.
fn everything(address: DeviceId) -> ReportScope {
    let system = if address == DeviceId::FunctionBlock {
        SystemMessages::all()
    } else {
        SystemMessages::empty()
    };
    ReportScope::from_wire(
        address,
        system.bits(),
        ChannelControllers::all().bits(),
        NoteData::all().bits(),
    )
    .unwrap()
}

fn function_block() -> ReportRequest {
    ReportRequest::new(DataControl::Full, everything(DeviceId::FunctionBlock))
}

/// An Initiator whose capabilities are known, and so nothing waits.
fn known(features: ProcessFeatures) -> (ProcessInitiator, Instant) {
    let (mut initiator, _, now) = start();
    collected(|out| initiator.on_message(&features_reply(features), now, out));
    assert_eq!(initiator.deadline(), None);
    (initiator, now)
}

/// Spec: m2-101/9.2#1
#[test]
fn it_starts_with_a_capabilities_inquiry_to_the_peer_on_the_function_block() {
    // §9.2: the Destination is the Function Block, never a Channel.
    let (initiator, actions, now) = start();
    let [
        inquiry @ message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
            process_inquiry::CapabilitiesInquiry { destination, .. },
        )),
    ] = sent(&actions)[..]
    else {
        panic!("one inquiry, got {actions:?}");
    };
    let header = inquiry.header();
    assert_eq!(header.device_id, DeviceId::FunctionBlock);
    assert_eq!(header.source, Muid::new(OURS).unwrap());
    assert_eq!(*destination, Muid::new(PEER).unwrap());
    assert_eq!(initiator.peer(), Muid::new(PEER).unwrap());
    assert_eq!(initiator.features(), None);
    assert_eq!(initiator.deadline(), Some(now + PEER_REPLY_TIMEOUT));
}

#[test]
fn the_reply_gives_the_features_and_ends_the_wait() {
    let (mut initiator, _, now) = start();
    let actions = collected(|out| {
        initiator.on_message(
            &features_reply(ProcessFeatures::MIDI_MESSAGE_REPORT),
            now,
            out,
        )
    });
    assert_eq!(
        actions,
        [Action::Event(ProcessEvent::Capabilities(Ok(
            ProcessFeatures::MIDI_MESSAGE_REPORT
        )))]
    );
    assert_eq!(
        initiator.features(),
        Some(ProcessFeatures::MIDI_MESSAGE_REPORT)
    );
    assert_eq!(initiator.deadline(), None);
    // A second reply, for no inquiry, changes nothing.
    assert!(
        collected(|out| initiator.on_message(&features_reply(ProcessFeatures::empty()), now, out))
            .is_empty()
    );
    assert_eq!(
        initiator.features(),
        Some(ProcessFeatures::MIDI_MESSAGE_REPORT)
    );
}

#[test]
fn a_silent_peer_times_out_the_capabilities_after_the_process_timeout() {
    let (mut initiator, _, now) = start();
    assert_eq!(PEER_REPLY_TIMEOUT, Duration::from_secs(3));
    let early = now + PEER_REPLY_TIMEOUT - Duration::from_millis(1);
    assert!(collected(|out| initiator.on_timeout(early, out)).is_empty());
    assert_eq!(initiator.deadline(), Some(now + PEER_REPLY_TIMEOUT));
    assert_eq!(
        collected(|out| initiator.on_timeout(now + PEER_REPLY_TIMEOUT, out)),
        [Action::Event(ProcessEvent::Capabilities(Err(
            InquiryError::TimedOut
        )))]
    );
    assert_eq!(initiator.deadline(), None);
}

#[test]
fn a_nak_of_the_capabilities_inquiry_ends_it_as_refused() {
    let (mut initiator, _, now) = start();
    let refusal = nak(
        DeviceId::FunctionBlock,
        SUB_ID2_PROCESS_CAPABILITIES_INQUIRY,
        NakStatus::MessageNotSupported,
    );
    let actions = collected(|out| initiator.on_message(&refusal, now, out));
    let [Action::Event(ProcessEvent::Capabilities(Err(InquiryError::Refused(nak))))] = &actions[..]
    else {
        panic!("a refusal, got {actions:?}");
    };
    assert_eq!(nak.status, NakStatus::MessageNotSupported);
    assert_eq!(initiator.deadline(), None);
}

#[test]
fn a_report_is_one_inquiry_a_reply_and_an_end_on_the_inquirys_device_id() {
    // §9.4 stages 1, 2 and 4.
    for address in [
        DeviceId::FunctionBlock,
        DeviceId::Group,
        DeviceId::Channel(MidiChannel::new(6).unwrap()),
    ] {
        let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
        let request = ReportRequest::new(DataControl::NonDefault, everything(address));
        let actions = collected(|out| initiator.report(request, now, out))
            .map(|((), v)| v)
            .unwrap();
        let [
            inquiry @ message::Message::ProcessInquiry(
                process_inquiry::Message::MessageReportInquiry(
                    process_inquiry::MessageReportInquiry {
                        destination,
                        control,
                        scope,
                        ..
                    },
                ),
            ),
        ] = sent(&actions)[..]
        else {
            panic!("one inquiry, got {actions:?}");
        };
        assert_eq!(inquiry.header().device_id, address);
        assert_eq!(*destination, Muid::new(PEER).unwrap());
        assert_eq!(*control, DataControl::NonDefault);
        assert_eq!(*scope, request.scope);
        assert!(initiator.is_reporting());

        let declared = ReportScope::none(address);
        assert_eq!(
            collected(|out| initiator.on_message(&begin(declared), now, out)),
            [Action::Event(ProcessEvent::Report(Ok(
                ReportEvent::Began { declared }
            )))]
        );
        assert!(initiator.is_reporting());
        assert_eq!(
            collected(|out| initiator.on_message(&end(address), now, out)),
            [Action::Event(ProcessEvent::Report(Ok(ReportEvent::Ended)))]
        );
        assert!(!initiator.is_reporting());
        assert_eq!(initiator.deadline(), None);
    }
}

/// Spec: m2-101/9.6#4
#[test]
fn a_reply_declares_only_the_kinds_that_were_asked() {
    // §9.6: a Responder sets no bit that was not requested.
    let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
    let asked = ReportScope::Group {
        controllers: ChannelControllers::PITCH_BEND,
        notes: NoteData::empty(),
    };
    collected(|out| initiator.report(ReportRequest::new(DataControl::Full, asked), now, out))
        .map(|((), v)| v)
        .unwrap();
    let overreach = ReportScope::Group {
        controllers: ChannelControllers::all(),
        notes: NoteData::NOTES,
    };
    assert_eq!(
        collected(|out| initiator.on_message(&begin(overreach), now, out)),
        [Action::Event(ProcessEvent::Report(Ok(
            ReportEvent::Began { declared: asked }
        )))]
    );
}

#[test]
fn a_reply_or_end_on_another_device_id_is_not_the_reports() {
    let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    let other = DeviceId::Group;
    assert!(collected(|out| initiator.on_message(&begin(everything(other)), now, out)).is_empty());
    assert!(collected(|out| initiator.on_message(&end(other), now, out)).is_empty());
    assert!(initiator.is_reporting());
}

#[test]
fn an_end_before_the_reply_does_not_end_the_report() {
    let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    assert!(
        collected(|out| initiator.on_message(&end(DeviceId::FunctionBlock), now, out)).is_empty()
    );
    assert!(initiator.is_reporting());
}

/// Spec: m2-101/9.8.1#2
#[test]
fn a_nak_ends_the_report_without_an_end() {
    // §9.8.1.
    for status in [NakStatus::Terminate(Party::Responder), NakStatus::Retry] {
        let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
        collected(|out| initiator.report(function_block(), now, out))
            .map(|((), v)| v)
            .unwrap();
        collected(|out| {
            initiator.on_message(&begin(everything(DeviceId::FunctionBlock)), now, out)
        });
        let actions = collected(|out| {
            initiator.on_message(
                &nak(
                    DeviceId::FunctionBlock,
                    SUB_ID2_MESSAGE_REPORT_INQUIRY,
                    status,
                ),
                now,
                out,
            )
        });
        let [Action::Event(ProcessEvent::Report(Err(InquiryError::Refused(nak))))] = &actions[..]
        else {
            panic!("a refusal, got {actions:?}");
        };
        assert_eq!(nak.status, status);
        assert!(!initiator.is_reporting());
        assert_eq!(initiator.deadline(), None);
    }
}

#[test]
fn a_nak_of_the_report_before_the_reply_ends_it_too() {
    let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
    let channel = DeviceId::Channel(MidiChannel::new(2).unwrap());
    let request = ReportRequest::new(DataControl::Full, everything(channel));
    collected(|out| initiator.report(request, now, out))
        .map(|((), v)| v)
        .unwrap();
    let actions = collected(|out| {
        initiator.on_message(
            &nak(channel, SUB_ID2_MESSAGE_REPORT_INQUIRY, NakStatus::NotInUse),
            now,
            out,
        )
    });
    assert!(matches!(
        &actions[..],
        [Action::Event(ProcessEvent::Report(Err(
            InquiryError::Refused(_)
        )))]
    ));
    assert!(!initiator.is_reporting());
}

#[test]
fn a_nak_of_the_capabilities_does_not_end_a_report() {
    let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    let refusal = nak(
        DeviceId::FunctionBlock,
        SUB_ID2_PROCESS_CAPABILITIES_INQUIRY,
        NakStatus::Nak,
    );
    assert!(collected(|out| initiator.on_message(&refusal, now, out)).is_empty());
    assert!(initiator.is_reporting());
}

#[test]
fn a_report_waits_for_the_reply_and_the_reply_starts_the_wait_for_the_end() {
    let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    assert_eq!(initiator.deadline(), Some(now + PEER_REPLY_TIMEOUT));
    // The Reply arrives late in its wait; the End gets a wait of its own.
    let later = now + PEER_REPLY_TIMEOUT - Duration::from_millis(1);
    collected(|out| initiator.on_message(&begin(everything(DeviceId::FunctionBlock)), later, out));
    assert_eq!(initiator.deadline(), Some(later + PEER_REPLY_TIMEOUT));
    assert_eq!(
        collected(|out| initiator.on_timeout(later + PEER_REPLY_TIMEOUT, out)),
        [Action::Event(ProcessEvent::Report(Err(
            InquiryError::TimedOut
        )))]
    );
    assert!(!initiator.is_reporting());
    // A report with no Reply times out in the first wait.
    collected(|out| initiator.report(function_block(), later, out))
        .map(|((), v)| v)
        .unwrap();
    assert_eq!(
        collected(|out| initiator.on_timeout(later + PEER_REPLY_TIMEOUT, out)),
        [Action::Event(ProcessEvent::Report(Err(
            InquiryError::TimedOut
        )))]
    );
}

#[test]
fn a_timeout_wait_ack_adds_its_time_to_the_named_transaction() {
    // §5.10, Table 14: Status Data is the time to wait in 100 ms, added to the
    // time left (M2-103 §12.2.1); a wait of 0 adds nothing.
    let (mut initiator, _, now) = start();
    collected(|out| {
        initiator.on_message(
            &wait(
                DeviceId::FunctionBlock,
                SUB_ID2_PROCESS_CAPABILITIES_INQUIRY,
                100,
            ),
            now,
            out,
        )
    });
    assert_eq!(
        initiator.deadline(),
        Some(now + PEER_REPLY_TIMEOUT + Duration::from_secs(10))
    );
    collected(|out| {
        initiator.on_message(
            &wait(
                DeviceId::FunctionBlock,
                SUB_ID2_PROCESS_CAPABILITIES_INQUIRY,
                0,
            ),
            now,
            out,
        )
    });
    assert_eq!(
        initiator.deadline(),
        Some(now + PEER_REPLY_TIMEOUT + Duration::from_secs(10))
    );

    let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    collected(|out| {
        initiator.on_message(
            &wait(DeviceId::FunctionBlock, SUB_ID2_MESSAGE_REPORT_INQUIRY, 50),
            now,
            out,
        )
    });
    assert_eq!(
        initiator.deadline(),
        Some(now + PEER_REPLY_TIMEOUT + Duration::from_secs(5))
    );
    // On another Device ID, or naming another message, it is not this report's.
    collected(|out| {
        initiator.on_message(
            &wait(DeviceId::Group, SUB_ID2_MESSAGE_REPORT_INQUIRY, 120),
            now,
            out,
        )
    });
    collected(|out| {
        initiator.on_message(
            &wait(
                DeviceId::FunctionBlock,
                SUB_ID2_PROCESS_CAPABILITIES_INQUIRY,
                120,
            ),
            now,
            out,
        )
    });
    assert_eq!(
        initiator.deadline(),
        Some(now + PEER_REPLY_TIMEOUT + Duration::from_secs(5))
    );
}

#[test]
fn a_peer_without_midi_message_report_cannot_be_asked_for_one() {
    let (mut initiator, now) = known(ProcessFeatures::empty());
    assert_eq!(
        collected(|out| initiator.report(function_block(), now, out)).map(|((), v)| v),
        Err(ProcessError::NotSupported)
    );
    assert!(!initiator.is_reporting());
}

#[test]
fn a_report_is_sent_before_the_capabilities_are_known() {
    // §9 does not make the capabilities inquiry a precondition.
    let (mut initiator, _, now) = start();
    let actions = collected(|out| initiator.report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    assert_eq!(sent(&actions).len(), 1);
}

#[test]
fn a_second_report_is_refused_while_one_is_in_flight() {
    let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    assert_eq!(
        collected(|out| initiator.report(function_block(), now, out)).map(|((), v)| v),
        Err(ProcessError::AlreadyAsking)
    );
    collected(|out| initiator.on_message(&begin(everything(DeviceId::FunctionBlock)), now, out));
    collected(|out| initiator.on_message(&end(DeviceId::FunctionBlock), now, out));
    assert!(
        collected(|out| initiator.report(function_block(), now, out))
            .map(|((), v)| v)
            .is_ok()
    );
}

#[test]
fn a_message_from_another_source_or_to_another_muid_is_not_this_peers() {
    let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    let scope = everything(DeviceId::FunctionBlock);
    let from_other = Decoded::Message(message::Message::ProcessInquiry(
        process_inquiry::Message::MessageReportReply(process_inquiry::MessageReportReply {
            header: Header {
                device_id: scope.address(),
                ..Header::new(Muid::new(OTHER).unwrap())
            },
            destination: Muid::new(OURS).unwrap(),
            scope,
        }),
    ));
    let to_other = Decoded::Message(message::Message::ProcessInquiry(
        process_inquiry::Message::MessageReportReply(process_inquiry::MessageReportReply {
            header: Header {
                device_id: scope.address(),
                ..Header::new(Muid::new(PEER).unwrap())
            },
            destination: Muid::new(OTHER).unwrap(),
            scope,
        }),
    ));
    assert!(collected(|out| initiator.on_message(&from_other, now, out)).is_empty());
    assert!(collected(|out| initiator.on_message(&to_other, now, out)).is_empty());
    assert!(collected(|out| initiator.on_message(&Decoded::NotCi, now, out)).is_empty());
}

#[test]
fn asking_again_for_the_capabilities_starts_the_wait_over_and_keeps_the_features_until_the_reply() {
    let (mut initiator, now) = known(ProcessFeatures::MIDI_MESSAGE_REPORT);
    let later = now + Duration::from_secs(60);
    let actions = collected(|out| initiator.inquire_capabilities(later, out));
    assert_eq!(sent(&actions).len(), 1);
    assert_eq!(initiator.deadline(), Some(later + PEER_REPLY_TIMEOUT));
    assert_eq!(
        initiator.features(),
        Some(ProcessFeatures::MIDI_MESSAGE_REPORT)
    );
    // The new inquiry timing out drops what the old one said.
    collected(|out| initiator.on_timeout(later + PEER_REPLY_TIMEOUT, out));
    assert_eq!(initiator.features(), None);
}
