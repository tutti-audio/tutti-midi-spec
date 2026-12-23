use crate::header::DeviceId;
use crate::header::Header;
use crate::header::Muid;
use crate::message;
use crate::message::MESSAGE_FORMAT_VERSION;
use crate::nak;
use crate::process_inquiry::ChannelControllerMessages;
use crate::process_inquiry::MessageDataControl;
use crate::process_inquiry::NoteDataMessages;
use crate::process_inquiry::ReportScope;
use crate::process_inquiry::SupportedFeatures;
use crate::process_inquiry::SystemMessages;
use crate::{management, process_inquiry};
use tutti_midi_testing::payload;
use tutti_midi1::MidiChannel;
use tutti_units::OutOfRange;

use crate::testing::{
    DESTINATION_MUID, SOURCE_MUID, channel, decoded_message, destination_bytes, header_on,
    not_understood, preamble,
};

/// Every flag of a set against the bit the table gives it.
fn bits_of<F: bitflags::Flags<Bits = u8> + Copy + std::fmt::Debug>(table: &[(F, u8)]) {
    for &(flag, bit) in table {
        assert_eq!(flag.bits(), 1 << bit, "{flag:?}");
    }
    let all = table.iter().fold(0, |all, (flag, _)| all | flag.bits());
    assert_eq!(F::all().bits(), all);
}

#[test]
fn the_process_features_bitmap_is_d0_report_and_reserved_above_table_42() {
    bits_of(&[(SupportedFeatures::MIDI_MESSAGE_REPORT, 0)]);
    assert_eq!(
        SupportedFeatures::from_bits(0x01),
        Some(SupportedFeatures::MIDI_MESSAGE_REPORT)
    );
    for bit in 1..8 {
        assert_eq!(SupportedFeatures::from_bits(1 << bit), None, "D{bit}");
    }
}

#[test]
fn the_system_bitmap_is_d0_to_d2_of_table_43() {
    bits_of(&[
        (SystemMessages::MTC_QUARTER_FRAME, 0),
        (SystemMessages::SONG_POSITION, 1),
        (SystemMessages::SONG_SELECT, 2),
    ]);
    for bit in 3..8 {
        assert_eq!(SystemMessages::from_bits(1 << bit), None, "D{bit}");
    }
}

#[test]
fn the_channel_controller_bitmap_is_d0_to_d5_of_table_43() {
    bits_of(&[
        (ChannelControllerMessages::PITCHBEND, 0),
        (ChannelControllerMessages::CONTROL_CHANGE, 1),
        (ChannelControllerMessages::REGISTERED_CONTROLLER, 2),
        (ChannelControllerMessages::ASSIGNABLE_CONTROLLER, 3),
        (ChannelControllerMessages::PROGRAM_CHANGE, 4),
        (ChannelControllerMessages::CHANNEL_PRESSURE, 5),
    ]);
    for bit in 6..8 {
        assert_eq!(
            ChannelControllerMessages::from_bits(1 << bit),
            None,
            "D{bit}"
        );
    }
}

#[test]
fn the_note_data_bitmap_is_d0_to_d4_of_table_43() {
    bits_of(&[
        (NoteDataMessages::NOTES, 0),
        (NoteDataMessages::POLY_PRESSURE, 1),
        (NoteDataMessages::PER_NOTE_PITCHBEND, 2),
        (NoteDataMessages::REGISTERED_PER_NOTE_CONTROLLER, 3),
        (NoteDataMessages::ASSIGNABLE_PER_NOTE_CONTROLLER, 4),
    ]);
    for bit in 5..8 {
        assert_eq!(NoteDataMessages::from_bits(1 << bit), None, "D{bit}");
    }
}

#[test]
fn the_message_data_control_is_closed_over_table_44() {
    assert_eq!(
        MessageDataControl::new(0x00),
        Some(MessageDataControl::NoData)
    );
    assert_eq!(
        MessageDataControl::new(0x01),
        Some(MessageDataControl::NonDefault)
    );
    assert_eq!(
        MessageDataControl::new(0x7F),
        Some(MessageDataControl::Full)
    );
    for raw in (0x02..=0x7E).chain(0x80..=0xFF) {
        assert_eq!(MessageDataControl::new(raw), None, "{raw:#x}");
        assert_eq!(
            MessageDataControl::try_from(raw),
            Err(OutOfRange::<MessageDataControl>(raw))
        );
    }
    assert_eq!(u8::from(MessageDataControl::Full), 0x7F);
}

