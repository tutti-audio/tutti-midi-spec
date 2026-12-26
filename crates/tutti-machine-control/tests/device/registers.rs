//! The time code fields and the arithmetic on them.
//!
//! A standard time code is `hr mn sc fr` and a last byte: `hr` is `0 tt hhhhh` with `tt` `00`
//! 24 frames, `01` 25, `10` 30 drop frame, `11` 30; `sc` has the blank bit `40`; `fr` has the
//! sign `40` and `20` when the last byte is status and not subframes; status `08` is "no time
//! code".

use tutti_machine_control::{Config, ControlledDevice, Output, TimeCodeReader};
use tutti_midi1::data_types::U4;
use tutti_universal_sysex::machine_control::{
    AudioTrack, StandardTrackBitmap, Track, UserBitFlags, UserBits,
};
use tutti_universal_sysex::mtc::{Moment, Rate};

use crate::rig::{ask, at, config, device, error_code, outputs, read_field, send, still};

const SELECTED: u8 = 0x01;
const MASTER: u8 = 0x02;
const REQUESTED: u8 = 0x03;
const ACTUAL: u8 = 0x04;
const DEVIATION: u8 = 0x05;
const GENERATOR: u8 = 0x06;
const INPUT: u8 = 0x07;
const GP0: u8 = 0x08;
const GP1: u8 = 0x09;
const GP2: u8 = 0x0A;

/// WRITE of one time code field.
fn write(device: &mut ControlledDevice, name: u8, time: [u8; 5]) -> Vec<Output> {
    send(device, &[&[0x40, 0x06, name][..], &time].concat()).unwrap();
    outputs(device)
}

/// The five bytes of a time code field.
fn time(device: &mut ControlledDevice, name: u8) -> [u8; 5] {
    let field = read_field(device, name);
    assert_eq!(field[0], name);
    field[1..].try_into().unwrap()
}

/// `hours:minutes:seconds:frames` of a 30 frame time, as the number of its frames.
fn frames(hours: u32, minutes: u32, seconds: u32, frames: u32) -> f64 {
    f64::from(((hours * 60 + minutes) * 60 + seconds) * 30 + frames)
}

fn run(device: &mut ControlledDevice, commands: &[u8]) {
    send(device, commands).unwrap();
    let _ = outputs(device);
}

/// The status byte of a field of type `st` ends in `08`, no time code; the subframes of one of
/// type `ff` are zero.
///
/// Spec: rp-013/p.8#12, rp-013/appendix-b#2, rp-013/appendix-b#12, rp-013/appendix-b#17, rp-013/appendix-b#21
#[test]
fn a_field_never_loaded_is_blank() {
    let mut device = device();
    let blank = [0x60, 0x00, 0x40, 0x20, 0x08];
    for name in [SELECTED, MASTER, INPUT] {
        assert_eq!(time(&mut device, name), blank, "{name}");
    }
    for name in [REQUESTED, GP0, 0x0F] {
        assert_eq!(
            time(&mut device, name),
            [0x60, 0x00, 0x40, 0x00, 0x00],
            "{name}"
        );
    }
    // The generator is not blank.
    assert_eq!(time(&mut device, GENERATOR), [0x60, 0x00, 0x00, 0x20, 0x00]);
}

/// Spec: rp-013/p.55#1, rp-013/p.25#12, rp-013/appendix-b#3
#[test]
fn time_standard_types_what_nothing_else_has() {
    let mut device = ControlledDevice::new(config().with_time_standard(Rate::Fps25));
    assert_eq!(read_field(&mut device, 0x45), [0x45, 0x01, 0x20]);
    assert_eq!(time(&mut device, SELECTED)[0], 0x20);
    run(&mut device, &[0x40, 0x03, 0x45, 0x01, 0x00]);
    assert_eq!(time(&mut device, SELECTED)[0], 0x00);
    // A WRITE into SELECTED TIME CODE gives it the type written.
    let _ = write(&mut device, SELECTED, [0x41, 0x02, 0x03, 0x04, 0x00]);
    assert_eq!(time(&mut device, SELECTED)[0], 0x41);
    run(&mut device, &[0x0D]);
    assert_eq!(time(&mut device, SELECTED), [0x20, 0x00, 0x40, 0x20, 0x08]);
}

