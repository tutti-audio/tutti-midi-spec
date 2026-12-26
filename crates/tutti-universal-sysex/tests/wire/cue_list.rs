//! RP-004 MTC cueing: a unit's event list, fed set-ups and the time a follower reads.

use tutti_midi1::U14;
use tutti_ump::{Instant, sysex7};
use tutti_universal_sysex::machine_control::Subframes;
use tutti_universal_sysex::mtc::cueing::{
    Event as Cue, Message, SetUp, SetUpTime, SetUpType, Special,
};
use tutti_universal_sysex::mtc::{
    CueList, CueListFull, Event, Follower, Labels, Moment, Rate, Received, TimeCode,
};
use tutti_universal_sysex::{DeviceId, Read, read};

const RATE: Rate = Rate::Fps25;

fn point_number(number: u16) -> U14 {
    U14::new(number).unwrap()
}

/// `seconds`, `frames` and hundredths of a frame after midnight at 25 frames a second.
fn time(seconds: u8, frames: u8, hundredths: u8) -> SetUpTime {
    let labels = Labels {
        hours: 0,
        minutes: 0,
        seconds,
        frames,
    };
    SetUpTime {
        time_code: TimeCode::new(RATE, labels).unwrap(),
        fractional_frames: Subframes::new(hundredths).unwrap(),
    }
}

fn list() -> CueList {
    CueList::new(DeviceId::new(5).unwrap(), 8)
}

fn give(list: &mut CueList, time: SetUpTime, action: SetUpType) {
    assert!(matches!(list.apply(&SetUp { time, action }), Ok(None)));
}

fn add(list: &mut CueList, at: SetUpTime, cue: Cue) {
    give(list, at, SetUpType::Event(cue));
}

fn apply_special(list: &mut CueList, special: Special) {
    give(list, time(0, 0, 0), SetUpType::Special(special));
}

fn point(n: u16) -> Cue {
    Cue::CuePoint(point_number(n))
}

fn started(list: &mut CueList, frames: f64) -> Vec<Cue> {
    let event = Event::Started {
        at: Instant::from_micros(0),
        time: Moment::wrapping(RATE, frames),
    };
    list.follow(&event).collect()
}

fn reading(list: &mut CueList, frames: f64) -> Vec<Cue> {
    let event = Event::Reading {
        at: Instant::from_micros(0),
        time: Moment::wrapping(RATE, frames),
        speed: 1.0,
        locked: true,
    };
    list.follow(&event).collect()
}

/// The events between frames 0 and 100, read by a source that runs there.
fn played(list: &mut CueList) -> Vec<Cue> {
    let mut reached = started(list, 0.0);
    reached.extend(reading(list, 100.0));
    reached
}

/// RP-004 "Special": an enabled list executes each event when the time reaches it, to the
/// hundredth of a frame the event time states, and once.
///
/// Spec: rp-004/cue#8, rp-004/cue#14
#[test]
fn an_event_is_carried_out_when_time_reaches_it() {
    let mut list = list();
    add(&mut list, time(2, 0, 0), point(2));
    add(&mut list, time(1, 0, 50), point(1));
    assert_eq!(started(&mut list, 0.0), []);
    assert_eq!(reading(&mut list, 25.49), []);
    assert_eq!(reading(&mut list, 25.5), [point(1)]);
    assert_eq!(reading(&mut list, 25.5), []);
    // The reading's jitter goes back a little and forward again.
    assert_eq!(reading(&mut list, 25.45), []);
    assert_eq!(reading(&mut list, 25.6), []);
    assert_eq!(reading(&mut list, 60.0), [point(2)]);
}

/// Spec: rp-004/cue#9
#[test]
fn a_disabled_list_carries_out_nothing_and_is_kept() {
    let mut list = list();
    add(&mut list, time(1, 0, 0), point(1));
    apply_special(&mut list, Special::DisableEventList);
    assert_eq!(played(&mut list), []);
    assert_eq!(list.len(), 1);
    apply_special(&mut list, Special::EnableEventList);
    assert_eq!(played(&mut list), [point(1)]);
}

/// Spec: rp-004/cue#10, rp-004/cue#7
#[test]
fn clear_erases_the_list_whatever_time_it_states() {
    let mut list = list();
    add(&mut list, time(1, 0, 0), point(1));
    give(
        &mut list,
        time(59, 24, 0),
        SetUpType::Special(Special::ClearEventList),
    );
    assert!(list.is_empty());
}

