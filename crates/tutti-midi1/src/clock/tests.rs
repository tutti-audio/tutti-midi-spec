use alloc::vec;
use alloc::vec::Vec;

use super::*;
use tutti_units::Bpm;

fn real_time(message: RealTime) -> Message {
    Message::RealTime(message)
}

const CLOCK: Message = Message::RealTime(RealTime::TimingClock);

fn pointer(position: u16) -> Message {
    Message::Common(Common::SongPositionPointer(U14::new(position).unwrap()))
}

fn instant(micros: u64) -> Instant {
    Instant::from_micros(micros)
}

fn record(sent: &mut Vec<Message>) -> impl FnMut(Message) -> bool {
    |message| {
        sent.push(message);
        true
    }
}

/// Plays `sequence` through the lines before `until`, giving what was sent.
fn run(sequence: &mut Sequence, mut position: Beat, until: Beat) -> Vec<Message> {
    let mut sent = Vec::new();
    for _ in 0..1_000 {
        let Some(line) = sequence.next_clock(position, BeatDuration::ZERO) else {
            break;
        };
        if line >= until {
            break;
        }
        sequence.send_clock(line, instant(0), record(&mut sent));
        position = Beat::new(line.get() + 0.001);
    }
    sent
}

/// MIDI 1.0 p. 30: Start plays from the beginning, Continue resumes; p. 28: any other place is
/// pointed at first. 24 clocks a quarter note, counted from the start of the song.
///
/// Spec: m1/tx/start, m1/tx/continue, m1/rx/song-position-count
#[test]
fn play_from_the_start_is_a_start_and_from_elsewhere_a_pointer_and_continue() {
    let mut sequence = Sequence::new();
    let mut sent = Vec::new();
    sequence
        .play(
            Beat::new(0.0),
            BeatDuration::ZERO,
            instant(0),
            record(&mut sent),
        )
        .unwrap();
    assert_eq!(sent, [real_time(RealTime::Start)]);
    assert_eq!(
        run(&mut sequence, Beat::new(0.0), Beat::new(1.0)),
        [CLOCK; 24]
    );
    sent.clear();
    sequence.stop(record(&mut sent));
    sequence
        .play(
            Beat::new(2.0),
            BeatDuration::ZERO,
            instant(0),
            record(&mut sent),
        )
        .unwrap();
    assert_eq!(
        sent,
        [
            real_time(RealTime::Stop),
            pointer(8),
            real_time(RealTime::Continue)
        ]
    );
}

/// MIDI 1.0 p. 30 and 31: the first clock is at least 1 ms after Start or Continue, and the
/// position does not move before it is sent.
///
/// Spec: m1/tx/start-clock-gap, m1/tx/no-advance-before-first-clock
#[test]
fn the_first_clock_waits_and_the_position_waits_for_it() {
    let mut sequence = Sequence::new();
    sequence
        .play(Beat::new(1.0), BeatDuration::ZERO, instant(5_000), |_| true)
        .unwrap();
    assert_eq!(sequence.earliest_from(instant(5_100)), instant(6_000));
    assert_eq!(sequence.earliest_from(instant(7_000)), instant(7_000));
    assert_eq!(sequence.position(), Beat::new(1.0));
    // Playback is past the line by then: the clock of the line is still due.
    assert_eq!(
        sequence.next_clock(Beat::new(1.01), BeatDuration::ZERO),
        Some(Beat::new(1.0))
    );
    sequence.send_clock(Beat::new(1.0), instant(6_000), |_| true);
    assert_eq!(sequence.position(), Beat::new(25.0 / 24.0));
}

/// MIDI 1.0 p. 31: a sequencer keeps the place it sent Stop, so Continue resumes every device
/// there; p. 27: a Start puts Song Position back to 0.
///
/// Spec: m1/tx/stop-keeps-position, m1/tx/start-resets-position
#[test]
fn stop_keeps_the_place_and_start_returns_to_zero() {
    let mut sequence = Sequence::new();
    sequence
        .play(Beat::new(0.0), BeatDuration::ZERO, instant(0), |_| true)
        .unwrap();
    run(&mut sequence, Beat::new(0.0), Beat::new(1.125));
    let mut sent = Vec::new();
    sequence.stop(record(&mut sent));
    assert_eq!(sequence.position(), Beat::new(27.0 / 24.0));
    sequence.resume(instant(0), record(&mut sent)).unwrap();
    assert_eq!(
        sent,
        [real_time(RealTime::Stop), real_time(RealTime::Continue)]
    );
    sequence.stop(|_| true);
    sequence
        .play(Beat::new(0.0), BeatDuration::ZERO, instant(0), |_| true)
        .unwrap();
    assert_eq!(sequence.position(), Beat::new(0.0));
}

