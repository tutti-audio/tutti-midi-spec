//! The time code generator and the MIDI Time Code the device sends.
//!
//! GENERATOR COMMAND is `4A 01 nn` and MIDI TIME CODE COMMAND `4B 01 nn`. GENERATOR TIME CODE is
//! field `06`, GENERATOR COMMAND TALLY `5B 02 cc ss`, SET UP `5C 03 ref source mode`, USERBITS
//! `5D`, MIDI TIME CODE COMMAND TALLY `5E 02 cc ss` and SET UP `5F 02 flags source`.

use tutti_machine_control::{Config, ControlledDevice, Output};
use tutti_midi1::system::{Common, Message as System};
use tutti_ump::{Group, Instant, Message as UmpMessage, Ump};
use tutti_universal_sysex::machine_control::{Direction, InformationField, Speed};
use tutti_universal_sysex::mtc::{Moment, Rate};

use crate::rig::{
    ID, at, config, error_code, message_to, outputs, read_field, responses, send, set_level, speed,
    still,
};

const RUN: [u8; 3] = [0x4A, 0x01, 0x01];
const HALT: [u8; 3] = [0x4A, 0x01, 0x00];
const JAM: [u8; 3] = [0x4A, 0x01, 0x02];
const FOLLOW: [u8; 3] = [0x4B, 0x01, 0x02];
const OFF: [u8; 3] = [0x4B, 0x01, 0x00];

/// MIDI TIME CODE SET UP flags.
const WHEN_STOPPED: u8 = 0x01;
const FULL_STOPPED: u8 = 0x02;
const WHEN_FAST: u8 = 0x04;
const FULL_FAST: u8 = 0x08;
const USER_BITS: u8 = 0x10;

/// Sources.
const SELECTED: u8 = 0x01;
const MASTER: u8 = 0x02;
const GENERATOR: u8 = 0x06;
const INPUT: u8 = 0x07;

const SECOND: u64 = 1_000_000;

fn keeping() -> Config {
    config()
        .with_time_standard(Rate::Fps25)
        .with_generator()
        .with_time_code_output(Group::MIN)
}

fn device() -> ControlledDevice {
    ControlledDevice::new(keeping())
}

/// Sends `commands` at `now` and returns what the device asks.
fn run_at(device: &mut ControlledDevice, commands: &[u8], now: u64) -> Vec<Output> {
    device.on_timeout(at(now));
    device.receive(&message_to(ID, commands), at(now)).unwrap();
    outputs(device)
}

fn run(device: &mut ControlledDevice, commands: &[u8]) -> Vec<Output> {
    run_at(device, commands, 0)
}

/// READ of one field at `now`.
fn read_at(device: &mut ControlledDevice, name: u8, now: u64) -> Vec<u8> {
    device.on_timeout(at(now));
    device
        .receive(&message_to(ID, &[0x42, 0x01, name]), at(now))
        .unwrap();
    responses(device).remove(0)
}

/// The generator's time at `now` as `[minutes, seconds, frames]`.
fn shows(device: &mut ControlledDevice, now: u64) -> [u8; 3] {
    let field = read_at(device, 0x06, now);
    [field[2], field[3], field[4] & 0x1F]
}

/// Turns the time code on and drives the device until `until`.
fn follow(device: &mut ControlledDevice, until: u64) -> Sent {
    let mut first = sent(&run(device, &FOLLOW));
    let rest = drive(device, until);
    first.quarters.extend(rest.quarters);
    first.exclusive += rest.exclusive;
    first
}

/// `[command, status]` of the generator's tally.
fn tally(device: &mut ControlledDevice) -> [u8; 2] {
    let field = read_field(device, 0x5B);
    [field[2], field[3]]
}

#[derive(Debug, Default, PartialEq)]
struct Sent {
    /// When each quarter frame is due, and its data byte.
    quarters: Vec<(u64, u8)>,
    /// The System Exclusive packets, two to a Full Message.
    exclusive: usize,
}

fn sent(outputs: &[Output]) -> Sent {
    let mut sent = Sent::default();
    for output in outputs {
        if let Output::TimeCode { at, packet } = *output {
            match quarter(packet) {
                Some(data) => sent.quarters.push((at.as_micros(), data)),
                None => sent.exclusive += 1,
            }
        }
    }
    sent
}

fn quarter(packet: Ump) -> Option<u8> {
    match UmpMessage::try_from(packet).ok()? {
        UmpMessage::System(_, System::Common(Common::QuarterFrame(frame))) => {
            Some(frame.data().get())
        }
        _ => None,
    }
}