/// RP-004 set-up types 03, 04, 09, 0A and 0D: a delete names the type, the number and the time,
/// and takes the point with or without additional information.
///
/// Spec: rp-004/cue#3, rp-004/cue#4
#[test]
fn a_delete_removes_the_point_of_its_type_number_and_time() {
    let information =
        tutti_universal_sysex::mtc::cueing::AdditionalInformation::from_data(&[0x91]).unwrap();
    let n = point_number(3);
    for (added, delete) in [
        (Cue::PunchIn(n), SetUpType::DeletePunchIn(n)),
        (Cue::PunchOut(n), SetUpType::DeletePunchOut(n)),
        (
            Cue::EventStartWithAdditionalInformation(n, information),
            SetUpType::DeleteEventStart(n),
        ),
        (
            Cue::EventStopWithAdditionalInformation(n, information),
            SetUpType::DeleteEventStop(n),
        ),
        (
            Cue::CuePointWithAdditionalInformation(n, information),
            SetUpType::DeleteCuePoint(n),
        ),
    ] {
        let mut list = list();
        add(&mut list, time(1, 0, 0), added);
        give(&mut list, time(1, 0, 1), delete);
        assert_eq!(list.len(), 1, "another time: {added:?}");
        give(&mut list, time(1, 0, 0), delete);
        assert!(list.is_empty(), "{added:?}");
    }
}

/// RP-004 "Event Number": each type has its own numbers, and one number may occur at several
/// times.
///
/// Spec: rp-004/cue#5, rp-004/cue#2
#[test]
fn each_type_has_its_own_numbers() {
    let mut list = list();
    add(&mut list, time(1, 0, 0), Cue::EventStart(point_number(1)));
    add(&mut list, time(1, 0, 0), Cue::EventStop(point_number(1)));
    add(&mut list, time(1, 0, 0), point(1));
    add(&mut list, time(2, 0, 0), point(1));
    assert_eq!(list.len(), 4);
    give(
        &mut list,
        time(1, 0, 0),
        SetUpType::DeleteCuePoint(point_number(1)),
    );
    assert_eq!(list.len(), 3);
    // Set up again, the same point is the same entry.
    add(&mut list, time(2, 0, 0), point(1));
    assert_eq!(list.len(), 3);
}

/// RP-004 Special `00 00`: the unit's events are offset from the master time code, by one value
/// that a later one replaces.
///
/// Spec: rp-004/cue#6
#[test]
fn the_offset_is_added_to_every_time_once() {
    let mut list = list();
    add(&mut list, time(1, 0, 0), point(1));
    for seconds in [3, 1] {
        give(
            &mut list,
            time(seconds, 0, 0),
            SetUpType::Special(Special::TimeCodeOffset),
        );
    }
    assert_eq!(started(&mut list, 0.0), []);
    assert_eq!(reading(&mut list, 49.99), []);
    assert_eq!(reading(&mut list, 50.0), [point(1)]);
}

/// An offset near 24 hours puts a unit behind the master, round midnight.
#[test]
fn times_go_round_midnight() {
    let mut list = list();
    add(&mut list, time(0, 1, 0), point(1));
    let day = 25.0 * 86_400.0;
    assert_eq!(started(&mut list, day - 10.0), []);
    assert_eq!(reading(&mut list, 2.0), [point(1)]);
}

/// A jump passes over events, and a Full Message's time is where time then runs from.
#[test]
fn a_jump_carries_out_nothing_it_passes() {
    let mut list = list();
    add(&mut list, time(1, 0, 0), point(1));
    add(&mut list, time(2, 0, 0), point(2));
    assert_eq!(started(&mut list, 0.0), []);
    assert_eq!(started(&mut list, 40.0), []);
    let cued = Event::Cued {
        time: Moment::wrapping(RATE, 50.0),
    };
    assert_eq!(list.follow(&cued).count(), 0);
    // Running from the cue, the event at it is reached by the first time read.
    assert_eq!(started(&mut list, 51.0), [point(2)]);
}

