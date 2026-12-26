//! Motion states and processes, the tally, and the controls that go with them.
//!
//! MOTION CONTROL TALLY is `48 03 ms mp ss`: the last motion state command, the last process
//! (`7F` none) and `0 ppp 0 sss` with the success of the state in the low three bits and of the
//! process in bits 4 to 6.

use tutti_machine_control::{Config, ControlledDevice, Motion, Output};
use tutti_universal_sysex::machine_control::{Direction, Speed};
use tutti_universal_sysex::mtc::{Moment, Rate};

use crate::rig::{at, config, device, error_code, outputs, read_field, send, speed, still};

const STOP: u8 = 0x01;
const PLAY: u8 = 0x02;
const DEFERRED_PLAY: u8 = 0x03;
const FAST_FORWARD: u8 = 0x04;
const REWIND: u8 = 0x05;
const PAUSE: u8 = 0x09;
const EJECT: u8 = 0x0A;
const CHASE: u8 = 0x0B;
const NONE: u8 = 0x7F;
const LOCATE: u8 = 0x44;

/// LOCATE [TARGET] 0:00:02:00.00 of 30 frames: `44 06 01 hr mn sc fr ff`.
const LOCATE_TWO_SECONDS: [u8; 8] = [0x44, 0x06, 0x01, 0x60, 0x00, 0x02, 0x00, 0x00];

fn moment(frames: f64) -> Moment {
    Moment::wrapping(Rate::Fps30, frames)
}

/// The play speed forward, `01 00 00` on the wire.
fn play() -> Speed {
    speed(Direction::Forward, 0x4000)
}

fn back() -> Speed {
    speed(Direction::Reverse, 0x4000)
}

fn run(device: &mut ControlledDevice, commands: &[u8]) -> Vec<Output> {
    send(device, commands).unwrap();
    outputs(device)
}

/// `[state, process, state success, process success]`.
fn tally(device: &mut ControlledDevice) -> [u8; 4] {
    let field = read_field(device, 0x48);
    assert_eq!(field[..2], [0x48, 0x03]);
    [field[2], field[3], field[4] & 0x07, field[4] >> 4]
}

/// Spec: rp-013/p.57#8, rp-013/p.57#9, rp-013/p.25#13
#[test]
fn at_power_up_the_device_is_stopped_with_no_process() {
    assert_eq!(tally(&mut device()), [STOP, NONE, 1, 0]);
}

/// Each command is in transition (`000`) until the transport moves as it asks (`001`).
///
/// Spec: rp-013/p.12#1, rp-013/p.12#3, rp-013/p.20#4, rp-013/p.56#4, rp-013/p.57#1, rp-013/p.57#3
#[test]
fn a_motion_state_is_achieved_when_the_transport_does_it() {
    let cases = [
        (PLAY, Motion::Play, still(), play()),
        (FAST_FORWARD, Motion::FastForward, still(), play()),
        (REWIND, Motion::Rewind, play(), back()),
        (STOP, Motion::Stop, play(), still()),
        (PAUSE, Motion::Pause, play(), still()),
        (EJECT, Motion::Eject, play(), still()),
    ];
    for (command, motion, before, after) in cases {
        let mut device = device();
        device.set_position(moment(0.0), before, at(0));
        assert_eq!(run(&mut device, &[command]), [Output::Move(motion)]);
        assert_eq!(tally(&mut device), [command, NONE, 0, 0], "{motion:?}");
        device.set_position(moment(1.0), after, at(1));
        assert_eq!(tally(&mut device), [command, NONE, 1, 0], "{motion:?}");
        device.mark_failed(motion, at(2));
        assert_eq!(tally(&mut device), [command, NONE, 2, 0], "{motion:?}");
    }
}

/// Spec: rp-013/p.24#6
#[test]
fn a_second_pause_is_a_pause() {
    let mut device = device();
    for _ in 0..2 {
        assert_eq!(run(&mut device, &[PAUSE]), [Output::Move(Motion::Pause)]);
        assert_eq!(tally(&mut device), [PAUSE, NONE, 1, 0]);
    }
}