/// Calls the device at each instant it asks for until `until`, and returns what it sent.
fn drive(device: &mut ControlledDevice, until: u64) -> Sent {
    let mut all = sent(&outputs(device));
    while let Some(due) = device.deadline().filter(|due| *due <= at(until)) {
        device.on_timeout(due);
        let more = sent(&outputs(device));
        all.quarters.extend(more.quarters);
        all.exclusive += more.exclusive;
    }
    all
}

/// GENERATOR COMMAND runs and stops the generator, whose time code is what it shows now.
///
/// Spec: rp-013/p.31#6, rp-013/p.46#2, rp-013/p.68#2
#[test]
fn the_generator_runs_and_stops() {
    let mut device = device();
    assert_eq!(shows(&mut device, 0), [0, 0, 0]);
    run(&mut device, &RUN);
    assert_eq!(shows(&mut device, 3 * SECOND), [0, 3, 0]);
    assert_eq!(tally(&mut device), [0x01, 0x01]);
    run_at(&mut device, &HALT, 4 * SECOND);
    assert_eq!(shows(&mut device, 60 * SECOND), [0, 4, 0]);
    assert_eq!(tally(&mut device), [0x00, 0x01]);
}

/// GENERATOR TIME CODE can be written, running or stopped, and its rate says how the generator
/// counts: the crystal of the frame reference, drop A being 29.97 frames a second.
///
/// Spec: rp-013/appendix-b#18, rp-013/p.68#5
#[test]
fn the_generator_counts_at_the_rate_written() {
    // WRITE GENERATOR TIME CODE 00:00:10:00 non-drop 30, then run for 100 s.
    for (reference, after) in [(0x00, [1, 50, 0]), (0x02, [1, 49, 27]), (0x03, [1, 49, 27])] {
        let mut device = device();
        run(
            &mut device,
            &[0x40, 0x05, 0x5C, 0x03, reference, SELECTED, 0x00],
        );
        run(
            &mut device,
            &[0x40, 0x06, 0x06, 0x60, 0x00, 0x0A, 0x00, 0x00],
        );
        run(&mut device, &RUN);
        assert_eq!(shows(&mut device, 100 * SECOND), after);
    }
    let mut device = device();
    run(&mut device, &RUN);
    run_at(
        &mut device,
        &[0x40, 0x06, 0x06, 0x60, 0x01, 0x00, 0x00, 0x00],
        SECOND,
    );
    assert_eq!(shows(&mut device, 2 * SECOND), [1, 1, 0]);
}

/// Copy/jam takes the source's time while the generator runs. When the source stops the
/// generator stops with it, or in mode 01 counts on, and the tally flags the loss.
///
/// Spec: rp-013/p.31#7, rp-013/p.68#3, rp-013/p.68#7, rp-013/p.68#8, rp-013/p.68#9
#[test]
fn copy_jam_follows_the_source() {
    for (mode, after) in [(0x00, [0, 20, 0]), (0x01, [0, 29, 0])] {
        let mut device = device();
        run(&mut device, &[0x40, 0x05, 0x5C, 0x03, 0x00, SELECTED, mode]);
        assert!(run(&mut device, &JAM).is_empty());
        // No source yet: in transition.
        assert_eq!(tally(&mut device), [0x02, 0x00]);
        let source = Moment::wrapping(Rate::Fps25, 500.0);
        device.set_position(source, Speed::PLAY, at(SECOND));
        assert_eq!(shows(&mut device, SECOND), [0, 20, 0]);
        assert_eq!(tally(&mut device), [0x02, 0x01]);
        device.set_position(source, still(), at(SECOND));
        assert_eq!(shows(&mut device, 10 * SECOND), after);
        // Loss of the source is bit 4.
        assert_eq!(tally(&mut device)[1] & 0x10, 0x10);
    }
}

/// A master that says nothing for half a second is gone.
#[test]
fn copy_jam_loses_a_silent_master() {
    let mut device = device();
    run(&mut device, &[0x40, 0x05, 0x5C, 0x03, 0x00, MASTER, 0x00]);
    run(&mut device, &JAM);
    device.set_master(Moment::wrapping(Rate::Fps25, 100.0), at(0));
    device.set_master(Moment::wrapping(Rate::Fps25, 101.0), at(40_000));
    outputs(&mut device);
    assert_eq!(device.deadline(), Some(at(540_000)));
    assert_eq!(shows(&mut device, 5 * SECOND), [0, 4, 13]);
    assert_eq!(tally(&mut device)[1], 0x11);
    assert_eq!(device.deadline(), None);
}

