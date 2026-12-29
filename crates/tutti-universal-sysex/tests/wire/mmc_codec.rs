//! What the Machine Control codec takes and refuses (RP-013): the bits a WRITE ignores, fields
//! that are longer or longer than one message, and messages that go alone.

use tutti_midi1::U7;
use tutti_midi1::data_types::U4;
use tutti_test_support::range_contract::{RangeContract, check_range_contract};
use tutti_ump::sysex7;
use tutti_universal_sysex::machine_control::generator::RunReference;
use tutti_universal_sysex::machine_control::{
    BytesError, CodeStatus, Command, InformationField, Position, Reassembler, Segment,
    SegmentBytes, SegmentCount, SegmentPlace, Segments, Sequence, StandardTimeCode, SupportBitmap,
    SystemMaster, TimeTail, UserBitFlags, UserBits, VitcFirstLine, VitcSecondLine,
};
use tutti_universal_sysex::mtc::cueing::{SetUpType, Special};
use tutti_universal_sysex::mtc::{Labels, Rate, TimeCode};
use tutti_universal_sysex::universal::NonRealTime;
use tutti_universal_sysex::{DeviceId, Read, Recipient, Universal, read};

fn parse(bytes: &[u8]) -> Read {
    read(sysex7::Message::try_from(bytes).expect("a framed message"))
}

/// The commands a message of `data` gives, errors as their codes.
fn commands(data: &[u8]) -> Vec<Result<Command, u8>> {
    let bytes = [&[0xF0, 0x7F, 0x7F, 0x06][..], data, &[0xF7]].concat();
    match parse(&bytes) {
        Read::Universal(addressed) => match addressed.message {
            Universal::RealTime(tutti_universal_sysex::universal::RealTime::MachineControl(
                commands,
            )) => commands.iter().map(Ok).collect(),
            other => panic!("{other:?}"),
        },
        Read::MachineControlErrors { commands, .. } => commands
            .iter()
            .map(|command| command.map_err(|error| error.error.get()))
            .collect(),
        other => panic!("{data:02X?}: {other:?}"),
    }
}

/// The time code a WRITE of the five byte field `name` loads.
fn written(name: u8, data: [u8; 5]) -> StandardTimeCode {
    let message = [&[0x40, 0x06, name][..], &data].concat();
    match &commands(&message)[..] {
        [Ok(Command::Write(fields))] => match fields.iter().next() {
            Some(InformationField::TimeCode(_, code)) => code,
            other => panic!("{other:?}"),
        },
        other => panic!("{data:02X?} to {name:02X}: {other:?}"),
    }
}

const CLEAR: TimeTail = TimeTail::Status(CodeStatus {
    estimated: false,
    invalid: false,
    field_one: false,
    no_time_code: false,
});

/// 30 frames non-drop, 01:02:03:04, with color frame, blank, sign and status bits all set, and a
/// last byte that is no status (its reserved bits set).
const ALL_FLAGS: [u8; 5] = [0x61, 0x42, 0x43, 0x64, 0x7F];

/// SELECTED TIME CODE: c, k, g, i, e, v, d and n of the data are ignored.
///
/// Spec: rp-013/appendix-b#9
#[test]
fn a_write_to_selected_time_code_ignores_every_flag_and_the_last_byte() {
    let code = written(0x01, ALL_FLAGS);
    assert!(!code.label.is_color_frame() && !code.label.is_blank());
    assert_eq!(code.label.sign().get(), 0);
    let time = code.label.time_code().timecode();
    assert_eq!(
        [time.hours(), time.minutes(), time.seconds(), time.frames()],
        [1, 2, 3, 4]
    );
    assert_eq!(code.tail, CLEAR);
}

/// GENERATOR TIME CODE: every flag but the time type is ignored.
///
/// Spec: rp-013/appendix-b#19
#[test]
fn a_write_to_generator_time_code_keeps_the_time_type_only() {
    let code = written(0x06, ALL_FLAGS);
    assert!(!code.label.is_color_frame() && !code.label.is_blank());
    assert_eq!(code.label.sign().get(), 0);
    assert_eq!(code.label.time_code().rate(), Rate::Fps30);
    assert_eq!(code.tail, CLEAR);
}

