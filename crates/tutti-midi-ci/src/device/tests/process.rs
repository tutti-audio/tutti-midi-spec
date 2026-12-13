use super::*;
use crate::Action;
use crate::{management, process_inquiry};

/// A device that declares Process Inquiry.
fn process_device() -> (CiDevice<impl FnMut() -> u32>, Instant) {
    let now = Instant::now();
    let device = CiDevice::builder(identity(), MaxSysexSize::new(512).unwrap())
        .categories(CiCategories::PROCESS_INQUIRY)
        .start(|| OURS, now, &mut Vec::new());
    (device, now)
}

fn report_inquiry(scope: ReportScope, control: DataControl, destination: u32) -> Decoded {
    on(scope.address(), PEER, destination, |header, destination| {
        CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(
            process_inquiry::MessageReportInquiry {
                source: header.source,
                ci_version: header.ci_version,
                destination,
                control,
                scope,
            },
        ))
    })
}

/// Spec: m2-101/9.3#1
#[test]
fn a_device_declaring_process_inquiry_reports_midi_message_report_supported() {
    // §9.3, Table 42: D0, MIDI Message Report, which the empty report below is.
    let (mut device, now) = process_device();
    let inquiry = on(
        CiDeviceId::FunctionBlock,
        PEER,
        OURS,
        |header, destination| {
            CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry {
                    source: header.source,
                    ci_version: header.ci_version,
                    destination,
                },
            ))
        },
    );
    let actions = collected(|out| device.on_message(&inquiry, now, out));
    let [
        reply @ CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
            process_inquiry::CapabilitiesReply {
                destination,
                features,
                ..
            },
        )),
    ] = sent(&actions)[..]
    else {
        panic!("one Reply, got {actions:?}");
    };
    let header = reply.header();
    assert_eq!(header.device_id, CiDeviceId::FunctionBlock);
    assert_eq!(header.source, Muid::new(OURS).unwrap());
    assert_eq!(*destination, Muid::new(PEER).unwrap());
    assert_eq!(*features, ProcessFeatures::MIDI_MESSAGE_REPORT);
}

#[test]
fn a_report_inquiry_to_us_is_handed_to_the_caller_unanswered_whatever_its_address() {
    // §9.5: the report is of state the caller holds, so the device sends nothing;
    // a Channel is never refused, as an inquiry reaches the device on the first
    // Group of its Function Block.
    for control in [
        DataControl::Capabilities,
        DataControl::NonDefault,
        DataControl::Full,
    ] {
        for address in [
            CiDeviceId::FunctionBlock,
            CiDeviceId::Group,
            CiDeviceId::Channel(tutti_midi1::MidiChannel::new(3).unwrap()),
        ] {
            let (mut device, now) = process_device();
            let scope = ReportScope::from_wire(address, 0, 0x3F, 0x1F).unwrap();
            let actions =
                collected(|out| device.on_message(&report_inquiry(scope, control, OURS), now, out));
            assert_eq!(
                actions,
                [Action::Event(CiEvent::ReportAsked {
                    peer: Muid::new(PEER).unwrap(),
                    control,
                    scope
                })]
            );
        }
    }
}

#[test]
fn a_process_inquiry_for_another_muid_is_not_answered() {
    let (mut device, now) = process_device();
    let scope = ReportScope::none(CiDeviceId::FunctionBlock);
    assert!(
        collected(|out| device.on_message(
            &report_inquiry(scope, DataControl::Full, OTHER),
            now,
            out
        ))
        .is_empty()
    );
}

#[test]
fn a_device_not_declaring_process_inquiry_nakks_both_inquiries_0x01() {
    let (mut device, _, now) = device([OURS]);
    let capabilities = on(
        CiDeviceId::FunctionBlock,
        PEER,
        OURS,
        |header, destination| {
            CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry {
                    source: header.source,
                    ci_version: header.ci_version,
                    destination,
                },
            ))
        },
    );
    let report = report_inquiry(
        ReportScope::none(CiDeviceId::Group),
        DataControl::Full,
        OURS,
    );
    for (inquiry, original) in [
        (capabilities, SUB_ID2_PROCESS_CAPABILITIES_INQUIRY),
        (report, SUB_ID2_MESSAGE_REPORT_INQUIRY),
    ] {
        let actions = collected(|out| device.on_message(&inquiry, now, out));
        let [
            CiMessage::Management(management::Message::Nak(management::Nak {
                destination,
                nak,
                ..
            })),
        ] = sent(&actions)[..]
        else {
            panic!("one NAK, got {actions:?}");
        };
        assert_eq!(*destination, Muid::new(PEER).unwrap());
        assert_eq!(nak.original_sub_id2, original);
        assert_eq!(nak.status, NakStatus::MessageNotSupported);
    }
}

#[test]
fn a_process_reply_or_end_is_the_initiators_and_is_not_answered() {
    let (mut device, now) = process_device();
    let reply = on(
        CiDeviceId::FunctionBlock,
        PEER,
        OURS,
        |header, destination| {
            CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply {
                    source: header.source,
                    ci_version: header.ci_version,
                    destination,
                    features: ProcessFeatures::MIDI_MESSAGE_REPORT,
                },
            ))
        },
    );
    let end = on(CiDeviceId::Group, PEER, OURS, |header, destination| {
        CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportEnd(
            process_inquiry::MessageReportEnd {
                header,
                destination,
            },
        ))
    });
    assert!(collected(|out| device.on_message(&reply, now, out)).is_empty());
    assert!(collected(|out| device.on_message(&end, now, out)).is_empty());
}
