//! The names of commands and fields, and the columns of the index list (RP-013 pp.17 to 20).

use tutti_universal_sysex::machine_control::{
    CommandName as C, InformationFieldName as F, MessageType as M,
};

/// Spec: rp-013/p.17#1
#[test]
fn each_command_has_the_code_and_type_of_the_index_list() {
    let rows: [(C, u8, M); 37] = [
        (C::STOP, 0x01, M::TransportControl),
        (C::PLAY, 0x02, M::TransportControl),
        (C::DEFERRED_PLAY, 0x03, M::TransportControl),
        (C::FAST_FORWARD, 0x04, M::TransportControl),
        (C::REWIND, 0x05, M::TransportControl),
        (C::RECORD_STROBE, 0x06, M::TransportControl),
        (C::RECORD_EXIT, 0x07, M::TransportControl),
        (C::RECORD_PAUSE, 0x08, M::TransportControl),
        (C::PAUSE, 0x09, M::TransportControl),
        (C::EJECT, 0x0A, M::TransportControl),
        (C::CHASE, 0x0B, M::Synchronization),
        (C::COMMAND_ERROR_RESET, 0x0C, M::ReadWrite),
        (C::MMC_RESET, 0x0D, M::TransportControl),
        (C::WRITE, 0x40, M::ReadWrite),
        (C::MASKED_WRITE, 0x41, M::ReadWrite),
        (C::READ, 0x42, M::ReadWrite),
        (C::UPDATE, 0x43, M::ReadWrite),
        (C::LOCATE, 0x44, M::TransportControl),
        (C::VARIABLE_PLAY, 0x45, M::TransportControl),
        (C::SEARCH, 0x46, M::TransportControl),
        (C::SHUTTLE, 0x47, M::TransportControl),
        (C::STEP, 0x48, M::TransportControl),
        (C::ASSIGN_SYSTEM_MASTER, 0x49, M::Synchronization),
        (C::GENERATOR_COMMAND, 0x4A, M::Generator),
        (C::MIDI_TIME_CODE_COMMAND, 0x4B, M::MidiTimeCode),
        (C::MOVE, 0x4C, M::Mathematics),
        (C::ADD, 0x4D, M::Mathematics),
        (C::SUBTRACT, 0x4E, M::Mathematics),
        (C::DROP_FRAME_ADJUST, 0x4F, M::Mathematics),
        (C::PROCEDURE, 0x50, M::Procedure),
        (C::EVENT, 0x51, M::Event),
        (C::GROUP, 0x52, M::Communications),
        (C::COMMAND_SEGMENT, 0x53, M::Communications),
        (C::DEFERRED_VARIABLE_PLAY, 0x54, M::TransportControl),
        (C::RECORD_STROBE_VARIABLE, 0x55, M::TransportControl),
        (C::WAIT, 0x7C, M::Communications),
        (C::RESUME, 0x7F, M::Communications),
    ];
    for (name, code, kind) in rows {
        assert_eq!(name.code().get(), code, "{name:?}");
        assert_eq!(name.message_type(), Some(kind), "{name:?}");
    }
}

