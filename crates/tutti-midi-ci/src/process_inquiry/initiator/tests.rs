use crate::Action;
use crate::header::DeviceId;
use crate::header::Header;
use crate::header::Muid;
use crate::management::InquiryError;
use crate::message;
use crate::message::Decoded;
use crate::message::MESSAGE_FORMAT_VERSION;
use crate::process_inquiry;
use crate::process_inquiry::ChannelControllerMessages;
use crate::process_inquiry::MessageDataControl;
use crate::process_inquiry::NoteDataMessages;
use crate::process_inquiry::ReportScope;
use crate::process_inquiry::SupportedFeatures;
use crate::process_inquiry::SystemMessages;
use crate::property_exchange::Role;
use std::time::Duration;
use tutti_midi_testing::collected;
use tutti_ump::Instant;

use tutti_midi1::MidiChannel;
use tutti_ump::Ump;

use super::*;
use crate::testing::{OTHER, OURS, PEER, REPLY_TIMEOUT, header_from, nak, sent, wait};

fn start() -> (
    process_inquiry::Initiator,
    Vec<Action<process_inquiry::Event>>,
    Instant,
) {
    let now = Instant::from_micros(0);
    let mut actions = Vec::new();
    let initiator = process_inquiry::Initiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        REPLY_TIMEOUT,
        now,
        &mut actions,
    );
    (initiator, actions, now)
}

fn features_reply(features: SupportedFeatures) -> Decoded {
    Decoded::Message(message::Message::ProcessInquiry(
        process_inquiry::Message::CapabilitiesReply(process_inquiry::CapabilitiesReply {
            header: Header::new(Muid::new(PEER).unwrap()),
            destination: Muid::new(OURS).unwrap(),
            supported_features: features,
        }),
    ))
}

fn begin(scope: ReportScope) -> Decoded {
    Decoded::Message(message::Message::ProcessInquiry(
        process_inquiry::Message::MidiMessageReportReply(process_inquiry::MidiMessageReportReply {
            message_format_version: MESSAGE_FORMAT_VERSION,
            source: Muid::new(PEER).unwrap(),
            destination: Muid::new(OURS).unwrap(),
            scope,
        }),
    ))
}

fn end_of_report(address: DeviceId) -> Decoded {
    Decoded::Message(message::Message::ProcessInquiry(
        process_inquiry::Message::EndOfMidiMessageReport(process_inquiry::EndOfMidiMessageReport {
            header: header_from(PEER, address),
            destination: Muid::new(OURS).unwrap(),
        }),
    ))
}

/// Every kind of message the address may be requested for.
fn everything(address: DeviceId) -> ReportScope {
    let system = if address == DeviceId::FunctionBlock {
        SystemMessages::all()
    } else {
        SystemMessages::empty()
    };
    ReportScope::from_wire(
        address,
        system.bits(),
        ChannelControllerMessages::all().bits(),
        NoteDataMessages::all().bits(),
    )
    .unwrap()
}

fn function_block() -> ReportRequest {
    ReportRequest::new(
        MessageDataControl::Full,
        everything(DeviceId::FunctionBlock),
    )
}

/// An Initiator whose capabilities are known, and so nothing waits.
fn initiator_with_capabilities(
    features: SupportedFeatures,
) -> (process_inquiry::Initiator, Instant) {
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
    assert_eq!(initiator.supported_features(), None);
    assert_eq!(initiator.deadline(), Some(now + REPLY_TIMEOUT));
}

#[test]
fn the_reply_gives_the_features_and_ends_the_wait() {
    let (mut initiator, _, now) = start();
    let actions = collected(|out| {
        initiator.on_message(
            &features_reply(SupportedFeatures::MIDI_MESSAGE_REPORT),
            now,
            out,
        )
    });
    assert_eq!(
        actions,
        [Action::Event(process_inquiry::Event::Capabilities(Ok(
            SupportedFeatures::MIDI_MESSAGE_REPORT
        )))]
    );
    assert_eq!(
        initiator.supported_features(),
        Some(SupportedFeatures::MIDI_MESSAGE_REPORT)
    );
    assert_eq!(initiator.deadline(), None);
    // A second reply, for no inquiry, changes nothing.
    assert!(
        collected(|out| initiator.on_message(
            &features_reply(SupportedFeatures::empty()),
            now,
            out
        ))
        .is_empty()
    );
    assert_eq!(
        initiator.supported_features(),
        Some(SupportedFeatures::MIDI_MESSAGE_REPORT)
    );
}

