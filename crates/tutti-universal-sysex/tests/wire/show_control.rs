//! MIDI Show Control (MSC 1.1.1): the message `F0 7F <device_ID> 02 <command_format> <command>
//! <data> F7`, its cue and time data, and the two-phase commit messages.

use core::time::Duration;

use tutti_test_support::range_contract::{RangeContract, check_range_contract};
use tutti_ump::sysex7;
use tutti_universal_sysex::machine_control;
use tutti_universal_sysex::mtc;
use tutti_universal_sysex::show_control;
use tutti_universal_sysex::show_control::MAX_CUE_BYTES;
use tutti_universal_sysex::universal;
use tutti_universal_sysex::universal::{BadChecksum, Checksum, MalformedError, RealTime};
use tutti_universal_sysex::{Addressed, DeviceId, Recipient, Universal, read};

use tutti_midi1::{U7, U14};

fn parse(bytes: &[u8]) -> universal::Read {
    read(sysex7::Message::try_from(bytes).expect("a framed message"))
}

fn message(bytes: &[u8]) -> (Recipient, show_control::Message) {
    match parse(bytes) {
        universal::Read::Universal(Addressed {
            device_id,
            message: Universal::RealTime(RealTime::ShowControl(message)),
        }) => (device_id, message),
        other => panic!("{other:02X?}"),
    }
}

/// The payload bytes of a message to `device_id`, framed with `F0` and `F7`.
fn framed(device_id: Recipient, message: show_control::Message) -> Vec<u8> {
    let payload = Addressed {
        device_id,
        message: Universal::RealTime(RealTime::ShowControl(message)),
    }
    .payload();
    let mut bytes = vec![0xF0];
    bytes.extend(payload.as_slice().iter().map(|b| b.get()));
    bytes.push(0xF7);
    bytes
}

fn cue(number: &str) -> show_control::Cue {
    show_control::Cue::new(number).unwrap()
}

fn u14(raw: u16) -> U14 {
    U14::new(raw).unwrap()
}

fn seq(raw: u16) -> show_control::SequenceNumber {
    show_control::SequenceNumber::new(raw).unwrap()
}

fn u7s<const N: usize>(bytes: [u8; N]) -> [U7; N] {
    bytes.map(|byte| U7::new(byte).unwrap())
}

/// 01:02:03:04.50 at 30 frames: `hr` is `0tthhhhh` with `tt` 11 (MSC section 3.2.1).
fn time() -> show_control::StandardTimeSpecification {
    let label = machine_control::TimeLabel::new(
        mtc::TimeCode::new(
            mtc::Rate::Fps30,
            mtc::Labels {
                hours: 1,
                minutes: 2,
                seconds: 3,
                frames: 4,
            },
        )
        .unwrap(),
    );
    show_control::StandardTimeSpecification::new(machine_control::StandardTimeCode {
        label,
        tail: machine_control::TimeTail::Subframes(machine_control::Subframes::new(50).unwrap()),
    })
    .unwrap()
}

const TIME_BYTES: [u8; 5] = [0x61, 0x02, 0x03, 0x04, 0x32];

/// MSC section 3.1: cue 235.6 in list 36.6 on path 59 is the hex data
/// `32 33 35 2E 36 00 33 36 2E 36 00 35 39`.
///
/// Spec: rp-002/3.1#1
#[test]
fn a_cue_is_number_list_and_path_as_ascii_with_null_delimiters() {
    let bytes = [
        0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x01, 0x32, 0x33, 0x35, 0x2E, 0x36, 0x00, 0x33, 0x36, 0x2E,
        0x36, 0x00, 0x35, 0x39, 0xF7,
    ];
    let (device_id, heard) = message(&bytes);
    assert_eq!(device_id, Recipient::AllCall);
    assert_eq!(heard.format(), show_control::CommandFormat::Lighting);
    let expected = cue("235.6")
        .with_list("36.6")
        .unwrap()
        .with_path("59")
        .unwrap();
    assert_eq!(heard.command(), show_control::Command::Go(Some(expected)));
    assert_eq!(framed(device_id, heard), bytes);
    // `<Q_number> F7` and `<Q_number> 00 <Q_list> F7` are the two short forms.
    let (_, number_only) = message(&[0xF0, 0x7F, 0x01, 0x02, 0x01, 0x01, 0x31, 0x32, 0xF7]);
    assert_eq!(
        number_only.command(),
        show_control::Command::Go(Some(cue("12")))
    );
    let (_, with_list) = message(&[0xF0, 0x7F, 0x01, 0x02, 0x01, 0x01, 0x31, 0x00, 0x32, 0xF7]);
    assert_eq!(
        with_list.command(),
        show_control::Command::Go(Some(cue("1").with_list("2").unwrap()))
    );
}

/// MSC section 3.1: a receiver accepts more than one delimiter, also directly before `F7` and
/// when no cue is sent: GO, STOP and RESUME take an optional cue (section 5).
///
/// Spec: rp-002/3.1#2, rp-002/3.1#9
#[test]
fn extra_delimiters_and_no_cue_are_accepted() {
    for tail in [&[][..], &[0x00], &[0x00, 0x00, 0x00]] {
        let mut bytes = vec![0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x02];
        bytes.extend_from_slice(tail);
        bytes.push(0xF7);
        assert_eq!(
            message(&bytes).1.command(),
            show_control::Command::Stop(None),
            "{tail:?}"
        );
    }
    let (_, trailing) = message(&[0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x03, 0x37, 0x00, 0x00, 0xF7]);
    assert_eq!(
        trailing.command(),
        show_control::Command::Resume(Some(cue("7")))
    );
    // Two decimal points together are accepted (section 3.1).
    let (_, dots) = message(&[
        0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x01, 0x31, 0x2E, 0x2E, 0x32, 0xF7,
    ]);
    let show_control::Command::Go(Some(dots)) = dots.command() else {
        panic!("{:?}", dots.command());
    };
    assert_eq!(dots.number().as_str(), "1..2");
}

/// MSC section 3.1: the number is required when the list is sent, and the list when the path is;
/// the fields are ASCII digits and decimal points.
///
/// Spec: rp-002/3.1#3
#[test]
fn a_cue_that_breaks_the_field_rules_is_malformed() {
    for bytes in [
        // A list without a number.
        &[0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x01, 0x00, 0x31, 0xF7][..],
        // A path without a list.
        &[
            0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x01, 0x31, 0x00, 0x00, 0x32, 0xF7,
        ],
        // A letter in a number.
        &[0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x01, 0x31, 0x41, 0xF7],
        // A fourth field.
        &[
            0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x01, 0x31, 0x00, 0x32, 0x00, 0x33, 0x00, 0x34, 0xF7,
        ],
        // LOAD requires its number.
        &[0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x05, 0xF7],
    ] {
        assert!(
            matches!(
                parse(bytes),
                universal::Read::Malformed {
                    device_id: Recipient::AllCall,
                    ..
                }
            ),
            "{bytes:02X?}"
        );
    }
    assert_eq!(
        show_control::Cue::new(""),
        Err(show_control::CueError::Empty)
    );
    assert_eq!(
        show_control::Cue::new("1a"),
        Err(show_control::CueError::NotNumber)
    );
    assert_eq!(
        show_control::Cue::new("1").unwrap().with_path("2"),
        Err(show_control::CueError::PathWithoutList)
    );
    assert_eq!(
        show_control::CueField::new("-1"),
        Err(show_control::CueError::NotNumber)
    );
}

