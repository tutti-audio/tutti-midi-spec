//! The clocks of the cue lists, and the Auto Follow cues they start.
//!
//! Times are at 25 frames a second, seconds from `00:00:00:00`.

use core::time::Duration;

use tutti_show_control::{CueDevice, CueKind, Output};
use tutti_universal_sysex::Read;
use tutti_universal_sysex::machine_control::{
    Sign, StandardTimeCode, Subframes, TimeLabel, TimeTail,
};
use tutti_universal_sysex::mtc::{Event, Moment, Rate, TimeCode};
use tutti_universal_sysex::show_control::{CueField, StandardTimeSpecification};

use crate::rig::*;

const STOP: u8 = 0x02;
const RESUME: u8 = 0x03;
const ALL_OFF: u8 = 0x08;
const RESTORE: u8 = 0x09;
const RESET: u8 = 0x0A;
const GO_JAM: u8 = 0x10;
const START_CLOCK: u8 = 0x15;
const STOP_CLOCK: u8 = 0x16;
const ZERO_CLOCK: u8 = 0x17;
const SET_CLOCK: u8 = 0x18;
const CHASE_ON: u8 = 0x19;
const CHASE_OFF: u8 = 0x1A;
const OPEN_LIST: u8 = 0x1B;
const CLOSE_LIST: u8 = 0x1C;

fn go_time(seconds: u64) -> CueKind {
    let code = StandardTimeCode {
        label: TimeLabel::new(TimeCode::from_frame_count(25 * seconds, Rate::Fps25)),
        tail: TimeTail::Subframes(Subframes::new(0).unwrap()),
    };
    CueKind::AutoFollow(StandardTimeSpecification::new(code).unwrap())
}

/// A device with Auto Follow cues, each with its Go Time in seconds.
fn device_of(cues: &[(&[&str], u64)]) -> CueDevice {
    let mut device = CueDevice::new(config());
    for &(fields, seconds) in cues {
        device.add_cue(cue(fields), go_time(seconds)).unwrap();
    }
    device
}

/// Cues 1 and 2 with the Go Times 10 s and 20 s.
fn two_cues() -> CueDevice {
    device_of(&[(&["1"], 10), (&["2"], 20)])
}

fn command(device: &mut CueDevice, command: u8, data: &[u8], seconds: u64) -> Vec<Output> {
    send_at(device, &message(command, data), at(seconds))
}

/// SET_CLOCK to `seconds` of the list `list`, or of all if it is empty.
fn set_clock(seconds: u64, list: &str) -> Read {
    // `hr` is `0tthhhhh` with `tt` 01, 25 frames.
    let minutes = (seconds / 60) as u8;
    let data = [0x20, minutes, (seconds % 60) as u8, 0, 0];
    message(SET_CLOCK, &[&data[..], list.as_bytes()].concat())
}

fn set(device: &mut CueDevice, to: u64, seconds: u64) -> Vec<Output> {
    send_at(device, &set_clock(to, ""), at(seconds))
}

fn wake(device: &mut CueDevice, seconds: u64) -> Vec<Output> {
    device.on_timeout(at(seconds));
    drain(device)
}

fn shows(device: &CueDevice, seconds: u64) -> Duration {
    device.clock_time(None, at(seconds)).unwrap()
}

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn moment(seconds: u64) -> Moment {
    Moment::wrapping(Rate::Fps25, 25.0 * seconds as f64)
}

/// The follower's report of a running source, or of one somewhere else.
fn reading(seconds: u64) -> Event {
    Event::Reading {
        at: at(0),
        time: moment(seconds),
        speed: 1.0,
        locked: true,
    }
}

fn started(seconds: u64) -> Event {
    Event::Started {
        at: at(0),
        time: moment(seconds),
    }
}

fn hear(device: &mut CueDevice, event: Event) -> Vec<Output> {
    device.follow_time_code(&event, at(0));
    drain(device)
}

