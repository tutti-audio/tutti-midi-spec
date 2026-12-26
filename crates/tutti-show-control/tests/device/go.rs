//! The general commands: which cues they start, halt and load, and what else they ask.

use core::time::Duration;

use tutti_midi1::{U7, U14};
use tutti_show_control::{AddCueError, CueKind, NotActive, Output, QueueFull};
use tutti_units::Losses;

use crate::rig::*;

const STOP: u8 = 0x02;
const RESUME: u8 = 0x03;
const TIMED_GO: u8 = 0x04;
const LOAD: u8 = 0x05;
const SET: u8 = 0x06;
const FIRE: u8 = 0x07;
const ALL_OFF: u8 = 0x08;
const RESTORE: u8 = 0x09;
const RESET: u8 = 0x0A;
const GO_OFF: u8 = 0x0B;

/// 00:00:02:12.50 at 25 frames (`hr` is `0tthhhhh`, `tt` 01), which is 2.5 s.
const TIME: [u8; 5] = [0x20, 0, 2, 12, 50];
const TIME_LENGTH: Duration = Duration::from_millis(2500);

fn go(device: &mut tutti_show_control::CueDevice, number: &str) -> Vec<Output> {
    send(device, &message(GO, &names(&[number])))
}

fn next(device: &mut tutti_show_control::CueDevice) -> Vec<Output> {
    send(device, &message(GO, &[]))
}

fn stops(cues: &[&[&str]]) -> Vec<Output> {
    cues.iter()
        .map(|fields| Output::Stop { cue: cue(fields) })
        .collect()
}

fn resumes(cues: &[&[&str]]) -> Vec<Output> {
    cues.iter()
        .map(|fields| Output::Resume { cue: cue(fields) })
        .collect()
}

fn loads(cues: &[&[&str]]) -> Vec<Output> {
    cues.iter()
        .map(|fields| Output::Load { cue: cue(fields) })
        .collect()
}

fn offs(cues: &[&[&str]]) -> Vec<Output> {
    cues.iter()
        .map(|fields| Output::GoOff {
            cue: cue(fields),
            duration: None,
        })
        .collect()
}

/// Spec: rp-002/5.go#1
#[test]
fn go_with_no_number_starts_the_next_cue_in_numerical_order() {
    // Added out of order.
    let mut device = device(&[&["10"], &["2.5"], &["1"], &["2.45"]]);
    for number in ["1", "2.45", "2.5", "10"] {
        assert_eq!(next(&mut device), starts(&[&[number]]));
    }
    assert_eq!(next(&mut device), []);
    assert_eq!(device.ignored_commands(), 1);
}

/// Spec: rp-002/5.go#2
#[test]
fn go_with_a_number_starts_that_cue_and_the_one_after_is_next() {
    let mut device = device(&[&["1"], &["2"], &["3"], &["4"]]);
    assert_eq!(go(&mut device, "3"), starts(&[&["3"]]));
    assert_eq!(next(&mut device), starts(&[&["4"]]));
    // "2.0" is cue 2.
    assert_eq!(go(&mut device, "2.0"), starts(&[&["2"]]));
}

/// A transition is left the time the cue has, and goes on until the app says it has ended.
///
/// Spec: rp-002/5.go#3
#[test]
fn a_started_cue_is_active_until_it_is_completed() {
    let mut device = device(&[&["1"], &["2"]]);
    assert_eq!(go(&mut device, "1"), starts(&[&["1"]]));
    go(&mut device, "2");
    assert_eq!(device.completed(&cue(&["1"])), Ok(()));
    assert_eq!(device.completed(&cue(&["1"])), Err(NotActive));
    assert_eq!(send(&mut device, &message(STOP, &[])), stops(&[&["2"]]));
}

/// Spec: rp-002/5.go#4
#[test]
fn go_with_no_number_starts_the_next_cues_of_one_number_in_every_list() {
    let cues: &[&[&str]] = &[&["1", "1"], &["1", "2"], &["2", "1"], &["3", "2"]];
    let mut device = device(cues);
    assert_eq!(next(&mut device), starts(&[&["1", "1"], &["1", "2"]]));
    // List 1 is at cue 2 and list 2 at cue 3: only the lower goes.
    assert_eq!(next(&mut device), starts(&[&["2", "1"]]));
    assert_eq!(next(&mut device), starts(&[&["3", "2"]]));
}