/// MSC section 4.1: the command_format codes of the index list.
///
/// Spec: rp-002/4.1#1
#[test]
fn the_command_formats_are_the_index_list() {
    use show_control::CommandFormat::*;
    let list = [
        (0x01, Lighting),
        (0x02, MovingLights),
        (0x03, ColorChangers),
        (0x04, Strobes),
        (0x05, Lasers),
        (0x06, Chasers),
        (0x10, Sound),
        (0x11, Music),
        (0x12, CdPlayers),
        (0x13, EpromPlayback),
        (0x14, AudioTapeMachines),
        (0x15, Intercoms),
        (0x16, Amplifiers),
        (0x17, AudioEffectsDevices),
        (0x18, Equalizers),
        (0x20, Machinery),
        (0x21, Rigging),
        (0x22, Flys),
        (0x23, Lifts),
        (0x24, Turntables),
        (0x25, Trusses),
        (0x26, Robots),
        (0x27, Animation),
        (0x28, Floats),
        (0x29, Breakaways),
        (0x2A, Barges),
        (0x30, Video),
        (0x31, VideoTapeMachines),
        (0x32, VideoCassetteMachines),
        (0x33, VideoDiscPlayers),
        (0x34, VideoSwitchers),
        (0x35, VideoEffects),
        (0x36, VideoCharacterGenerators),
        (0x37, VideoStillStores),
        (0x38, VideoMonitors),
        (0x40, Projection),
        (0x41, FilmProjectors),
        (0x42, SlideProjectors),
        (0x43, VideoProjectors),
        (0x44, Dissolvers),
        (0x45, ShutterControls),
        (0x50, ProcessControl),
        (0x51, HydraulicOil),
        (0x52, H2o),
        (0x53, Co2),
        (0x54, CompressedAir),
        (0x55, NaturalGas),
        (0x56, Fog),
        (0x57, Smoke),
        (0x58, CrackedHaze),
        (0x60, Pyro),
        (0x61, Fireworks),
        (0x62, Explosions),
        (0x63, Flame),
        (0x64, SmokePots),
        (0x7F, AllTypes),
    ];
    for (code, format) in list {
        let (_, heard) = message(&[0xF0, 0x7F, 0x7F, 0x02, code, 0x08, 0xF7]);
        assert_eq!(
            (heard.format(), heard.command()),
            (format, show_control::Command::AllOff),
            "{code:02X}"
        );
        assert_eq!(format.get(), code);
    }
}

/// MSC sections 2.3 to 2.5: `command_format 00` and `command 00` are reserved for extensions,
/// and not all codes are defined: the reader names no message for one.
///
/// Spec: rp-002/msc#1
#[test]
fn reserved_and_undefined_codes_are_unrecognized() {
    for bytes in [
        &[0xF0, 0x7F, 0x7F, 0x02, 0x00, 0x01, 0xF7][..],
        &[0xF0, 0x7F, 0x7F, 0x02, 0x09, 0x01, 0xF7],
        &[0xF0, 0x7F, 0x7F, 0x02, 0x70, 0x01, 0xF7],
        &[0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x00, 0xF7],
        &[0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x0C, 0xF7],
        &[0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x1F, 0xF7],
        &[0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x27, 0xF7],
        &[0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x7F, 0xF7],
    ] {
        assert_eq!(parse(bytes), universal::Read::Unrecognized, "{bytes:02X?}");
    }
    // A message cut inside its sub-ids is malformed, not of another kind.
    assert_eq!(
        parse(&[0xF0, 0x7F, 0x7F, 0x02, 0xF7]),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Truncated,
        }
    );
    assert_eq!(
        parse(&[0xF0, 0x7F, 0x7F, 0x02, 0x01, 0xF7]),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Truncated,
        }
    );
}

/// MSC section 2.2: a device id of `00` to `6F` is an individual, `70` to `7E` a group and `7F`
/// the all-call; with command_format All-types the all-call resets a whole system: `7F 7F 02 7F 0A`.
///
/// Spec: rp-002/2.2#1
#[test]
fn the_all_types_reset_to_all_call_is_one_message() {
    let bytes = [0xF0, 0x7F, 0x7F, 0x02, 0x7F, 0x0A, 0xF7];
    let (device_id, heard) = message(&bytes);
    assert_eq!(device_id, Recipient::AllCall);
    assert_eq!(
        heard,
        show_control::Message::new(
            show_control::CommandFormat::AllTypes,
            show_control::Command::Reset
        )
        .unwrap()
    );
    assert_eq!(framed(device_id, heard), bytes);
    let (group, _) = message(&[0xF0, 0x7F, 0x70, 0x02, 0x01, 0x01, 0xF7]);
    assert_eq!(group, Recipient::Device(DeviceId::new(0x70).unwrap()));
}

/// MSC section 5 and 4.3: the commands with no data, the clock commands' lists, FIRE's macro
/// number, and SET's 4 or 9 data bytes (a generic control and its value, each 14 bits LSB first,
/// and an optional time).
///
/// Spec: rp-002/5#1
#[test]
fn the_general_and_sound_commands_carry_their_data() {
    let framed_message = |code: u8, data: &[u8]| {
        let mut bytes = vec![0xF0, 0x7F, 0x7F, 0x02, 0x01, code];
        bytes.extend_from_slice(data);
        bytes.push(0xF7);
        bytes
    };
    let field = |text: &str| show_control::CueField::new(text).unwrap();
    let cases: Vec<(u8, Vec<u8>, show_control::Command)> = vec![
        (
            0x04,
            [&TIME_BYTES[..], &[0x35]].concat(),
            show_control::Command::TimedGo {
                time: time(),
                cue: Some(cue("5")),
            },
        ),
        (
            0x04,
            TIME_BYTES.to_vec(),
            show_control::Command::TimedGo {
                time: time(),
                cue: None,
            },
        ),
        (
            0x05,
            vec![0x31, 0x2E, 0x32],
            show_control::Command::Load(cue("1.2")),
        ),
        (
            0x06,
            vec![0x00, 0x04, 0x7F, 0x01],
            show_control::Command::Set {
                control: u14(512),
                value: u14(255),
                time: None,
            },
        ),
        (
            0x06,
            [&[0x00, 0x04, 0x7F, 0x01][..], &TIME_BYTES].concat(),
            show_control::Command::Set {
                control: u14(512),
                value: u14(255),
                time: Some(time()),
            },
        ),
        (
            0x07,
            vec![0x05],
            show_control::Command::Fire(U7::new(5).unwrap()),
        ),
        (0x08, vec![], show_control::Command::AllOff),
        (0x09, vec![], show_control::Command::Restore),
        (0x0A, vec![], show_control::Command::Reset),
        (
            0x0B,
            vec![0x39],
            show_control::Command::GoOff(Some(cue("9"))),
        ),
        (0x10, vec![], show_control::Command::GoJamClock(None)),
        (
            0x11,
            vec![0x32],
            show_control::Command::StandbyPlus(Some(field("2"))),
        ),
        (0x12, vec![], show_control::Command::StandbyMinus(None)),
        (
            0x13,
            vec![0x33],
            show_control::Command::SequencePlus(Some(field("3"))),
        ),
        (0x14, vec![], show_control::Command::SequenceMinus(None)),
        (0x15, vec![], show_control::Command::StartClock(None)),
        (
            0x16,
            vec![0x31],
            show_control::Command::StopClock(Some(field("1"))),
        ),
        (0x17, vec![], show_control::Command::ZeroClock(None)),
        (
            0x18,
            TIME_BYTES.to_vec(),
            show_control::Command::SetClock {
                time: time(),
                list: None,
            },
        ),
        (
            0x18,
            [&TIME_BYTES[..], &[0x34]].concat(),
            show_control::Command::SetClock {
                time: time(),
                list: Some(field("4")),
            },
        ),
        (0x19, vec![], show_control::Command::MtcChaseOn(None)),
        (
            0x1A,
            vec![0x35],
            show_control::Command::MtcChaseOff(Some(field("5"))),
        ),
        (
            0x1B,
            vec![0x36, 0x2E, 0x36],
            show_control::Command::OpenCueList(field("6.6")),
        ),
        (
            0x1C,
            vec![0x37],
            show_control::Command::CloseCueList(field("7")),
        ),
        (
            0x1D,
            vec![0x35, 0x39],
            show_control::Command::OpenCuePath(field("59")),
        ),
        (
            0x1E,
            vec![0x38],
            show_control::Command::CloseCuePath(field("8")),
        ),
    ];
    for (code, data, command) in cases {
        let bytes = framed_message(code, &data);
        let (device_id, heard) = message(&bytes);
        assert_eq!(heard.command(), command, "{code:02X}");
        assert_eq!(framed(device_id, heard), bytes, "{code:02X}");
    }
    // OPEN_CUE_LIST requires its list (section 5).
    assert_eq!(
        parse(&framed_message(0x1B, &[])),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Field,
        }
    );
    // SET is 4 or 9 data bytes.
    assert_eq!(
        parse(&framed_message(0x06, &[0, 4, 0x7F, 1, 0x61])),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Truncated,
        }
    );
}