/// REQUESTED OFFSET and GP0-GP7: `i` 0 loads subframes, `i` 1 ignores the byte and loads 00.
///
/// Spec: rp-013/appendix-b#15
#[test]
fn a_write_to_an_offset_or_register_loads_subframes_or_none() {
    for name in [0x03, 0x08, 0x0F] {
        let status_form = written(name, [0x61, 0x02, 0x43, 0x64, 0x7F]);
        assert!(!status_form.label.is_blank(), "{name:02X}");
        assert_eq!(status_form.label.sign().get(), 1, "{name:02X}");
        assert_eq!(Position::try_from(status_form).unwrap().subframes.get(), 0);
        let subframes = written(name, [0x61, 0x02, 0x43, 0x04, 50]);
        assert_eq!(Position::try_from(subframes).unwrap().subframes.get(), 50);
    }
    // The color frame bit is written to a register and ignored by the offset.
    assert!(written(0x08, [0x61, 0x42, 3, 4, 0]).label.is_color_frame());
    assert!(!written(0x03, [0x61, 0x42, 3, 4, 0]).label.is_color_frame());
}

/// The bitmaps of the base set and both extension sets are 20 bytes each.
///
/// Spec: rp-013/p.48#3
#[test]
fn a_signature_bitmap_reaches_the_second_extension_set() {
    let mut bits = [U7::MIN; 60];
    bits[59] = U7::new(0x08).unwrap();
    let bitmap = SupportBitmap::new(&bits).expect("sixty bytes");
    assert_eq!(bitmap.as_slice().len(), 60);
    let last = tutti_universal_sysex::machine_control::InformationFieldName::new(
        tutti_universal_sysex::machine_control::Extension::Second,
        U7::new(0x7F).unwrap(),
    )
    .unwrap();
    assert!(bitmap.supports(last));
    assert!(SupportBitmap::new(&[U7::MIN; 61]).is_none());

    // SIGNATURE with both arrays full is one field of 128 bytes, read from its segments.
    let mut string = vec![0x40, 126, 1, 0, 0, 0, 60];
    string.extend([0; 59]);
    string.push(0x08);
    string.push(60);
    string.extend([0; 59]);
    string.push(0x08);
    let string: Vec<U7> = string.iter().map(|&b| U7::new(b).unwrap()).collect();
    let mut reassembler = Reassembler::<InformationField>::new();
    let mut read = None;
    for segment in Segments::new(&string).unwrap() {
        if let Some(text) = reassembler.push(segment).unwrap() {
            read = text.iter().next();
        }
    }
    let Some(InformationField::Signature(signature)) = read else {
        panic!("{read:?}")
    };
    assert!(signature.commands.supports(last) && signature.fields.supports(last));
}

fn segment() -> Segment {
    Segment::new(
        SegmentPlace::First,
        SegmentCount::new(1).unwrap(),
        SegmentBytes::new(&[U7::new(0x4C).unwrap()]).unwrap(),
    )
}

/// Spec: rp-013/p.73#2
#[test]
fn a_response_segment_shares_its_message_with_no_response() {
    let level = InformationField::CommandErrorLevel(U7::MIN);
    let part = InformationField::ResponseSegment(segment());
    let mut after = Sequence::<InformationField>::new();
    after.push(&level).unwrap();
    assert!(after.push(&part).is_err());
    let mut before = Sequence::<InformationField>::new();
    before.push(&part).unwrap();
    assert!(before.push(&level).is_err());
    assert_eq!(before.iter().collect::<Vec<_>>(), [part]);
}

/// Spec: rp-013/p.2#15
#[test]
fn wait_and_resume_go_alone() {
    for handshake in [Command::Wait, Command::Resume] {
        let mut after = Sequence::<Command>::play();
        assert!(after.push(&handshake).is_err());
        let mut before = Sequence::<Command>::new();
        before.push(&handshake).unwrap();
        assert!(before.push(&Command::Play).is_err());
    }
    for handshake in [InformationField::Wait, InformationField::Resume] {
        let level = InformationField::CommandErrorLevel(U7::MIN);
        let mut before = Sequence::<InformationField>::new();
        before.push(&handshake).unwrap();
        assert!(before.push(&level).is_err());
        let mut after = Sequence::<InformationField>::new();
        after.push(&level).unwrap();
        assert!(after.push(&handshake).is_err());
    }
}

