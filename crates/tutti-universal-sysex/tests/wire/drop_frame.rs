//! Drop-frame counting leaves out the labels `ss:00` and `ss:01` of second 0 in every minute but
//! each tenth (RP-013 p.10, Drop Frame Notes), so no time code has them. MTC (Full Message, Quarter
//! Frames, cueing set-up) has no rule for one that arrives and refuses it; Machine Control (RP-013
//! p.10, note 2) and Show Control (RP-002 section 3.2.1, note 2) read it as the next number that
//! exists.

use tutti_midi1::data_types::U4;
use tutti_midi1::system::{MessageType, QuarterFrame};
use tutti_music::{SmpteFrameRate, SmpteTimecode};
use tutti_ump::sysex7;
use tutti_universal_sysex::machine_control::{
    Command, ErrorKind, InformationField, Locate, Position, StandardTimeCode,
};
use tutti_universal_sysex::universal::{MalformedError, Read, RealTime};
use tutti_universal_sysex::{Recipient, Universal, mtc, read, show_control};

/// The minutes drop-frame counting skips labels in, with minutes past the first hour's tens.
const SKIPPING: [u8; 23] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 18, 19, 21, 31, 41, 51, 59,
];
const KEEPING: [u8; 6] = [0, 10, 20, 30, 40, 50];
const HOURS: [u8; 3] = [0, 1, 23];

fn time(rate: mtc::Rate, [hours, minutes, seconds, frames]: [u8; 4]) -> Option<mtc::TimeCode> {
    mtc::TimeCode::new(
        rate,
        mtc::Labels {
            hours,
            minutes,
            seconds,
            frames,
        },
    )
}

/// The rate and labels of a time code.
fn labels(code: mtc::TimeCode) -> (mtc::Rate, [u8; 4]) {
    let time = code.timecode();
    (
        code.rate(),
        [time.hours(), time.minutes(), time.seconds(), time.frames()],
    )
}

fn parse(sub_id: u8, class: u8, data: &[u8]) -> Read {
    let bytes = [&[0xF0, class, 0x7F, sub_id][..], data, &[0xF7]].concat();
    read(sysex7::Message::try_from(&bytes[..]).expect("a framed message"))
}

/// `0 10 hhhhh`: the hours byte at drop frame.
fn hr(hours: u8) -> u8 {
    0x40 | hours
}

fn full_message(h: u8, m: u8, s: u8, f: u8) -> Read {
    parse(0x01, 0x7F, &[0x01, hr(h), m, s, f])
}

/// A cueing set-up, punch in: `04 01 hr mn sc fr ff sl sm`.
fn set_up(h: u8, m: u8, s: u8, f: u8) -> Read {
    parse(0x04, 0x7E, &[0x01, hr(h), m, s, f, 0, 0, 0])
}

/// The one command of a Machine Control Command message of `data`.
fn command(data: &[u8]) -> Command {
    let read = parse(0x06, 0x7F, data);
    let Read::Universal(addressed) = read else {
        panic!("{data:02X?}: {read:?}")
    };
    let Universal::RealTime(RealTime::MachineControl(commands)) = addressed.message else {
        panic!("{data:02X?}: Machine Control commands")
    };
    commands.iter().next().expect("a command")
}

/// The time code a WRITE of `name` with these bytes reads as.
fn written(name: u8, [hr, mn, sc, fr, last]: [u8; 5]) -> StandardTimeCode {
    let Command::Write(fields) = command(&[0x40, 0x06, name, hr, mn, sc, fr, last]) else {
        panic!("a WRITE")
    };
    let Some(InformationField::TimeCode(_, code)) = fields.iter().next() else {
        panic!("a time code field")
    };
    code
}

/// The target of a LOCATE of these bytes.
fn located([hr, mn, sc, fr, ff]: [u8; 5]) -> Position {
    let Command::Locate(Locate::Target(target)) = command(&[0x44, 0x06, 0x01, hr, mn, sc, fr, ff])
    else {
        panic!("a LOCATE target")
    };
    target
}