/// MSC section 3.2.1: `hr mn sc fr ff`: `hr` is `0tthhhhh` with `tt` 00 24, 01 25, 10 30 drop, 11
/// 30 frame, `mn` is `0cmmmmmm` with the colour frame bit, `sc` is `0kssssss` with `k` reserved
/// zero, `fr` is `0gifffff` with the sign and the final-byte bit, and `ff` is 0 to 99 hundredths
/// of a frame or, when `i` is set, the status `0evdxxxx` with the reserved nibble zero.
///
/// Spec: rp-002/3.2.1#1
#[test]
fn the_standard_time_has_flags_subframes_and_status() {
    let data = |fr: u8, last: u8, mn: u8, sc: u8| {
        vec![
            0xF0,
            0x7F,
            0x7F,
            0x02,
            0x01,
            0x18,
            0x20 | 23,
            mn,
            sc,
            fr,
            last,
            0xF7,
        ]
    };
    let (_, subframes) = message(&data(0x14, 99, 0x40 | 59, 58));
    let show_control::Command::SetClock { time, .. } = subframes.command() else {
        panic!()
    };
    let code = time.time_code();
    assert_eq!(
        code.tail,
        machine_control::TimeTail::Subframes(machine_control::Subframes::new(99).unwrap())
    );
    assert!(code.label.is_color_frame());
    assert_eq!(
        code.label.time_code(),
        mtc::TimeCode::new(
            mtc::Rate::Fps25,
            mtc::Labels {
                hours: 23,
                minutes: 59,
                seconds: 58,
                frames: 20
            }
        )
        .unwrap()
    );
    // Bit 5 of `fr` is `i`: the last byte is status. `evd` set: 0b0111_0000.
    let (_, status) = message(&data(0x20 | 0x40 | 1, 0x70, 0, 0));
    let show_control::Command::SetClock { time, .. } = status.command() else {
        panic!()
    };
    assert_eq!(
        time.time_code().label.sign(),
        machine_control::Sign::Negative
    );
    assert_eq!(
        time.time_code().tail,
        machine_control::TimeTail::Status(machine_control::CodeStatus {
            estimated: true,
            invalid: true,
            field_one: true,
            no_time_code: false,
        })
    );
    for bad in [
        // `k`, reserved: a set bit 6 of the seconds byte (Machine Control's blank flag).
        data(0, 0, 0, 0x40),
        // 100 hundredths of a frame.
        data(0, 100, 0, 0),
        // The reserved nibble of the status, and Machine Control's "no time code" bit.
        data(0x20, 0x01, 0, 0),
        data(0x20, 0x08, 0, 0),
        // Frame 25 at 25 frames.
        data(25, 0, 0, 0),
    ] {
        assert_eq!(
            parse(&bad),
            universal::Read::Malformed {
                device_id: Recipient::AllCall,
                error: MalformedError::Field,
            },
            "{bad:02X?}"
        );
    }
}

/// MSC section 6.7: the status `(s1 * 4) + (s2 * 512)`, as the two bytes of the tables: `80 24`
/// (not standing by) is `09 40`.
///
/// Spec: rp-002/6.7#1
#[test]
fn a_status_code_is_s1_times_four_plus_s2_times_512() {
    let cases = [
        (show_control::StatusCode::UNKNOWN, 0x0000, [0x00, 0x00]),
        (
            show_control::StatusCode::CHECKSUM_ERROR,
            0x8000,
            [0x00, 0x40],
        ),
        (show_control::StatusCode::COMPLETING, 0x8004, [0x01, 0x40]),
        (show_control::StatusCode::TIMEOUT, 0x8020, [0x08, 0x40]),
        (
            show_control::StatusCode::NOT_STANDING_BY,
            0x8024,
            [0x09, 0x40],
        ),
        (
            show_control::StatusCode::DEADMAN_INTERLOCK_NOT_ESTABLISHED,
            0x8040,
            [0x10, 0x40],
        ),
        (
            show_control::StatusCode::TOO_MANY_CUES_ACTIVE,
            0x805C,
            [0x17, 0x40],
        ),
        (
            show_control::StatusCode::READING_NEW_CUES,
            0x80B0,
            [0x2C, 0x40],
        ),
    ];
    for (status, code, bytes) in cases {
        assert_eq!(status.get(), code);
        assert_eq!(status.to_bytes().map(|b| b.get()), bytes);
        let [s1, s2] = u7s(bytes);
        assert_eq!(show_control::StatusCode::from_bytes(s1, s2), status);
    }
    // A command_format dependent code: `10 04` is a data pair `01 08`.
    let [s1, s2] = u7s([0x01, 0x08]);
    assert_eq!(show_control::StatusCode::from_bytes(s1, s2).get(), 0x1004);
    assert!(show_control::StatusCode::new(0x8002).is_none());
    assert!(show_control::StatusCode::new(0xFFFC).is_some());
}