/// VARIABLE PLAY `45`, SEARCH `46` and SHUTTLE `47` take a speed `sh sm sl`; `48 40 00` is the
/// play speed backwards, written with one shift.
///
/// Spec: rp-013/p.29#5, rp-013/p.29#7, rp-013/p.57#4, rp-013/p.58#7
#[test]
fn a_speed_is_passed_on_and_the_velocity_tallied() {
    for command in [0x45, 0x46, 0x47] {
        let mut device = device();
        let told = run(&mut device, &[command, 0x03, 0x48, 0x40, 0x00]);
        let [Output::Move(motion)] = told[..] else {
            panic!("{told:?}");
        };
        let asked = match motion {
            Motion::VariablePlay(speed) | Motion::Search(speed) | Motion::Shuttle(speed) => speed,
            other => panic!("{other:?}"),
        };
        assert_eq!(asked.direction(), Direction::Reverse);
        assert_eq!((asked.shift().get(), asked.mantissa().get()), (1, 0x2000));
        assert_eq!(tally(&mut device), [command, NONE, 0, 0]);
        device.set_position(moment(0.0), asked, at(0));
        assert_eq!(tally(&mut device), [command, NONE, 1, 0]);
        // VELOCITY TALLY.
        assert_eq!(
            read_field(&mut device, 0x49),
            [0x49, 0x03, 0x48, 0x40, 0x00]
        );
    }
}

/// STEP `48 01 <steps>`, `40` of the byte for backwards. A step length is 50 hundredths of a
/// frame at power up.
///
/// Spec: rp-013/p.30#3, rp-013/p.30#4, rp-013/p.57#5, rp-013/p.65#1
#[test]
fn steps_add_up_until_another_command() {
    let mut device = device();
    device.set_position(moment(100.0), still(), at(0));
    assert_eq!(read_field(&mut device, 0x54), [0x54, 0x01, 0x32]);
    // 4 steps: 2 frames.
    let step = |frames| [Output::Move(Motion::Step(moment(frames)))];
    assert_eq!(run(&mut device, &[0x48, 0x01, 0x04]), step(102.0));
    assert_eq!(tally(&mut device), [0x48, NONE, 4, 0]);
    // 2 steps back before the first is done.
    assert_eq!(run(&mut device, &[0x48, 0x01, 0x42]), step(101.0));
    device.set_position(moment(101.0), still(), at(1));
    assert_eq!(tally(&mut device), [0x48, NONE, 1, 0]);
    // After another command a step is from where the device is.
    let _ = run(&mut device, &[STOP]);
    device.set_position(moment(10.0), still(), at(2));
    assert_eq!(run(&mut device, &[0x48, 0x01, 0x02]), step(11.0));
}

/// LOCATE goes to its target, and pauses there.
///
/// Spec: rp-013/p.28#5, rp-013/p.29#4, rp-013/p.57#6, rp-013/p.13#3, rp-013/p.13#4
#[test]
fn a_locate_ends_in_pause() {
    let mut device = device();
    device.set_position(moment(0.0), play(), at(0));
    let _ = run(&mut device, &[PLAY]);
    let locate = [Output::Move(Motion::Locate(moment(60.0)))];
    assert_eq!(run(&mut device, &LOCATE_TWO_SECONDS), locate);
    assert_eq!(tally(&mut device), [PLAY, LOCATE, 1, 0]);
    // Passing the target is not arriving.
    device.set_position(moment(60.0), play(), at(1));
    assert_eq!(device.poll(), None);
    device.set_position(moment(60.0), still(), at(2));
    assert_eq!(outputs(&mut device), [Output::Move(Motion::Pause)]);
    assert_eq!(tally(&mut device), [PAUSE, LOCATE, 1, 1]);
}

