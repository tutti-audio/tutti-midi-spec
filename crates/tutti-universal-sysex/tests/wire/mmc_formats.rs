//! The bytes of the Machine Control commands and information fields (RP-013), each read from the
//! bytes of the specification's format and written back as them.

use tutti_midi1::U7;
use tutti_midi1::data_types::U4;
use tutti_ump::sysex7;
use tutti_universal_sysex::machine_control::generator::{
    Action, JamMode, JamReference, RunReference, SetUp, Tally,
};
use tutti_universal_sysex::machine_control::mtc as output;
use tutti_universal_sysex::machine_control::{
    Arithmetic, ChaseMode, Command, CommandSuccess, Direction, EventDirection, EventFlags,
    EventResponse, FastMode, GlobalMonitor, InformationField, InformationFieldName, MaskedWrite,
    Move, PlaySpeedReference, Position, RecordActivity, RecordMode, RecordMonitor, RecordStatus,
    ResolvedPlayMode, Sequence, Sign, Speed, StopMode, SupportBitmap, SystemMaster, TimeCodeName,
    TimeCodeSource, TriggerSource, UserBitFlags, UserBits,
};
use tutti_universal_sysex::universal::RealTime;
use tutti_universal_sysex::{DeviceId, Read, Universal, read};

fn parse(sub_id: u8, data: &[u8]) -> Read {
    let bytes = [&[0xF0, 0x7F, 0x01, sub_id][..], data, &[0xF7]].concat();
    read(sysex7::Message::try_from(&bytes[..]).expect("a framed message"))
}

fn commands(data: &[u8]) -> Vec<Command> {
    match parse(0x06, data) {
        Read::Universal(addressed) => match addressed.message {
            Universal::RealTime(RealTime::MachineControl(commands)) => commands.iter().collect(),
            other => panic!("{other:?}"),
        },
        other => panic!("{data:02X?}: {other:?}"),
    }
}

/// Reads `data` as `command` alone and writes `command` as `data`.
fn command(data: &[u8], command: Command) {
    assert_eq!(commands(data), [command], "{data:02X?}");
    let mut list = Sequence::<Command>::new();
    list.push(&command).expect("fits a message");
    assert_eq!(written(list.as_slice()), data);
}

/// Reads `data` as `field` alone and writes `field` as `data`.
fn field(data: &[u8], field: InformationField) {
    match parse(0x07, data) {
        Read::MachineControlResponse { fields, .. } => {
            assert_eq!(fields.iter().collect::<Vec<_>>(), [field], "{data:02X?}");
        }
        other => panic!("{data:02X?}: {other:?}"),
    }
    let mut list = Sequence::<InformationField>::new();
    list.push(&field).expect("fits a message");
    assert_eq!(written(list.as_slice()), data);
}

fn written(data: &[U7]) -> Vec<u8> {
    data.iter().map(|byte| byte.get()).collect()
}

fn name(code: u8) -> InformationFieldName {
    InformationFieldName::base(U7::new(code).unwrap()).unwrap()
}

fn user_bits() -> (UserBits, [u8; 9]) {
    let bytes = [1, 2, 3, 4, 5, 6, 7, 8, 0b101];
    let groups = [1, 2, 3, 4, 5, 6, 7, 8].map(|n| U4::new(n).unwrap());
    let flags = UserBitFlags {
        secondary_time_code: true,
        group_flag_1: false,
        group_flag_0: true,
    };
    (UserBits { groups, flags }, bytes)
}

/// The codes 78 to 7F are followed by the next command, with no count between.
///
/// Spec: rp-013/p.6#78
#[test]
fn a_handshake_code_carries_no_count() {
    let read = commands(&[0x78, 0x01]);
    assert!(
        matches!(read[..], [Command::Reserved(_), Command::Stop]),
        "{read:?}"
    );
    command(&[0x7C], Command::Wait);
    command(&[0x7F], Command::Resume);
}

/// USERBITS are nine bytes, a group of four bits in each of eight and the flags in the last.
///
/// Spec: rp-013/p.9#4, rp-013/p.56#2, rp-013/p.69#2
#[test]
fn user_bits_are_nine_bytes() {
    let (bits, bytes) = user_bits();
    let of = |name| [&[name, 9][..], &bytes].concat();
    field(&of(0x47), InformationField::SelectedTimeCodeUserbits(bits));
    field(&of(0x5D), InformationField::GeneratorUserBits(bits));
}

/// Spec: rp-013/p.26#3
#[test]
fn a_masked_write_names_a_field_a_byte_a_mask_and_data() {
    let write = MaskedWrite {
        field: name(0x4F),
        byte: U7::new(1).unwrap(),
        mask: U7::new(0x60).unwrap(),
        data: U7::new(0x20).unwrap(),
    };
    command(&[0x41, 4, 0x4F, 1, 0x60, 0x20], Command::MaskedWrite(write));
}