/// Spec: rp-002/5.go#5
#[test]
fn a_number_without_a_list_starts_that_cue_in_every_list() {
    let mut device = device(&[&["7", "1"], &["7", "2"], &["8", "2"]]);
    assert_eq!(go(&mut device, "7"), starts(&[&["7", "1"], &["7", "2"]]));
    let in_one = send(&mut device, &message(GO, &names(&["7", "2"])));
    assert_eq!(in_one, starts(&[&["7", "2"]]));
}

/// Spec: rp-002/5.stop#1
#[test]
fn stop_with_no_number_halts_every_active_cue() {
    let mut device = device(&[&["1"], &["2"], &["3"]]);
    go(&mut device, "1");
    go(&mut device, "2");
    let stopped = send(&mut device, &message(STOP, &[]));
    assert_eq!(stopped, stops(&[&["1"], &["2"]]));
    // They are stopped already, and nothing was looked for in vain.
    assert_eq!(send(&mut device, &message(STOP, &[])), []);
    assert_eq!(device.ignored_commands(), 0);
}

/// Spec: rp-002/5.stop#2
#[test]
fn stop_with_a_number_halts_only_that_cue() {
    let mut device = device(&[&["1"], &["2"]]);
    go(&mut device, "1");
    go(&mut device, "2");
    let stop = message(STOP, &names(&["2"]));
    assert_eq!(send(&mut device, &stop), stops(&[&["2"]]));
    assert_eq!(send(&mut device, &message(STOP, &[])), stops(&[&["1"]]));
}

/// Spec: rp-002/5.resume#1
#[test]
fn resume_with_no_number_goes_on_with_every_stopped_cue() {
    let mut device = device(&[&["1"], &["2"], &["3"]]);
    for number in ["1", "2", "3"] {
        go(&mut device, number);
    }
    send(&mut device, &message(STOP, &names(&["1"])));
    send(&mut device, &message(STOP, &names(&["3"])));
    let resumed = send(&mut device, &message(RESUME, &[]));
    assert_eq!(resumed, resumes(&[&["1"], &["3"]]));
}

/// Spec: rp-002/5.resume#2
#[test]
fn resume_with_a_number_goes_on_with_only_that_cue() {
    let mut device = device(&[&["1"], &["2"]]);
    go(&mut device, "1");
    go(&mut device, "2");
    send(&mut device, &message(STOP, &[]));
    let resume = message(RESUME, &names(&["2"]));
    assert_eq!(send(&mut device, &resume), resumes(&[&["2"]]));
    assert_eq!(send(&mut device, &message(RESUME, &[])), resumes(&[&["1"]]));
}

fn timed_go(number: &str) -> tutti_universal_sysex::Read {
    message(TIMED_GO, &[&TIME[..], number.as_bytes()].concat())
}

/// Spec: rp-002/5.timed-go#1
#[test]
fn timed_go_makes_the_change_in_the_time_sent() {
    let mut device = device(&[&["1"], &["2"]]);
    let timed = |number| Output::Start {
        cue: cue(&[number]),
        duration: Some(TIME_LENGTH),
    };
    assert_eq!(send(&mut device, &timed_go("")), [timed("1")]);
    assert_eq!(send(&mut device, &timed_go("2")), [timed("2")]);
}

/// Spec: rp-002/5.timed-go#2
#[test]
fn a_device_without_times_takes_timed_go_for_go() {
    let mut device = device_with(config().without_timed_commands(), &[&["1"], &["2"]]);
    assert_eq!(send(&mut device, &timed_go("2")), starts(&[&["2"]]));
}

/// Spec: rp-002/5.load#1
#[test]
fn load_puts_a_cue_in_standby_for_the_next_go() {
    let mut device = device(&[&["1"], &["2"], &["3"]]);
    let load = message(LOAD, &names(&["3"]));
    assert_eq!(send(&mut device, &load), loads(&[&["3"]]));
    assert_eq!(next(&mut device), starts(&[&["3"]]));
}

/// Spec: rp-002/5.load#2
#[test]
fn a_load_without_a_list_loads_that_cue_in_every_list() {
    let cues: &[&[&str]] = &[&["1", "1"], &["5", "1"], &["5", "2"]];
    let mut device = device(cues);
    let load = message(LOAD, &names(&["5"]));
    assert_eq!(send(&mut device, &load), loads(&[&["5", "1"], &["5", "2"]]));
    assert_eq!(next(&mut device), starts(&[&["5", "1"], &["5", "2"]]));
}