/// The external frame reference the device follows can be lost, and the source set up for is one
/// of time code.
///
/// Spec: rp-013/p.68#6
#[test]
fn the_generator_set_up_is_kept() {
    let mut device = device();
    device.set_frame_reference_lost(true, at(0));
    assert_eq!(tally(&mut device)[1] & 0x20, 0x20);
    // Run external, jam external, from the master, running free.
    let asked = run(&mut device, &[0x40, 0x05, 0x5C, 0x03, 0x11, MASTER, 0x01]);
    assert!(matches!(
        asked[..],
        [Output::Setting(InformationField::GeneratorSetUp(_))]
    ));
    assert_eq!(
        read_field(&mut device, 0x5C),
        [0x5C, 0x03, 0x11, MASTER, 0x01]
    );
    // `7F` in every place leaves the choice to the device.
    run(&mut device, &[0x40, 0x05, 0x5C, 0x03, 0x77, 0x7F, 0x00]);
    assert_eq!(
        read_field(&mut device, 0x5C),
        [0x5C, 0x03, 0x00, SELECTED, 0x00]
    );
    set_level(&mut device, 0x7F);
    send(
        &mut device,
        &[0x40, 0x05, 0x5C, 0x03, 0x00, GENERATOR, 0x00],
    )
    .unwrap();
    let answers = responses(&mut device);
    // Unsupported field name in the field's data.
    assert_eq!(error_code(&answers[0]), 0x63);
}

/// GENERATOR USERBITS are what is written, and go out with the time code when asked.
///
/// Spec: rp-013/p.69#3, rp-013/p.70#6
#[test]
fn user_bits_go_out_when_asked() {
    let bits = [0x5D, 0x09, 1, 2, 3, 4, 5, 6, 7, 8, 0];
    let write = [&[0x40, 0x0B][..], &bits].concat();
    for (flags, packets) in [(0x00, 2), (USER_BITS, 5)] {
        let mut device = device();
        run(&mut device, &write);
        assert_eq!(read_field(&mut device, 0x5D), bits);
        run(&mut device, &[0x40, 0x04, 0x5F, 0x02, flags, GENERATOR]);
        run(&mut device, &RUN);
        // A Full Message of two packets, and the User Bits message of three.
        assert_eq!(sent(&run(&mut device, &FOLLOW)).exclusive, packets);
    }
}

/// Follow sends the quarter frames of the source, each on its quarter of a frame, and off ends
/// them.
///
/// Spec: rp-013/p.31#9, rp-013/p.71#3
#[test]
fn follow_sends_the_time_code_of_the_source() {
    let mut device = device();
    run(&mut device, &[0x40, 0x04, 0x5F, 0x02, 0x00, GENERATOR]);
    run(&mut device, &RUN);
    let Sent {
        quarters,
        exclusive,
    } = follow(&mut device, SECOND);
    assert_eq!(exclusive, 2);
    // 25 frames a second, 100 quarter frames; some past the second are sent ahead.
    assert!(
        quarters.len() >= 100 && quarters.len() <= 111,
        "{}",
        quarters.len()
    );
    for (place, (when, data)) in quarters.iter().enumerate() {
        assert_eq!(*when, 10_000 * u64::try_from(place).unwrap());
        assert_eq!(usize::from(data >> 4), place % 8);
    }
    // The rate is the source's: 25 frames, `01` in the last piece.
    assert_eq!(quarters[7].1 >> 1 & 0x03, 0x01);
    let ended = sent(&run_at(&mut device, &OFF, SECOND));
    assert_eq!(ended.exclusive, 1);
    assert!(ended.quarters.is_empty());
    assert_eq!(device.deadline(), None);
    assert_eq!(read_field(&mut device, 0x5E), [0x5E, 0x02, 0x00, 0x01]);
}