/// MSC section 5, 20 to 26: the two-phase commit messages carry `cc cc` (the checksum, which the writer
/// computes and the reader verifies) and `nn nn` (the sequence number), 14 bits LSB first, and STANDBY and GO_2PC four cue data values; the
/// example of section 6.9.1 sends ABORT for sequence 7 with `80 40`.
///
/// Spec: rp-002/5#2, rp-002/5.standby-2pc#2, rp-002/6.6#4
#[test]
fn the_two_phase_commit_messages_carry_checksum_sequence_and_status() {
    // The first two data bytes are the checksum, set by `msc_checksum` below.
    let framed_message = |code: u8, data: &[u8]| {
        let mut bytes = vec![0xF0, 0x7F, 0x7F, 0x02, 0x24, code];
        bytes.extend_from_slice(data);
        bytes.push(0xF7);
        let sum = msc_checksum(0x7F, &bytes[4..bytes.len() - 1]);
        bytes[6..8].copy_from_slice(&sum);
        bytes
    };
    let sequence = seq(7);
    let cases: Vec<(u8, Vec<u8>, show_control::Command)> = vec![
        (
            0x20,
            vec![0x00, 0x00, 0x07, 0x00, 1, 2, 3, 4, 0x33, 0x34],
            show_control::Command::Standby {
                sequence,
                data: u7s([1, 2, 3, 4]),
                cue: cue("34"),
            },
        ),
        (
            0x21,
            [&[0x00, 0x00, 0x07, 0x00][..], &TIME_BYTES, &[0x33, 0x34]].concat(),
            show_control::Command::StandingBy {
                sequence,
                max_time: time(),
                cue: Some(cue("34")),
            },
        ),
        (
            0x21,
            [&[0x00, 0x00, 0x07, 0x00][..], &TIME_BYTES].concat(),
            show_control::Command::StandingBy {
                sequence,
                max_time: time(),
                cue: None,
            },
        ),
        (
            0x22,
            vec![0x00, 0x00, 0x07, 0x00, 0, 0, 0, 0, 0x33, 0x34, 0x2E, 0x31],
            show_control::Command::Go2pc {
                sequence,
                data: u7s([0; 4]),
                cue: cue("34.1"),
            },
        ),
        (
            0x23,
            vec![0x00, 0x00, 0x07, 0x00],
            show_control::Command::Complete {
                sequence,
                cue: None,
            },
        ),
        (
            0x24,
            vec![0x00, 0x00, 0x07, 0x00, 0x31],
            show_control::Command::Cancel {
                sequence,
                cue: cue("1"),
            },
        ),
        (
            0x25,
            vec![0x00, 0x00, 0x01, 0x40, 0x07, 0x00],
            show_control::Command::Cancelled {
                status: show_control::StatusCode::COMPLETING,
                sequence,
            },
        ),
        (
            0x26,
            vec![0x00, 0x00, 0x10, 0x40, 0x07, 0x00],
            show_control::Command::Abort {
                status: show_control::StatusCode::DEADMAN_INTERLOCK_NOT_ESTABLISHED,
                sequence,
            },
        ),
    ];
    for (code, data, command) in cases {
        let bytes = framed_message(code, &data);
        let (device_id, heard) = message(&bytes);
        assert_eq!(heard.format(), show_control::CommandFormat::Turntables);
        assert_eq!(heard.command(), command, "{code:02X}");
        assert_eq!(framed(device_id, heard), bytes, "{code:02X}");
    }
    // STANDBY requires a cue number; ABORT has nothing after its sequence number.
    assert_eq!(
        parse(&framed_message(0x20, &[0x00, 0x00, 7, 0, 0, 0, 0, 0])),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Field,
        }
    );
    assert_eq!(
        parse(&framed_message(0x26, &[0x00, 0x00, 0x10, 0x40, 7, 0, 0])),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::TrailingBytes,
        }
    );
}

/// MSC section 2.1 note 2 and section 3.1: the total length of a Show Control message,
/// `F0` and `F7` included, is at most 128 bytes, whatever the command carries before a cue. The
/// bytes of fixed data before the variable text are the specification's: `7F <device_ID> 02
/// <command_format> <command>` and the data the section 5 table gives the command.
///
/// Spec: rp-002/2.1#1
#[test]
fn a_message_is_at_most_128_bytes_for_every_command() {
    fn digits(count: usize) -> String {
        "7".repeat(count)
    }
    fn cue_of(count: usize) -> show_control::Cue {
        show_control::Cue::new(&digits(count)).unwrap()
    }
    fn field_of(count: usize) -> show_control::CueField {
        show_control::CueField::new(&digits(count)).unwrap()
    }
    // 7 bytes frame the data (`F0 7F dd 02 cf command` and `F7`).
    let framing = 7;
    type Build = Box<dyn Fn(usize) -> show_control::Command>;
    let commands: Vec<(&str, usize, Build)> = vec![
        (
            "GO",
            0,
            Box::new(move |n| show_control::Command::Go(Some(cue_of(n)))),
        ),
        (
            "STOP",
            0,
            Box::new(move |n| show_control::Command::Stop(Some(cue_of(n)))),
        ),
        (
            "RESUME",
            0,
            Box::new(move |n| show_control::Command::Resume(Some(cue_of(n)))),
        ),
        (
            "LOAD",
            0,
            Box::new(move |n| show_control::Command::Load(cue_of(n))),
        ),
        (
            "GO_OFF",
            0,
            Box::new(move |n| show_control::Command::GoOff(Some(cue_of(n)))),
        ),
        (
            "GO/JAM_CLOCK",
            0,
            Box::new(move |n| show_control::Command::GoJamClock(Some(cue_of(n)))),
        ),
        // The time is five bytes.
        (
            "TIMED_GO",
            5,
            Box::new(move |n| show_control::Command::TimedGo {
                time: time(),
                cue: Some(cue_of(n)),
            }),
        ),
        (
            "STANDBY_+",
            0,
            Box::new(move |n| show_control::Command::StandbyPlus(Some(field_of(n)))),
        ),
        (
            "MTC_CHASE_OFF",
            0,
            Box::new(move |n| show_control::Command::MtcChaseOff(Some(field_of(n)))),
        ),
        (
            "SET_CLOCK",
            5,
            Box::new(move |n| show_control::Command::SetClock {
                time: time(),
                list: Some(field_of(n)),
            }),
        ),
        (
            "OPEN_CUE_LIST",
            0,
            Box::new(move |n| show_control::Command::OpenCueList(field_of(n))),
        ),
        (
            "CLOSE_CUE_PATH",
            0,
            Box::new(move |n| show_control::Command::CloseCuePath(field_of(n))),
        ),
        // Checksum and sequence number (4 bytes), then the cue data `d1` to `d4`.
        (
            "STANDBY",
            8,
            Box::new(move |n| show_control::Command::Standby {
                sequence: seq(1),
                data: u7s([0; 4]),
                cue: cue_of(n),
            }),
        ),
        // Checksum, sequence number and the five-byte time.
        (
            "STANDING_BY",
            9,
            Box::new(move |n| show_control::Command::StandingBy {
                sequence: seq(1),
                max_time: time(),
                cue: Some(cue_of(n)),
            }),
        ),
        (
            "GO_2PC",
            8,
            Box::new(move |n| show_control::Command::Go2pc {
                sequence: seq(1),
                data: u7s([0; 4]),
                cue: cue_of(n),
            }),
        ),
        (
            "COMPLETE",
            4,
            Box::new(move |n| show_control::Command::Complete {
                sequence: seq(1),
                cue: Some(cue_of(n)),
            }),
        ),
        (
            "CANCEL",
            4,
            Box::new(move |n| show_control::Command::Cancel {
                sequence: seq(1),
                cue: cue_of(n),
            }),
        ),
    ];
    for (name, fixed, build) in &commands {
        let room = 128 - framing - fixed;
        // A cue of `room` bytes makes exactly 128 bytes and is written and read back.
        let at_limit = show_control::Message::new(show_control::CommandFormat::Sound, build(room))
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let bytes = framed(Recipient::AllCall, at_limit);
        assert_eq!(bytes.len(), 128, "{name}");
        assert_eq!(message_of(&bytes), at_limit, "{name}");
        // One more byte is 129. A command with data before its cue refuses the message,
        // naming its length; a GO's cue is already the longest a cue holds, so the cue itself
        // is refused.
        if room < MAX_CUE_BYTES {
            assert_eq!(
                show_control::Message::new(show_control::CommandFormat::Sound, build(room + 1)),
                Err(show_control::Error::TooLong { length: 129 }),
                "{name}"
            );
        } else {
            assert_eq!(room, MAX_CUE_BYTES, "{name}");
            assert_eq!(
                show_control::Cue::new(&digits(room + 1)),
                Err(show_control::CueError::TooLong)
            );
        }
    }
    // A cue or a field alone holds up to what the longest command can: a GO's.
    assert_eq!(MAX_CUE_BYTES, 121);
    assert!(show_control::Cue::new(&digits(MAX_CUE_BYTES)).is_ok());
    assert_eq!(
        show_control::Cue::new(&digits(MAX_CUE_BYTES + 1)),
        Err(show_control::CueError::TooLong)
    );
    // Delimiters count: 60 + `00` + 61 is 122 bytes with them, and one digit less fits.
    assert!(cue_of(60).with_list(&digits(60)).is_ok());
    assert_eq!(
        cue_of(60).with_list(&digits(61)),
        Err(show_control::CueError::TooLong)
    );
    // A message read is bound by the same limit: 121 bytes of cue in a GO is read, 122 is not.
    let mut go = vec![0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x01];
    go.extend(std::iter::repeat_n(0x37, MAX_CUE_BYTES));
    go.push(0xF7);
    assert_eq!(go.len(), 128);
    assert!(matches!(parse(&go), universal::Read::Universal(_)));
    go.insert(6, 0x37);
    assert_eq!(go.len(), 129);
    assert_eq!(
        parse(&go),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Field,
        }
    );
    // A STANDBY of 114 bytes of cue is 129 bytes, malformed as read.
    let mut standby = vec![0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x20, 0, 0, 1, 0, 0, 0, 0, 0];
    standby.extend(std::iter::repeat_n(0x37, 113));
    standby.push(0xF7);
    assert_eq!(standby.len(), 128);
    let sum = msc_checksum(0x7F, &standby[4..standby.len() - 1]);
    standby[6..8].copy_from_slice(&sum);
    assert!(matches!(parse(&standby), universal::Read::Universal(_)));
    standby.insert(14, 0x37);
    assert_eq!(
        parse(&standby),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Field,
        }
    );
}