/// SET of control 510 to 16383, in `TIME` or at once.
fn set(time: &[u8]) -> tutti_universal_sysex::Read {
    message(SET, &[&[0x7E, 0x03, 0x7F, 0x7F][..], time].concat())
}

fn set_to(duration: Option<Duration>) -> Output {
    Output::Set {
        control: U14::new(510).unwrap(),
        value: U14::new(16_383).unwrap(),
        duration,
    }
}

/// Spec: rp-002/5.set#1
#[test]
fn set_gives_a_control_its_value_in_the_time_sent() {
    let mut device = device(&[]);
    assert_eq!(send(&mut device, &set(&[])), [set_to(None)]);
    assert_eq!(send(&mut device, &set(&TIME)), [set_to(Some(TIME_LENGTH))]);
}

/// Spec: rp-002/5.set#2
#[test]
fn a_device_without_times_sets_the_value_at_once() {
    let mut device = device_with(config().without_timed_commands(), &[]);
    assert_eq!(send(&mut device, &set(&TIME)), [set_to(None)]);
}

#[test]
fn fire_asks_for_its_macro() {
    let mut device = device(&[]);
    let fired = send(&mut device, &message(FIRE, &[5]));
    assert_eq!(fired, [Output::Fire(U7::new(5).unwrap())]);
}

/// ALL_OFF asks the outputs off and nothing of the settings, and no cue is ended by it.
///
/// Spec: rp-002/5.all-off#1
#[test]
fn all_off_turns_off_and_ends_no_cue() {
    let mut device = device(&[&["1"]]);
    go(&mut device, "1");
    let off = send(&mut device, &message(ALL_OFF, &[]));
    assert_eq!(off, [Output::AllOff]);
    assert_eq!(device.completed(&cue(&["1"])), Ok(()));
}

/// Spec: rp-002/5.restore#1
#[test]
fn restore_brings_back_what_was_there_before_all_off() {
    let mut device = device(&[&["1"], &["2"]]);
    // With nothing turned off there is nothing to bring back.
    assert_eq!(send(&mut device, &message(RESTORE, &[])), []);
    go(&mut device, "1");
    go(&mut device, "2");
    send(&mut device, &message(STOP, &names(&["1"])));
    send(&mut device, &message(ALL_OFF, &[]));
    let restored = send(&mut device, &message(RESTORE, &[]));
    assert_eq!(restored, [Output::Restore]);
    // Cue 2 runs and cue 1 is stopped, as before.
    assert_eq!(send(&mut device, &message(STOP, &[])), stops(&[&["2"]]));
    let resumed = send(&mut device, &message(RESUME, &[]));
    assert_eq!(resumed, resumes(&[&["1"], &["2"]]));
    assert_eq!(send(&mut device, &message(RESTORE, &[])), []);
}

/// Spec: rp-002/5.reset#1
#[test]
fn reset_ends_every_cue() {
    let mut device = device(&[&["1"], &["2"]]);
    go(&mut device, "1");
    go(&mut device, "2");
    let reset = send(&mut device, &message(RESET, &[]));
    assert_eq!(reset[0], Output::Reset);
    assert!(
        !reset
            .iter()
            .any(|asked| matches!(asked, Output::Set { .. }))
    );
    assert_eq!(device.completed(&cue(&["2"])), Err(NotActive));
    // Nor is a cue current: there is nothing to take off.
    assert_eq!(send(&mut device, &message(GO_OFF, &[])), []);
}

/// Spec: rp-002/5.reset#2
#[test]
fn reset_loads_the_first_cue_of_each_list() {
    let cues: &[&[&str]] = &[&["1", "1"], &["2", "1"], &["7", "2"], &["8", "2"]];
    let mut device = device(cues);
    send(&mut device, &message(GO, &names(&["8"])));
    send(&mut device, &message(GO, &names(&["2"])));
    let reset = send(&mut device, &message(RESET, &[]));
    let mut expected = vec![Output::Reset];
    expected.extend(loads(&[&["1", "1"], &["7", "2"]]));
    assert_eq!(reset, expected);
    assert_eq!(next(&mut device), starts(&[&["1", "1"]]));
}