/// Time code at 1:02:03:04: k and n are clear.
///
/// Spec: rp-013/p.44#1, rp-013/p.44#2, rp-013/appendix-b#4, rp-013/appendix-b#5, rp-013/appendix-b#6, rp-013/appendix-b#7, rp-013/appendix-b#8
#[test]
fn a_position_read_from_time_code_is_the_selected_time_code() {
    let mut device = ControlledDevice::new(config().with_time_code(TimeCodeReader::Ltc));
    device.set_position(
        Moment::wrapping(Rate::Fps30, frames(1, 2, 3, 4) + 0.5),
        still(),
        at(0),
    );
    assert_eq!(time(&mut device, SELECTED), [0x61, 0x02, 0x03, 0x24, 0x00]);
}

/// With no time code to read the position is a tape counter, and `n` stays.
///
/// Spec: rp-013/p.44#3, rp-013/p.44#4, rp-013/p.55#4
#[test]
fn a_position_with_no_time_code_is_a_tape_counter() {
    let mut device = device();
    device.set_position(
        Moment::wrapping(Rate::Fps30, frames(0, 0, 1, 2)),
        still(),
        at(0),
    );
    assert_eq!(time(&mut device, SELECTED), [0x60, 0x00, 0x01, 0x22, 0x08]);
    // SELECTED TIME CODE SOURCE: the tape counter.
    assert_eq!(read_field(&mut device, 0x46), [0x46, 0x01, 0x02]);
    let mut with_code = ControlledDevice::new(config().with_time_code(TimeCodeReader::Ltc));
    assert_eq!(read_field(&mut with_code, 0x46), [0x46, 0x01, 0x00]);
}

/// VITC is `01` and LTC `00`.
///
/// Spec: rp-013/p.55#7
#[test]
fn a_source_that_needs_vitc_falls_back_to_ltc() {
    let mut without = ControlledDevice::new(config().with_time_code(TimeCodeReader::Ltc));
    let mut with = ControlledDevice::new(config().with_time_code(TimeCodeReader::LtcAndVitc));
    for (device, source, chosen) in [(&mut without, 0x01, 0x00), (&mut with, 0x01, 0x01)] {
        send(device, &[0x40, 0x03, 0x46, 0x01, source]).unwrap();
        assert_eq!(outputs(device).len(), 1);
        assert_eq!(read_field(device, 0x46), [0x46, 0x01, chosen]);
    }
    run(&mut without, &[0x40, 0x03, 0x46, 0x01, 0x04]);
    assert_eq!(read_field(&mut without, 0x46), [0x46, 0x01, 0x00]);
}

/// A WRITE of -1:02:03:04.05 with color frame and blank set: the sign, the color frame and the
/// blank bit are not loaded into SELECTED TIME CODE, its last byte is status with `n` set, and
/// the application is told.
///
/// Spec: rp-013/p.44#5, rp-013/p.44#6, rp-013/p.26#2, rp-013/appendix-b#10
#[test]
fn a_write_sets_the_tape_counter() {
    let mut device = device();
    let told = write(&mut device, SELECTED, [0x61, 0x42, 0x43, 0x44, 0x05]);
    assert!(matches!(told[..], [Output::Setting(_)]));
    assert_eq!(time(&mut device, SELECTED), [0x61, 0x02, 0x03, 0x24, 0x08]);
}