/// The time of a register is copied when LOCATE is carried out; `44 02 00 <name>` names GP0.
///
/// Spec: rp-013/p.29#1, rp-013/p.29#2
#[test]
fn a_locate_to_a_register_goes_where_it_pointed() {
    let mut device = device();
    let write = [0x40, 0x06, 0x08, 0x60, 0x00, 0x02, 0x00, 0x00];
    let other = [0x40, 0x06, 0x08, 0x60, 0x00, 0x05, 0x00, 0x00];
    let told = run(
        &mut device,
        &[&write[..], &[0x44, 0x02, 0x00, 0x08], &other].concat(),
    );
    assert_eq!(told, [Output::Move(Motion::Locate(moment(60.0)))]);
    device.set_position(moment(60.0), still(), at(0));
    assert_eq!(outputs(&mut device), [Output::Move(Motion::Pause)]);

    // Not a general purpose register: an unsupported field in command data, at the name.
    assert!(run(&mut device, &[0x44, 0x02, 0x00, 0x01]).is_empty());
    let error = read_field(&mut device, 0x43);
    assert_eq!((error_code(&error), error[6]), (0x43, 3));
}

/// Error `26` is Blank time code. The process byte reads LOCATE with failure `010`.
///
/// Spec: rp-013/p.28#6, rp-013/p.58#4
#[test]
fn a_locate_to_a_blank_time_fails() {
    for locate in [
        &[0x44, 0x02, 0x00, 0x08][..],
        // A target marked blank.
        &[0x44, 0x06, 0x01, 0x60, 0x00, 0x40, 0x00, 0x00],
    ] {
        let mut device = device();
        assert!(run(&mut device, locate).is_empty());
        assert_eq!(tally(&mut device), [STOP, LOCATE, 1, 2]);
        assert_eq!(error_code(&read_field(&mut device, 0x43)), 0x26);
    }
}

/// The transport may arrive before the DEFERRED PLAY is carried out or after. It was received
/// during the LOCATE either way, so both give PLAY and no PAUSE between.
///
/// Spec: rp-013/p.20#5, rp-013/p.20#6, rp-013/p.20#7, rp-013/p.12#2, rp-013/p.21#1
#[test]
fn a_deferred_play_starts_when_the_locate_ends() {
    let both = [&LOCATE_TWO_SECONDS[..], &[DEFERRED_PLAY]].concat();
    let mut waiting = device();
    send(&mut waiting, &both).unwrap();
    assert_eq!(
        outputs(&mut waiting),
        [Output::Move(Motion::Locate(moment(60.0)))]
    );
    // `100`: locating with deferred play pending.
    assert_eq!(tally(&mut waiting), [STOP, LOCATE, 1, 4]);
    waiting.set_position(moment(60.0), still(), at(0));
    assert_eq!(outputs(&mut waiting), [Output::Move(Motion::Play)]);
    assert_eq!(tally(&mut waiting), [PLAY, NONE, 0, 0]);

    // A transport that locates at once, told between two calls of `poll`.
    let mut at_once = device();
    send(&mut at_once, &both).unwrap();
    assert!(at_once.poll().is_some());
    at_once.set_position(moment(60.0), still(), at(0));
    assert_eq!(outputs(&mut at_once), [Output::Move(Motion::Play)]);
    assert_eq!(tally(&mut at_once)[..2], [PLAY, NONE]);
}

/// DEFERRED VARIABLE PLAY is `54 03 sh sm sl`; waiting, the process success is `110`.
///
/// Spec: rp-013/p.40#9, rp-013/p.40#10, rp-013/p.41#1
#[test]
fn a_deferred_variable_play_starts_when_the_locate_ends() {
    let mut device = device();
    let both = [&LOCATE_TWO_SECONDS[..], &[0x54, 0x03, 0x01, 0x00, 0x00]].concat();
    assert_eq!(run(&mut device, &both).len(), 1);
    assert_eq!(tally(&mut device), [STOP, LOCATE, 1, 6]);
    device.set_position(moment(60.0), still(), at(0));
    assert_eq!(
        outputs(&mut device),
        [Output::Move(Motion::VariablePlay(play()))]
    );
    assert_eq!(tally(&mut device)[..2], [0x45, NONE]);
}

/// Spec: rp-013/p.20#8, rp-013/p.41#2
#[test]
fn a_deferred_play_with_no_locate_plays_at_once() {
    let mut device = device();
    assert_eq!(
        run(&mut device, &[DEFERRED_PLAY]),
        [Output::Move(Motion::Play)]
    );
    assert_eq!(
        run(&mut device, &[0x54, 0x03, 0x01, 0x00, 0x00]),
        [Output::Move(Motion::VariablePlay(play()))]
    );
}