#[test]
fn the_data_control_is_a_range_checked_value() {
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};
    check_range_contract(&RangeContract {
        new: MessageDataControl::new,
        get: MessageDataControl::get,
        valid: &[0x00, 0x01, 0x7F],
        invalid: &[0x02, 0x40, 0x7E, 0x80, 0xFF],
    });
}

/// Spec: m2-101/9.5#4
#[test]
fn a_system_bitmap_is_unwritable_off_the_function_block() {
    let system = SystemMessages::SONG_SELECT.bits();
    assert_eq!(ReportScope::from_wire(channel(2), system, 0, 0), None);
    assert_eq!(ReportScope::from_wire(DeviceId::Group, system, 0, 0), None);
    let scope = ReportScope::from_wire(DeviceId::FunctionBlock, system, 0, 0).unwrap();
    assert_eq!(scope.system(), SystemMessages::SONG_SELECT);
    // The channelized bitmaps are at every address, and a Group or Channel
    // scope has an empty system bitmap.
    let group = ReportScope::from_wire(DeviceId::Group, 0, 0x01, 0x02).unwrap();
    assert_eq!(group.system(), SystemMessages::empty());
    assert_eq!(group.controllers(), ChannelControllerMessages::PITCHBEND);
    assert_eq!(group.notes(), NoteDataMessages::POLY_PRESSURE);
}

#[test]
fn a_scope_read_from_the_wire_drops_a_reserved_bit() {
    let scope = ReportScope::from_wire(DeviceId::FunctionBlock, 0x7F, 0x7F, 0x7F).unwrap();
    assert_eq!(scope.system(), SystemMessages::all());
    assert_eq!(scope.controllers(), ChannelControllerMessages::all());
    assert_eq!(scope.notes(), NoteDataMessages::all());
}

#[test]
fn a_reply_scope_within_a_request_keeps_only_what_was_asked() {
    let requested = ReportScope::FunctionBlock {
        system: SystemMessages::SONG_POSITION,
        controllers: ChannelControllerMessages::PITCHBEND
            | ChannelControllerMessages::CONTROL_CHANGE,
        notes: NoteDataMessages::empty(),
    };
    let reply = ReportScope::FunctionBlock {
        system: SystemMessages::all(),
        controllers: ChannelControllerMessages::CONTROL_CHANGE
            | ChannelControllerMessages::PROGRAM_CHANGE,
        notes: NoteDataMessages::NOTES,
    };
    assert_eq!(
        reply.intersection(&requested),
        ReportScope::FunctionBlock {
            system: SystemMessages::SONG_POSITION,
            controllers: ChannelControllerMessages::CONTROL_CHANGE,
            notes: NoteDataMessages::empty(),
        }
    );
}

/// Spec: m2-101/9.2#1
#[test]
fn the_capabilities_inquiry_is_table_40_on_the_function_block() {
    let message = message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
        process_inquiry::CapabilitiesInquiry {
            header: Header::new(Muid::new(SOURCE_MUID).unwrap()),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
        },
    ));
    let mut want = preamble(0x7F, 0x40, destination_bytes());
    assert_eq!(message.encode().as_bytes().to_vec(), want);
    assert_eq!(decoded_message(payload(&want)), message);
    // Per-channel requests are not allowed: the Device ID is 0x7F, and a message
    // on another Device ID is not read.
    assert_eq!(message.header().device_id, DeviceId::FunctionBlock);
    want[1] = 0x04;
    assert_eq!(
        not_understood(payload(&want)).reason,
        message::Reason::Malformed
    );
    want[1] = 0x7E;
    assert_eq!(
        not_understood(payload(&want)).reason,
        message::Reason::Malformed
    );
}