/// REQUESTED OFFSET takes the sign, and the subframes unless the last byte is status. A general
/// purpose register takes the type and the color frame too.
///
/// Spec: rp-013/appendix-b#14, rp-013/appendix-b#20, rp-013/appendix-b#24, rp-013/appendix-b#25, rp-013/p.4#4
#[test]
fn a_write_loads_what_each_field_holds() {
    let mut device = device();
    let data = [0x21, 0x42, 0x43, 0x44, 0x05];
    for name in [REQUESTED, GP0] {
        let _ = write(&mut device, name, data);
    }
    assert_eq!(time(&mut device, REQUESTED), [0x61, 0x02, 0x03, 0x44, 0x05]);
    assert_eq!(time(&mut device, GP0), [0x21, 0x42, 0x03, 0x44, 0x05]);
    let _ = write(&mut device, GP0, [0x21, 0x02, 0x03, 0x24, 0x50]);
    assert_eq!(time(&mut device, GP0), [0x21, 0x02, 0x03, 0x04, 0x00]);
    // The generator takes the type and no sign, subframes or flags.
    let _ = write(&mut device, GENERATOR, data);
    assert_eq!(time(&mut device, GENERATOR), [0x21, 0x02, 0x03, 0x24, 0x00]);
}

/// Spec: rp-013/p.30#12, rp-013/p.46#3, rp-013/appendix-b#11, rp-013/appendix-b#22, rp-013/appendix-b#23
#[test]
fn the_master_and_the_time_code_received_are_loaded() {
    let mut device = device();
    device.set_master(Moment::wrapping(Rate::Fps25, 26.0), at(0));
    device.set_time_code_input(Moment::wrapping(Rate::Fps24, 25.0), at(0));
    assert_eq!(time(&mut device, MASTER), [0x20, 0x00, 0x01, 0x21, 0x00]);
    assert_eq!(time(&mut device, INPUT), [0x00, 0x00, 0x01, 0x21, 0x00]);
}

/// With the device at 0:01:00:00 and the master at 0:00:00:00 the actual offset is a minute,
/// and with a requested offset of 0:00:30:00 the lock deviation is 30 seconds. A requested
/// offset of +23 hours is -1 hour.
///
/// Spec: rp-013/p.45#1, rp-013/p.45#2, rp-013/p.45#3, rp-013/p.46#1, rp-013/appendix-b#16
#[test]
fn the_offsets_are_differences_within_twelve_hours() {
    let mut device = device();
    let zero = Moment::wrapping(Rate::Fps30, 0.0);
    device.set_master(zero, at(0));
    device.set_position(
        Moment::wrapping(Rate::Fps30, frames(0, 1, 0, 0)),
        still(),
        at(0),
    );
    let _ = write(&mut device, REQUESTED, [0x60, 0x00, 0x1E, 0x00, 0x00]);
    assert_eq!(time(&mut device, ACTUAL), [0x60, 0x01, 0x00, 0x00, 0x00]);
    assert_eq!(time(&mut device, DEVIATION), [0x60, 0x00, 0x1E, 0x00, 0x00]);
    // The device 23 hours ahead is one hour behind.
    device.set_position(
        Moment::wrapping(Rate::Fps30, frames(23, 0, 0, 0)),
        still(),
        at(0),
    );
    assert_eq!(time(&mut device, ACTUAL), [0x61, 0x00, 0x00, 0x40, 0x00]);
    // LOCK DEVIATION: -1:00:00 less 30 seconds.
    assert_eq!(time(&mut device, DEVIATION), [0x61, 0x00, 0x1E, 0x40, 0x00]);
}

/// Spec: rp-013/appendix-b#13
#[test]
fn the_offsets_of_drop_frame_code_are_non_drop() {
    let mut device = device();
    device.set_position(Moment::wrapping(Rate::Fps30DropFrame, 30.0), still(), at(0));
    assert_eq!(time(&mut device, SELECTED)[0], 0x40);
    for name in [REQUESTED, ACTUAL, DEVIATION] {
        assert_eq!(time(&mut device, name)[0], 0x60, "{name}");
    }
}