/// Spec: rp-013/p.12#2, rp-013/p.57#8, rp-013/p.13#1, rp-013/p.13#2
#[test]
fn a_motion_command_ends_a_process_and_its_deferred_play() {
    let mut device = device();
    let both = [&LOCATE_TWO_SECONDS[..], &[DEFERRED_PLAY, STOP]].concat();
    let _ = run(&mut device, &both);
    assert_eq!(tally(&mut device), [STOP, NONE, 1, 0]);
    device.set_position(moment(60.0), still(), at(0));
    assert_eq!(device.poll(), None);
    // A new process replaces the one before.
    let _ = run(&mut device, &LOCATE_TWO_SECONDS);
    device.set_master(moment(0.0), at(1));
    let _ = run(&mut device, &[0x40, 0x06, 0x03, 0x60, 0, 0, 0, 0, CHASE]);
    assert_eq!(tally(&mut device)[1], CHASE);
}

/// The same at the device's own controls.
///
/// Spec: rp-013/p.12#3, rp-013/p.13#4
#[test]
fn the_device_s_own_controls_are_tallied() {
    let mut device = device();
    let _ = run(&mut device, &LOCATE_TWO_SECONDS);
    device.set_motion(Motion::Rewind, at(0));
    assert_eq!(tally(&mut device), [REWIND, NONE, 0, 0]);
    device.set_motion(Motion::Chase, at(1));
    assert_eq!(tally(&mut device)[..2], [REWIND, CHASE]);
    assert_eq!(device.poll(), None);
}

/// CHASE with no REQUESTED OFFSET, or no master time code, is a Blank time code error.
///
/// Spec: rp-013/p.25#2, rp-013/p.25#3, rp-013/p.58#4
#[test]
fn a_chase_needs_an_offset_and_a_master() {
    for (offset, master) in [(false, true), (true, false)] {
        let mut device = device();
        device.set_position(moment(0.0), still(), at(0));
        if master {
            device.set_master(moment(0.0), at(0));
        }
        if offset {
            let _ = run(&mut device, &[0x40, 0x06, 0x03, 0x60, 0, 0, 0, 0]);
        }
        assert!(run(&mut device, &[CHASE]).is_empty());
        assert_eq!(tally(&mut device)[1..], [CHASE, 1, 2]);
        assert_eq!(error_code(&read_field(&mut device, 0x43)), 0x26);
    }
}

/// `000` synchronizing in play, `001` synchronized, `100` chasing out of play, `110` parked.
///
/// Spec: rp-013/p.57#7, rp-013/p.58#2
#[test]
fn a_chase_is_judged_by_the_lock_deviation() {
    let mut device = device();
    device.set_master(moment(30.0), at(0));
    device.set_position(moment(0.0), still(), at(0));
    let chase = [0x40, 0x06, 0x03, 0x60, 0, 0, 0, 0, CHASE];
    assert_eq!(run(&mut device, &chase), [Output::Move(Motion::Chase)]);
    let fast = speed(Direction::Forward, 0x4000);
    let shuttling = Speed::new(
        Direction::Forward,
        tutti_universal_sysex::machine_control::Shift::new(2).unwrap(),
        fast.mantissa(),
    );
    for (position, velocity, success) in [
        (0.0, still(), 4),
        (0.0, shuttling, 4),
        (20.0, play(), 0),
        (30.0, play(), 1),
        (30.0, still(), 6),
    ] {
        device.set_position(moment(position), velocity, at(1));
        assert_eq!(tally(&mut device)[3], success, "{position}");
    }
    device.mark_failed(Motion::Chase, at(2));
    assert_eq!(tally(&mut device)[3], 2);
}

