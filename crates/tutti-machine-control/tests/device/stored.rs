//! Procedures and events.
//!
//! PROCEDURE is `50 count sub name ..`: assemble (`00`, then the commands), delete (`01`), set
//! (`02`) and execute (`03`). EVENT is `51 count sub name ..`: define (`00`, then the flags, the
//! trigger source, the register with the time and one command), delete, set and test (`03`).

use tutti_machine_control::{Config, ControlledDevice, Motion, Output};
use tutti_universal_sysex::machine_control::{Direction, InformationField, Speed};
use tutti_universal_sysex::mtc::{Moment, Rate};

use crate::rig::{
    at, config, error_code, outputs, read_field, responses, send, set_level, speed, still,
};

const STOP: u8 = 0x01;
const PLAY: u8 = 0x02;
const DEFERRED_PLAY: u8 = 0x03;
const FAST_FORWARD: u8 = 0x04;
const REWIND: u8 = 0x05;
const PAUSE: u8 = 0x09;

/// Errors.
const UNDEFINED_PROCEDURE: u8 = 0x22;
const PROCEDURE_OVERFLOW: u8 = 0x23;
const UNDEFINED_EVENT: u8 = 0x24;
const EVENT_OVERFLOW: u8 = 0x25;
const BLANK: u8 = 0x26;
const UNSUPPORTED_COMMAND: u8 = 0x40;
const UNSUPPORTED_IN_PROCEDURE: u8 = 0x44;
const TRIGGER_UNAVAILABLE: u8 = 0x45;

/// Event flags: forwards, backwards or either way, at any speed, and not deleted.
const FORWARD: u8 = 0x00;
const REVERSE: u8 = 0x01;
const EITHER: u8 = 0x02;
const ALL_SPEEDS: u8 = 0x10;
const KEEP: u8 = 0x40;

/// Trigger sources.
const SELECTED: u8 = 0x01;
const MASTER: u8 = 0x02;
const GENERATOR: u8 = 0x06;

const GP0: u8 = 0x08;

fn keeping() -> Config {
    config().with_procedures(2).with_events(2)
}

fn device() -> ControlledDevice {
    let mut device = ControlledDevice::new(keeping());
    // Every error is told and halts nothing below level 7F.
    set_level(&mut device, 0x00);
    device
}

fn run(device: &mut ControlledDevice, commands: &[u8]) -> Vec<Output> {
    send(device, commands).unwrap();
    outputs(device)
}

fn moves(outputs: &[Output]) -> Vec<Motion> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::Move(motion) => Some(*motion),
            _ => None,
        })
        .collect()
}

fn assemble(name: u8, commands: &[u8]) -> Vec<u8> {
    let count = u8::try_from(commands.len()).unwrap() + 2;
    let mut command = vec![0x50, count, 0x00, name];
    command.extend_from_slice(commands);
    command
}

fn procedure(sub: u8, name: u8) -> [u8; 4] {
    [0x50, 0x02, sub, name]
}

fn execute(name: u8) -> [u8; 4] {
    procedure(0x03, name)
}

fn define(name: u8, flags: u8, source: u8, command: &[u8]) -> Vec<u8> {
    let count = u8::try_from(command.len()).unwrap() + 5;
    let mut define = vec![0x51, count, 0x00, name, flags, source, GP0];
    define.extend_from_slice(command);
    define
}

fn event(sub: u8, name: u8) -> [u8; 4] {
    [0x51, 0x02, sub, name]
}

/// A device with GP0 at `00:00:02:00` of 30 frames: 60 frames.
fn timed() -> ControlledDevice {
    let mut device = device();
    run(
        &mut device,
        &[0x40, 0x06, GP0, 0x60, 0x00, 0x02, 0x00, 0x00],
    );
    device
}

fn moment(frames: f64) -> Moment {
    Moment::wrapping(Rate::Fps30, frames)
}

/// The transport is at `frames`, playing forwards, and what that makes the device ask.
fn played_to(device: &mut ControlledDevice, frames: f64) -> Vec<Motion> {
    device.set_position(moment(frames), Speed::PLAY, at(0));
    moves(&outputs(device))
}