/// MIDI 1.0 p. 29: Song Position Pointer and Song Select are sent only while not playing; a
/// seek or loop while playing stops first.
///
/// Spec: m1/tx/song-messages-while-stopped
#[test]
fn a_pointer_and_a_song_select_are_refused_while_playing() {
    let mut sequence = Sequence::new();
    let mut sent = Vec::new();
    assert_eq!(sequence.select(U7::MIN, record(&mut sent)), Ok(()));
    assert_eq!(sequence.locate(Beat::new(0.25), record(&mut sent)), Ok(()));
    sequence.resume(instant(0), record(&mut sent)).unwrap();
    assert_eq!(
        sequence.select(U7::MIN, record(&mut sent)),
        Err(SendError::Playing)
    );
    assert_eq!(
        sequence.locate(Beat::new(4.0), record(&mut sent)),
        Err(SendError::Playing)
    );
    assert_eq!(
        sent,
        [
            Message::Common(Common::SongSelect(U7::MIN)),
            pointer(1),
            real_time(RealTime::Continue),
        ]
    );
    sent.clear();
    sequence
        .play(
            Beat::new(4.0),
            BeatDuration::ZERO,
            instant(0),
            record(&mut sent),
        )
        .unwrap();
    assert_eq!(
        sent,
        [
            real_time(RealTime::Stop),
            pointer(16),
            real_time(RealTime::Continue)
        ]
    );
}

/// A position between sixteenths has no pointer: the next sixteenth is named and the clocks
/// start there.
#[test]
fn a_place_between_sixteenths_names_the_next_one() {
    let mut sequence = Sequence::new();
    let mut sent = Vec::new();
    sequence
        .play(
            Beat::new(0.3),
            BeatDuration::ZERO,
            instant(0),
            record(&mut sent),
        )
        .unwrap();
    assert_eq!(sent, [pointer(2), real_time(RealTime::Continue)]);
    assert_eq!(
        sequence.next_clock(Beat::new(0.3), BeatDuration::ZERO),
        Some(Beat::new(0.5))
    );
}

/// A receiver counts clocks (p. 29), so lines passed over are made up by pointing it anew on
/// the next quarter note.
#[test]
fn lines_passed_over_are_pointed_at_on_the_next_quarter() {
    let mut sequence = Sequence::new();
    sequence
        .play(Beat::new(0.0), BeatDuration::ZERO, instant(0), |_| true)
        .unwrap();
    run(&mut sequence, Beat::new(0.0), Beat::new(0.5));
    // Playback is found at beat 0.75: nothing to say until beat 1.
    let sent = run(&mut sequence, Beat::new(0.75), Beat::new(1.0 + 0.5 / 24.0));
    let mut want = vec![CLOCK; 6];
    want.extend([
        real_time(RealTime::Stop),
        pointer(4),
        real_time(RealTime::Continue),
        CLOCK,
    ]);
    assert_eq!(sent, want);
}

/// A refused Stop goes before anything else; a refused Start leaves it stopped.
#[test]
fn a_refused_stop_is_kept_and_a_refused_start_is_asked_again() {
    let mut sequence = Sequence::new();
    let start = sequence.play(Beat::new(2.0), BeatDuration::ZERO, instant(0), |_| false);
    assert_eq!(
        (start, sequence.is_playing()),
        (Err(SendError::Refused), false)
    );
    sequence
        .play(Beat::new(2.0), BeatDuration::ZERO, instant(0), |_| true)
        .unwrap();
    sequence.stop(|_| false);
    assert_eq!(sequence.final_stop(), Some(real_time(RealTime::Stop)));
    let refused = sequence.play(Beat::new(4.0), BeatDuration::ZERO, instant(0), |_| false);
    assert_eq!(
        (refused, sequence.refused()),
        (Err(SendError::Refused), Losses::refused(3))
    );
    let mut sent = Vec::new();
    sequence
        .play(
            Beat::new(4.0),
            BeatDuration::ZERO,
            instant(0),
            record(&mut sent),
        )
        .unwrap();
    assert_eq!(
        sent,
        [
            real_time(RealTime::Stop),
            pointer(16),
            real_time(RealTime::Continue)
        ]
    );
}