/// CONTROL DISABLE `58`: with it STOP is ignored and no error, and a level is still written.
///
/// Spec: rp-013/p.66#5, rp-013/p.66#7, rp-013/p.66#8
#[test]
fn disabled_controls_are_ignored() {
    let mut device = device();
    assert_eq!(read_field(&mut device, 0x58), [0x58, 0x01, 0x00]);
    let _ = run(&mut device, &[0x40, 0x03, 0x58, 0x01, 0x01]);
    assert!(run(&mut device, &[PLAY, CHASE, 0x0D]).is_empty());
    let _ = run(&mut device, &[0x40, 0x06, 0x03, 0x60, 0, 1, 0, 0]);
    assert_eq!(read_field(&mut device, 0x03)[3] & 0x40, 0x40, "still blank");
    // STEP LENGTH is a transport control field, so it keeps its half frame.
    let _ = run(&mut device, &[0x40, 0x03, 0x54, 0x01, 0x20]);
    assert_eq!(read_field(&mut device, 0x54), [0x54, 0x01, 50]);
    let _ = run(&mut device, &[0x40, 0x03, 0x44, 0x01, 0x11]);
    assert_eq!(read_field(&mut device, 0x44), [0x44, 0x01, 0x11]);
    assert_eq!(read_field(&mut device, 0x58), [0x58, 0x01, 0x01]);
    let _ = run(&mut device, &[0x40, 0x03, 0x58, 0x01, 0x00]);
    assert_eq!(run(&mut device, &[PLAY]), [Output::Move(Motion::Play)]);
}

/// LIFTER DEFEAT `57`: `00` by default, `01`, and `7F` for the device's own choice.
///
/// Spec: rp-013/p.66#3
#[test]
fn the_lifter_defeat_is_told() {
    let mut device = device();
    assert_eq!(read_field(&mut device, 0x57), [0x57, 0x01, 0x00]);
    for (written, kept) in [(0x01, 0x01), (0x7F, 0x00)] {
        let told = run(&mut device, &[0x40, 0x03, 0x57, 0x01, written]);
        assert!(matches!(told[..], [Output::Setting(_)]));
        assert_eq!(read_field(&mut device, 0x57), [0x57, 0x01, kept]);
    }
}

/// FIXED SPEED `56`: `40` is the standard speed, one either side of it here.
///
/// Spec: rp-013/p.66#1, rp-013/p.66#2
#[test]
fn a_fixed_speed_past_the_device_s_takes_the_nearest() {
    let mut device = ControlledDevice::new(config().with_fixed_speeds(1, 1));
    for (written, kept) in [
        (0x00, 0x3F),
        (0x3F, 0x3F),
        (0x41, 0x41),
        (0x50, 0x41),
        (0x7F, 0x40),
    ] {
        let _ = run(&mut device, &[0x40, 0x03, 0x56, 0x01, written]);
        assert_eq!(
            read_field(&mut device, 0x56),
            [0x56, 0x01, kept],
            "{written:#x}"
        );
    }
    let id = crate::rig::device_id(crate::rig::ID);
    let mut single = ControlledDevice::new(Config::new(id));
    let _ = run(&mut single, &[0x40, 0x03, 0x56, 0x01, 0x20]);
    assert_eq!(read_field(&mut single, 0x56), [0x56, 0x01, 0x40]);
}

/// The tally is a field like any other: UPDATE sends it when the transport arrives.
#[test]
fn an_update_of_the_tally_reports_the_arrival() {
    let mut device = device();
    let both = [&[0x43, 0x02, 0x00, 0x48][..], &LOCATE_TWO_SECONDS].concat();
    let _ = run(&mut device, &both);
    device.set_position(moment(60.0), still(), at(1_000_000));
    let told = outputs(&mut device);
    assert_eq!(told[0], Output::Move(Motion::Pause));
    let Output::Send(payload) = told[1] else {
        panic!("{told:?}");
    };
    assert_eq!(payload.as_bytes()[3..], [0x48, 0x03, PAUSE, LOCATE, 0x11]);
}

/// An unsupported command, major or implementation errors alike, is not the last motion state.
///
/// Spec: rp-013/p.58#3
#[test]
fn a_command_in_error_is_not_tallied() {
    let mut device = device();
    let _ = run(&mut device, &[PLAY]);
    // RECORD STROBE `06`, which the device does not support.
    assert!(run(&mut device, &[0x06]).is_empty());
    assert_eq!(tally(&mut device)[0], PLAY);
}