/// A device that plays from 0, with `flags` on an event that stops it at GP0.
fn stopping_at_gp0(flags: u8) -> ControlledDevice {
    let mut device = timed();
    run(&mut device, &[PLAY]);
    device.set_position(moment(0.0), Speed::PLAY, at(0));
    run(&mut device, &define(1, flags, SELECTED, &[STOP]));
    device
}

/// The error of the next response.
fn error_of(device: &mut ControlledDevice, commands: &[u8]) -> u8 {
    set_level(device, 0x7F);
    send(device, commands).unwrap();
    let answers = responses(device);
    let code = error_code(&answers[0]);
    run(device, &[0x0C]);
    set_level(device, 0x00);
    code
}

/// PROCEDURE and EVENT are commands of a device with room for them.
#[test]
fn a_device_with_no_room_supports_neither() {
    let mut device = ControlledDevice::new(config());
    let assembled = assemble(1, &[STOP]);
    assert_eq!(error_of(&mut device, &assembled), UNSUPPORTED_COMMAND);
    let defined = define(1, FORWARD, SELECTED, &[STOP]);
    assert_eq!(error_of(&mut device, &defined), UNSUPPORTED_COMMAND);
}

/// A procedure is kept, executed at once, in its order and before what came after it, and stays
/// until it is deleted.
///
/// Spec: rp-013/p.34#5, rp-013/p.35#1
#[test]
fn a_procedure_is_run_by_name() {
    let mut device = device();
    assert_eq!(run(&mut device, &assemble(1, &[REWIND, PAUSE])), []);
    let mut message = execute(1).to_vec();
    message.push(FAST_FORWARD);
    for _ in 0..2 {
        assert_eq!(
            moves(&run(&mut device, &message)),
            [Motion::Rewind, Motion::Pause, Motion::FastForward]
        );
    }
}

/// Assembling a name again replaces it; delete removes one, or all with `7F`.
///
/// Spec: rp-013/p.34#6, rp-013/p.35#2
#[test]
fn procedures_are_replaced_and_deleted() {
    let mut device = device();
    run(&mut device, &assemble(1, &[REWIND]));
    run(&mut device, &assemble(1, &[PAUSE]));
    run(&mut device, &assemble(2, &[STOP]));
    assert_eq!(moves(&run(&mut device, &execute(1))), [Motion::Pause]);
    run(&mut device, &procedure(0x01, 1));
    assert_eq!(error_of(&mut device, &execute(1)), UNDEFINED_PROCEDURE);
    assert_eq!(moves(&run(&mut device, &execute(2))), [Motion::Stop]);
    run(&mut device, &procedure(0x01, 0x7F));
    assert_eq!(error_of(&mut device, &execute(2)), UNDEFINED_PROCEDURE);
}

/// Naming an undefined procedure is an error, though deleting or setting all of none is not.
///
/// Spec: rp-013/p.35#4
#[test]
fn an_undefined_procedure_is_an_error() {
    let mut device = device();
    for sub in [0x01, 0x02, 0x03] {
        assert_eq!(
            error_of(&mut device, &procedure(sub, 5)),
            UNDEFINED_PROCEDURE
        );
    }
    let mut fresh = ControlledDevice::new(keeping());
    set_level(&mut fresh, 0x7F);
    run(&mut fresh, &procedure(0x01, 0x7F));
    run(&mut fresh, &procedure(0x02, 0x7F));
    // No error: `7F`.
    assert_eq!(read_field(&mut fresh, 0x43)[4], 0x7F);
}

/// A procedure past the room is refused; the earlier ones stay.
///
/// Spec: rp-013/p.34#7
#[test]
fn a_procedure_past_the_room_overflows() {
    let mut device = device();
    run(&mut device, &assemble(1, &[REWIND]));
    run(&mut device, &assemble(2, &[PAUSE]));
    assert_eq!(
        error_of(&mut device, &assemble(3, &[STOP])),
        PROCEDURE_OVERFLOW
    );
    assert_eq!(moves(&run(&mut device, &execute(1))), [Motion::Rewind]);
}