/// A counted command or field may grow: what is defined is read and the rest passed over. A
/// shorter one is refused.
#[test]
fn a_longer_counted_field_is_read_as_far_as_it_is_defined() {
    // STEP with one byte more, then PLAY.
    assert_eq!(
        commands(&[0x48, 0x02, 0x05, 0x33, 0x02]),
        commands(&[0x48, 0x01, 0x05, 0x02])
    );
    // RECORD MODE inside a WRITE, its count 2. The list keeps the bytes as received.
    let written = |wire: &[u8]| match commands(wire).as_slice() {
        [Ok(Command::Write(fields))] => fields.iter().collect::<Vec<_>>(),
        other => panic!("{other:02X?}"),
    };
    assert_eq!(
        written(&[0x40, 0x04, 0x4C, 0x02, 0x01, 0x55]),
        written(&[0x40, 0x03, 0x4C, 0x01, 0x01])
    );
    // LOCATE [TARGET] with a byte after the time.
    assert_eq!(
        commands(&[0x44, 0x07, 0x01, 1, 2, 3, 4, 5, 9]),
        commands(&[0x44, 0x06, 0x01, 1, 2, 3, 4, 5])
    );
    assert!(commands(&[0x48, 0x00])[0].is_err());
    assert!(commands(&[0x44, 0x05, 0x01, 1, 2, 3, 4])[0].is_err());
}

/// A longer PROCEDURE [EXECUTE] of the procedure it is in still runs itself.
#[test]
fn a_longer_execute_is_still_recursive() {
    assert_eq!(
        commands(&[0x50, 0x07, 0x00, 0x05, 0x50, 0x03, 0x03, 0x05, 0x00]),
        [Err(0x47)]
    );
}

/// A set-up's special codes 01 to 04 ignore the time: an impossible one still reads.
#[test]
fn a_special_set_up_that_ignores_its_time_takes_any_time() {
    let set_up = |code: u8| {
        // Minute 99, frame 99 at 25 frames a second.
        parse(&[
            0xF0, 0x7E, 0x7F, 0x04, 0x00, 0x20, 99, 0, 99, 0, code, 0x00, 0xF7,
        ])
    };
    for (code, special) in [
        (1, Special::EnableEventList),
        (2, Special::DisableEventList),
        (3, Special::ClearEventList),
        (4, Special::SystemStop),
    ] {
        let Read::Universal(addressed) = set_up(code) else {
            panic!("{code}: {:?}", set_up(code))
        };
        let Universal::NonRealTime(NonRealTime::MidiTimeCode(set_up)) = addressed.message else {
            panic!("a set-up")
        };
        assert_eq!(set_up.action, SetUpType::Special(special));
        assert_eq!(set_up.time.time_code.rate(), Rate::Fps25);
        assert_eq!(set_up.time.time_code.timecode().frame_count(), 0);
    }
    // Time Code Offset and Event List Request use the time.
    for code in [0, 5] {
        assert!(matches!(set_up(code), Read::Malformed { .. }), "{code}");
    }
}

/// RP-013 p.26: a masked write takes a field whose bitmap starts after the count, today a track
/// bitmap (`4F`, `52`, `53`, `62`).
///
/// Spec: rp-013/p.26#5
#[test]
fn a_masked_write_takes_a_track_bitmap_only() {
    let masked = |name: u8| commands(&[0x41, 0x04, name, 0x00, 0x7F, 0x01]);
    for name in [0x4F, 0x52, 0x53, 0x62] {
        assert!(matches!(masked(name)[..], [Ok(_)]), "{name:02X}");
    }
    // 4E is read only; 4C is not a bitmap.
    assert_eq!(masked(0x4E), [Err(0x61)]);
    assert_eq!(masked(0x4C), [Err(0x43)]);
}

/// RP-013 pp.36-37: the trigger source is `01`, `02`, `06` or `07` and the time name a register
/// `08` to `0F`.
///
/// Spec: rp-013/p.36#10
#[test]
fn an_event_takes_a_time_code_and_a_register() {
    let define =
        |source: u8, time: u8| commands(&[0x51, 0x07, 0x00, 0x01, 0x00, source, time, 0x01, 0x01]);
    for source in [1, 2, 6, 7] {
        for time in [0x08, 0x0F] {
            let got = commands(&[0x51, 0x06, 0x00, 0x01, 0x00, source, time, 0x02]);
            assert!(matches!(got[..], [Ok(_)]), "{source} {time}: {got:?}");
        }
    }
    assert_eq!(define(3, 0x08), [Err(0x45)]);
    assert_eq!(define(1, 0x10), [Err(0x43)]);
}

/// RP-013 p.47: the short fields `21` to `2F` are read only.
///
/// Spec: rp-013/p.47#2
#[test]
fn no_write_loads_a_short_field() {
    for name in 0x21..=0x2F {
        assert_eq!(
            commands(&[0x40, 0x03, name, 0x00, 0x00]),
            [Err(0x61)],
            "{name:02X}"
        );
    }
}

