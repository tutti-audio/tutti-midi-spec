use alloc::vec;
use alloc::vec::Vec;

use super::*;
use crate::U14;

const CLOCK: Message = Message::RealTime(RealTime::TimingClock);
const START: Message = Message::RealTime(RealTime::Start);
const CONTINUE: Message = Message::RealTime(RealTime::Continue);
const STOP: Message = Message::RealTime(RealTime::Stop);
const RESET: Message = Message::RealTime(RealTime::Reset);

fn pointer(sixteenths: u16) -> Message {
    Message::Common(Common::SongPositionPointer(U14::new(sixteenths).unwrap()))
}

fn clock_beat(clock: u64) -> Beat {
    Beat::new(clock as f64 / 24.0)
}

fn events(follower: &mut Follower, message: Message) -> Vec<Event> {
    follower.receive(message).collect()
}

fn clocks(follower: &mut Follower, n: usize) -> Vec<Event> {
    (0..n).flat_map(|_| events(follower, CLOCK)).collect()
}

/// MIDI 1.0 p. 29: pointer 4, Continue, three clocks are 24 + 3 clocks in; p. 28: playback
/// joins at the pointer plus the clocks counted while locating.
///
/// Spec: m1/rx/song-position-pointer-moves, m1/rx/song-position-counts-while-locating,
/// m1/rx/song-position-joins-in-sync, m1/rx/continue, m1/rx/start-waits-for-clock,
/// m1/rx/first-clock-at-once, m1/rx/song-position-count
#[test]
fn a_pointer_continue_and_clocks_count_from_the_pointer() {
    let mut follower = Follower::new();
    assert_eq!(
        events(&mut follower, pointer(4)),
        [Event::Locate(clock_beat(24))]
    );
    assert_eq!(events(&mut follower, CONTINUE), []);
    assert!(!follower.is_playing(), "not before the clock");
    assert_eq!(
        clocks(&mut follower, 3),
        [
            Event::Play(clock_beat(24)),
            Event::Tick(clock_beat(25)),
            Event::Tick(clock_beat(26)),
        ]
    );
    assert_eq!(follower.position(), clock_beat(27));
}

/// MIDI 1.0 p. 28 and 31: Start is position 0 and Continue; Stop keeps the position, and clocks
/// after it do not move it.
///
/// Spec: m1/rx/start-is-position-zero, m1/rx/stop, m1/rx/stop-freezes-position
#[test]
fn stop_keeps_the_position_and_start_returns_to_zero() {
    let mut follower = Follower::new();
    events(&mut follower, START);
    clocks(&mut follower, 30);
    assert_eq!(events(&mut follower, STOP), [Event::Stop(clock_beat(30))]);
    assert_eq!(clocks(&mut follower, 5), []);
    assert_eq!(follower.position(), clock_beat(30));
    events(&mut follower, CONTINUE);
    assert_eq!(clocks(&mut follower, 1), [Event::Play(clock_beat(30))]);
    events(&mut follower, STOP);
    events(&mut follower, START);
    assert_eq!(clocks(&mut follower, 1), [Event::Play(clock_beat(0))]);
}

/// MIDI 1.0 p. 32: Start or Continue while playing, and Stop while stopped, are ignored.
///
/// Spec: m1/rx/redundant-commands
#[test]
fn redundant_commands_are_ignored() {
    let mut follower = Follower::new();
    assert_eq!(events(&mut follower, STOP), []);
    events(&mut follower, START);
    clocks(&mut follower, 10);
    assert_eq!(events(&mut follower, START), []);
    assert_eq!(events(&mut follower, CONTINUE), []);
    assert_eq!(follower.position(), clock_beat(10));
}

/// MIDI 1.0 p. 27 to 29: a device not set to MIDI sync ignores a Song Position Pointer and a
/// Song Select.
///
/// Spec: m1/rx/song-position-needs-sync, m1/rx/song-select-needs-sync, m1/rx/song-select
#[test]
fn song_position_and_select_need_sync() {
    let select = Message::Common(Common::SongSelect(U7::new(3).unwrap()));
    let mut follower = Follower::new();
    assert_eq!(
        events(&mut follower, select),
        [Event::Song(U7::new(3).unwrap())]
    );
    follower.set_following(false);
    assert_eq!(events(&mut follower, pointer(8)), []);
    let other = Message::Common(Common::SongSelect(U7::new(5).unwrap()));
    assert_eq!(events(&mut follower, other), []);
    assert_eq!(
        (follower.position(), follower.song()),
        (clock_beat(0), U7::new(3))
    );
}

/// MIDI 1.0 p. 33: System Reset stops playback and sets Song Position to 0.
///
/// Spec: m1/rx/system-reset-stops-playback, m1/rx/system-reset-song-position
#[test]
fn a_system_reset_stops_and_returns_to_zero() {
    let mut follower = Follower::new();
    events(&mut follower, pointer(2));
    events(&mut follower, CONTINUE);
    clocks(&mut follower, 4);
    assert_eq!(events(&mut follower, RESET), [Event::Stop(clock_beat(0))]);
    assert!(!follower.is_playing());
    assert_eq!(clocks(&mut follower, 1), []);
}