/// RP-004 "Real Time MIDI Cueing": a Real Time set-up takes effect as it is received.
///
/// Spec: rp-004/cue#17
#[test]
fn a_real_time_cue_is_handed_back_at_once() {
    let mut list = list();
    let message = read_sysex(&[0xF0, 0x7F, 0x05, 0x05, 0x0B, 0x07, 0x00, 0xF7]);
    let Ok(Some(Received::Now(Message::Event(cue)))) = list.receive(&message) else {
        panic!("a cue now");
    };
    assert_eq!(cue, point(7));
    assert!(list.is_empty());
    // For another unit.
    let other = read_sysex(&[0xF0, 0x7F, 0x06, 0x05, 0x0B, 0x07, 0x00, 0xF7]);
    assert!(matches!(list.receive(&other), Ok(None)));
}

/// RP-004 Special `05 00`: the unit sends its list as set-ups from the time asked for.
///
/// Spec: rp-004/cue#12
#[test]
fn a_request_lists_the_events_from_its_time() {
    let mut list = list();
    add(&mut list, time(2, 0, 0), point(2));
    add(&mut list, time(1, 0, 0), point(1));
    add(&mut list, time(3, 0, 0), Cue::PunchIn(point_number(3)));
    let request = SetUp {
        time: time(2, 0, 0),
        action: SetUpType::Special(Special::EventListRequest),
    };
    let Ok(Some(Received::List(listing))) = list.apply(&request) else {
        panic!("a list");
    };
    let sent: Vec<Vec<u8>> = listing
        .map(|message| {
            message
                .payload()
                .as_slice()
                .iter()
                .map(|byte| byte.get())
                .collect()
        })
        .collect();
    // `7E 05 04`, the type, `hr mn sc fr ff` at 25 frames a second, the number.
    assert_eq!(
        sent,
        [
            vec![0x7E, 0x05, 0x04, 0x0B, 0x20, 0, 2, 0, 0, 2, 0],
            vec![0x7E, 0x05, 0x04, 0x01, 0x20, 0, 3, 0, 0, 3, 0],
        ]
    );
}

/// RP-013 Appendix D: the list is of MTC events only, so Machine Control neither changes it nor
/// is listed from it.
///
/// Spec: rp-013/p.101#1, rp-013/p.101#2
#[test]
fn machine_control_leaves_the_list_alone() {
    let mut list = list();
    add(&mut list, time(1, 0, 0), point(1));
    // EVENT [CLEAR] and COMMAND ERROR RESET.
    let commands = read_sysex(&[0xF0, 0x7F, 0x05, 0x06, 0x4A, 0x01, 0x00, 0x0C, 0xF7]);
    assert!(matches!(list.receive(&commands), Ok(None)));
    assert_eq!(list.len(), 1);
}

/// RP-004 Special `04 00`: the unit is told of System Stop, and may shut down.
///
/// Spec: rp-004/cue#11
#[test]
fn system_stop_is_handed_to_the_app() {
    let mut list = list();
    let stop = SetUp {
        time: time(1, 0, 0),
        action: SetUpType::Special(Special::SystemStop),
    };
    assert!(matches!(
        list.apply(&stop),
        Ok(Some(Received::Now(Message::SystemStop)))
    ));
}

/// A name is kept and listed, and carried out by nothing; a full list refuses another event and
/// keeps what it has.
#[test]
fn a_full_list_refuses_an_event() {
    let mut list = CueList::new(DeviceId::new(5).unwrap(), 1);
    let name = Cue::EventName(point_number(1), Default::default());
    add(&mut list, time(1, 0, 0), name);
    let more = SetUp {
        time: time(2, 0, 0),
        action: SetUpType::Event(point(1)),
    };
    assert_eq!(list.apply(&more).unwrap_err(), CueListFull);
    assert_eq!(list.len(), 1);
    assert_eq!(played(&mut list), []);
}

fn read_sysex(bytes: &[u8]) -> Read {
    read(sysex7::Message::try_from(bytes).unwrap())
}

/// Following time and listing sort in place and allocate nothing, even at a new rate.
#[test]
fn following_and_listing_allocate_nothing() {
    let mut list = list();
    add(&mut list, time(2, 0, 0), point(2));
    add(&mut list, time(1, 0, 0), point(1));
    let at = Instant::from_micros(0);
    let event = |frames| Event::Started {
        at,
        time: Moment::wrapping(Rate::Fps24, frames),
    };
    assert_no_alloc::assert_no_alloc(|| {
        assert_eq!(list.follow(&event(24.0)).count(), 1);
        add(&mut list, time(3, 0, 0), point(3));
        let request = SetUp {
            time: time(0, 0, 0),
            action: SetUpType::Special(Special::EventListRequest),
        };
        let Ok(Some(Received::List(listing))) = list.apply(&request) else {
            panic!("a list");
        };
        assert_eq!(listing.count(), 3);
    });
}