/// MSC section 6.5, as the text states it: `<command_format> <command> <data>` is an array of
/// two-byte values (the low byte first), padded with a zero to an even count, the checksum's own
/// two bytes zeroed; the values are summed, `<device_ID>` added, and the sum ANDed with `7F7F`.
/// The bytes of the result are sent low first.
fn msc_checksum(device: u8, body: &[u8]) -> [u8; 2] {
    let mut bytes = body.to_vec();
    bytes[2] = 0;
    bytes[3] = 0;
    if bytes.len() % 2 == 1 {
        bytes.push(0);
    }
    let sum: u32 = u32::from(device)
        + bytes
            .chunks(2)
            .map(|pair| u32::from(pair[0]) | u32::from(pair[1]) << 8)
            .sum::<u32>();
    let word = (sum & 0x7F7F) as u16;
    word.to_le_bytes()
}

/// MSC section 6.5, worked by hand for one STANDBY to device 05, command format `7F`
/// (all types), sequence number `1234h`, cue data `d1..d4` all 0 and the cue `1`.
///
/// ```text
/// bytes after `02`:  7F 20 [cc cc] 34 24 00 00 00 00 31      (11 bytes, a zero is appended)
/// two-byte values:   207F, 0000, 2434, 0000, 0000, 0031      (low byte first)
/// sum:               207F + 2434 = 44B3; + 0031 = 44E4
/// plus <device_ID>:  44E4 + 05 = 44E9
/// and 7F7F:          4469
/// ```
///
/// The checksum bytes, low first, are `69 44`. The sequence number `1234h` is `34 24`: its
/// low seven bits and then its high seven.
///
/// Spec: rp-002/6.5#1
#[test]
fn a_standby_checksum_is_the_spec_sum_of_two_byte_values() {
    let message = show_control::Message::new(
        show_control::CommandFormat::AllTypes,
        show_control::Command::Standby {
            sequence: seq(0x1234),
            data: u7s([0; 4]),
            cue: cue("1"),
        },
    )
    .unwrap();
    let device_id = Recipient::Device(DeviceId::new(5).unwrap());
    let expected = [
        0xF0, 0x7F, 0x05, 0x02, 0x7F, 0x20, 0x69, 0x44, 0x34, 0x24, 0, 0, 0, 0, 0x31, 0xF7,
    ];
    assert_eq!(framed(device_id, message), expected);
    assert_eq!(addressed_message(&expected), (device_id, message));
    // The test's own arithmetic is the same.
    assert_eq!(
        msc_checksum(5, &expected[4..expected.len() - 1]),
        [0x69, 0x44]
    );
}

/// MSC section 6.5: a receiver recomputes the checksum and compares it; a message whose
/// checksum does not hold is a `BadChecksum` naming the sum it should be and the one it carried.
///
/// Spec: rp-002/6.5#2
#[test]
fn a_corrupted_two_phase_message_reads_as_a_bad_checksum() {
    let good = [
        0xF0, 0x7F, 0x05, 0x02, 0x7F, 0x20, 0x69, 0x44, 0x34, 0x24, 0, 0, 0, 0, 0x31, 0xF7,
    ];
    let device_id = Recipient::Device(DeviceId::new(5).unwrap());
    // Every other byte of the message, changed to another value that still parses, is a mismatch:
    // a data byte, the cue, the sequence number, the command format, and the device.
    for (at, changed) in [(8, 0x35), (10, 0x01), (14, 0x32), (4, 0x01), (2, 0x06)] {
        let mut bytes = good;
        bytes[at] = changed;
        let universal::Read::BadShowControlChecksum {
            bad:
                BadChecksum {
                    device_id: heard,
                    expected,
                    found,
                },
            message: _,
        } = parse(&bytes)
        else {
            panic!("byte {at}: {:?}", parse(&bytes));
        };
        // The checksum the bytes make is the spec's, whatever the checksum field says.
        let device = bytes[2];
        let sum = msc_checksum(device, &bytes[4..bytes.len() - 1]);
        let make = |sum: [u8; 2]| {
            Checksum::TwoPhase(show_control::Checksum::from_bytes(
                U7::new(sum[0]).unwrap(),
                U7::new(sum[1]).unwrap(),
            ))
        };
        assert_eq!(expected, make(sum), "byte {at}");
        assert_eq!(found, make([0x69, 0x44]), "byte {at}");
        assert_eq!(heard, Recipient::from(U7::new(device).unwrap()));
    }
    // A corrupted checksum byte is the same.
    let mut bytes = good;
    bytes[6] = 0x6A;
    // The message is kept, for the ABORT that names its sequence number.
    let universal::Read::BadShowControlChecksum { message: kept, .. } = parse(&bytes) else {
        panic!("{:?}", parse(&bytes));
    };
    assert_eq!(kept.format(), show_control::CommandFormat::AllTypes);
    assert!(matches!(
        kept.command(),
        show_control::Command::Standby { sequence, .. } if sequence == seq(0x1234)
    ));
    assert_eq!(device_id, Recipient::Device(DeviceId::new(5).unwrap()));
    // A message that is not a two-phase one has no checksum to fail: GO with any bytes.
    assert!(matches!(
        parse(&[0xF0, 0x7F, 0x05, 0x02, 0x7F, 0x01, 0x31, 0xF7]),
        universal::Read::Universal(_)
    ));
}