#[test]
fn the_capabilities_reply_is_table_41_with_the_features_byte() {
    let message = message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
        process_inquiry::CapabilitiesReply {
            header: Header::new(Muid::new(SOURCE_MUID).unwrap()),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            supported_features: SupportedFeatures::MIDI_MESSAGE_REPORT,
        },
    ));
    let mut want = preamble(0x7F, 0x41, destination_bytes());
    want.push(0x01);
    assert_eq!(message.encode().as_bytes().to_vec(), want);
    assert_eq!(decoded_message(payload(&want)), message);
    // A reserved feature bit of a later revision is dropped; none is not
    // supported.
    *want.last_mut().unwrap() = 0x7F;
    assert_eq!(decoded_message(payload(&want)), message);
    *want.last_mut().unwrap() = 0x00;
    let message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
        process_inquiry::CapabilitiesReply {
            supported_features: features,
            ..
        },
    )) = decoded_message(payload(&want))
    else {
        panic!()
    };
    assert!(features.is_empty());
    // A missing byte and another Device ID are malformed.
    assert_eq!(
        not_understood(payload(&want[..13])).reason,
        message::Reason::Malformed
    );
    want[1] = 0x00;
    *want.last_mut().unwrap() = 0x01;
    assert_eq!(
        not_understood(payload(&want)).reason,
        message::Reason::Malformed
    );
}

fn inquiry(control: MessageDataControl, scope: ReportScope) -> message::Message {
    message::Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportInquiry(
        process_inquiry::MidiMessageReportInquiry {
            message_format_version: MESSAGE_FORMAT_VERSION,
            source: Muid::new(SOURCE_MUID).unwrap(),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            message_data_control: control,
            scope,
        },
    ))
}

#[test]
fn the_message_report_inquiry_is_table_43_byte_for_byte() {
    let scope = ReportScope::FunctionBlock {
        system: SystemMessages::MTC_QUARTER_FRAME | SystemMessages::SONG_SELECT,
        controllers: ChannelControllerMessages::PITCHBEND
            | ChannelControllerMessages::CHANNEL_PRESSURE,
        notes: NoteDataMessages::NOTES | NoteDataMessages::ASSIGNABLE_PER_NOTE_CONTROLLER,
    };
    let message = inquiry(MessageDataControl::Full, scope);
    let mut want = preamble(0x7F, 0x42, destination_bytes());
    // Control, system bitmap, the reserved byte, controllers, notes.
    want.extend([0x7F, 0b101, 0x00, 0b10_0001, 0b1_0001]);
    assert_eq!(message.encode().as_bytes().to_vec(), want);
    assert_eq!(decoded_message(payload(&want)), message);
}

#[test]
fn the_message_report_inquiry_is_on_the_device_id_of_its_scope() {
    for (scope, id) in [
        (ReportScope::empty(channel(0)), 0x00),
        (ReportScope::empty(channel(15)), 0x0F),
        (ReportScope::empty(DeviceId::Group), 0x7E),
        (ReportScope::empty(DeviceId::FunctionBlock), 0x7F),
    ] {
        let message = inquiry(MessageDataControl::NoData, scope);
        let mut want = preamble(id, 0x42, destination_bytes());
        want.extend([0x00, 0, 0, 0, 0]);
        assert_eq!(message.encode().as_bytes().to_vec(), want, "{id:#x}");
        assert_eq!(
            decoded_message(payload(&want)).header().device_id,
            scope.device_id()
        );
    }
}

#[test]
fn a_message_report_inquiry_of_a_channel_carries_its_channelized_bitmaps() {
    let scope = ReportScope::Channel {
        channel: MidiChannel::new(5).unwrap(),
        controllers: ChannelControllerMessages::PROGRAM_CHANGE,
        notes: NoteDataMessages::POLY_PRESSURE,
    };
    let message = inquiry(MessageDataControl::NonDefault, scope);
    let mut want = preamble(0x05, 0x42, destination_bytes());
    want.extend([0x01, 0x00, 0x00, 0b1_0000, 0b10]);
    assert_eq!(message.encode().as_bytes().to_vec(), want);
    assert_eq!(decoded_message(payload(&want)), message);
}