#[test]
fn a_counting_clock_starts_each_cue_at_its_go_time_once() {
    let mut device = two_cues();
    assert_eq!(device.deadline(), None);
    assert_eq!(command(&mut device, START_CLOCK, &[], 100), []);
    assert_eq!(device.deadline(), Some(at(110)));
    assert_eq!(wake(&mut device, 109), []);
    assert_eq!(wake(&mut device, 110), starts(&[&["1"]]));
    assert_eq!(wake(&mut device, 111), []);
    assert_eq!(device.deadline(), Some(at(120)));
    // A wake that is late starts it all the same.
    assert_eq!(wake(&mut device, 125), starts(&[&["2"]]));
    assert_eq!(device.deadline(), None);
}

#[test]
fn a_cue_reached_is_started_with_the_command_that_comes_after_its_go_time() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    let asked = command(&mut device, STOP_CLOCK, &[], 15);
    assert_eq!(asked, starts(&[&["1"]]));
}

#[test]
fn a_cue_at_the_time_the_clock_shows_starts_when_it_is_started() {
    let mut device = device_of(&[(&["1"], 0)]);
    assert_eq!(wake(&mut device, 5), []);
    let asked = command(&mut device, START_CLOCK, &[], 5);
    assert_eq!(asked, starts(&[&["1"]]));
}

/// Spec: rp-002/5.clock#1
#[test]
fn a_clock_command_acts_on_every_open_list_or_on_the_one_named() {
    let cues: &[(&[&str], u64)] = &[(&["1", "1"], 10), (&["1", "2"], 10), (&["1", "3"], 10)];
    let mut device = device_of(cues);
    let show = |device: &CueDevice, list: &str| {
        let list = CueField::new(list).unwrap();
        device.clock_time(Some(&list), at(4)).unwrap()
    };
    command(&mut device, CLOSE_LIST, b"3", 0);
    command(&mut device, START_CLOCK, &[], 0);
    command(&mut device, STOP_CLOCK, b"2", 1);
    assert_eq!(
        [show(&device, "1"), show(&device, "2"), show(&device, "3")],
        [secs(4), secs(1), secs(0)]
    );
    assert_eq!(wake(&mut device, 10), starts(&[&["1", "1"]]));
    // A closed list is not named either.
    command(&mut device, START_CLOCK, b"3", 0);
    assert_eq!(device.ignored_commands(), 1);
}

/// Spec: rp-002/5.start-clock#1
#[test]
fn start_clock_counts_on_from_the_time_kept_and_is_nothing_to_a_counting_clock() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    command(&mut device, STOP_CLOCK, &[], 4);
    command(&mut device, START_CLOCK, &[], 100);
    command(&mut device, START_CLOCK, &[], 103);
    assert_eq!(shows(&device, 105), secs(9));
    assert_eq!(wake(&mut device, 106), starts(&[&["1"]]));
}

/// Spec: rp-002/5.stop-clock#1
#[test]
fn stop_clock_keeps_the_time_it_was_received_at() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    command(&mut device, STOP_CLOCK, &[], 7);
    command(&mut device, STOP_CLOCK, &[], 9);
    assert_eq!(shows(&device, 1000), secs(7));
    assert_eq!(wake(&mut device, 1000), []);
    assert_eq!(device.deadline(), None);
}

/// Spec: rp-002/5.zero-clock#1
#[test]
fn zero_clock_sets_zero_and_leaves_the_clock_counting_or_not() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    command(&mut device, ZERO_CLOCK, &[], 8);
    assert_eq!(shows(&device, 9), secs(1));
    command(&mut device, STOP_CLOCK, &[], 9);
    command(&mut device, ZERO_CLOCK, &[], 9);
    assert_eq!(shows(&device, 20), secs(0));
}