/// Spec: rp-013/p.18#1
#[test]
fn each_field_has_the_code_type_and_access_of_the_index_list() {
    // The code, the message type, and `r` to read, `w` to read and write.
    let rows: [(F, u8, M, &str); 55] = [
        (F::SELECTED_TIME_CODE, 0x01, M::TimeCode, "w"),
        (F::SELECTED_MASTER_CODE, 0x02, M::Synchronization, "r"),
        (F::REQUESTED_OFFSET, 0x03, M::Synchronization, "w"),
        (F::ACTUAL_OFFSET, 0x04, M::Synchronization, "r"),
        (F::LOCK_DEVIATION, 0x05, M::Synchronization, "r"),
        (F::GENERATOR_TIME_CODE, 0x06, M::Generator, "w"),
        (F::MIDI_TIME_CODE_INPUT, 0x07, M::MidiTimeCode, "r"),
        (F::GP0, 0x08, M::Mathematics, "w"),
        (F::GP1, 0x09, M::Mathematics, "w"),
        (F::GP2, 0x0A, M::Mathematics, "w"),
        (F::GP3, 0x0B, M::Mathematics, "w"),
        (F::GP4, 0x0C, M::Mathematics, "w"),
        (F::GP5, 0x0D, M::Mathematics, "w"),
        (F::GP6, 0x0E, M::Mathematics, "w"),
        (F::GP7, 0x0F, M::Mathematics, "w"),
        (F::SIGNATURE, 0x40, M::ReadWrite, "r"),
        (F::UPDATE_RATE, 0x41, M::ReadWrite, "w"),
        (F::RESPONSE_ERROR, 0x42, M::ReadWrite, ""),
        (F::COMMAND_ERROR, 0x43, M::ReadWrite, "r"),
        (F::COMMAND_ERROR_LEVEL, 0x44, M::ReadWrite, "w"),
        (F::TIME_STANDARD, 0x45, M::TimeCode, "w"),
        (F::SELECTED_TIME_CODE_SOURCE, 0x46, M::TimeCode, "w"),
        (F::SELECTED_TIME_CODE_USERBITS, 0x47, M::TimeCode, "r"),
        (F::MOTION_CONTROL_TALLY, 0x48, M::TransportControl, "r"),
        (F::VELOCITY_TALLY, 0x49, M::TransportControl, "r"),
        (F::STOP_MODE, 0x4A, M::TransportControl, "w"),
        (F::FAST_MODE, 0x4B, M::TransportControl, "w"),
        (F::RECORD_MODE, 0x4C, M::TransportControl, "w"),
        (F::RECORD_STATUS, 0x4D, M::TransportControl, "r"),
        (F::TRACK_RECORD_STATUS, 0x4E, M::TransportControl, "r"),
        (F::TRACK_RECORD_READY, 0x4F, M::TransportControl, "w"),
        (F::GLOBAL_MONITOR, 0x50, M::TransportControl, "w"),
        (F::RECORD_MONITOR, 0x51, M::TransportControl, "w"),
        (F::TRACK_SYNC_MONITOR, 0x52, M::TransportControl, "w"),
        (F::TRACK_INPUT_MONITOR, 0x53, M::TransportControl, "w"),
        (F::STEP_LENGTH, 0x54, M::TransportControl, "w"),
        (F::PLAY_SPEED_REFERENCE, 0x55, M::TransportControl, "w"),
        (F::FIXED_SPEED, 0x56, M::TransportControl, "w"),
        (F::LIFTER_DEFEAT, 0x57, M::TransportControl, "w"),
        (F::CONTROL_DISABLE, 0x58, M::TransportControl, "w"),
        (F::RESOLVED_PLAY_MODE, 0x59, M::Synchronization, "w"),
        (F::CHASE_MODE, 0x5A, M::Synchronization, "w"),
        (F::GENERATOR_COMMAND_TALLY, 0x5B, M::Generator, "r"),
        (F::GENERATOR_SET_UP, 0x5C, M::Generator, "w"),
        (F::GENERATOR_USERBITS, 0x5D, M::Generator, "w"),
        (F::MIDI_TIME_CODE_COMMAND_TALLY, 0x5E, M::MidiTimeCode, "r"),
        (F::MIDI_TIME_CODE_SET_UP, 0x5F, M::MidiTimeCode, "w"),
        (F::PROCEDURE_RESPONSE, 0x60, M::Procedure, "r"),
        (F::EVENT_RESPONSE, 0x61, M::Event, "r"),
        (F::TRACK_MUTE, 0x62, M::TransportControl, "w"),
        (F::VITC_INSERT_ENABLE, 0x63, M::Generator, "w"),
        (F::RESPONSE_SEGMENT, 0x64, M::Communications, ""),
        (F::FAILURE, 0x65, M::TransportControl, ""),
        (F::WAIT, 0x7C, M::Communications, ""),
        (F::RESUME, 0x7F, M::Communications, ""),
    ];
    for (name, code, kind, access) in rows {
        assert_eq!(name.code().get(), code, "{name:?}");
        assert_eq!(name.message_type(), Some(kind), "{name:?}");
        assert_eq!(name.is_readable(), !access.is_empty(), "{name:?}");
        assert_eq!(name.is_writable(), access == "w", "{name:?}");
    }
}

/// Spec: rp-013/p.18#2
#[test]
fn a_short_time_code_is_read_only_and_of_the_type_of_its_standard_one() {
    let short = F::GP0.short_name().unwrap();
    assert_eq!(short.code().get(), 0x28);
    assert_eq!(short.message_type(), Some(M::Mathematics));
    assert!(short.is_readable() && !short.is_writable());
    assert_eq!(F::SIGNATURE.short_name(), None);
    assert_eq!(F::SIGNATURE.standard_name(), F::SIGNATURE);
}