/// The time of a Show Control TIMED_GO of cue 1 (`04`) or of a SET_CLOCK (`18`).
fn show_time(code: u8, [hr, mn, sc, fr, ff]: [u8; 5]) -> StandardTimeCode {
    let cue: &[u8] = if code == 0x04 { b"1" } else { b"" };
    let data = [&[0x01, code, hr, mn, sc, fr, ff][..], cue].concat();
    let read = parse(0x02, 0x7F, &data);
    let Read::Universal(addressed) = read else {
        panic!("{data:02X?}: {read:?}")
    };
    let Universal::RealTime(RealTime::ShowControl(message)) = addressed.message else {
        panic!("{data:02X?}: Show Control")
    };
    match message.command() {
        show_control::Command::TimedGo { time, .. }
        | show_control::Command::SetClock { time, .. } => time.time_code(),
        other => panic!("{other:?}"),
    }
}

/// The error and offset Machine Control gives for the one command of `data`, if it gives one.
fn command_error(data: &[u8]) -> Option<(ErrorKind, u8)> {
    match parse(0x06, 0x7F, data) {
        Read::Universal(_) => None,
        Read::MachineControlErrors { commands, .. } => {
            let errors: Vec<_> = commands.iter().filter_map(Result::err).collect();
            let [error] = &errors[..] else {
                panic!("{errors:?}")
            };
            Some((error.error, error.command.as_ref().unwrap().offset.get()))
        }
        other => panic!("{data:02X?}: {other:?}"),
    }
}

fn cycle(rate_and_hours: u8, m: u8, s: u8, f: u8) -> mtc::QuarterFrameCycle {
    [f, s, m, rate_and_hours]
        .into_iter()
        .flat_map(|byte| [byte & 0x0F, byte >> 4])
        .zip(0u8..)
        .fold(mtc::QuarterFrameCycle::ZERO, |cycle, (nibble, piece)| {
            cycle.with(QuarterFrame::new(
                MessageType::new(piece).unwrap(),
                U4::new(nibble).unwrap(),
            ))
        })
}

/// RP-013 p.10: `00:22:00:00` is a non-existent drop-frame number, and so is every `ss:00` and
/// `ss:01` of second 0 in a minute that is not a tenth one. No type makes one, and MTC has no
/// rule that reads one as another.
///
/// Spec: rp-013/p.10#1, rp-004/mtc#6
#[test]
fn a_skipped_label_is_no_time_code() {
    for (hours, minutes) in HOURS.into_iter().flat_map(|h| SKIPPING.map(|m| (h, m))) {
        for frames in [0, 1] {
            let labels = [hours, minutes, 0, frames];
            assert_eq!(time(mtc::Rate::Fps30DropFrame, labels), None, "{labels:?}");
            let smpte =
                SmpteTimecode::new(hours, minutes, 0, frames, SmpteFrameRate::Fps2997Df).unwrap();
            assert!(mtc::TimeCode::try_from(smpte).is_err(), "{labels:?}");
            assert_eq!(
                mtc::TimeCode::from_cycle(cycle(hr(hours), minutes, 0, frames)),
                None,
                "{labels:?}"
            );
        }
    }
}

/// RP-013 p.10: the MTC Full Message and cueing set-up carrying a skipped label are malformed.
///
/// Spec: rp-013/p.10#1
#[test]
fn an_mtc_message_with_a_skipped_label_is_malformed() {
    let malformed = Read::Malformed {
        device_id: Recipient::AllCall,
        error: MalformedError::Field,
    };
    for minutes in SKIPPING {
        for frames in [0, 1] {
            let at = (1, minutes, 0, frames);
            let (h, m, s, f) = at;
            assert_eq!(full_message(h, m, s, f), malformed, "{at:?}");
            assert_eq!(set_up(h, m, s, f), malformed, "{at:?}");
        }
    }
}