#[test]
fn a_message_report_inquiry_that_table_43_forbids_is_malformed() {
    let mut want = preamble(0x7F, 0x42, destination_bytes());
    want.extend([0x00, 0, 0, 0, 0]);
    // A reserved Message Data Control.
    for control in [0x02, 0x40, 0x7E] {
        want[13] = control;
        let got = not_understood(payload(&want));
        assert_eq!(got.reason, message::Reason::Malformed, "{control:#x}");
        let Some(message::Message::Management(management::Message::Nak(management::Nak {
            nak,
            ..
        }))) = got.nak(Muid::new(9).unwrap())
        else {
            panic!("a NAK");
        };
        assert_eq!(nak.status, nak::Status::Malformed);
    }
    want[13] = 0x00;
    // System Messages requested of a Channel or a Group.
    for id in [0x03, 0x7E] {
        let mut requested = want.clone();
        requested[1] = id;
        requested[14] = 0x01;
        assert_eq!(
            not_understood(payload(&requested)).reason,
            message::Reason::Malformed,
            "{id:#x}"
        );
    }
    // A body too short.
    assert_eq!(
        not_understood(payload(&want[..17])).reason,
        message::Reason::Malformed
    );
    // The reserved byte is not read, and a reserved bit is dropped.
    let mut requested = want.clone();
    requested[15] = 0x7F;
    requested[16] = 0x7F;
    let message::Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportInquiry(
        process_inquiry::MidiMessageReportInquiry { scope, .. },
    )) = decoded_message(payload(&requested))
    else {
        panic!()
    };
    assert_eq!(scope.controllers(), ChannelControllerMessages::all());
}

#[test]
fn the_message_report_reply_is_table_45_on_the_inquirys_device_id() {
    let scope = ReportScope::Group {
        controllers: ChannelControllerMessages::CONTROL_CHANGE
            | ChannelControllerMessages::REGISTERED_CONTROLLER,
        notes: NoteDataMessages::empty(),
    };
    let message = message::Message::ProcessInquiry(
        process_inquiry::Message::MidiMessageReportReply(process_inquiry::MidiMessageReportReply {
            message_format_version: MESSAGE_FORMAT_VERSION,
            source: Muid::new(SOURCE_MUID).unwrap(),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            scope,
        }),
    );
    let mut want = preamble(0x7E, 0x43, destination_bytes());
    want.extend([0x00, 0x00, 0b110, 0x00]);
    assert_eq!(message.encode().as_bytes().to_vec(), want);
    assert_eq!(decoded_message(payload(&want)), message);
    // System bits on a Group.
    want[13] = 0x01;
    assert_eq!(
        not_understood(payload(&want)).reason,
        message::Reason::Malformed
    );
}

#[test]
fn the_end_of_message_report_is_table_46_with_no_body() {
    for (address, id) in [
        (channel(7), 0x07),
        (DeviceId::Group, 0x7E),
        (DeviceId::FunctionBlock, 0x7F),
    ] {
        let message =
            message::Message::ProcessInquiry(process_inquiry::Message::EndOfMidiMessageReport(
                process_inquiry::EndOfMidiMessageReport {
                    header: header_on(address),
                    destination: Muid::new(DESTINATION_MUID).unwrap(),
                },
            ));
        let want = preamble(id, 0x44, destination_bytes());
        assert_eq!(message.encode().as_bytes().to_vec(), want);
        assert_eq!(decoded_message(payload(&want)), message);
    }
}

/// Spec: m2-101/3.3.3#3
#[test]
fn a_process_inquiry_message_to_the_broadcast_muid_is_not_read() {
    for sub in 0x40..=0x44 {
        let bytes = preamble(0x7F, sub, [0x7F; 4]);
        assert_eq!(
            not_understood(payload(&bytes)).reason,
            message::Reason::WrongDestination,
            "{sub:#x}"
        );
    }
}

#[test]
fn the_sub_id2s_are_those_of_appendix_d_category_4() {
    assert_eq!(process_inquiry::CapabilitiesInquiry::SUB_ID_2.get(), 0x40);
    assert_eq!(process_inquiry::CapabilitiesReply::SUB_ID_2.get(), 0x41);
    assert_eq!(
        process_inquiry::MidiMessageReportInquiry::SUB_ID_2.get(),
        0x42
    );
    assert_eq!(
        process_inquiry::MidiMessageReportReply::SUB_ID_2.get(),
        0x43
    );
    assert_eq!(
        process_inquiry::EndOfMidiMessageReport::SUB_ID_2.get(),
        0x44
    );
    // Sub-ID#2 0x45 is reserved.
    assert_eq!(
        not_understood(payload(&preamble(0x7F, 0x45, destination_bytes()))).reason,
        message::Reason::MessageNotSupported
    );
}