/// MOVE is `4C 02 <destination> <source>`. From `st` to `ff` the subframes are zero; from `ff`
/// to `st` the last byte is status with `n` set.
///
/// Spec: rp-013/p.32#2, rp-013/p.32#3, rp-013/p.32#4, rp-013/p.32#5, rp-013/p.32#6
#[test]
fn a_move_carries_the_time_and_its_flags() {
    let mut device = ControlledDevice::new(config().with_time_code(TimeCodeReader::Ltc));
    device.set_position(Moment::wrapping(Rate::Fps30, 31.75), still(), at(0));
    run(&mut device, &[0x4C, 0x02, GP0, SELECTED]);
    assert_eq!(time(&mut device, GP0), [0x60, 0x00, 0x01, 0x01, 0x00]);
    let _ = write(&mut device, GP1, [0x60, 0x00, 0x02, 0x03, 0x32]);
    send(&mut device, &[0x4C, 0x02, SELECTED, GP1]).unwrap();
    assert!(matches!(outputs(&mut device)[..], [Output::Setting(_)]));
    assert_eq!(time(&mut device, SELECTED), [0x60, 0x00, 0x02, 0x23, 0x08]);
}

/// ADD is `4D 03 <destination> <first> <second>` and SUBTRACT `4E`. 23:00:00:00.60 + 2:00:00:00.50
/// is past a day: 1:00:00:01.10. 1 - 2 hours is -1 hour where a sign is allowed, and 23 hours
/// where not.
///
/// Spec: rp-013/p.32#8, rp-013/p.32#9, rp-013/p.33#3, rp-013/p.33#6, rp-013/p.33#4
#[test]
fn sums_stay_within_a_day() {
    let mut device = device();
    let _ = write(&mut device, GP0, [0x77, 0x00, 0x00, 0x00, 0x3C]);
    let _ = write(&mut device, GP1, [0x62, 0x00, 0x00, 0x00, 0x32]);
    run(&mut device, &[0x4D, 0x03, GP2, GP0, GP1]);
    assert_eq!(time(&mut device, GP2), [0x61, 0x00, 0x00, 0x01, 0x0A]);

    let _ = write(&mut device, GP0, [0x61, 0x00, 0x00, 0x00, 0x00]);
    let _ = write(&mut device, GP1, [0x62, 0x00, 0x00, 0x00, 0x00]);
    run(&mut device, &[0x4E, 0x03, GP2, GP0, GP1]);
    assert_eq!(time(&mut device, GP2), [0x61, 0x00, 0x00, 0x40, 0x00]);
    run(&mut device, &[0x4E, 0x03, SELECTED, GP0, GP1]);
    assert_eq!(time(&mut device, SELECTED), [0x77, 0x00, 0x00, 0x20, 0x08]);
}

/// The destination is one of the sources.
///
/// Spec: rp-013/p.32#11
#[test]
fn a_sum_reads_its_sources_before_it_writes() {
    let mut device = device();
    let _ = write(&mut device, GP0, [0x60, 0x00, 0x01, 0x00, 0x00]);
    run(&mut device, &[0x4D, 0x03, GP0, GP0, GP0]);
    assert_eq!(time(&mut device, GP0), [0x60, 0x00, 0x02, 0x00, 0x00]);
}

/// 00:22:00:02 drop frame is 00:21:58:22 non-drop (p.10), and back.
///
/// Spec: rp-013/p.10#7, rp-013/p.10#8, rp-013/p.32#10, rp-013/p.33#1, rp-013/p.33#2, rp-013/p.33#7, rp-013/p.33#8, rp-013/p.34#4
#[test]
fn drop_frame_is_worked_on_as_non_drop() {
    let mut device = ControlledDevice::new(config().with_time_standard(Rate::Fps25));
    let _ = write(&mut device, GP0, [0x40, 0x16, 0x00, 0x02, 0x00]);
    run(&mut device, &[0x4D, 0x03, GP1, GP0, 0x0B]);
    assert_eq!(time(&mut device, GP1), [0x60, 0x15, 0x3A, 0x16, 0x00]);
    run(&mut device, &[0x4F, 0x01, GP1]);
    assert_eq!(time(&mut device, GP1), [0x40, 0x16, 0x00, 0x02, 0x00]);
    // Not 30 frame non-drop: nothing.
    run(&mut device, &[0x4F, 0x01, GP1]);
    assert_eq!(time(&mut device, GP1), [0x40, 0x16, 0x00, 0x02, 0x00]);
}