/// MSC section 6.5: the checksum is two bytes, each 7-bit, the sum masked with `7F7F`: it is no
/// 14-bit number, so its low byte goes first and carries no bit of the second.
///
/// Spec: rp-002/6.5#3
#[test]
fn a_checksum_is_two_seven_bit_bytes() {
    let top = U7::new(0x7F).unwrap();
    assert_eq!(
        show_control::Checksum::from_bytes(top, top)
            .to_bytes()
            .map(|b| b.get()),
        [0x7F, 0x7F]
    );
    let checksum =
        show_control::Checksum::from_bytes(U7::new(0x01).unwrap(), U7::new(0x02).unwrap());
    assert_eq!(checksum.to_bytes().map(|b| b.get()), [0x01, 0x02]);
}

fn message_of(bytes: &[u8]) -> show_control::Message {
    message(bytes).1
}

fn addressed_message(bytes: &[u8]) -> (Recipient, show_control::Message) {
    message(bytes)
}

mod properties {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    fn config() -> Config {
        Config {
            cases: 512,
            failure_persistence: None,
            rng_seed: RngSeed::Fixed(0x4d53_4300_0001),
            ..Config::default()
        }
    }

    fn digits(max: usize) -> impl Strategy<Value = String> {
        proptest::string::string_regex(&format!("[0-9.]{{1,{max}}}"))
            .unwrap()
            .prop_filter("a sender writes no two points together", |text| {
                !text.contains("..")
            })
    }

    fn cue_strategy() -> impl Strategy<Value = show_control::Cue> {
        (
            digits(30),
            proptest::option::of((digits(30), proptest::option::of(digits(30)))),
        )
            .prop_map(|(number, rest)| {
                let cue = show_control::Cue::new(&number).unwrap();
                match rest {
                    None => cue,
                    Some((list, None)) => cue.with_list(&list).unwrap(),
                    Some((list, Some(path))) => {
                        cue.with_list(&list).unwrap().with_path(&path).unwrap()
                    }
                }
            })
    }

    fn field_strategy() -> impl Strategy<Value = show_control::CueField> {
        digits(60).prop_map(|text| show_control::CueField::new(&text).unwrap())
    }

    fn time_strategy() -> impl Strategy<Value = show_control::StandardTimeSpecification> {
        (
            prop::sample::select(mtc::Rate::ALL.to_vec()),
            (0u8..24, 0u8..60, 0u8..60, 0u8..24),
            (any::<bool>(), any::<bool>()),
            prop_oneof![
                (0u8..100).prop_map(|n| machine_control::TimeTail::Subframes(
                    machine_control::Subframes::new(n).unwrap()
                )),
                (any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
                    |(estimated, invalid, field_one)| {
                        machine_control::TimeTail::Status(machine_control::CodeStatus {
                            estimated,
                            invalid,
                            field_one,
                            no_time_code: false,
                        })
                    }
                ),
            ],
        )
            .prop_map(|(rate, (h, m, s, f), (color, negative), tail)| {
                let label = machine_control::TimeLabel::new(
                    mtc::TimeCode::new(
                        rate,
                        mtc::Labels {
                            hours: h,
                            minutes: m,
                            seconds: s,
                            frames: f,
                        },
                    )
                    .unwrap(),
                )
                .with_color_frame(color)
                .with_sign(if negative {
                    machine_control::Sign::Negative
                } else {
                    machine_control::Sign::Positive
                });
                show_control::StandardTimeSpecification::new(machine_control::StandardTimeCode {
                    label,
                    tail,
                })
                .unwrap()
            })
    }

    fn u14s() -> impl Strategy<Value = U14> {
        (0u16..0x4000).prop_map(u14)
    }

    fn sequences() -> impl Strategy<Value = show_control::SequenceNumber> {
        (1u16..0x4000).prop_map(seq)
    }

    /// Every status an ABORT carries.
    fn statuses() -> impl Strategy<Value = show_control::StatusCode> {
        (0u16..0x4000).prop_filter_map("an ABORT status", |number| {
            let status = show_control::StatusCode::new(number * 4).unwrap();
            show_control::Refusal::new(status).map(show_control::Refusal::status)
        })
    }

    fn data() -> impl Strategy<Value = [U7; 4]> {
        prop::array::uniform4(0u8..128).prop_map(u7s)
    }

    fn command() -> impl Strategy<Value = show_control::Command> {
        let opt_cue = || proptest::option::of(cue_strategy());
        let opt_field = || proptest::option::of(field_strategy());
        prop_oneof![
            opt_cue().prop_map(show_control::Command::Go),
            opt_cue().prop_map(show_control::Command::GoOff),
            cue_strategy().prop_map(show_control::Command::Load),
            (time_strategy(), opt_cue())
                .prop_map(|(time, cue)| show_control::Command::TimedGo { time, cue }),
            (u14s(), u14s(), proptest::option::of(time_strategy())).prop_map(
                |(control, value, time)| show_control::Command::Set {
                    control,
                    value,
                    time
                }
            ),
            (0u8..128).prop_map(|n| show_control::Command::Fire(U7::new(n).unwrap())),
            opt_field().prop_map(show_control::Command::StartClock),
            (time_strategy(), opt_field())
                .prop_map(|(time, list)| show_control::Command::SetClock { time, list }),
            field_strategy().prop_map(show_control::Command::OpenCuePath),
            (sequences(), data(), cue_strategy()).prop_map(|(sequence, data, cue)| {
                show_control::Command::Standby {
                    sequence,
                    data,
                    cue,
                }
            }),
            (sequences(), time_strategy(), opt_cue()).prop_map(|(sequence, max_time, cue)| {
                show_control::Command::StandingBy {
                    sequence,
                    max_time,
                    cue,
                }
            }),
            (statuses(), sequences())
                .prop_map(|(status, sequence)| show_control::Command::Abort { status, sequence }),
        ]
    }

    fn format() -> impl Strategy<Value = show_control::CommandFormat> {
        prop::sample::select(vec![
            show_control::CommandFormat::Lighting,
            show_control::CommandFormat::Sound,
            show_control::CommandFormat::Pyro,
            show_control::CommandFormat::AllTypes,
        ])
    }

    proptest! {
        #![proptest_config(config())]

        /// What is written reads back as the same message, to every kind of recipient.
        ///
        /// Spec: m1/p.34#6
        #[test]
        fn a_written_message_reads_back(format in format(), command in command(), device in 0u8..128) {
            let device_id = Recipient::from(U7::new(device).unwrap());
            let message = show_control::Message::new(format, command).unwrap();
            let bytes = framed(device_id, message);
            prop_assert!(bytes.len() <= 128);
            prop_assert_eq!(&bytes[..4], [0xF0, 0x7F, device, 0x02]);
            prop_assert_eq!(parse(&bytes), universal::Read::Universal(Addressed {
                device_id,
                message: Universal::RealTime(RealTime::ShowControl(message)),
            }));
        }
    }
}