/// What the device cannot run is found when a procedure or an event is given, not when it runs:
/// the definition is dropped.
///
/// Spec: rp-013/p.53#7
#[test]
fn a_definition_holds_only_what_the_device_supports() {
    // RECORD STROBE on a device with no record, READ and WRITE of RECORD MODE.
    let cases: [(&[u8], u8); 3] = [
        (&[0x06], UNSUPPORTED_COMMAND),
        (&[0x42, 0x01, 0x4C], UNSUPPORTED_IN_PROCEDURE),
        (&[0x40, 0x03, 0x4C, 0x01, 0x01], 0x60),
    ];
    let mut device = timed();
    for (commands, error) in cases {
        assert_eq!(error_of(&mut device, &assemble(1, commands)), error);
        assert_eq!(error_of(&mut device, &execute(1)), UNDEFINED_PROCEDURE);
        let defined = define(1, FORWARD, SELECTED, commands);
        assert_eq!(error_of(&mut device, &defined), error);
        assert_eq!(error_of(&mut device, &event(0x03, 1)), UNDEFINED_EVENT);
    }
    // A generator the device does not have is no trigger source.
    let defined = define(1, FORWARD, GENERATOR, &[STOP]);
    assert_eq!(error_of(&mut device, &defined), TRIGGER_UNAVAILABLE);
}

/// Procedures that execute each other end: one command grows into so many and no more.
#[test]
fn procedures_that_execute_each_other_end() {
    let mut device = device();
    run(
        &mut device,
        &assemble(1, &[&[STOP][..], &execute(2)].concat()),
    );
    run(&mut device, &assemble(2, &execute(1)));
    set_level(&mut device, 0x7F);
    send(&mut device, &execute(1)).unwrap();
    let asked = outputs(&mut device);
    // Two commands of the first and one of the second a round, of 256.
    assert_eq!(moves(&asked).len(), 85);
    assert!(asked.iter().any(|output| matches!(output,
        Output::Send(payload) if error_code(&payload.as_bytes()[3..]) == PROCEDURE_OVERFLOW)));
}

/// LOCATE and DEFERRED PLAY in a procedure start the play when the locate ends.
#[test]
fn a_deferred_play_in_a_procedure_waits_for_the_locate() {
    let mut device = timed();
    let commands = [0x44, 0x02, 0x00, GP0, DEFERRED_PLAY];
    run(&mut device, &assemble(1, &commands));
    send(&mut device, &execute(1)).unwrap();
    assert!(matches!(
        device.poll(),
        Some(Output::Move(Motion::Locate(_)))
    ));
    device.set_position(moment(60.0), still(), at(1));
    assert_eq!(moves(&outputs(&mut device)), [Motion::Play]);
}

/// PROCEDURE SET chooses what a READ of PROCEDURE RESPONSE gives, one response each for all.
///
/// Spec: rp-013/p.35#3, rp-013/p.71#4, rp-013/p.71#5
#[test]
fn a_procedure_is_read_back() {
    let mut device = device();
    let invalid = [0x60, 0x01, 0x7F];
    assert_eq!(read_field(&mut device, 0x60), invalid);
    run(&mut device, &procedure(0x02, 0x7F));
    assert_eq!(read_field(&mut device, 0x60), invalid);
    run(&mut device, &assemble(1, &[REWIND, PAUSE]));
    run(&mut device, &assemble(2, &[STOP]));
    assert_eq!(
        read_field(&mut device, 0x60),
        [0x60, 0x03, 1, REWIND, PAUSE, 0x60, 0x02, 2, STOP]
    );
    run(&mut device, &procedure(0x02, 2));
    assert_eq!(read_field(&mut device, 0x60), [0x60, 0x02, 2, STOP]);
    run(&mut device, &procedure(0x02, 9));
    assert_eq!(read_field(&mut device, 0x60), invalid);
}