/// RP-013 pp.55 and 58-72: a `7F` that selects the local choice is written and never read back.
///
/// Spec: rp-013/p.55#9
#[test]
fn a_response_reports_no_local_selection() {
    // RECORD MODE 7F.
    let load = commands(&[0x40, 0x03, 0x4C, 0x01, 0x7F]);
    let [Ok(Command::Write(fields))] = load.as_slice() else {
        panic!("{load:?}");
    };
    let response = [0xF0, 0x7F, 0x01, 0x07, 0x4C, 0x01, 0x7F, 0xF7];
    assert!(matches!(parse(&response), Read::Malformed { .. }));
    assert_eq!(
        fields.payload(DeviceId::new(1).unwrap()),
        Err(BytesError::WriteOnlyValue)
    );
}

/// RP-013 pp.2 and 31: WAIT, RESUME and ASSIGN SYSTEM MASTER go to all devices.
///
/// Spec: rp-013/p.2#16, rp-013/p.31#2
#[test]
fn a_handshake_and_a_master_assignment_go_to_all_devices() {
    let one = Recipient::from(U7::new(3).unwrap());
    let mut wait = Sequence::<Command>::new();
    wait.push(&Command::Wait).unwrap();
    assert_eq!(wait.payload(one).as_bytes()[1], 0x7F);
    let mut master = Sequence::<Command>::new();
    master
        .push(&Command::AssignSystemMaster(SystemMaster::Nobody))
        .unwrap();
    assert_eq!(master.payload(one).as_bytes()[1], 0x7F);
    assert_eq!(Sequence::stop().payload(one).as_bytes()[1], 3);
}

/// RP-013 p.40: a message that is no segment ends the string in progress, except WAIT and RESUME.
#[test]
fn a_reassembler_cancels_itself_but_not_for_a_handshake() {
    let string = [U7::new(0x02).unwrap(); 60];
    let mut segments = Segments::new(&string).unwrap();
    let mut first = Sequence::<Command>::new();
    first
        .push(&Command::CommandSegment(segments.next().unwrap()))
        .unwrap();
    let mut reassembler = Reassembler::<Command>::new();
    for handshake in [Command::Wait, Command::Resume] {
        reassembler.push_message(first.commands()).unwrap();
        let mut message = Sequence::<Command>::new();
        message.push(&handshake).unwrap();
        assert!(
            reassembler
                .push_message(message.commands())
                .unwrap()
                .is_some()
        );
        assert!(reassembler.is_in_progress());
        reassembler.cancel();
    }
    reassembler.push_message(first.commands()).unwrap();
    reassembler
        .push_message(Sequence::stop().commands())
        .unwrap();
    assert!(!reassembler.is_in_progress());
}

/// RP-013 p.72: control `00`, `01` or `7F`, a first line `06` to `14`, a second `08` to `16`,
/// each or `7F`, the second more than the first plus one.
///
/// Spec: rp-013/p.72#5, rp-013/p.72#6
#[test]
fn vitc_insert_lines_are_bounded_and_apart() {
    let field = |control: u8, first: u8, second: u8| {
        commands(&[0x40, 0x05, 0x63, 0x03, control, first, second])
    };
    for good in [
        (0, 0x0A, 0x0C),
        (1, 0x12, 0x14),
        (0x7F, 0x7F, 0x7F),
        (1, 0x06, 0x16),
    ] {
        let got = field(good.0, good.1, good.2);
        assert!(matches!(got[..], [Ok(_)]), "{good:?}: {got:?}");
    }
    for bad in [
        (2, 0x0A, 0x0C),
        (1, 0x05, 0x0C),
        (1, 0x15, 0x16),
        (1, 0x06, 0x07),
        (1, 0x06, 0x17),
        (1, 0x0A, 0x0B),
    ] {
        assert_eq!(field(bad.0, bad.1, bad.2), [Err(0x62)], "{bad:?}");
    }
}

/// RP-013 p.9: the invalid code flag says nothing when the code is estimated.
///
/// Spec: rp-013/p.9#3, rp-002/3.2.1#3
#[test]
fn an_estimated_code_is_not_unconfirmed() {
    for (estimated, invalid, unconfirmed) in [
        (false, false, false),
        (false, true, true),
        (true, true, false),
        (true, false, false),
    ] {
        let status = CodeStatus {
            estimated,
            invalid,
            field_one: false,
            no_time_code: false,
        };
        assert_eq!(status.is_unconfirmed(), unconfirmed);
    }
}