/// Spec: rp-002/5.go-off#1
#[test]
fn go_off_takes_the_current_cue_or_the_named_one_off() {
    let mut device = device(&[&["1"], &["2"]]);
    go(&mut device, "1");
    assert_eq!(device.completed(&cue(&["1"])), Ok(()));
    // Its change has ended, and it is still the current cue.
    assert_eq!(send(&mut device, &message(GO_OFF, &[])), offs(&[&["1"]]));
    assert_eq!(device.completed(&cue(&["1"])), Ok(()));
    let named = message(GO_OFF, &names(&["2"]));
    assert_eq!(send(&mut device, &named), offs(&[&["2"]]));
    // Going off is a change like any other, which STOP halts.
    assert_eq!(send(&mut device, &message(STOP, &[])), stops(&[&["2"]]));
}

/// Spec: rp-002/5.go-off#2
#[test]
fn go_off_with_no_number_takes_every_active_cue_of_every_list_off() {
    let mut device = device(&[&["1", "1"], &["2", "1"], &["3", "2"]]);
    for number in ["1", "2", "3"] {
        go(&mut device, number);
    }
    let off = send(&mut device, &message(GO_OFF, &[]));
    // Each once, the current ones among them.
    assert_eq!(off, offs(&[&["1", "1"], &["2", "1"], &["3", "2"]]));
}

/// Spec: rp-002/5.go-off#3
#[test]
fn a_go_off_number_without_a_list_takes_that_cue_off_in_every_list() {
    let mut device = device(&[&["4", "1"], &["4", "2"], &["5", "2"]]);
    let off = send(&mut device, &message(GO_OFF, &names(&["4"])));
    assert_eq!(off, offs(&[&["4", "1"], &["4", "2"]]));
}

#[test]
fn a_cue_with_no_room_to_be_active_is_not_started_and_is_counted() {
    let one = config().with_active_capacity(1);
    let mut device = device_with(one, &[&["1"], &["2"]]);
    next(&mut device);
    assert_eq!(next(&mut device), []);
    assert_eq!(device.losses(), Losses::refused(1));
    // It stays next, and starts when there is room.
    assert_eq!(device.completed(&cue(&["1"])), Ok(()));
    assert_eq!(next(&mut device), starts(&[&["2"]]));
}

/// Spec: rp-002/4.3#1
#[test]
fn a_device_takes_every_general_command() {
    let mut device = device(&[&["1"], &["2"]]);
    let one = names(&["1"]);
    let commands = [
        message(GO, &one),
        message(STOP, &one),
        message(RESUME, &one),
        timed_go("2"),
        message(LOAD, &one),
        set(&[]),
        message(FIRE, &[1]),
        message(ALL_OFF, &[]),
        message(RESTORE, &[]),
        message(RESET, &[]),
        message(GO_OFF, &one),
    ];
    for (at, command) in commands.iter().enumerate() {
        assert!(!send(&mut device, command).is_empty(), "command {}", at + 1);
    }
}

#[test]
fn a_cue_the_device_does_not_have_is_ignored_and_counted() {
    let mut device = device(&[&["1"]]);
    assert_eq!(send(&mut device, &message(GO, &names(&["2"]))), []);
    assert_eq!(device.ignored_commands(), 1);
}

#[test]
fn a_go_of_a_stopped_cue_starts_it_again() {
    let mut device = device(&[&["1"]]);
    go(&mut device, "1");
    send(&mut device, &message(STOP, &[]));
    assert_eq!(go(&mut device, "1"), starts(&[&["1"]]));
    assert_eq!(send(&mut device, &message(RESUME, &[])), []);
    assert_eq!(send(&mut device, &message(STOP, &[])), stops(&[&["1"]]));
}

#[test]
fn a_full_table_of_cues_refuses_a_new_one_and_takes_one_it_has() {
    let one = config().with_cue_capacity(1);
    let mut device = device_with(one, &[&["1"]]);
    assert_eq!(
        device.add_cue(cue(&["2"]), CueKind::Manual),
        Err(AddCueError::CuesFull)
    );
    // "1.0" is cue 1.
    assert_eq!(device.add_cue(cue(&["1.0"]), CueKind::Manual), Ok(()));
    assert_eq!(next(&mut device), starts(&[&["1"]]));
}

#[test]
fn a_command_with_no_room_to_wait_is_refused_and_counted() {
    let one = config().with_command_capacity(1);
    let mut device = device_with(one, &[&["1"], &["2"]]);
    let go = message(GO, &[]);
    assert_eq!(device.receive(&go, at(0)), Ok(()));
    assert_eq!(device.receive(&go, at(0)), Err(QueueFull));
    assert_eq!(device.losses(), Losses::refused(1));
}