/// Past 16 383 sixteenths no pointer reaches: nothing is sent, and it is counted.
#[test]
fn a_place_past_the_last_pointer_is_counted() {
    let mut sequence = Sequence::new();
    let mut sent = Vec::new();
    sequence
        .play(
            Beat::new(5_000.0),
            BeatDuration::ZERO,
            instant(0),
            record(&mut sent),
        )
        .unwrap();
    assert_eq!((sent.len(), sequence.unplaced()), (0, Losses::refused(1)));
    assert_eq!(
        sequence.next_clock(Beat::new(5_000.0), BeatDuration::ZERO),
        None
    );
}

fn timeouts(master: &mut Master, count: usize) -> Vec<(u64, Message)> {
    let mut out = Vec::new();
    for _ in 0..count {
        let Some(at) = master.deadline() else { break };
        master.on_timeout(at, |message| {
            out.push((at.as_micros(), message));
            true
        });
    }
    out
}

/// MIDI 1.0 p. 30: clocks sent while not playing go at the tempo set at the time.
///
/// Spec: m1/tx/clock-while-stopped, m1/tx/stop-at-once
#[test]
fn a_master_keeps_clocks_at_the_tempo_of_the_time_while_stopped() {
    // 125 beats a minute is 20 ms a clock, 250 is 10 ms.
    let mut master = Master::new(Bpm::new(125.0).unwrap());
    assert_eq!(master.deadline(), None);
    master.set_idle_clocks(true, instant(0));
    assert_eq!(timeouts(&mut master, 2), [(0, CLOCK), (20_000, CLOCK)]);
    master.set_tempo(Bpm::new(250.0).unwrap());
    assert_eq!(timeouts(&mut master, 2), [(40_000, CLOCK), (50_000, CLOCK)]);
    let mut sent = Vec::new();
    master.start(instant(55_000), record(&mut sent)).unwrap();
    assert_eq!(timeouts(&mut master, 2), [(56_000, CLOCK), (66_000, CLOCK)]);
    master.stop(instant(70_000), record(&mut sent));
    assert_eq!(
        sent,
        [real_time(RealTime::Start), real_time(RealTime::Stop)]
    );
    assert_eq!(timeouts(&mut master, 1), [(70_000, CLOCK)]);
    // Resumed, it goes on from two clocks in, not from the idle ones.
    assert_eq!(master.sequence().position(), Beat::new(2.0 / 24.0));
}

/// A clock sent late does not delay the ones after it.
#[test]
fn a_late_clock_does_not_move_the_next() {
    let mut master = Master::new(Bpm::new(125.0).unwrap());
    master.set_idle_clocks(true, instant(0));
    master.on_timeout(instant(7_000), |_| true);
    assert_eq!(master.deadline(), Some(instant(20_000)));
}

/// A position read on a grid is past a line by less than a step when the line fell between two
/// positions: that line is the one to start on, and to send the clock of. A line a whole step
/// behind is past.
///
/// Spec: m1/tx/start
#[test]
fn a_line_less_than_a_step_behind_the_position_is_on_it() {
    let step = BeatDuration::new(0.001);
    // Line 24 is beat 1.
    let mut sent = Vec::new();
    let mut sequence = Sequence::new();
    sequence
        .play(Beat::new(1.0009), step, instant(0), record(&mut sent))
        .unwrap();
    assert_eq!(sent[0], pointer(4));
    sequence.send_clock(Beat::new(1.0), instant(1_000), |_| true);
    assert_eq!(
        sequence.next_clock(Beat::new(1.0426), step),
        Some(clock_line(25))
    );
    sent.clear();
    sequence
        .play(Beat::new(1.001), step, instant(0), record(&mut sent))
        .unwrap();
    // The next sixteenth is beat 1.25.
    assert_eq!(
        sent,
        [
            real_time(RealTime::Stop),
            pointer(5),
            real_time(RealTime::Continue)
        ]
    );
}

/// Spec: m1/tx/start
#[test]
fn a_step_of_zero_takes_a_position_as_exact() {
    let mut sequence = Sequence::new();
    let mut sent = Vec::new();
    sequence
        .play(
            Beat::new(1.0009),
            BeatDuration::ZERO,
            instant(0),
            record(&mut sent),
        )
        .unwrap();
    assert_eq!(sent, [pointer(5), real_time(RealTime::Continue)]);
}

fn clock_line(number: u32) -> Beat {
    Beat::new(f64::from(number) / 24.0)
}