/// One System Exclusive carries one command: what is written is the one, and a second command
/// behind it is refused.
/// Spec: rp-002/2.1#2
#[test]
fn a_system_exclusive_carries_one_command() {
    let all_off = show_control::Message::new(
        show_control::CommandFormat::new(1).unwrap(),
        show_control::Command::AllOff,
    )
    .unwrap();
    let bytes = framed(Recipient::Device(DeviceId::new(0).unwrap()), all_off);
    assert_eq!(bytes, [0xF0, 0x7F, 0x00, 0x02, 0x01, 0x08, 0xF7]);
    assert!(matches!(parse(&bytes), universal::Read::Universal(_)));
    let two = parse(&[0xF0, 0x7F, 0x00, 0x02, 0x01, 0x08, 0x08, 0xF7]);
    assert!(!matches!(two, universal::Read::Universal(_)), "{two:02X?}");
}

/// CANCELLED is its status and its sequence number, with no field that may be left out.
/// Spec: rp-002/5.cancelled#3
#[test]
fn cancelled_has_no_optional_fields() {
    let cancelled = show_control::Message::new(
        show_control::CommandFormat::new(1).unwrap(),
        show_control::Command::Cancelled {
            status: show_control::StatusCode::COMPLETING,
            sequence: seq(7),
        },
    )
    .unwrap();
    // `25`, then the checksum, the status and the sequence number, two bytes each.
    let bytes = framed(Recipient::AllCall, cancelled);
    assert_eq!(bytes[..6], [0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x25]);
    assert_eq!(bytes[8..], [0x01, 0x40, 0x07, 0x00, 0xF7]);
    assert_eq!(message(&bytes).1, cancelled);

    // Anything shorter or longer is no CANCELLED.
    for length in [2, 4, 5, 7] {
        let data = [0x00, 0x00, 0x01, 0x40, 0x07, 0x00, 0x00];
        let mut bytes = vec![0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x25];
        bytes.extend_from_slice(&data[..length]);
        bytes.push(0xF7);
        let read = parse(&bytes);
        assert!(
            matches!(read, universal::Read::Malformed { .. }),
            "{length}: {read:02X?}"
        );
    }
}

/// MSC section 3.1: a sender writes a digit between two decimal points, though a receiver takes
/// the field as it is.
///
/// Spec: rp-002/3.1#10
#[test]
fn a_cue_field_made_here_has_a_digit_between_two_points() {
    use show_control::{CueError, CueField};
    assert_eq!(CueField::new("1..2"), Err(CueError::DoublePoint));
    assert_eq!(
        show_control::Cue::new("1").unwrap().with_list("2..3"),
        Err(CueError::DoublePoint)
    );
    assert!(CueField::new("1.2.3.").is_ok());
}

/// MSC section 5, SEQUENCE_+: the order of the example, whose parent is the number before the
/// first point.
///
/// Spec: rp-002/5.sequence-plus#2
#[test]
fn cue_numbers_order_as_the_example_does() {
    let order = [
        "29.325", "29.4", "29.7", "29.9.876", "36.7", "36.7.832", "36.8", "37.", "37.1", "100",
    ];
    let fields = order.map(|text| show_control::CueField::new(text).unwrap());
    for pair in fields.windows(2) {
        assert_eq!(
            pair[0].cmp_numbers(&pair[1]),
            core::cmp::Ordering::Less,
            "{pair:?}"
        );
    }
    assert_eq!(
        fields.map(|field| field.parent().to_owned())[..3],
        ["29"; 3]
    );
    // Leading zeros add nothing to a whole number.
    let zeros = show_control::CueField::new("029.4").unwrap();
    assert_eq!(zeros.cmp_numbers(&fields[1]), core::cmp::Ordering::Equal);
    assert_eq!(zeros.parent(), "29");
}

/// MSC section 6.6: `0` is reserved, so no message is written with it, and one that carries it is
/// not read.
///
/// Spec: rp-002/6.6#2
#[test]
fn a_sequence_number_is_never_zero() {
    check_range_contract(&RangeContract {
        new: show_control::SequenceNumber::new,
        get: show_control::SequenceNumber::get,
        valid: &[1, 2, 0x3FFF],
        invalid: &[0, 0x4000, u16::MAX],
    });
    // COMPLETE with sequence 0, its checksum right.
    let mut bytes = vec![0xF0, 0x7F, 0x7F, 0x02, 0x24, 0x23, 0, 0, 0, 0, 0xF7];
    let sum = msc_checksum(0x7F, &bytes[4..bytes.len() - 1]);
    bytes[6..8].copy_from_slice(&sum);
    assert_eq!(parse(&bytes), universal::Read::Unrecognized);
}

/// MSC section 6.4.2: timeout (`80 20`) is a controller's own reading and no message carries it;
/// a CANCELLED carries only its six statuses.
///
/// Spec: rp-002/6.4.2#4
#[test]
fn a_status_a_response_does_not_carry_is_refused() {
    use show_control::{Command, CommandFormat, Error, Message, StatusCode};
    let format = CommandFormat::Lighting;
    let abort = |status| {
        Message::new(
            format,
            Command::Abort {
                status,
                sequence: seq(1),
            },
        )
    };
    let cancelled = |status| {
        Message::new(
            format,
            Command::Cancelled {
                status,
                sequence: seq(1),
            },
        )
    };
    let timeout = StatusCode::TIMEOUT;
    assert_eq!(abort(timeout), Err(Error::Status { status: timeout }));
    assert_eq!(cancelled(timeout), Err(Error::Status { status: timeout }));
    assert!(abort(StatusCode::UNKNOWN).is_ok());
    let unknown = StatusCode::UNKNOWN;
    assert_eq!(cancelled(unknown), Err(Error::Status { status: unknown }));
    assert!(cancelled(StatusCode::PAUSED).is_ok());
}

/// MSC section 6.7: the ranges of the status codes, and the names of those that mean the same
/// for every command format or depend on the format.
///
/// Spec: rp-002/6.7#2, rp-002/6.7#3, rp-002/6.7#4
#[test]
fn a_status_code_has_a_range_and_a_name() {
    use show_control::{CommandFormat, StatusCode, StatusRange};
    let code = |raw| StatusCode::new(raw).unwrap();
    for (raw, range) in [
        (0x0000, StatusRange::Unknown),
        (0x0004, StatusRange::Manufacturer),
        (0x0FFC, StatusRange::Manufacturer),
        (0x1000, StatusRange::Format),
        (0x7FFC, StatusRange::Format),
        (0x8000, StatusRange::Common),
        (0xFFFC, StatusRange::Common),
    ] {
        assert_eq!(code(raw).range(), range, "{raw:04X}");
    }
    assert_eq!(code(0x8050).name(), Some("unknown cue number"));
    assert_eq!(code(0x1004).name(), None);
    // `10 04` in each group of formats.
    for (format, meaning) in [
        (CommandFormat::Lasers, "position motor failure"),
        (CommandFormat::CdPlayers, "amplifier failure"),
        (CommandFormat::Lifts, "motor failure"),
        (CommandFormat::VideoMonitors, "sync lost"),
        (CommandFormat::Dissolvers, "film tension lost"),
        (CommandFormat::Fog, "hydraulic oil low"),
        (CommandFormat::Flame, "charge not loaded"),
    ] {
        assert_eq!(code(0x1004).meaning(format), Some(meaning), "{format:?}");
    }
    assert_eq!(code(0x1004).meaning(CommandFormat::AllTypes), None);
    assert_eq!(code(0x8000).meaning(CommandFormat::Lighting), None);
}