/// Spec: rp-002/5.set-clock#1
#[test]
fn set_clock_sets_the_time_and_leaves_the_clock_counting_or_not() {
    let mut device = two_cues();
    set(&mut device, 75, 0);
    assert_eq!(shows(&device, 50), secs(75));
    command(&mut device, START_CLOCK, &[], 50);
    set(&mut device, 3, 60);
    assert_eq!(shows(&device, 62), secs(5));
}

#[test]
fn a_clock_that_is_set_past_a_go_time_starts_nothing() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    assert_eq!(set(&mut device, 25, 1), []);
    assert_eq!(wake(&mut device, 100), []);
    // Set to a Go Time itself, the cue has not been skipped.
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    assert_eq!(set(&mut device, 20, 1), starts(&[&["2"]]));
}

#[test]
fn a_clock_moved_back_arms_the_cues_ahead_of_it_again() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    assert_eq!(wake(&mut device, 20).len(), 2);
    set(&mut device, 15, 20);
    assert_eq!(wake(&mut device, 25), starts(&[&["2"]]));
    command(&mut device, ZERO_CLOCK, &[], 25);
    assert_eq!(wake(&mut device, 35), starts(&[&["1"]]));
}

/// Spec: rp-002/5.go-jam#1
#[test]
fn go_jam_starts_an_auto_follow_cue_and_puts_the_clock_at_its_go_time() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    let asked = command(&mut device, GO_JAM, b"2", 1);
    assert_eq!(asked, starts(&[&["2"]]));
    assert_eq!(shows(&device, 1), secs(20));
    // Cue 1 was skipped, and cue 2 is not started a second time.
    assert_eq!(wake(&mut device, 100), []);
}

/// Spec: rp-002/5.go-jam#2
#[test]
fn go_jam_with_no_number_leaves_a_manual_cue_alone() {
    let mut device = device(&[&["1"]]);
    device.add_cue(cue(&["2"]), go_time(20)).unwrap();
    assert_eq!(command(&mut device, GO_JAM, &[], 0), []);
    assert_eq!(shows(&device, 0), secs(0));
    command(&mut device, GO, &[], 0);
    let asked = command(&mut device, GO_JAM, &[], 0);
    assert_eq!(asked, starts(&[&["2"]]));
    assert_eq!(shows(&device, 0), secs(20));
}

/// Spec: rp-002/5.go-jam#3
#[test]
fn go_jam_of_a_manual_cue_leaves_the_clock_as_it_is() {
    let mut device = device(&[&["1"]]);
    set(&mut device, 5, 0);
    assert_eq!(command(&mut device, GO_JAM, b"1", 0), starts(&[&["1"]]));
    assert_eq!(shows(&device, 0), secs(5));
}

#[test]
fn a_time_passed_while_a_list_is_closed_starts_nothing_when_it_opens() {
    let mut device = device_of(&[(&["1", "1"], 10)]);
    command(&mut device, START_CLOCK, &[], 0);
    command(&mut device, CLOSE_LIST, b"1", 1);
    assert_eq!(device.deadline(), None);
    assert_eq!(command(&mut device, OPEN_LIST, b"1", 30), []);
    assert_eq!(wake(&mut device, 31), []);
}

#[test]
fn a_time_passed_between_all_off_and_restore_starts_nothing() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    command(&mut device, ALL_OFF, &[], 1);
    assert_eq!(device.deadline(), None);
    assert_eq!(command(&mut device, RESTORE, &[], 15), [Output::Restore]);
    assert_eq!(wake(&mut device, 20), starts(&[&["2"]]));
}

#[test]
fn reset_puts_the_clocks_at_zero_not_counting() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    wake(&mut device, 15);
    command(&mut device, RESET, &[], 15);
    assert_eq!(shows(&device, 100), secs(0));
    command(&mut device, START_CLOCK, &[], 100);
    assert_eq!(wake(&mut device, 110), starts(&[&["1"]]));
}