/// RP-013 p.10, note 2: LOCATE to `00:22:00:00` and a load of GP0 with it, at drop frame, go to
/// `00:22:00:02`; the subframes stay.
///
/// Spec: rp-013/p.10#2
#[test]
fn machine_control_reads_a_skipped_label_as_the_next_one() {
    let at = [hr(0), 22, 0, 0, 50];
    let next = (mtc::Rate::Fps30DropFrame, [0, 22, 0, 2]);
    let target = located(at);
    assert_eq!(labels(target.label.time_code()), next);
    assert_eq!(target.subframes.get(), 50);
    assert_eq!(labels(written(0x08, at).label.time_code()), next);
    // GENERATOR TIME CODE takes the rate it is written with, so it is read the same way.
    assert_eq!(labels(written(0x06, at).label.time_code()), next);
    for minutes in SKIPPING {
        for frames in [0, 1] {
            let code = written(0x08, [hr(1), minutes, 0, frames, 0]);
            assert_eq!(
                labels(code.label.time_code()),
                (mtc::Rate::Fps30DropFrame, [1, minutes, 0, 2]),
                "{minutes} {frames}"
            );
        }
    }
}

/// RP-002 section 3.2.1, Drop Frame Notes, note 2: SET_CLOCK or TIMED_GO at `00:22:00:00` drop
/// frame is at `00:22:00:02`.
///
/// Spec: rp-002/3.2.1#2
#[test]
fn show_control_reads_a_skipped_label_as_the_next_one() {
    for command in [0x04, 0x18] {
        let code = show_time(command, [hr(0), 22, 0, 0, 0]);
        assert_eq!(
            labels(code.label.time_code()),
            (mtc::Rate::Fps30DropFrame, [0, 22, 0, 2]),
            "{command:02X}"
        );
    }
}

/// RP-013 Appendix B, fields `01` and `03` disregard the `tt` bits of WRITE data (`01` once time
/// code has been read): the number written is kept whatever rate its bits name. Where that rate has no
/// such number, it is read at 30 frames non-drop, the rate REQUESTED OFFSET keeps at drop frame,
/// which has every number.
///
/// Spec: rp-013/appendix-b#1
#[test]
fn a_write_whose_rate_bits_are_ignored_keeps_its_number() {
    for name in [0x01, 0x03] {
        for (bits, minutes, frames) in [(hr(0), 22, 0), (hr(0), 1, 1), (0x00, 2, 28)] {
            let code = written(name, [bits, minutes, 0, frames, 0]);
            assert_eq!(
                labels(code.label.time_code()),
                (mtc::Rate::Fps30, [0, minutes, 0, frames]),
                "{name:02X} {bits:02X}"
            );
        }
        // A number the named rate has is read at it.
        let code = written(name, [hr(0), 22, 0, 2, 0]);
        assert_eq!(
            labels(code.label.time_code()),
            (mtc::Rate::Fps30DropFrame, [0, 22, 0, 2])
        );
        // A number no rate has is still in error, at its byte.
        assert_eq!(
            command_error(&[0x40, 0x06, name, hr(0), 60, 0, 0, 0]),
            Some((ErrorKind::UnrecognizedFieldData, 4))
        );
        assert_eq!(
            command_error(&[0x40, 0x06, name, hr(0), 1, 0, 30, 0]),
            Some((ErrorKind::UnrecognizedFieldData, 6))
        );
        // An error after it in the same WRITE is at its own byte.
        assert_eq!(
            command_error(&[0x40, 0x0C, name, hr(0), 1, 0, 0, 0, 0x08, 0x00, 2, 0, 28, 0]),
            Some((ErrorKind::UnrecognizedFieldData, 12))
        );
    }
    // The other fields are written with their rate: 24 frames has no frame 28.
    assert_eq!(
        command_error(&[0x40, 0x06, 0x08, 0x00, 2, 0, 28, 0]),
        Some((ErrorKind::UnrecognizedFieldData, 6))
    );
    // A WRITE inside a PROCEDURE is read the same way.
    let assemble = [0x50, 0x0A, 0x00, 0x01, 0x40, 0x06, 0x03, hr(0), 22, 0, 0, 0];
    assert_eq!(command_error(&assemble), None);
}