/// Events at one time come in the order they were added, whatever rate the list is followed at.
#[test]
fn events_at_one_time_keep_the_order_they_were_added_in() {
    let mut list = CueList::new(DeviceId::new(5).unwrap(), 64);
    let at = |frames, seconds| {
        let labels = Labels {
            hours: 0,
            minutes: 0,
            seconds,
            frames,
        };
        SetUpTime {
            time_code: TimeCode::new(Rate::Fps30, labels).unwrap(),
            fractional_frames: Subframes::new(0).unwrap(),
        }
    };
    let order: Vec<u16> = (0..40).map(|n| (n * 17) % 40).collect();
    for &n in &order {
        add(&mut list, at(0, 1), point(n));
    }
    // Frame 29 is before the next second at 30 frames a second, and after it at 24.
    add(&mut list, at(29, 0), point(99));
    add(&mut list, at(0, 1), point(order[0]));
    let event = |frames| Event::Started {
        at: Instant::from_micros(0),
        time: Moment::wrapping(Rate::Fps24, frames),
    };
    assert_eq!(list.follow(&event(0.0)).count(), 0);
    let reading = Event::Reading {
        at: Instant::from_micros(0),
        time: Moment::wrapping(Rate::Fps24, 40.0),
        speed: 1.0,
        locked: true,
    };
    let mut expected: Vec<Cue> = order.iter().map(|&n| point(n)).collect();
    expected.push(point(99));
    assert_eq!(list.follow(&reading).collect::<Vec<_>>(), expected);
}

/// A follower and the list behind it, fed a Quarter Frame every 10 ms.
struct FollowedList {
    follower: Follower,
    list: CueList,
    micros: u64,
}

impl FollowedList {
    /// The pieces of the set of frame `count`, in reverse order if `back`.
    fn feed_set(&mut self, count: u64, back: bool) -> Vec<Cue> {
        let mut pieces = TimeCode::from_frame_count(count, RATE)
            .quarter_frames()
            .frames();
        if back {
            pieces.reverse();
        }
        let mut reached = Vec::new();
        for piece in pieces {
            let mut events = Vec::new();
            self.follower.receive_quarter_frame(
                piece,
                Instant::from_micros(self.micros),
                &mut events,
            );
            self.micros += 10_000;
            for event in &events {
                reached.extend(self.list.follow(event));
            }
        }
        reached
    }
}

/// A source that runs back a minute and forward again: the follower places the list anew at the
/// turn, so the events met the second time are carried out again.
#[test]
fn events_are_carried_out_again_after_a_source_ran_back() {
    let mut followed = FollowedList {
        follower: Follower::new(),
        list: list(),
        micros: 1_000_000,
    };
    // Frame 1475 is 00:00:59:00, and 130 is 00:00:05:05.
    add(&mut followed.list, time(5, 5, 0), point(1));
    add(&mut followed.list, time(59, 0, 0), point(2));
    let mut reached = Vec::new();
    for count in (1460..1620).step_by(2) {
        reached.extend(followed.feed_set(count, false));
    }
    assert_eq!(reached, [point(2)]);
    for count in (100..1620).rev().step_by(2) {
        assert_eq!(followed.feed_set(count, true), []);
    }
    let mut reached = Vec::new();
    for count in (100..160).step_by(2) {
        reached.extend(followed.feed_set(count, false));
    }
    assert_eq!(reached, [point(1)]);
}

/// The same turn as constructed events: a source running back is Located set by set, and time
/// running again is Started.
#[test]
fn a_place_read_while_running_back_is_where_time_runs_on_from() {
    let mut list = list();
    add(&mut list, time(5, 0, 0), point(1));
    assert_eq!(started(&mut list, 0.0), []);
    assert_eq!(reading(&mut list, 2000.0), [point(1)]);
    for frames in [1500.0, 500.0, 100.0] {
        let located = Event::Located {
            time: Moment::wrapping(RATE, frames),
        };
        assert_eq!(list.follow(&located).count(), 0);
    }
    assert_eq!(started(&mut list, 101.0), []);
    assert_eq!(reading(&mut list, 130.0), [point(1)]);
}