/// Spec: rp-013/p.31#4, rp-013/p.31#5, rp-013/p.31#8
#[test]
fn a_master_a_generator_and_a_time_code_command_take_one_byte() {
    let five = SystemMaster::Device(DeviceId::new(5).unwrap());
    command(&[0x49, 1, 5], Command::AssignSystemMaster(five));
    command(
        &[0x49, 1, 0x7F],
        Command::AssignSystemMaster(SystemMaster::Nobody),
    );
    for (byte, action) in [(0, Action::Stop), (1, Action::Run), (2, Action::CopyJam)] {
        command(&[0x4A, 1, byte], Command::GeneratorCommand(action));
    }
    for (byte, action) in [(0, output::Action::Off), (2, output::Action::Follow)] {
        command(&[0x4B, 1, byte], Command::MidiTimeCodeCommand(action));
    }
}

/// MOVE, ADD, SUBTRACT and DROP FRAME ADJUST name the destination first.
///
/// Spec: rp-013/p.32#1, rp-013/p.32#7, rp-013/p.34#3
#[test]
fn a_calculation_names_its_destination_then_its_sources() {
    let moved = Move {
        destination: name(0x08),
        source: name(0x01),
    };
    command(&[0x4C, 2, 0x08, 0x01], Command::Move(moved));
    let sum = Arithmetic {
        destination: name(0x09),
        first: name(0x01),
        second: name(0x08),
    };
    command(&[0x4D, 3, 0x09, 0x01, 0x08], Command::Add(sum));
    command(&[0x4E, 3, 0x09, 0x01, 0x08], Command::Subtract(sum));
    command(&[0x4F, 1, 0x08], Command::DropFrameAdjust(name(0x08)));
}

/// A general purpose register reads with the sign bit of its frames byte set.
///
/// Spec: rp-013/p.47#1
#[test]
fn a_register_holds_a_negative_time() {
    let data = [0x08, 0x60, 0x00, 0x01, 0x42, 0x00];
    let Read::MachineControlResponse { fields, .. } = parse(0x07, &data) else {
        panic!("a response");
    };
    let Some(InformationField::TimeCode(TimeCodeName::Gp0, code)) = fields.iter().next() else {
        panic!("{fields:?}");
    };
    assert_eq!(code.label.sign(), Sign::Negative);
    assert_eq!(Position::try_from(code).unwrap().label, code.label);
}

/// Spec: rp-013/p.55#3, rp-013/p.58#8, rp-013/p.59#5, rp-013/p.60#1, rp-013/p.61#1
#[test]
fn the_source_and_the_modes_are_one_byte_each() {
    use InformationField as F;
    for (byte, value) in [
        (0x00, TimeCodeSource::Ltc),
        (0x01, TimeCodeSource::Vitc),
        (0x02, TimeCodeSource::TapeCounter),
        (0x04, TimeCodeSource::AutoVitcLtc),
    ] {
        field(&[0x46, 1, byte], F::SelectedTimeCodeSource(value));
    }
    field(&[0x4A, 1, 0], F::StopMode(StopMode::Disabled));
    field(&[0x4A, 1, 1], F::StopMode(StopMode::Enabled));
    field(&[0x4B, 1, 0], F::FastMode(FastMode::Unmonitored));
    field(&[0x4B, 1, 1], F::FastMode(FastMode::Monitored));
    for (byte, value) in [
        (0, RecordMode::Disabled),
        (1, RecordMode::Insert),
        (2, RecordMode::Assemble),
        (4, RecordMode::Rehearse),
        (5, RecordMode::CrashRecord),
    ] {
        field(&[0x4C, 1, byte], F::RecordMode(value));
    }
    let status = RecordStatus {
        activity: RecordActivity::RecordPause,
        record_inhibited: true,
        rehearse_inhibited: false,
        no_tracks_active: true,
    };
    field(&[0x4D, 1, 0b101_0110], F::RecordStatus(status));
}

/// Spec: rp-013/p.58#6
#[test]
fn the_velocity_tally_is_a_standard_speed() {
    let play = Speed::new(
        Direction::Reverse,
        0.try_into().unwrap(),
        0x4000.try_into().unwrap(),
    );
    field(
        &[0x49, 3, 0x41, 0x00, 0x00],
        InformationField::VelocityTally(play),
    );
}