#[test]
fn a_silent_peer_times_out_the_capabilities_after_the_process_timeout() {
    let (mut initiator, _, now) = start();
    let early = now + REPLY_TIMEOUT - Duration::from_millis(1);
    assert!(collected(|out| initiator.on_timeout(early, out)).is_empty());
    assert_eq!(initiator.deadline(), Some(now + REPLY_TIMEOUT));
    assert_eq!(
        collected(|out| initiator.on_timeout(now + REPLY_TIMEOUT, out)),
        [Action::Event(process_inquiry::Event::Capabilities(Err(
            InquiryError::Timeout
        )))]
    );
    assert_eq!(initiator.deadline(), None);
}

#[test]
fn a_nak_of_the_capabilities_inquiry_ends_it_as_refused() {
    let (mut initiator, _, now) = start();
    let refusal = nak(
        DeviceId::FunctionBlock,
        process_inquiry::CapabilitiesInquiry::SUB_ID_2,
        nak::Status::MessageNotSupported,
    );
    let actions = collected(|out| initiator.on_message(&refusal, now, out));
    let [Action::Event(process_inquiry::Event::Capabilities(Err(InquiryError::Nak(nak))))] =
        &actions[..]
    else {
        panic!("a refusal, got {actions:?}");
    };
    assert_eq!(nak.status, nak::Status::MessageNotSupported);
    assert_eq!(initiator.deadline(), None);
}

