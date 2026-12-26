use super::*;
use crate::Action;
use crate::device;
use crate::device::Device;
use crate::discovery::Categories;
use crate::discovery::ReceivableMaximumSysExMessageSize;
use crate::header::DeviceId;
use crate::header::Muid;
use crate::message;
use crate::message::Decoded;
use crate::nak;
use crate::process_inquiry::MessageDataControl;
use crate::process_inquiry::ReportScope;
use crate::process_inquiry::SupportedFeatures;
use crate::{management, process_inquiry};
use tutti_ump::Instant;

/// A device that declares Process Inquiry.
fn process_device() -> (Device<impl FnMut() -> u32>, Instant) {
    let now = Instant::from_micros(0);
    let device = Device::builder(
        identity(),
        ReceivableMaximumSysExMessageSize::new(512).unwrap(),
        MAX_PEERS,
    )
    .categories(Categories::PROCESS_INQUIRY)
    .unwrap()
    .start(|| OURS, now, &mut Vec::new());
    (device, now)
}

fn report_inquiry(scope: ReportScope, control: MessageDataControl, destination: u32) -> Decoded {
    decoded_from(
        scope.device_id(),
        PEER,
        destination,
        |header, destination| {
            message::Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportInquiry(
                process_inquiry::MidiMessageReportInquiry {
                    message_format_version: header.message_format_version,
                    source: header.source,
                    destination,
                    message_data_control: control,
                    scope,
                },
            ))
        },
    )
}

/// Spec: m2-101/9.3#1
#[test]
fn a_device_declaring_process_inquiry_reports_midi_message_report_supported() {
    // §9.3, Table 42: D0, MIDI Message Report, which the empty report below is.
    let (mut device, now) = process_device();
    let inquiry = decoded_from(
        DeviceId::FunctionBlock,
        PEER,
        OURS,
        |header, destination| {
            message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry {
                    header,
                    destination,
                },
            ))
        },
    );
    let actions = collected(|out| device.on_message(&inquiry, now, out));
    let [
        reply @ message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
            process_inquiry::CapabilitiesReply {
                destination,
                supported_features: features,
                ..
            },
        )),
    ] = sent(&actions)[..]
    else {
        panic!("one Reply, got {actions:?}");
    };
    let header = reply.header();
    assert_eq!(header.device_id, DeviceId::FunctionBlock);
    assert_eq!(header.source, Muid::new(OURS).unwrap());
    assert_eq!(*destination, Muid::new(PEER).unwrap());
    assert_eq!(*features, SupportedFeatures::MIDI_MESSAGE_REPORT);
}

#[test]
fn a_report_inquiry_to_us_is_handed_to_the_caller_unanswered_whatever_its_address() {
    // §9.5: the report is of state the caller holds, so the device sends nothing;
    // a Channel is never refused, as an inquiry reaches the device on the first
    // Group of its Function Block.
    for control in [
        MessageDataControl::NoData,
        MessageDataControl::NonDefault,
        MessageDataControl::Full,
    ] {
        for address in [
            DeviceId::FunctionBlock,
            DeviceId::Group,
            DeviceId::Channel(tutti_midi1::MidiChannel::new(3).unwrap()),
        ] {
            let (mut device, now) = process_device();
            let scope = ReportScope::from_wire(address, 0, 0x3F, 0x1F).unwrap();
            let actions =
                collected(|out| device.on_message(&report_inquiry(scope, control, OURS), now, out));
            assert_eq!(
                actions,
                [Action::Event(device::Event::MidiMessageReportInquiry {
                    peer: Muid::new(PEER).unwrap(),
                    message_data_control: control,
                    scope
                })]
            );
        }
    }
}

#[test]
fn a_process_inquiry_for_another_muid_is_not_answered() {
    let (mut device, now) = process_device();
    let scope = ReportScope::empty(DeviceId::FunctionBlock);
    assert!(
        collected(|out| device.on_message(
            &report_inquiry(scope, MessageDataControl::Full, OTHER),
            now,
            out
        ))
        .is_empty()
    );
}

#[test]
fn a_device_not_declaring_process_inquiry_nakks_both_inquiries_0x01() {
    let (mut device, _, now) = device([OURS]);
    let capabilities = decoded_from(
        DeviceId::FunctionBlock,
        PEER,
        OURS,
        |header, destination| {
            message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry {
                    header,
                    destination,
                },
            ))
        },
    );
    let report = report_inquiry(
        ReportScope::empty(DeviceId::Group),
        MessageDataControl::Full,
        OURS,
    );
    for (inquiry, original) in [
        (capabilities, process_inquiry::CapabilitiesInquiry::SUB_ID_2),
        (report, process_inquiry::MidiMessageReportInquiry::SUB_ID_2),
    ] {
        let actions = collected(|out| device.on_message(&inquiry, now, out));
        let [
            message::Message::Management(management::Message::Nak(management::Nak {
                destination,
                nak,
                ..
            })),
        ] = sent(&actions)[..]
        else {
            panic!("one NAK, got {actions:?}");
        };
        assert_eq!(*destination, Muid::new(PEER).unwrap());
        assert_eq!(nak.original_transaction_sub_id2, original);
        assert_eq!(nak.status, nak::Status::MessageNotSupported);
    }
}

#[test]
fn a_process_reply_or_end_is_the_initiators_and_is_not_answered() {
    let (mut device, now) = process_device();
    let reply = decoded_from(
        DeviceId::FunctionBlock,
        PEER,
        OURS,
        |header, destination| {
            message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply {
                    header,
                    destination,
                    supported_features: SupportedFeatures::MIDI_MESSAGE_REPORT,
                },
            ))
        },
    );
    let end = decoded_from(DeviceId::Group, PEER, OURS, |header, destination| {
        message::Message::ProcessInquiry(process_inquiry::Message::EndOfMidiMessageReport(
            process_inquiry::EndOfMidiMessageReport {
                header,
                destination,
            },
        ))
    });
    assert!(collected(|out| device.on_message(&reply, now, out)).is_empty());
    assert!(collected(|out| device.on_message(&end, now, out)).is_empty());
}