/// Spec: rp-013/p.25#5
#[test]
fn a_reset_returns_the_tally_to_power_up() {
    let mut device = device();
    device.set_position(moment(0.0), play(), at(0));
    let _ = run(&mut device, &[PLAY]);
    let _ = run(&mut device, &LOCATE_TWO_SECONDS);
    assert_eq!(run(&mut device, &[0x0D]), [Output::Reset]);
    // The transport still moves, so it is not yet stopped as the tally at power up says.
    assert_eq!(tally(&mut device), [STOP, NONE, 0, 0]);
    device.set_position(moment(60.0), still(), at(1));
    assert_eq!(device.poll(), None);
    assert_eq!(tally(&mut device), [STOP, NONE, 1, 0]);
}

/// A target of 25 frames a second (`tt` `01`) on a device of 30: 2 seconds is frame 50 of 25.
#[test]
fn a_locate_reads_its_target_at_the_target_s_own_rate() {
    let target = Moment::wrapping(Rate::Fps25, 50.0);
    let locate = [Output::Move(Motion::Locate(target))];
    let mut device = device();
    assert_eq!(
        run(
            &mut device,
            &[0x44, 0x06, 0x01, 0x20, 0x00, 0x02, 0x00, 0x00]
        ),
        locate
    );
    let write = [0x40, 0x06, 0x08, 0x20, 0x00, 0x02, 0x00, 0x00];
    assert_eq!(
        run(
            &mut device,
            &[&write[..], &[0x44, 0x02, 0x00, 0x08]].concat()
        ),
        locate
    );
}

/// STOP MODE `4A`, FAST MODE `4B`, PLAY SPEED REFERENCE `55`, RESOLVED PLAY MODE `59` and CHASE
/// MODE `5A` are each one byte, `00` at power up. `01` is kept and `7F` takes the device's own
/// choice, which is what it has at power up.
///
/// Spec: rp-013/p.58#8, rp-013/p.59#5, rp-013/p.65#2, rp-013/p.67#1, rp-013/p.67#5
#[test]
fn the_one_byte_modes_are_told_and_read_back() {
    let mut device = device();
    for name in [0x4A, 0x4B, 0x55, 0x59, 0x5A] {
        assert_eq!(read_field(&mut device, name), [name, 0x01, 0x00]);
        for (written, kept) in [(0x01, 0x01), (0x7F, 0x00)] {
            let told = run(&mut device, &[0x40, 0x03, name, 0x01, written]);
            assert!(matches!(told[..], [Output::Setting(_)]), "{name:#x}");
            assert_eq!(read_field(&mut device, name), [name, 0x01, kept]);
        }
    }
}

/// MMC RESET puts the modes back.
#[test]
fn a_reset_puts_the_modes_back() {
    let mut device = device();
    let _ = run(&mut device, &[0x40, 0x03, 0x4A, 0x01, 0x01]);
    let _ = run(&mut device, &[0x0D]);
    assert_eq!(read_field(&mut device, 0x4A), [0x4A, 0x01, 0x00]);
}

/// With RESOLVED PLAY MODE free resolve, a PLAY that runs tallies `101` until the device says it
/// is locked, and in the normal mode it is successful as it runs. A new PLAY has to lock again.
///
/// Spec: rp-013/p.57#2
#[test]
fn a_free_resolved_play_is_successful_once_locked() {
    let mut device = device();
    run(&mut device, &[PLAY]);
    device.set_position(moment(0.0), play(), at(1));
    assert_eq!(tally(&mut device)[2], 1);
    // WRITE RESOLVED PLAY MODE, free resolve.
    run(&mut device, &[0x40, 0x03, 0x59, 0x01, 0x01]);
    assert_eq!(tally(&mut device)[2], 5);
    device.set_resolved(true, at(2));
    assert_eq!(tally(&mut device)[2], 1);
    run(&mut device, &[PLAY]);
    assert_eq!(tally(&mut device)[2], 5);
    run(&mut device, &[STOP]);
    device.set_position(moment(10.0), still(), at(3));
    assert_eq!(tally(&mut device)[2], 1);
}