/// Spec: m2-101/9.5#3
#[test]
fn a_report_is_one_inquiry_a_reply_and_an_end_on_the_inquirys_device_id() {
    // §9.4 stages 1, 2 and 4.
    for address in [
        DeviceId::FunctionBlock,
        DeviceId::Group,
        DeviceId::Channel(MidiChannel::new(6).unwrap()),
    ] {
        let (mut initiator, now) =
            initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
        let request = ReportRequest::new(MessageDataControl::NonDefault, everything(address));
        let actions = collected(|out| initiator.request_midi_message_report(request, now, out))
            .map(|((), v)| v)
            .unwrap();
        let [
            inquiry @ message::Message::ProcessInquiry(
                process_inquiry::Message::MidiMessageReportInquiry(
                    process_inquiry::MidiMessageReportInquiry {
                        destination,
                        message_data_control: control,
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
        assert_eq!(*control, MessageDataControl::NonDefault);
        assert_eq!(*scope, request.scope);
        assert!(initiator.is_pending());

        let reported = ReportScope::empty(address);
        assert_eq!(
            collected(|out| initiator.on_message(&begin(reported), now, out)),
            [Action::Event(process_inquiry::Event::Report(Ok(
                ReportEvent::Begin { scope: reported }
            )))]
        );
        assert!(initiator.is_pending());
        assert_eq!(
            collected(|out| initiator.on_message(&end_of_report(address), now, out)),
            [Action::Event(process_inquiry::Event::Report(Ok(
                ReportEvent::End
            )))]
        );
        assert!(!initiator.is_pending());
        assert_eq!(initiator.deadline(), None);
    }
}

#[test]
fn a_reply_declares_only_the_kinds_that_were_asked() {
    // §9.6: a Responder sets no bit that was not requested.
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    let requested = ReportScope::Group {
        controllers: ChannelControllerMessages::PITCHBEND,
        notes: NoteDataMessages::empty(),
    };
    collected(|out| {
        initiator.request_midi_message_report(
            ReportRequest::new(MessageDataControl::Full, requested),
            now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    let overreach = ReportScope::Group {
        controllers: ChannelControllerMessages::all(),
        notes: NoteDataMessages::NOTES,
    };
    assert_eq!(
        collected(|out| initiator.on_message(&begin(overreach), now, out)),
        [Action::Event(process_inquiry::Event::Report(Ok(
            ReportEvent::Begin { scope: requested }
        )))]
    );
}

#[test]
fn a_reply_or_end_on_another_device_id_is_not_the_reports() {
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.request_midi_message_report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    let other = DeviceId::Group;
    assert!(collected(|out| initiator.on_message(&begin(everything(other)), now, out)).is_empty());
    assert!(collected(|out| initiator.on_message(&end_of_report(other), now, out)).is_empty());
    assert!(initiator.is_pending());
}

#[test]
fn an_end_before_the_reply_does_not_end_the_report() {
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.request_midi_message_report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    assert!(
        collected(|out| initiator.on_message(&end_of_report(DeviceId::FunctionBlock), now, out))
            .is_empty()
    );
    assert!(initiator.is_pending());
}

/// Spec: m2-101/9.8.1#2
#[test]
fn a_nak_ends_the_report_without_an_end() {
    // §9.8.1.
    for status in [
        nak::Status::TerminatesTransaction(Role::Responder),
        nak::Status::Error,
    ] {
        let (mut initiator, now) =
            initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
        collected(|out| initiator.request_midi_message_report(function_block(), now, out))
            .map(|((), v)| v)
            .unwrap();
        collected(|out| {
            initiator.on_message(&begin(everything(DeviceId::FunctionBlock)), now, out)
        });
        let actions = collected(|out| {
            initiator.on_message(
                &nak(
                    DeviceId::FunctionBlock,
                    process_inquiry::MidiMessageReportInquiry::SUB_ID_2,
                    status,
                ),
                now,
                out,
            )
        });
        let [Action::Event(process_inquiry::Event::Report(Err(InquiryError::Nak(nak))))] =
            &actions[..]
        else {
            panic!("a refusal, got {actions:?}");
        };
        assert_eq!(nak.status, status);
        assert!(!initiator.is_pending());
        assert_eq!(initiator.deadline(), None);
    }
}

#[test]
fn a_nak_of_the_report_before_the_reply_ends_it_too() {
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    let channel = DeviceId::Channel(MidiChannel::new(2).unwrap());
    let request = ReportRequest::new(MessageDataControl::Full, everything(channel));
    collected(|out| initiator.request_midi_message_report(request, now, out))
        .map(|((), v)| v)
        .unwrap();
    let actions = collected(|out| {
        initiator.on_message(
            &nak(
                channel,
                process_inquiry::MidiMessageReportInquiry::SUB_ID_2,
                nak::Status::NotInUse,
            ),
            now,
            out,
        )
    });
    assert!(matches!(
        &actions[..],
        [Action::Event(process_inquiry::Event::Report(Err(
            InquiryError::Nak(_)
        )))]
    ));
    assert!(!initiator.is_pending());
}

#[test]
fn a_nak_of_the_capabilities_does_not_end_a_report() {
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.request_midi_message_report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    let refusal = nak(
        DeviceId::FunctionBlock,
        process_inquiry::CapabilitiesInquiry::SUB_ID_2,
        nak::Status::Nak,
    );
    assert!(collected(|out| initiator.on_message(&refusal, now, out)).is_empty());
    assert!(initiator.is_pending());
}

#[test]
fn a_report_waits_for_the_reply_and_the_reply_starts_the_wait_for_the_end() {
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.request_midi_message_report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    assert_eq!(initiator.deadline(), Some(now + REPLY_TIMEOUT));
    // The Reply arrives late in its wait; the End gets a wait of its own.
    let later = now + REPLY_TIMEOUT - Duration::from_millis(1);
    collected(|out| initiator.on_message(&begin(everything(DeviceId::FunctionBlock)), later, out));
    assert_eq!(initiator.deadline(), Some(later + REPLY_TIMEOUT));
    assert_eq!(
        collected(|out| initiator.on_timeout(later + REPLY_TIMEOUT, out)),
        [Action::Event(process_inquiry::Event::Report(Err(
            InquiryError::Timeout
        )))]
    );
    assert!(!initiator.is_pending());
    // A report with no Reply times out in the first wait.
    collected(|out| initiator.request_midi_message_report(function_block(), later, out))
        .map(|((), v)| v)
        .unwrap();
    assert_eq!(
        collected(|out| initiator.on_timeout(later + REPLY_TIMEOUT, out)),
        [Action::Event(process_inquiry::Event::Report(Err(
            InquiryError::Timeout
        )))]
    );
}

#[test]
fn a_timeout_wait_ack_adds_its_time_to_the_named_transaction() {
    // §5.10, Table 14: Status Data counts the wait in units of 100 ms, added to the
    // time left (M2-103 §12.2.1); a wait of 0 adds nothing.
    let (mut initiator, _, now) = start();
    collected(|out| {
        initiator.on_message(
            &wait(
                DeviceId::FunctionBlock,
                process_inquiry::CapabilitiesInquiry::SUB_ID_2,
                100,
            ),
            now,
            out,
        )
    });
    assert_eq!(
        initiator.deadline(),
        Some(now + REPLY_TIMEOUT + Duration::from_secs(10))
    );
    collected(|out| {
        initiator.on_message(
            &wait(
                DeviceId::FunctionBlock,
                process_inquiry::CapabilitiesInquiry::SUB_ID_2,
                0,
            ),
            now,
            out,
        )
    });
    assert_eq!(
        initiator.deadline(),
        Some(now + REPLY_TIMEOUT + Duration::from_secs(10))
    );

    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.request_midi_message_report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    collected(|out| {
        initiator.on_message(
            &wait(
                DeviceId::FunctionBlock,
                process_inquiry::MidiMessageReportInquiry::SUB_ID_2,
                50,
            ),
            now,
            out,
        )
    });
    assert_eq!(
        initiator.deadline(),
        Some(now + REPLY_TIMEOUT + Duration::from_secs(5))
    );
    // On another Device ID, or naming another message, it is not this report's.
    collected(|out| {
        initiator.on_message(
            &wait(
                DeviceId::Group,
                process_inquiry::MidiMessageReportInquiry::SUB_ID_2,
                120,
            ),
            now,
            out,
        )
    });
    collected(|out| {
        initiator.on_message(
            &wait(
                DeviceId::FunctionBlock,
                process_inquiry::CapabilitiesInquiry::SUB_ID_2,
                120,
            ),
            now,
            out,
        )
    });
    assert_eq!(
        initiator.deadline(),
        Some(now + REPLY_TIMEOUT + Duration::from_secs(5))
    );
}

#[test]
fn a_peer_without_midi_message_report_cannot_be_asked_for_one() {
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::empty());
    assert_eq!(
        collected(|out| initiator.request_midi_message_report(function_block(), now, out))
            .map(|((), v)| v),
        Err(process_inquiry::Error::NotSupported)
    );
    assert!(!initiator.is_pending());
}

#[test]
fn a_report_is_sent_before_the_capabilities_are_known() {
    // §9 does not make the capabilities inquiry a precondition.
    let (mut initiator, _, now) = start();
    let actions =
        collected(|out| initiator.request_midi_message_report(function_block(), now, out))
            .map(|((), v)| v)
            .unwrap();
    assert_eq!(sent(&actions).len(), 1);
}

#[test]
fn a_second_report_is_refused_while_one_is_in_flight() {
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.request_midi_message_report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    assert_eq!(
        collected(|out| initiator.request_midi_message_report(function_block(), now, out))
            .map(|((), v)| v),
        Err(process_inquiry::Error::AlreadyPending)
    );
    collected(|out| initiator.on_message(&begin(everything(DeviceId::FunctionBlock)), now, out));
    collected(|out| initiator.on_message(&end_of_report(DeviceId::FunctionBlock), now, out));
    assert!(
        collected(|out| initiator.request_midi_message_report(function_block(), now, out))
            .map(|((), v)| v)
            .is_ok()
    );
}

#[test]
fn a_message_from_another_source_or_to_another_muid_is_not_this_peers() {
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    collected(|out| initiator.request_midi_message_report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    let scope = everything(DeviceId::FunctionBlock);
    let from_other = Decoded::Message(message::Message::ProcessInquiry(
        process_inquiry::Message::MidiMessageReportReply(process_inquiry::MidiMessageReportReply {
            message_format_version: MESSAGE_FORMAT_VERSION,
            source: Muid::new(OTHER).unwrap(),
            destination: Muid::new(OURS).unwrap(),
            scope,
        }),
    ));
    let to_other = Decoded::Message(message::Message::ProcessInquiry(
        process_inquiry::Message::MidiMessageReportReply(process_inquiry::MidiMessageReportReply {
            message_format_version: MESSAGE_FORMAT_VERSION,
            source: Muid::new(PEER).unwrap(),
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
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    let later = now + Duration::from_secs(60);
    let actions = collected(|out| initiator.inquire_capabilities(later, out));
    assert_eq!(sent(&actions).len(), 1);
    assert_eq!(initiator.deadline(), Some(later + REPLY_TIMEOUT));
    assert_eq!(
        initiator.supported_features(),
        Some(SupportedFeatures::MIDI_MESSAGE_REPORT)
    );
    // The new inquiry timing out drops what the old one said.
    collected(|out| initiator.on_timeout(later + REPLY_TIMEOUT, out));
    assert_eq!(initiator.supported_features(), None);
}

/// A packet of message type `kind` on Group 0 with `status` and two data bytes, as M2-104
/// section 7 lays out the types of one word.
fn word(kind: u32, status: u32, data: [u32; 2]) -> Ump {
    Ump::masked([kind << 28 | status << 16 | data[0] << 8 | data[1], 0, 0, 0])
}

/// A MIDI 1.0 Control Change of Volume on `channel`.
fn volume(channel: u32) -> Ump {
    word(0x2, 0xB0 | channel, [7, 100])
}

/// An Initiator with a report of `address` begun at `now`.
fn reporting(address: DeviceId) -> (process_inquiry::Initiator, Instant) {
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    let request = ReportRequest::new(MessageDataControl::Full, everything(address));
    collected(|out| initiator.request_midi_message_report(request, now, out))
        .map(|((), v)| v)
        .unwrap();
    collected(|out| initiator.on_message(&begin(everything(address)), now, out));
    (initiator, now)
}

/// §9.4: the report's messages come between the Reply and the End, and no CI message does. One
/// that takes five waits to arrive finishes if its messages are shown, and times out if not.
#[test]
fn a_report_longer_than_the_wait_finishes_while_its_messages_arrive() {
    let step = REPLY_TIMEOUT - Duration::from_millis(1);
    let finished = [Action::Event(process_inquiry::Event::Report(Ok(
        ReportEvent::End,
    )))];
    let timed_out = [Action::Event(process_inquiry::Event::Report(Err(
        InquiryError::Timeout,
    )))];
    let address = DeviceId::FunctionBlock;
    for shown in [true, false] {
        let (mut initiator, mut now) = reporting(address);
        let mut events = Vec::new();
        for _ in 0..5 {
            now += step;
            events.extend(collected(|out| initiator.on_timeout(now, out)));
            if shown {
                initiator.on_report_data(volume(3), now);
            }
        }
        events.extend(collected(|out| {
            initiator.on_message(&end_of_report(address), now, out)
        }));
        if shown {
            assert_eq!(events, finished);
        } else {
            assert_eq!(events, timed_out);
        }
    }
}

/// §9.5, §9.7: channel voice messages, and for the Function Block the three System Common
/// messages of the bitmap; for one Channel, that Channel's. A clock (status F8), Active Sensing
/// (FE), a Tune Request (F6) and a utility message are none of a report.
#[test]
fn only_a_message_a_report_can_hold_starts_the_wait_again() {
    let channel = DeviceId::Channel(MidiChannel::new(3).unwrap());
    let midi2 = Ump::masked([0x40B3_0700, 0x8000_0000, 0, 0]);
    let system = [
        word(0x1, 0xF1, [0x21, 0]),
        word(0x1, 0xF2, [1, 2]),
        word(0x1, 0xF3, [4, 0]),
    ];
    let never = [
        word(0x1, 0xF8, [0, 0]),
        word(0x1, 0xFE, [0, 0]),
        word(0x1, 0xF6, [0, 0]),
        word(0x0, 0, [0, 0]),
    ];
    let restarts = |address: DeviceId, ump: Ump| {
        let (mut initiator, now) = reporting(address);
        let later = now + Duration::from_millis(1);
        initiator.on_report_data(ump, later);
        match initiator.deadline() {
            Some(at) if at == later + REPLY_TIMEOUT => true,
            Some(at) if at == now + REPLY_TIMEOUT => false,
            other => panic!("neither wait: {other:?}"),
        }
    };
    for address in [DeviceId::FunctionBlock, DeviceId::Group, channel] {
        assert!(restarts(address, volume(3)), "{address:?}");
        assert!(restarts(address, midi2), "{address:?}");
        assert_eq!(restarts(address, volume(4)), address != channel);
        for ump in system {
            assert_eq!(
                restarts(address, ump),
                address == DeviceId::FunctionBlock,
                "{address:?} {ump:?}"
            );
        }
        for ump in never {
            assert!(!restarts(address, ump), "{address:?} {ump:?}");
        }
    }
}

#[test]
fn report_data_before_the_reply_or_with_no_report_changes_no_wait() {
    let (mut initiator, now) = initiator_with_capabilities(SupportedFeatures::MIDI_MESSAGE_REPORT);
    let later = now + Duration::from_millis(1);
    initiator.on_report_data(volume(0), later);
    assert_eq!(initiator.deadline(), None);
    collected(|out| initiator.request_midi_message_report(function_block(), now, out))
        .map(|((), v)| v)
        .unwrap();
    initiator.on_report_data(volume(0), later);
    assert_eq!(initiator.deadline(), Some(now + REPLY_TIMEOUT));
}

/// §5.10: the time a device asked for is not cut short by the data that follows.
#[test]
fn report_data_does_not_shorten_a_wait_the_device_extended() {
    let (mut initiator, now) = reporting(DeviceId::FunctionBlock);
    collected(|out| {
        initiator.on_message(
            &wait(
                DeviceId::FunctionBlock,
                process_inquiry::MidiMessageReportInquiry::SUB_ID_2,
                100,
            ),
            now,
            out,
        )
    });
    initiator.on_report_data(volume(0), now + Duration::from_millis(1));
    assert_eq!(
        initiator.deadline(),
        Some(now + REPLY_TIMEOUT + Duration::from_secs(10))
    );
}