/// A source lost while playing may have stopped unheard: a Start is then taken, and a Continue
/// or a pointer reports the stop first.
#[test]
fn a_lost_source_that_continues_had_stopped() {
    let mut follower = Follower::new();
    events(&mut follower, START);
    clocks(&mut follower, 12);
    assert!(follower.mark_lost());
    // Clocks come back, as from a source that sends them while stopped.
    assert_eq!(clocks(&mut follower, 1), [Event::Tick(clock_beat(12))]);
    assert_eq!(events(&mut follower, CONTINUE), [Event::StoppedUnheard]);
    assert_eq!(clocks(&mut follower, 1), [Event::Play(clock_beat(12))]);
    assert_eq!(events(&mut follower, CONTINUE), []);
    follower.mark_lost();
    assert_eq!(events(&mut follower, START), []);
    assert_eq!(clocks(&mut follower, 1), [Event::Play(clock_beat(0))]);
    assert_eq!(vec![follower.position()], [clock_beat(1)]);
}

/// MIDI 1.0 p. 29: a Song Position Pointer may only be sent while not playing, so one that
/// arrives while the source plays, or after a Start, is not acted on.
///
/// Spec: m1/rx/song-position-pointer-moves
#[test]
fn a_pointer_while_playing_is_counted_and_not_acted_on() {
    let mut follower = Follower::new();
    events(&mut follower, START);
    assert_eq!(events(&mut follower, pointer(8)), []);
    clocks(&mut follower, 3);
    assert_eq!(events(&mut follower, pointer(8)), []);
    assert_eq!(
        (follower.ignored_pointers(), follower.position()),
        (2, clock_beat(3))
    );
}

/// MIDI 1.0 p. 28: a Start is as a pointer of 0 and a Continue. So after a Start and a Stop
/// before its clock, a Continue plays from the beginning.
///
/// Spec: m1/rx/start-is-position-zero
#[test]
fn a_start_stopped_before_its_clock_has_still_returned_to_zero() {
    let mut follower = Follower::new();
    events(&mut follower, pointer(8));
    events(&mut follower, START);
    events(&mut follower, STOP);
    events(&mut follower, CONTINUE);
    assert_eq!(clocks(&mut follower, 1), [Event::Play(clock_beat(0))]);
}

#[test]
fn a_lost_source_is_taken_for_stopped_where_it_was_last_heard() {
    let mut follower = Follower::new();
    events(&mut follower, START);
    clocks(&mut follower, 24);
    assert_eq!(follower.mark_stopped(), None);
    assert!(!follower.is_lost());
    follower.mark_lost();
    assert!(follower.is_lost());
    // Clocks that come back do not say that it still plays.
    clocks(&mut follower, 3);
    assert!(follower.is_lost());
    assert_eq!(follower.mark_stopped(), Some(Event::StoppedUnheard));
    assert!(!follower.is_lost() && !follower.is_playing());
    assert_eq!(follower.position(), clock_beat(24));
    assert_eq!(follower.mark_stopped(), None);
}

/// Spec: m1/rx/start-waits-for-clock
#[test]
fn a_start_that_waits_outlasts_the_stop_of_a_lost_source() {
    // The stop is said by the call, or by what only a stopped source sends.
    for by in [None, Some(CONTINUE), Some(pointer(8))] {
        let mut follower = Follower::new();
        events(&mut follower, START);
        clocks(&mut follower, 24);
        follower.mark_lost();
        events(&mut follower, START);
        let said = match by {
            None => follower.mark_stopped(),
            Some(message) => follower.receive(message).next(),
        };
        assert_eq!(said, Some(Event::StoppedUnheard), "{by:?}");
        assert_eq!(
            events(&mut follower, CLOCK),
            [Event::Play(Beat::ZERO)],
            "{by:?}"
        );
    }
}

/// The messages of MIDI 1.0 that say what a source's transport does or where it is: Song
/// Position Pointer (F2), Song Select (F3), Timing Clock (F8), Start (FA), Continue (FB), Stop
/// (FC) and System Reset (FF). A follower takes these and no other System message.
#[test]
fn a_follower_takes_the_transport_messages_alone() {
    use crate::system::{Common, Message, QuarterFrame, RealTime};

    let zero = crate::U7::MIN;
    let taken = [
        Message::Common(Common::SongPositionPointer(U14::MIN)),
        Message::Common(Common::SongSelect(zero)),
        Message::RealTime(RealTime::TimingClock),
        Message::RealTime(RealTime::Start),
        Message::RealTime(RealTime::Continue),
        Message::RealTime(RealTime::Stop),
        Message::RealTime(RealTime::Reset),
    ];
    for message in taken {
        assert!(Follower::takes(message), "{message:?}");
    }
    for message in [
        Message::Common(Common::QuarterFrame(QuarterFrame::from_data(zero))),
        Message::Common(Common::TuneRequest),
        Message::RealTime(RealTime::ActiveSensing),
    ] {
        assert!(!Follower::takes(message), "{message:?}");
    }
}