/// Spec: rp-013/p.62#2, rp-013/p.63#1, rp-013/p.65#2, rp-013/p.65#5, rp-013/p.67#1,
/// rp-013/p.67#5
#[test]
fn the_monitors_references_and_speeds_are_one_byte_each() {
    use InformationField as F;
    field(
        &[0x50, 1, 0],
        F::GlobalMonitor(GlobalMonitor::PlaybackSynchronous),
    );
    field(&[0x50, 1, 1], F::GlobalMonitor(GlobalMonitor::Input));
    field(
        &[0x50, 1, 2],
        F::GlobalMonitor(GlobalMonitor::PlaybackRepro),
    );
    field(&[0x51, 1, 0], F::RecordMonitor(RecordMonitor::RecordOnly));
    field(
        &[0x51, 1, 1],
        F::RecordMonitor(RecordMonitor::RecordOrNonPlay),
    );
    field(
        &[0x51, 1, 2],
        F::RecordMonitor(RecordMonitor::RecordOrRecordReady),
    );
    field(
        &[0x55, 1, 0],
        F::PlaySpeedReference(PlaySpeedReference::Internal),
    );
    field(
        &[0x55, 1, 1],
        F::PlaySpeedReference(PlaySpeedReference::External),
    );
    for speed in [0x3F, 0x40, 0x41] {
        field(&[0x56, 1, speed], F::FixedSpeed(U7::new(speed).unwrap()));
    }
    field(&[0x59, 1, 0], F::ResolvedPlayMode(ResolvedPlayMode::Normal));
    field(
        &[0x59, 1, 1],
        F::ResolvedPlayMode(ResolvedPlayMode::FreeResolve),
    );
    field(&[0x5A, 1, 0], F::ChaseMode(ChaseMode::AbsoluteStandard));
    field(&[0x5A, 1, 1], F::ChaseMode(ChaseMode::AbsoluteResolve));
}

/// The generator's tally puts the frame reference lost in bit 5, the source lost in bit 4 and
/// the success level in the low three bits; its set up is the references, the source and the
/// jam mode.
///
/// Spec: rp-013/p.68#1, rp-013/p.68#4
#[test]
fn the_generator_tally_and_set_up_are_counted() {
    let tally = Tally {
        command: Action::CopyJam,
        frame_sync_lost: true,
        source_lost: false,
        success: CommandSuccess::Successful,
    };
    field(
        &[0x5B, 2, 2, 0b10_0001],
        InformationField::GeneratorCommandTally(tally),
    );
    let set_up = SetUp {
        run: RunReference::External,
        jam: JamReference::External,
        source: name(0x01),
        mode: JamMode::FreeRun,
    };
    field(
        &[0x5C, 3, 0x11, 0x01, 1],
        InformationField::GeneratorSetUp(set_up),
    );
}

/// Spec: rp-013/p.69#4, rp-013/p.70#1
#[test]
fn the_time_code_output_tally_and_set_up_are_counted() {
    let tally = output::Tally {
        command: output::Action::Follow,
        success: CommandSuccess::Successful,
    };
    field(&[0x5E, 2, 2, 1], InformationField::MtcCommandTally(tally));
    let set_up = output::SetUp {
        flags: output::Flags {
            send_while_stopped: true,
            full_messages_stopped: false,
            send_while_fast: true,
            full_messages_fast: false,
            send_user_bits: false,
            mute_response_cable: false,
        },
        source: name(0x06),
    };
    field(&[0x5F, 2, 0b101, 0x06], InformationField::MtcSetUp(set_up));
}

/// Spec: rp-013/p.71#8
#[test]
fn an_event_response_is_the_event_and_its_command() {
    let data = [0x61, 9, 3, 0b101_0010, 0x01, 0x60, 0, 2, 0, 0, 0x02];
    let Read::MachineControlResponse { fields, .. } = parse(0x07, &data) else {
        panic!("a response");
    };
    let Some(InformationField::EventResponse(response)) = fields.iter().next() else {
        panic!("{fields:?}");
    };
    let EventResponse::Event {
        event,
        flags,
        trigger_source,
        time,
        command,
    } = response
    else {
        panic!("{response:?}");
    };
    let expected = EventFlags {
        direction: EventDirection::Either,
        all_speeds: true,
        keep: true,
    };
    assert_eq!((event.get(), flags), (3, expected));
    assert_eq!(trigger_source, TriggerSource::SelectedTimeCode);
    assert_eq!(time.label.time_code().timecode().seconds(), 2);
    assert_eq!(command.iter().collect::<Vec<_>>(), [Command::Play]);
    field(&data, InformationField::EventResponse(response));
}

/// Spec: rp-013/p.73#6
#[test]
fn a_failure_is_counted_text() {
    for text in [&b""[..], b"tape"] {
        let data = [&[0x65, u8::try_from(text.len()).unwrap()][..], text].concat();
        let fragment = text.try_into().unwrap();
        field(&data, InformationField::Failure(fragment));
    }
}

/// Each 32 names take five bytes of a support bitmap, seven names in each of four and four in
/// the fifth, the lowest name in bit 0.
///
/// Spec: rp-013/p.48#5
#[test]
fn a_support_bitmap_takes_five_bytes_for_32_names() {
    let only = |byte: usize, bit: u8| {
        let mut bytes = [0u8; 10];
        bytes[byte] = 1 << bit;
        SupportBitmap::try_from(&bytes[..]).unwrap()
    };
    for (code, byte, bit) in [(1, 0, 1), (7, 1, 0), (27, 3, 6), (31, 4, 3), (32, 5, 0)] {
        assert!(only(byte, bit).supports(name(code)), "{code}");
    }
}