/// Error `43` is an unsupported field in command data. The destination is at offset 2 of the
/// command and the second source at offset 4.
#[test]
fn arithmetic_names_the_field_it_cannot_use() {
    let mut device = device();
    for (command, offset) in [
        (&[0x4C, 0x02, ACTUAL, GP0][..], 2),
        (&[0x4D, 0x03, GP0, GP0, 0x40], 4),
    ] {
        run(&mut device, command);
        let error = read_field(&mut device, 0x43);
        assert_eq!(error_code(&error), 0x43);
        assert_eq!(error[6], offset);
    }
}

/// USERBITS is `47 09`, eight groups and a byte of flags.
///
/// Spec: rp-013/p.56#3
#[test]
fn the_user_bits_are_the_last_read() {
    let mut device = device();
    let group = |value| U4::new(value).unwrap();
    device.set_user_bits(
        UserBits {
            groups: [1, 2, 3, 4, 5, 6, 7, 8].map(group),
            flags: UserBitFlags {
                secondary_time_code: false,
                group_flag_1: false,
                group_flag_0: false,
            },
        },
        at(0),
    );
    let field = read_field(&mut device, 0x47);
    assert_eq!(field, [0x47, 0x09, 1, 2, 3, 4, 5, 6, 7, 8, 0]);
}

/// A WRITE of every setting the application hears of asks it sixteen things, the most one
/// command can.
#[test]
fn one_command_asks_at_most_sixteen_things() {
    let track = Track::Audio(AudioTrack::new(1).unwrap());
    let tracks = StandardTrackBitmap::NONE.with(track);
    let config = Config::new(crate::rig::device_id(crate::rig::ID)).with_tracks(tracks);
    let mut device = ControlledDevice::new(config);
    // Empty bitmaps keep the fields to 47 bytes, of the 48 one command holds. With its code and
    // count that is more than one message carries, so it goes in two segments.
    let mut write = vec![0x40, 0x2F, 0x45, 0x01, 0x20, 0x46, 0x01, 0x00];
    write.extend([SELECTED, 0x20, 0x00, 0x01, 0x00, 0x00]);
    for name in [0x4A, 0x4B, 0x50, 0x51, 0x55, 0x56, 0x57, 0x59, 0x5A] {
        write.extend([name, 0x01, 0x00]);
    }
    for name in [0x4F, 0x52, 0x53, 0x62] {
        write.extend([name, 0x00]);
    }
    let (first, rest) = write.split_at(24);
    for (part, information) in [(first, 0x41), (rest, 0x00)] {
        let mut segment = vec![0x53, u8::try_from(part.len()).unwrap() + 1, information];
        segment.extend_from_slice(part);
        send(&mut device, &segment).unwrap();
    }
    let told = outputs(&mut device);
    assert_eq!(told.len(), 16);
    assert!(
        told.iter()
            .all(|output| matches!(output, Output::Setting(_)))
    );
    assert_eq!(
        ask(&mut device, &[0x42, 0x01, 0x45]),
        [vec![0x45, 0x01, 0x20]]
    );
}

/// The offsets are times. A master at 25 frames a second, one second in, is 30 frames into a
/// count of 30, and a REQUESTED OFFSET of 5 frames written at 25 is 6 of them.
///
/// Spec: rp-013/p.45#2
#[test]
fn offsets_of_two_frame_rates_are_compared_as_time() {
    let mut device = device();
    device.set_position(Moment::wrapping(Rate::Fps25, 0.0), still(), at(0));
    send(
        &mut device,
        &[0x40, 0x06, 0x03, 0x20, 0x00, 0x00, 0x05, 0x00],
    )
    .unwrap();
    let _ = outputs(&mut device);
    device.set_position(Moment::wrapping(Rate::Fps30, 60.0), still(), at(1));
    device.set_master(Moment::wrapping(Rate::Fps25, 25.0), at(1));

    // 2 s less 1 s: 00:00:01:00 at 30, whose hours byte carries rate 3.
    assert_eq!(read_field(&mut device, 0x04), [0x04, 0x60, 0, 1, 0, 0]);
    // Less 6 frames: 00:00:00:24.
    assert_eq!(read_field(&mut device, 0x05), [0x05, 0x60, 0, 0, 24, 0]);
}