/// RP-013 p.10: a time code in the user bits is BCD, frames first, units before tens; characters
/// are read as groups `hg fe dc ba`.
///
/// Spec: rp-013/p.10#3, rp-013/p.10#4
#[test]
fn user_bits_give_a_time_code_and_characters() {
    let bits = |nibbles: [u8; 8], secondary_time_code| UserBits {
        groups: nibbles.map(|n| U4::new(n).unwrap()),
        flags: UserBitFlags {
            secondary_time_code,
            group_flag_1: false,
            group_flag_0: false,
        },
    };
    // 23:59:58:29, the flag bits of each tens digit set.
    let time = bits([9, 0xE, 8, 0xD, 9, 0xD, 3, 0xE], true);
    assert_eq!(
        time.secondary_time_code(),
        Some(Labels {
            hours: 23,
            minutes: 59,
            seconds: 58,
            frames: 29
        })
    );
    assert_eq!(
        bits([0, 0, 0, 0, 0, 0, 0, 0], false).secondary_time_code(),
        None
    );
    assert_eq!(
        bits([0xA, 0, 0, 0, 0, 0, 0, 0], true).secondary_time_code(),
        None
    );
    assert_eq!(
        bits([1, 2, 3, 4, 5, 6, 7, 8], false).to_bytes(),
        [0x87, 0x65, 0x43, 0x21]
    );
}

/// RP-013 p.69, the internal crystal frame rate table.
///
/// Spec: rp-013/p.69#1
#[test]
fn the_crystal_runs_at_the_rate_of_the_table() {
    use RunReference::{DropA, DropB, External, Standard};
    let table = [
        (Standard, [24.0, 25.0, 29.97, 30.0]),
        (DropA, [24.0, 25.0, 29.97, 29.97]),
        (DropB, [23.976, 24.975, 29.97, 29.97]),
    ];
    let rates = [Rate::Fps24, Rate::Fps25, Rate::Fps30DropFrame, Rate::Fps30];
    for (reference, row) in table {
        for (rate, figure) in rates.into_iter().zip(row) {
            let hz = reference.crystal_rate(rate).unwrap().get();
            assert!((hz - figure).abs() < 0.0005, "{reference:?} {rate:?}: {hz}");
        }
    }
    assert_eq!(External.crystal_rate(Rate::Fps30), None);
}

/// RP-002 §3.2.1 note 3: an offset is calculated on the count of frames that passed, not on
/// drop-frame labels.
///
/// Spec: rp-002/3.2.1#5
#[test]
fn an_offset_across_a_dropped_label_counts_frames() {
    let at = |minutes, seconds, frames| {
        let labels = Labels {
            hours: 0,
            minutes,
            seconds,
            frames,
        };
        TimeCode::new(Rate::Fps30DropFrame, labels).unwrap()
    };
    // Labels 00:00:59:29 and 00:01:00:02 are one frame apart.
    assert_eq!(at(1, 0, 2).frames_since(at(0, 59, 29)), Some(1));
}

#[test]
fn a_video_line_is_in_its_range() {
    let first: Vec<u8> = (0x06..=0x14).collect();
    let second: Vec<u8> = (0x08..=0x16).collect();
    let others = |defined: &[u8]| {
        (0..=u8::MAX)
            .filter(|b| !defined.contains(b))
            .collect::<Vec<_>>()
    };
    check_range_contract(&RangeContract {
        new: VitcFirstLine::new,
        get: VitcFirstLine::get,
        valid: &first,
        invalid: &others(&first),
    });
    check_range_contract(&RangeContract {
        new: VitcSecondLine::new,
        get: VitcSecondLine::get,
        valid: &second,
        invalid: &others(&second),
    });
}

/// WAIT, RESUME and ASSIGN SYSTEM MASTER go to all devices, each as the only command of its message (RP-013 pp.2, 31
/// and the descriptions of `7C` and `7F`). A message that breaks that rule is written to the device it was read for:
/// its other command, such as STOP, is not for all of them.
#[test]
fn only_a_lone_handshake_is_written_to_all_devices() {
    use tutti_universal_sysex::{Read, read};
    let written = |bytes: &[u8]| {
        let payload = tutti_ump::sysex7::Payload::try_from(bytes).unwrap();
        let Read::Universal(message) = read(payload) else {
            panic!("{bytes:02X?} is a message");
        };
        let payload = message.payload();
        payload
            .as_slice()
            .iter()
            .map(|b| b.get())
            .collect::<Vec<u8>>()
    };
    const STOP: u8 = 0x01;
    for alone in [&[0x7C][..], &[0x7F], &[0x49, 0x01, 0x05]] {
        let to = |device| [&[0x7F, device, 0x06], alone].concat();
        assert_eq!(written(&to(5)), to(0x7F));
        for mixed in [[alone, &[STOP]].concat(), [&[STOP], alone].concat()] {
            let mixed = [&[0x7F, 5, 0x06], &mixed[..]].concat();
            assert_eq!(written(&mixed), mixed);
        }
    }
}