/// An event runs its command when its time code reaches the time, once, and at play speed.
///
/// Spec: rp-013/p.36#2, rp-013/p.36#7, rp-013/p.36#9, rp-013/p.37#1
#[test]
fn an_event_runs_when_the_time_is_reached() {
    let mut device = stopping_at_gp0(FORWARD);
    assert_eq!(played_to(&mut device, 59.0), []);
    assert_eq!(played_to(&mut device, 61.0), [Motion::Stop]);
    assert_eq!(error_of(&mut device, &event(0x03, 1)), UNDEFINED_EVENT);

    // Passed while winding, not at play speed.
    let mut winding = stopping_at_gp0(FORWARD);
    run(&mut winding, &[FAST_FORWARD]);
    let fast = speed(Direction::Forward, 0x4000 * 4);
    winding.set_position(moment(120.0), fast, at(0));
    assert_eq!(moves(&outputs(&mut winding)), []);
    // It is still there to be reached.
    run(&mut winding, &[PLAY]);
    winding.set_position(moment(30.0), Speed::PLAY, at(0));
    outputs(&mut winding);
    assert_eq!(played_to(&mut winding, 60.0), [Motion::Stop]);
}

/// With the all speeds flag passing the time is enough, and the non-delete flag keeps the event.
///
/// Spec: rp-013/p.36#8, rp-013/p.36#9
#[test]
fn an_event_at_all_speeds_runs_when_passed() {
    let mut device = stopping_at_gp0(FORWARD | ALL_SPEEDS | KEEP);
    for _ in 0..2 {
        run(&mut device, &[FAST_FORWARD]);
        device.set_position(moment(0.0), still(), at(0));
        outputs(&mut device);
        device.set_position(moment(900.0), still(), at(0));
        assert_eq!(moves(&outputs(&mut device)), [Motion::Stop]);
    }
}

/// The direction flags say which way through the time triggers.
///
/// Spec: rp-013/p.36#6
#[test]
fn the_direction_flags_of_an_event() {
    for (flags, forward, back) in [
        (FORWARD, true, false),
        (REVERSE, false, true),
        (EITHER, true, true),
    ] {
        let mut device = timed();
        run(&mut device, &[PLAY]);
        let stop = define(1, flags | ALL_SPEEDS | KEEP, SELECTED, &[STOP]);
        device.set_position(moment(0.0), Speed::PLAY, at(0));
        run(&mut device, &stop);
        assert_eq!(!played_to(&mut device, 90.0).is_empty(), forward);
        assert_eq!(!played_to(&mut device, 30.0).is_empty(), back);
    }
}

/// An event can be set on the master, which plays when it moves on without a jump.
#[test]
fn an_event_on_the_master_code() {
    let mut device = timed();
    run(&mut device, &define(1, FORWARD, MASTER, &[STOP]));
    device.set_master(moment(50.0), at(0));
    assert_eq!(outputs(&mut device), []);
    // A jump of more than a second is no play.
    device.set_master(moment(500.0), at(0));
    assert_eq!(outputs(&mut device), []);
    device.set_master(moment(50.0), at(0));
    device.set_master(moment(70.0), at(0));
    assert_eq!(moves(&outputs(&mut device)), [Motion::Stop]);
}

/// The time is copied from the register when the event is defined, and read back with it.
///
/// Spec: rp-013/p.37#2, rp-013/p.38#2, rp-013/p.71#6, rp-013/p.71#7
#[test]
fn an_event_keeps_its_own_time() {
    let mut device = stopping_at_gp0(FORWARD);
    run(
        &mut device,
        &[0x40, 0x06, GP0, 0x60, 0x00, 0x09, 0x00, 0x00],
    );
    let invalid = [0x61, 0x01, 0x7F];
    assert_eq!(read_field(&mut device, 0x61), invalid);
    run(&mut device, &event(0x02, 1));
    assert_eq!(
        read_field(&mut device, 0x61),
        [
            0x61, 0x09, 1, FORWARD, SELECTED, 0x60, 0x00, 0x02, 0x00, 0x00, STOP
        ]
    );
    run(&mut device, &define(2, REVERSE, MASTER, &[PAUSE]));
    run(&mut device, &event(0x02, 0x7F));
    let all = read_field(&mut device, 0x61);
    assert_eq!(all.len(), 22);
    assert_eq!(all[11..15], [0x61, 0x09, 2, REVERSE]);
    assert_eq!(played_to(&mut device, 61.0), [Motion::Stop]);
    run(&mut device, &event(0x02, 1));
    assert_eq!(read_field(&mut device, 0x61), invalid);
}