#[test]
fn an_auto_started_cue_is_active_like_any_other() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    wake(&mut device, 10);
    let one = cue(&["1"]);
    let stopped = command(&mut device, STOP, &[], 10);
    assert_eq!(stopped, [Output::Stop { cue: one }]);
    let resumed = command(&mut device, RESUME, &[], 10);
    assert_eq!(resumed, [Output::Resume { cue: one }]);
    // And the standby has moved past it.
    assert_eq!(device.standby_cue(None), Some(cue(&["2"])));
}

#[test]
fn a_cue_added_behind_the_clock_waits_for_it_to_be_moved_back() {
    let mut device = two_cues();
    set(&mut device, 30, 0);
    device.add_cue(cue(&["3"]), go_time(25)).unwrap();
    assert_eq!(command(&mut device, START_CLOCK, &[], 0), []);
    command(&mut device, ZERO_CLOCK, &[], 1);
    assert_eq!(wake(&mut device, 26).len(), 3);
}

#[test]
fn a_negative_go_time_is_refused() {
    let label =
        TimeLabel::new(TimeCode::from_frame_count(1, Rate::Fps25)).with_sign(Sign::Negative);
    let code = StandardTimeCode {
        label,
        tail: TimeTail::Subframes(Subframes::new(0).unwrap()),
    };
    let negative = CueKind::AutoFollow(StandardTimeSpecification::new(code).unwrap());
    let mut device = two_cues();
    let refused = device.add_cue(cue(&["3"]), negative);
    assert_eq!(
        refused,
        Err(tutti_show_control::AddCueError::NegativeGoTime)
    );
}

/// Spec: rp-002/5.mtc-chase-on#1
#[test]
fn a_chasing_clock_shows_the_time_code_and_starts_the_cues_it_reaches() {
    let mut device = two_cues();
    command(&mut device, CHASE_ON, &[], 0);
    assert_eq!(hear(&mut device, started(8)), []);
    assert_eq!(shows(&device, 500), secs(8));
    assert_eq!(hear(&mut device, reading(9)), []);
    assert_eq!(hear(&mut device, reading(10)), starts(&[&["1"]]));
    assert_eq!(shows(&device, 500), secs(10));
    // A reading that wavers back arms nothing again.
    assert_eq!(hear(&mut device, reading(9)), []);
    assert_eq!(hear(&mut device, reading(11)), []);
}

#[test]
fn a_chase_and_a_jump_of_the_time_code_start_nothing_they_skip() {
    // The clock is at 0 when the chase finds the time code at 15.
    let mut device = two_cues();
    command(&mut device, CHASE_ON, &[], 0);
    assert_eq!(hear(&mut device, reading(15)), []);
    assert_eq!(hear(&mut device, reading(16)), []);
    for jump in [
        Event::Located { time: moment(25) },
        Event::Cued { time: moment(25) },
        started(25),
    ] {
        let mut device = two_cues();
        command(&mut device, CHASE_ON, &[], 0);
        hear(&mut device, reading(1));
        assert_eq!(hear(&mut device, jump), [], "{jump:?}");
        assert_eq!(hear(&mut device, reading(26)), [], "{jump:?}");
        // Back again, both are ahead.
        hear(&mut device, Event::Located { time: moment(0) });
        assert_eq!(hear(&mut device, reading(21)).len(), 2, "{jump:?}");
    }
}

#[test]
fn a_source_started_where_it_was_cued_runs_from_there() {
    let mut device = two_cues();
    command(&mut device, CHASE_ON, &[], 0);
    assert_eq!(hear(&mut device, Event::Cued { time: moment(10) }), []);
    // It starts two frames past the time cued.
    let time = Moment::wrapping(Rate::Fps25, 252.0);
    let start = Event::Started { at: at(0), time };
    assert_eq!(hear(&mut device, start), starts(&[&["1"]]));
    // Started elsewhere than cued, it has jumped.
    hear(&mut device, Event::Cued { time: moment(11) });
    assert_eq!(hear(&mut device, started(22)), []);
}