/// RP-013 p.10: every tenth minute keeps frames 00 and 01, and a skipping minute keeps frame 02
/// and both in every later second.
///
/// Spec: rp-013/p.10#1
#[test]
fn the_labels_drop_frame_keeps_are_read_as_written() {
    let kept = KEEPING
        .into_iter()
        .flat_map(|m| [(m, 0, 0), (m, 0, 1)])
        .chain(
            SKIPPING
                .into_iter()
                .flat_map(|m| [(m, 0, 2), (m, 1, 0), (m, 1, 1)]),
        );
    for (minutes, seconds, frames) in kept {
        for hours in HOURS {
            let at = [hours, minutes, seconds, frames];
            let code = time(mtc::Rate::Fps30DropFrame, at).expect("a label counted");
            assert_eq!(
                mtc::TimeCode::from_cycle(code.quarter_frames()),
                Some(code),
                "{at:?}"
            );
            let (h, m, s, f) = (hours, minutes, seconds, frames);
            assert!(matches!(full_message(h, m, s, f), Read::Universal(_)));
            assert!(matches!(set_up(h, m, s, f), Read::Universal(_)));
            let bytes = [hr(h), m, s, f, 0];
            let same = (mtc::Rate::Fps30DropFrame, at);
            assert_eq!(labels(located(bytes).label.time_code()), same);
            assert_eq!(labels(written(0x08, bytes).label.time_code()), same);
            assert_eq!(labels(show_time(0x04, bytes).label.time_code()), same);
        }
    }
}

/// RP-013 p.10: only drop-frame skips labels; 24, 25 and 30 frames count every one, and a
/// Machine Control time code carrying one of those rates reads as written.
///
/// Spec: rp-013/p.10#1
#[test]
fn a_rate_that_counts_every_frame_has_every_label() {
    for rate in [mtc::Rate::Fps24, mtc::Rate::Fps25, mtc::Rate::Fps30] {
        for minutes in SKIPPING {
            for frames in [0, 1] {
                let at = [1, minutes, 0, frames];
                assert!(time(rate, at).is_some(), "{rate:?} {minutes} {frames}");
                let bytes = [rate.hours_byte(1).get(), minutes, 0, frames, 0];
                assert_eq!(labels(written(0x08, bytes).label.time_code()), (rate, at));
            }
        }
    }
}

/// RP-013 p.10, note 2: [`mtc::TimeCode::next_valid`] gives `00:22:00:02` for `00:22:00:00`,
/// the labels themselves where they exist, and nothing for labels out of range.
///
/// Spec: rp-013/p.10#2
#[test]
fn next_valid_is_the_next_label_that_exists() {
    let next = |[hours, minutes, seconds, frames]: [u8; 4]| {
        mtc::TimeCode::next_valid(
            mtc::Rate::Fps30DropFrame,
            mtc::Labels {
                hours,
                minutes,
                seconds,
                frames,
            },
        )
        .map(labels)
    };
    let at = |labels| Some((mtc::Rate::Fps30DropFrame, labels));
    assert_eq!(next([0, 22, 0, 0]), at([0, 22, 0, 2]));
    assert_eq!(next([23, 59, 0, 1]), at([23, 59, 0, 2]));
    assert_eq!(next([0, 20, 0, 0]), at([0, 20, 0, 0]));
    assert_eq!(next([0, 60, 0, 0]), None);
    assert_eq!(next([0, 0, 0, 30]), None);
}