/// Delete removes one event or all, and test runs its command at once and keeps it.
///
/// Spec: rp-013/p.36#3, rp-013/p.38#1, rp-013/p.38#3, rp-013/p.38#4
#[test]
fn events_are_tested_replaced_and_deleted() {
    let mut device = timed();
    run(&mut device, &define(1, FORWARD, SELECTED, &[STOP]));
    run(&mut device, &define(1, FORWARD, SELECTED, &[PAUSE]));
    for _ in 0..2 {
        assert_eq!(moves(&run(&mut device, &event(0x03, 1))), [Motion::Pause]);
    }
    run(&mut device, &event(0x01, 1));
    for sub in [0x01, 0x02, 0x03] {
        assert_eq!(error_of(&mut device, &event(sub, 1)), UNDEFINED_EVENT);
    }
    run(&mut device, &define(2, FORWARD, SELECTED, &[STOP]));
    run(&mut device, &event(0x01, 0x7F));
    assert_eq!(error_of(&mut device, &event(0x03, 2)), UNDEFINED_EVENT);
}

/// An event past the room, or at a register that was never written, is refused.
///
/// Spec: rp-013/p.36#4, rp-013/p.36#5
#[test]
fn an_event_that_cannot_be_kept_is_refused() {
    let mut blank = device();
    let defined = define(1, FORWARD, SELECTED, &[STOP]);
    assert_eq!(error_of(&mut blank, &defined), BLANK);
    let mut device = timed();
    run(&mut device, &defined);
    run(&mut device, &define(2, FORWARD, SELECTED, &[STOP]));
    let third = define(3, FORWARD, SELECTED, &[STOP]);
    assert_eq!(error_of(&mut device, &third), EVENT_OVERFLOW);
}

/// CONTROL DISABLE turns off what a procedure or an event holds, as it does a command from the
/// controller.
///
/// Spec: rp-013/p.66#6
#[test]
fn a_disabled_device_ignores_what_procedures_and_events_hold() {
    let mut device = timed();
    run(&mut device, &assemble(1, &[REWIND]));
    run(&mut device, &define(1, FORWARD, SELECTED, &[STOP]));
    // WRITE CONTROL DISABLE.
    run(&mut device, &[0x40, 0x03, 0x58, 0x01, 0x01]);
    assert_eq!(run(&mut device, &execute(1)), []);
    assert_eq!(run(&mut device, &event(0x03, 1)), []);
}

/// MMC RESET deletes every procedure and event.
///
/// Spec: rp-013/p.25#7, rp-013/p.25#8
#[test]
fn a_reset_deletes_procedures_and_events() {
    let mut device = timed();
    run(&mut device, &assemble(1, &[REWIND]));
    run(&mut device, &define(1, FORWARD, SELECTED, &[STOP]));
    assert_eq!(run(&mut device, &[0x0D]), [Output::Reset]);
    assert_eq!(error_of(&mut device, &execute(1)), UNDEFINED_PROCEDURE);
    assert_eq!(error_of(&mut device, &event(0x03, 1)), UNDEFINED_EVENT);
}

/// An error that halts inside a procedure drops the rest of it.
#[test]
fn an_error_halt_drops_the_rest_of_a_procedure() {
    let mut device = device();
    // Executing a name that is not there is an error.
    let commands = [&execute(9)[..], &[REWIND]].concat();
    run(&mut device, &assemble(1, &commands));
    set_level(&mut device, 0x7F);
    send(&mut device, &execute(1)).unwrap();
    assert_eq!(moves(&outputs(&mut device)), []);
    assert_eq!(device.losses().refused, 2);
}

/// A SETTING a procedure writes is asked of the application.
#[test]
fn a_procedure_writes_settings() {
    let mut device = device();
    run(&mut device, &assemble(1, &[0x40, 0x03, 0x45, 0x01, 0x20]));
    let asked = run(&mut device, &execute(1));
    assert!(matches!(
        asked[..],
        [Output::Setting(InformationField::TimeStandard(Rate::Fps25))]
    ));
}