/// Spec: rp-002/5.mtc-chase-on#2
#[test]
fn with_no_time_code_yet_a_chasing_clock_stays_as_it_was() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    command(&mut device, CHASE_ON, &[], 2);
    assert_eq!(shows(&device, 5), secs(5));
    assert_eq!(wake(&mut device, 10), starts(&[&["1"]]));
    hear(&mut device, reading(3));
    assert_eq!(shows(&device, 100), secs(3));
    // A clock that was stopped stays stopped until then.
    let mut device = two_cues();
    command(&mut device, CHASE_ON, &[], 0);
    assert_eq!(shows(&device, 100), secs(0));
}

/// Spec: rp-002/5.mtc-chase-on#3
#[test]
fn when_the_time_code_is_lost_the_clock_shows_the_last_time() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    command(&mut device, CHASE_ON, &[], 0);
    hear(&mut device, started(8));
    hear(&mut device, reading(9));
    hear(&mut device, Event::Lost { at: at(1) });
    assert_eq!(shows(&device, 100), secs(9));
    assert_eq!(wake(&mut device, 100), []);
    assert_eq!(device.deadline(), None);
    // The source went on as expected: the cue it passed meanwhile is reached.
    assert_eq!(hear(&mut device, reading(12)), starts(&[&["1"]]));
    let stopped = Event::Stopped {
        at: at(1),
        time: Some(moment(13)),
    };
    assert_eq!(hear(&mut device, stopped), []);
    assert_eq!(shows(&device, 200), secs(13));
}

/// Spec: rp-002/5.mtc-chase-off#1
#[test]
fn chase_off_returns_the_clock_to_counting_or_stopped_as_it_was() {
    for counting in [true, false] {
        let mut device = two_cues();
        if counting {
            command(&mut device, START_CLOCK, &[], 0);
        }
        command(&mut device, CHASE_ON, &[], 0);
        // Changed while chasing, it still returns to what it was.
        let other = if counting { STOP_CLOCK } else { START_CLOCK };
        hear(&mut device, reading(1));
        command(&mut device, other, &[], 0);
        // A second CHASE_ON changes nothing.
        command(&mut device, CHASE_ON, &[], 0);
        command(&mut device, CHASE_OFF, &[], 0);
        let after = if counting { secs(3) } else { secs(1) };
        assert_eq!(shows(&device, 2), after, "{counting}");
    }
}

/// Spec: rp-002/5.mtc-chase-off#2
#[test]
fn chase_off_keeps_the_time_the_clock_had() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    command(&mut device, CHASE_ON, &[], 0);
    hear(&mut device, reading(7));
    command(&mut device, CHASE_OFF, &[], 50);
    assert_eq!(shows(&device, 51), secs(8));
    assert_eq!(wake(&mut device, 53), starts(&[&["1"]]));
    // No time code is heard any more.
    assert_eq!(hear(&mut device, reading(25)), []);
    assert_eq!(shows(&device, 53), secs(10));
}

#[test]
fn a_clock_set_while_it_chases_is_moved_by_the_next_reading() {
    let mut device = two_cues();
    command(&mut device, CHASE_ON, &[], 0);
    hear(&mut device, reading(1));
    command(&mut device, SET_CLOCK, &[0x20, 0, 0, 0, 0], 0);
    assert_eq!(hear(&mut device, reading(25)), []);
}

#[test]
fn a_clock_counts_up_to_the_first_time_code_before_it_is_moved_to_it() {
    let mut device = two_cues();
    command(&mut device, START_CLOCK, &[], 0);
    command(&mut device, CHASE_ON, &[], 0);
    // By 15 s the clock has passed cue 1, whatever the time code then says.
    device.follow_time_code(&reading(12), at(15));
    assert_eq!(drain(&mut device), starts(&[&["1"]]));
}