/// Source 07 passes the MIDI time code input through, and 02 follows the master.
///
/// Spec: rp-013/p.70#8
#[test]
fn the_time_code_source_is_the_one_set_up() {
    for (source, name) in [(MASTER, "master"), (INPUT, "input")] {
        let mut device = device();
        run(&mut device, &[0x40, 0x04, 0x5F, 0x02, 0x00, source]);
        assert_eq!(sent(&run(&mut device, &FOLLOW)), Sent::default(), "{name}");
        let code = |frame| Moment::wrapping(Rate::Fps25, frame);
        let tell = |device: &mut ControlledDevice, frame, now| {
            if source == MASTER {
                device.set_master(code(frame), at(now));
            } else {
                device.set_time_code_input(code(frame), at(now));
            }
            sent(&outputs(device))
        };
        tell(&mut device, 250.0, 0);
        let moving = tell(&mut device, 251.0, 40_000);
        assert!(moving.quarters.len() >= 4, "{name}");
    }
}

/// A stopped source: nothing unless asked for, then quarter frames that do not move on, or Full
/// Messages.
///
/// Spec: rp-013/p.70#2, rp-013/p.70#3
#[test]
fn a_stopped_source_sends_what_the_flags_say() {
    let stopped = |flags: u8| {
        let mut device = device();
        run(&mut device, &[0x40, 0x04, 0x5F, 0x02, flags, SELECTED]);
        device.set_position(Moment::wrapping(Rate::Fps25, 100.0), still(), at(0));
        follow(&mut device, 2 * SECOND)
    };
    assert_eq!(stopped(0), Sent::default());
    let standing = stopped(WHEN_STOPPED);
    assert!(standing.quarters.len() >= 190);
    assert_eq!(standing.exclusive, 0);
    // The same eight pieces over and over: the time of frame 100.
    assert!(standing.quarters.as_chunks::<8>().0.iter().all(|set| {
        set.iter()
            .map(|quarter| quarter.1)
            .eq(standing.quarters[..8].iter().map(|quarter| quarter.1))
    }));
    let full = stopped(WHEN_STOPPED | FULL_STOPPED);
    assert!(full.quarters.is_empty());
    // At 0, 1 and 2 s.
    assert_eq!(full.exclusive, 6);
}

/// A source at twice play speed or more: nothing unless asked for, then bursts of consecutive
/// frames at the nominal rate, or Full Messages.
///
/// Spec: rp-013/p.70#4, rp-013/p.70#5, rp-013/p.71#2
#[test]
fn a_fast_source_sends_what_the_flags_say() {
    let fast = |flags: u8| {
        let mut device = device();
        run(&mut device, &[0x40, 0x04, 0x5F, 0x02, flags, SELECTED]);
        let speed = speed(Direction::Forward, 0x4000 * 4);
        device.set_position(Moment::wrapping(Rate::Fps25, 100.0), speed, at(0));
        follow(&mut device, SECOND + SECOND / 2)
    };
    assert_eq!(fast(0), Sent::default());
    let bursts = fast(WHEN_FAST);
    assert!(bursts.quarters.len() >= 40);
    // Within a burst the quarter frames are a quarter of a frame apart, as at play speed.
    assert!(
        bursts.quarters[..8]
            .windows(2)
            .all(|pair| pair[1].0 - pair[0].0 == 10_000)
    );
    let full = fast(WHEN_FAST | FULL_FAST);
    assert!(full.quarters.is_empty());
    // Two messages, at 0 and 1 s.
    assert_eq!(full.exclusive, 4);
}

/// The device wakes when the generator reaches the time of an event.
#[test]
fn an_event_on_the_generator() {
    let mut device = ControlledDevice::new(keeping().with_events(1));
    run(
        &mut device,
        &[0x40, 0x06, 0x08, 0x20, 0x00, 0x02, 0x00, 0x00],
    );
    // Define: forward, from the generator, at GP0, STOP.
    run(
        &mut device,
        &[0x51, 0x06, 0x00, 0x01, 0x00, GENERATOR, 0x08, 0x01],
    );
    run(&mut device, &RUN);
    let due = device.deadline().unwrap();
    assert!(due >= at(2 * SECOND) && due < Instant::from_micros(2 * SECOND + 100));
    device.on_timeout(due);
    assert!(matches!(device.poll(), Some(Output::Move(_))));
}

/// MMC RESET stops the generator and turns the time code off.
#[test]
fn a_reset_stops_both() {
    let mut device = device();
    run(&mut device, &RUN);
    run(&mut device, &FOLLOW);
    run(&mut device, &[0x0D]);
    assert_eq!(tally(&mut device), [0x00, 0x01]);
    assert_eq!(read_field(&mut device, 0x5E), [0x5E, 0x02, 0x00, 0x01]);
    assert_eq!(device.deadline(), None);
}