/// MSC section 5, SET: the standard generic control numbers of lighting.
///
/// Spec: rp-002/5.set#3
#[test]
fn the_lighting_control_numbers_are_the_table_s() {
    use show_control::LightingFunction as F;
    let playback = |playback, master| F::PlaybackMaster { playback, master };
    let cases = [
        (0, Some(F::Submaster(0))),
        (127, Some(F::Submaster(127))),
        (128, Some(playback(0, 0))),
        (131, Some(playback(1, 1))),
        (191, Some(playback(31, 1))),
        (192, Some(F::PlaybackSpeed(0))),
        (223, Some(F::PlaybackSpeed(31))),
        (224, Some(F::ChaseMaster(0))),
        (256, Some(F::ChaseSpeed(0))),
        (287, Some(F::ChaseSpeed(31))),
        (288, None),
        (509, None),
        (510, Some(F::GrandMaster)),
        (511, Some(F::FadeSpeed)),
        (512, Some(F::Channel(0))),
        (1023, Some(F::Channel(511))),
        (1024, None),
    ];
    for (number, function) in cases {
        assert_eq!(F::from_control(u14(number)), function, "{number}");
        if let Some(function) = function {
            assert_eq!(function.control(), Some(u14(number)), "{function:?}");
        }
    }
    assert_eq!(F::Submaster(128).control(), None);
    assert_eq!(playback(32, 0).control(), None);
}

/// MSC section 6.8.1: a go level is `d1 + 128 d2`, `0` to `255`; over that is invalid d1, and
/// `d3` and `d4` are not looked at (section 6.8).
///
/// Spec: rp-002/6.8.1#2
#[test]
fn a_go_level_over_255_is_an_invalid_d1() {
    use show_control::{GoLevel, StatusCode};
    let data = |d1, d2| u7s([d1, d2, 99, 99]);
    assert_eq!(GoLevel::from_data(data(127, 1)), Ok(GoLevel::ON));
    assert_eq!(GoLevel::from_data(data(0, 0)), Ok(GoLevel::OFF));
    assert_eq!(
        GoLevel::from_data(data(0, 2)).map_err(|refusal| refusal.status()),
        Err(StatusCode::INVALID_D1)
    );
    assert_eq!(GoLevel::new(128).to_data(), u7s([0, 1, 0, 0]));
}

/// MSC section 6.8.2: the switch number is `d1 + 128 d2` and `d3` its action.
#[test]
fn a_switch_reads_its_number_and_action() {
    use show_control::{StatusCode, Switch, SwitchAction};
    for (code, action, tests) in [
        (1, SwitchAction::Close, false),
        (2, SwitchAction::Open, false),
        (3, SwitchAction::TestClosed, true),
        (4, SwitchAction::TestOpen, true),
        (10, SwitchAction::ResetLatch, false),
        (11, SwitchAction::TestLatch, true),
        (20, SwitchAction::CueLight, false),
    ] {
        let switch = Switch {
            number: u14(129),
            action,
        };
        assert_eq!(Switch::from_data(u7s([1, 1, code, 5])), Ok(switch));
        assert_eq!(switch.to_data(), u7s([1, 1, code, 0]));
        let failed = action.failed_test().map(|refusal| refusal.status());
        let deadman = StatusCode::DEADMAN_INTERLOCK_NOT_ESTABLISHED;
        assert_eq!(failed, tests.then_some(deadman), "{action:?}");
    }
    assert_eq!(
        Switch::from_data(u7s([0; 4])).map_err(|refusal| refusal.status()),
        Err(StatusCode::INVALID_D3)
    );
}

/// A subsection of zero is a subsection, though zeros at the end add nothing.
#[test]
fn a_zero_subsection_is_not_no_subsection() {
    use core::cmp::Ordering;
    let field = |text| show_control::CueField::new(text).unwrap();
    assert_eq!(field("1.0.2").cmp_numbers(&field("1.2")), Ordering::Less);
    assert_eq!(field("1.0").cmp_numbers(&field("1")), Ordering::Equal);
    assert_eq!(field("1.0.0").cmp_numbers(&field("1.")), Ordering::Equal);
}

/// MSC section 3.2.1: a time is as long as its frames at its rate, drop-frame labels counted,
/// and subframes are hundredths of a frame.
#[test]
fn a_standard_time_lasts_as_long_as_its_frames() {
    let time = |rate, (hours, minutes, seconds, frames), subframes, sign| {
        let labels = mtc::Labels {
            hours,
            minutes,
            seconds,
            frames,
        };
        let code = machine_control::StandardTimeCode {
            label: machine_control::TimeLabel::new(mtc::TimeCode::new(rate, labels).unwrap())
                .with_sign(sign),
            tail: machine_control::TimeTail::Subframes(
                machine_control::Subframes::new(subframes).unwrap(),
            ),
        };
        show_control::StandardTimeSpecification::new(code).unwrap()
    };
    let positive = machine_control::Sign::Positive;
    // 01:02:03:04.50 at 30 frames is 3723 s and 4.5 frames.
    let even = time(mtc::Rate::Fps30, (1, 2, 3, 4), 50, positive);
    assert_eq!(even.duration(), Some(Duration::from_millis(3_723_150)));
    // 00:01:00:02 drop-frame is frame 1800, at 30000/1001 frames a second.
    let drop = time(mtc::Rate::Fps30DropFrame, (0, 1, 0, 2), 0, positive);
    assert_eq!(drop.duration(), Some(Duration::from_millis(60_060)));
    let negative = machine_control::Sign::Negative;
    let past = time(mtc::Rate::Fps25, (0, 0, 1, 0), 0, negative);
    assert_eq!(past.duration(), None);
    // A moment of MIDI Time Code at the same place lasts the same.
    let moment = mtc::Moment::wrapping(mtc::Rate::Fps30DropFrame, 1800.0);
    assert_eq!(moment.to_duration(), Duration::from_millis(60_060));
}

/// The status tables of section 6.7: the messages whose ABORT each code may be in.
#[test]
fn an_abort_status_answers_the_messages_its_table_row_names() {
    use show_control::{Refusal, StatusCode};
    let rows = [
        (0x0000, true, true),
        (0x8024, false, true),
        (0x8028, true, true),
        (0x8030, false, true),
        (0x8050, true, false),
        (0x8054, true, false),
        (0x8058, true, false),
        (0x805C, true, true),
        (0x8060, true, false),
        (0x8064, true, true),
        (0x8090, true, false),
        (0x80B0, true, true),
    ];
    for (code, standby, go) in rows {
        let refusal = Refusal::new(StatusCode::new(code).unwrap()).unwrap();
        // 80 30 answers STANDBY in no row, though a device in override sends it (6.4.5).
        assert_eq!(
            (refusal.answers_standby(), refusal.answers_go()),
            (standby, go),
            "{code:04X}"
        );
    }
}

#[test]
fn a_duration_is_written_no_shorter_than_it_is() {
    let written =
        |duration| show_control::StandardTimeSpecification::rounded_up(duration)?.duration();
    // A hundredth of a frame at 25 a second is 400 us.
    assert_eq!(written(Duration::ZERO), Some(Duration::ZERO));
    let odd = Duration::from_nanos(3_600_000_000_001);
    assert_eq!(written(odd), Some(Duration::from_micros(3_600_000_400)));
    let day = Duration::from_secs(86_400);
    assert_eq!(written(day), None);
    assert_eq!(
        written(day - Duration::from_micros(400)),
        Some(day - Duration::from_micros(400))
    );
}
