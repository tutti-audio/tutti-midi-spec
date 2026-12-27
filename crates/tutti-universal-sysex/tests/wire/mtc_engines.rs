//! The MIDI Time Code generator and follower (RP-004): what is sent and when, and what is made of
//! what arrives.

use tutti_midi1::U7;
use tutti_midi1::system::{Common, Message as System, QuarterFrame};
use tutti_ump::assembler::Step;
use tutti_ump::sysex7::Assembler;
use tutti_ump::{Group, Instant, Message, Ump};
use tutti_units::Seconds;
use tutti_universal_sysex::mtc::user_bits::UserBits;
use tutti_universal_sysex::mtc::{
    Direction, Due, Event, Follower, Generator, Labels, Moment, Rate, TimeCode,
};
use tutti_universal_sysex::sample_dump::{Handshake, HandshakeFlag};

fn time_code(rate: Rate, hours: u8, minutes: u8, seconds: u8, frames: u8) -> TimeCode {
    let labels = Labels {
        hours,
        minutes,
        seconds,
        frames,
    };
    TimeCode::new(rate, labels).unwrap()
}

fn drain(generator: &mut Generator) -> Vec<Due> {
    std::iter::from_fn(|| generator.poll()).collect()
}

/// The Quarter Frames among `sent`, each with the second it is due.
fn quarters(sent: &[Due]) -> Vec<(f64, u8, u8)> {
    sent.iter()
        .filter_map(|due| match Message::try_from(due.packet) {
            Ok(Message::System(_, System::Common(Common::QuarterFrame(frame)))) => Some((
                due.at.get(),
                frame.message_type().get(),
                frame.nibble().get(),
            )),
            _ => None,
        })
        .collect()
}

/// The SysEx bytes of the messages among `sent`, one list a message.
fn messages(sent: &[Due]) -> Vec<Vec<u8>> {
    packets(&sent.iter().map(|due| due.packet).collect::<Vec<_>>())
}

fn packets(sent: &[Ump]) -> Vec<Vec<u8>> {
    let mut assembler = Assembler::with_single_message([0; 64]);
    sent.iter()
        .filter_map(|&packet| match assembler.push(packet) {
            Step::Complete(payload) => Some(payload.data().map(|byte| byte.get()).collect()),
            _ => None,
        })
        .collect()
}

/// RP-004 pp.2-3: four Quarter Frames a frame, pieces `0` to `7` over two frames beginning on a
/// frame boundary, each set two frames past the one before, and a Full Message to `7F`.
///
/// Spec: rp-004/qf#2, rp-004/qf#3, rp-004/qf#7, rp-004/qf#9, rp-004/full#2
#[test]
fn sets_go_out_on_quarter_frames() {
    let origin = time_code(Rate::Fps25, 1, 2, 3, 5);
    let mut generator = Generator::new(Group::MIN, origin);
    // To just short of the fifth frame, which would begin a third set.
    generator.play(Seconds::new(0.0), Seconds::new(0.159));
    let sent = drain(&mut generator);
    // `0x21`: 25 frames a second, hour 1.
    assert_eq!(
        messages(&sent),
        [vec![0x7F, 0x7F, 0x01, 0x01, 0x21, 2, 3, 5]]
    );
    let sent = quarters(&sent);
    assert_eq!(sent.len(), 16);
    for (i, &(at, piece, _)) in sent.iter().enumerate() {
        assert!((at - 0.01 * i as f64).abs() < 1e-9, "{i}: {at}");
        assert_eq!(usize::from(piece), i % 8);
    }
    // The frames' low nibble, piece 0: frame 5, then frame 7.
    assert_eq!((sent[0].2, sent[8].2), (5, 7));
    // The hours' high nibble, piece 7: the rate and hour bit 4.
    assert_eq!(sent[7].2, 0b0010);
}

/// RP-004 p.4: at 24, 30 drop and 30 non-drop the frame a set states is even, whatever the time
/// play started at.
///
/// Spec: rp-004/qf#10
#[test]
fn a_set_states_an_even_frame() {
    for (rate, seconds_per_frame) in [
        (Rate::Fps24, 1.0 / 24.0),
        (Rate::Fps30DropFrame, 1001.0 / 30_000.0),
        (Rate::Fps30, 1.0 / 30.0),
    ] {
        let mut generator = Generator::new(Group::MIN, time_code(rate, 0, 0, 10, 0));
        generator.play(Seconds::new(seconds_per_frame), Seconds::new(1.0));
        let sent = quarters(&drain(&mut generator));
        for set in sent.as_chunks::<8>().0 {
            assert_eq!((set[0].1, set[0].2 & 1), (0, 0), "{rate:?}");
        }
    }
}

/// RP-004 pp.2-3: in reverse the pieces go `7` to `0`, eight to a set, and a change of direction
/// changes their order.
///
/// Spec: rp-004/qf#4, rp-004/qf#5, rp-004/cue-mode#1
#[test]
fn reverse_sends_the_pieces_backwards() {
    let mut generator = Generator::new(Group::MIN, time_code(Rate::Fps25, 0, 0, 1, 0));
    generator.play(Seconds::new(0.0), Seconds::new(0.16));
    drain(&mut generator);
    generator.play(Seconds::new(0.16), Seconds::new(0.0));
    let sent = quarters(&drain(&mut generator));
    assert!(sent.len() >= 8);
    let pieces: Vec<u8> = sent.iter().map(|&(_, piece, _)| piece).collect();
    assert_eq!(pieces[..8], [7, 6, 5, 4, 3, 2, 1, 0]);
    assert!(sent.windows(2).all(|pair| pair[1].0 < pair[0].0));
    // Piece 0 falls on the boundary of the frame it states.
    let (at, _, frames) = sent[7];
    assert!((at / 0.04 - (at / 0.04).round()).abs() < 1e-9);
    assert_eq!(frames, (at / 0.04).round() as u8 % 16);
}

/// RP-004 pp.2 and 4: a stop ends the Quarter Frames and sends a NAK; a generator at rest sends
/// none.
///
/// Spec: rp-004/qf#1, rp-004/sync#1
#[test]
fn a_stop_ends_the_quarter_frames_and_says_so() {
    let mut generator = Generator::new(Group::MIN, time_code(Rate::Fps25, 0, 0, 0, 0));
    generator.play(Seconds::new(0.0), Seconds::new(0.05));
    drain(&mut generator);
    generator.stop(Seconds::new(0.05));
    let sent = drain(&mut generator);
    assert!(quarters(&sent).is_empty());
    assert_eq!(messages(&sent), [vec![0x7E, 0x7F, 0x7E, 0x00]]);
    generator.stop(Seconds::new(1.0));
    assert_eq!(drain(&mut generator), []);
    assert_eq!(generator.deadline(), None);
    assert!(generator.is_idle());
}

/// M1 pp.52-53: a wind or a locate sends a Full Message, not Quarter Frames at speed.
///
/// Spec: m1/mtc/full-message-to-locate
#[test]
fn a_locate_is_a_full_message() {
    let mut generator = Generator::new(Group::MIN, time_code(Rate::Fps30, 0, 0, 0, 0));
    generator.locate(Seconds::new(3661.0));
    let sent = drain(&mut generator);
    assert!(quarters(&sent).is_empty());
    assert_eq!(
        messages(&sent),
        [vec![0x7F, 0x7F, 0x01, 0x01, 0x61, 1, 1, 0]]
    );
    // Playing on from there says it once.
    generator.play(Seconds::new(3661.0), Seconds::new(3661.1));
    assert!(messages(&drain(&mut generator)).is_empty());
}

/// RP-004 p.5: User Bits go to `7F`, as `01 02`, eight groups and the flags.
///
/// Spec: rp-004/ub#3
#[test]
fn user_bits_are_addressed_to_all() {
    let mut generator = Generator::new(Group::MIN, time_code(Rate::Fps30, 0, 0, 0, 0));
    generator.set_user_bits(UserBits::from_bytes([0x12, 0x34, 0x56, 0x78]));
    let sent = messages(&drain(&mut generator));
    assert_eq!(sent[0][..4], [0x7F, 0x7F, 0x01, 0x02]);
    assert_eq!(sent[0].len(), 13);
}

#[test]
fn a_refused_message_goes_again_and_a_quarter_frame_does_not() {
    let mut generator = Generator::new(Group::MIN, time_code(Rate::Fps25, 0, 0, 0, 0));
    generator.play(Seconds::new(0.0), Seconds::new(0.08));
    let first = generator.poll().unwrap();
    let second = generator.poll().unwrap();
    generator.put_back(second);
    assert_eq!(generator.poll(), None);
    assert_eq!(
        generator.final_packets().collect::<Vec<_>>(),
        [second.packet]
    );
    generator.play(Seconds::new(0.08), Seconds::new(0.16));
    let sent = drain(&mut generator);
    assert_eq!(sent[0].packet, second.packet);
    assert_eq!(messages(&[vec![first], sent.clone()].concat()).len(), 1);
    // The sets begin again on a boundary, and a refused piece is gone.
    let quarter = *sent.iter().find(|due| due.at.get() >= 0.08).unwrap();
    generator.put_back(quarter);
    assert_eq!(generator.losses().refused, 2);
    assert!(
        generator
            .poll()
            .is_none_or(|next| next.packet != quarter.packet)
    );
}

/// The pieces of one set.
fn set(time: TimeCode) -> [QuarterFrame; 8] {
    time.quarter_frames().frames()
}

/// An instant `quarters` quarter frames of 30 frame code after the first.
fn instant_of_quarter(quarters: u64) -> Instant {
    Instant::from_micros(1_000_000 + quarters * 1_000_000 / 120)
}

struct FedFollower {
    follower: Follower,
    events: Vec<Event>,
}

impl FedFollower {
    fn new() -> Self {
        Self {
            follower: Follower::new(),
            events: Vec::new(),
        }
    }

    /// The set `number` of a source that began at frame `from`.
    fn feed_set(&mut self, from: u64, number: u64) {
        let time = TimeCode::from_frame_count(from + 2 * number, Rate::Fps30);
        for (piece, frame) in set(time).into_iter().enumerate() {
            let quarter = 8 * number + piece as u64;
            self.follower.receive_quarter_frame(
                frame,
                instant_of_quarter(quarter),
                &mut self.events,
            );
        }
    }

    fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }
}

/// The frames of 01:37:52:16 at 30 non-drop, the example of RP-004 p.4.
fn example() -> u64 {
    time_code(Rate::Fps30, 1, 37, 52, 16).frame_count()
}

/// RP-004 pp.3-4: no time without a whole set of eight, and the set that starts it is read two
/// frames on, to a quarter frame.
///
/// Spec: rp-004/qf#8, rp-004/qf#11, rp-004/qf#12, rp-004/qf#15
#[test]
fn a_time_is_read_to_a_quarter_frame() {
    let mut fed = FedFollower::new();
    fed.feed_set(example(), 0);
    assert_eq!(fed.take(), []);
    assert_eq!(fed.follower.time(), None);
    fed.feed_set(example(), 1);
    let [
        Event::Started { time, .. },
        Event::Reading {
            time: read, speed, ..
        },
    ] = fed.take()[..]
    else {
        panic!("two sets start it");
    };
    assert_eq!(time, read);
    // The second set states frame 18; its last piece is seven quarter frames later.
    assert!((time.frames - (example() as f64 + 2.0 + 1.75)).abs() < 1e-3);
    assert!((speed - 1.0).abs() < 0.01);
    fed.feed_set(example(), 2);
    let Some(&Event::Reading { time, locked, .. }) = fed.events.last() else {
        panic!("it reads on");
    };
    assert!(locked);
    assert!((time.frames - (example() as f64 + 4.0 + 1.75)).abs() < 1e-3);
}

/// RP-004 p.3: every set is checked against what runs; one that says otherwise moves nothing
/// alone, and two that agree move it.
///
/// Spec: rp-004/qf#14
#[test]
fn a_move_takes_two_sets() {
    let mut fed = FedFollower::new();
    fed.feed_set(example(), 0);
    fed.feed_set(example(), 1);
    fed.feed_set(example() + 900, 2);
    let time = fed.follower.time().unwrap();
    assert!(time.frame_count() < example() + 10);
    fed.feed_set(example() + 900, 3);
    assert!(fed.follower.time().unwrap().frame_count() > example() + 900);
    assert!(
        fed.take()
            .iter()
            .any(|event| matches!(event, Event::Started { .. }))
    );
}

/// RP-004 p.5: a Full Message's time takes effect at the first Quarter Frame after it.
///
/// Spec: rp-004/full#1
#[test]
fn a_full_message_waits_for_a_quarter_frame() {
    let mut fed = FedFollower::new();
    let time = TimeCode::from_frame_count(example(), Rate::Fps30);
    fed.follower
        .receive_full_message(time, instant_of_quarter(0), &mut fed.events);
    let cued = Moment {
        rate: Rate::Fps30,
        frames: example() as f64,
    };
    assert_eq!(fed.take(), [Event::Cued { time: cued }]);
    assert_eq!(fed.follower.deadline(), None);
    let first = set(time)[0];
    fed.follower
        .receive_quarter_frame(first, instant_of_quarter(1), &mut fed.events);
    assert_eq!(
        fed.take(),
        [Event::Started {
            at: instant_of_quarter(1),
            time: cued
        }]
    );
}

/// RP-004 p.3: pieces in descending order are time running backwards.
///
/// Spec: rp-004/qf#13
#[test]
fn descending_pieces_are_reverse() {
    let mut fed = FedFollower::new();
    fed.feed_set(example(), 0);
    fed.feed_set(example(), 1);
    fed.take();
    let mut quarter = 16;
    for number in (0..2u64).rev() {
        let time = TimeCode::from_frame_count(example() + 2 * number, Rate::Fps30);
        for frame in set(time).into_iter().rev() {
            fed.follower
                .receive_quarter_frame(frame, instant_of_quarter(quarter), &mut fed.events);
            quarter += 1;
        }
    }
    assert_eq!(fed.follower.direction(), Direction::Reverse);
    let events = fed.take();
    assert!(matches!(events[0], Event::Stopped { .. }), "{events:?}");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Located { .. }))
    );
}

/// RP-004 p.3: a NAK says that the tape has come to a stop.
///
/// Spec: rp-004/sync#2
#[test]
fn a_nak_stops_a_running_source() {
    let mut fed = FedFollower::new();
    fed.feed_set(example(), 0);
    fed.feed_set(example(), 1);
    fed.take();
    let nak = Handshake {
        flag: HandshakeFlag::Nak,
        packet: U7::MIN,
    };
    fed.follower
        .receive_handshake(nak, instant_of_quarter(16), &mut fed.events);
    assert!(matches!(fed.take()[..], [Event::Stopped { .. }]));
    assert_eq!(fed.follower.deadline(), None);
}

#[test]
fn two_sets_that_stay_stop_it() {
    let mut fed = FedFollower::new();
    fed.feed_set(example(), 0);
    fed.feed_set(example(), 1);
    fed.feed_set(example() - 2, 2);
    fed.feed_set(example() - 4, 3);
    let stopped = fed
        .take()
        .into_iter()
        .find_map(|event| match event {
            Event::Stopped { time, .. } => time,
            _ => None,
        })
        .expect("it stands");
    assert_eq!(stopped.frames, example() as f64 + 2.0);
}

#[test]
fn silence_loses_a_running_source() {
    let mut fed = FedFollower::new();
    fed.feed_set(example(), 0);
    fed.feed_set(example(), 1);
    fed.take();
    // Four periods of 8.3 ms are under the 50 ms floor.
    let deadline = fed.follower.deadline().unwrap();
    assert_eq!(
        deadline,
        instant_of_quarter(15) + std::time::Duration::from_millis(50)
    );
    fed.follower.on_timeout(
        instant_of_quarter(15) + std::time::Duration::from_millis(49),
        &mut fed.events,
    );
    assert_eq!(fed.take(), []);
    fed.follower.on_timeout(deadline, &mut fed.events);
    assert_eq!(fed.take(), [Event::Lost { at: deadline }]);
}

/// A source known to be gone is given up at once, and at the end of its silence when that came
/// first: the 50 ms floor of this follower.
#[test]
fn a_source_marked_lost_is_given_up_at_once() {
    let last = instant_of_quarter(15);
    for (after, lost) in [(10, 10), (80, 50)] {
        let mut fed = FedFollower::new();
        fed.feed_set(example(), 0);
        fed.feed_set(example(), 1);
        fed.take();
        let millis = std::time::Duration::from_millis;
        fed.follower
            .mark_lost(last + millis(after), &mut fed.events);
        assert_eq!(
            fed.take(),
            [Event::Lost {
                at: last + millis(lost)
            }]
        );
        assert_eq!(fed.follower.deadline(), None);
        fed.follower.mark_lost(last + millis(90), &mut fed.events);
        assert_eq!(fed.take(), []);
    }

    // One set does not yet say that the source runs, so nothing is lost.
    let mut fed = FedFollower::new();
    fed.feed_set(example(), 0);
    fed.follower
        .mark_lost(instant_of_quarter(8), &mut fed.events);
    assert_eq!(fed.take(), []);
}

#[test]
fn a_late_arrival_does_not_move_the_speed() {
    let mut fed = FedFollower::new();
    let from = example();
    for number in 0..6 {
        let time = TimeCode::from_frame_count(from + 2 * number, Rate::Fps30);
        for (piece, frame) in set(time).into_iter().enumerate() {
            let quarter = 8 * number + piece as u64;
            // One piece, near the end, comes three quarter frames late.
            let late = if quarter == 44 { 3 } else { 0 };
            fed.follower.receive_quarter_frame(
                frame,
                instant_of_quarter(quarter + late),
                &mut fed.events,
            );
        }
    }
    let Some(&Event::Reading { speed, .. }) = fed.events.last() else {
        panic!("it reads");
    };
    assert!((speed - 1.0).abs() < 0.001, "{speed}");
}

#[test]
fn a_place_is_counted_the_nearer_way_round_midnight() {
    let origin = Labels {
        hours: 0,
        minutes: 0,
        seconds: 0,
        frames: 0,
    };
    let before = Moment::wrapping(Rate::Fps25, -25.0);
    assert_eq!(before.seconds_since(origin).get(), -1.0);
    assert_eq!(before.time_code().labels().hours, 23);
}

/// RP-013 p.8: a position is frames and hundredths; made from a time it is rounded to the nearest
/// and wraps at midnight either way.
#[test]
fn a_position_is_rounded_and_wraps_at_midnight() {
    let origin = Labels {
        hours: 23,
        minutes: 59,
        seconds: 59,
        frames: 0,
    };
    let after = Moment::from_seconds(
        Seconds::new(1.0 + 0.5 / 25.0 + 0.000_1),
        origin,
        Rate::Fps25,
    );
    let position = after.position();
    assert_eq!(
        position.label.time_code().labels(),
        time_code(Rate::Fps25, 0, 0, 0, 0).labels()
    );
    assert_eq!(position.subframes.get(), 50);
    assert!((Moment::from(position).frames - 0.5).abs() < 1e-9);
}

/// A source read one piece at a time, with the spacing of its Quarter Frames in seconds.
struct Cable {
    follower: Follower,
    time: f64,
    period: f64,
}

impl Cable {
    fn new(period: f64) -> Self {
        Self {
            follower: Follower::new(),
            time: 1.0,
            period,
        }
    }

    fn piece(&mut self, frame: QuarterFrame) -> Vec<Event> {
        let mut events = Vec::new();
        self.follower
            .receive_quarter_frame(frame, instant(self.time), &mut events);
        self.time += self.period;
        events
    }

    /// The sets whose labels are the frame counts in `counts`.
    fn sets(&mut self, rate: Rate, counts: impl IntoIterator<Item = u64>) -> Vec<Event> {
        counts
            .into_iter()
            .flat_map(|count| set(TimeCode::from_frame_count(count, rate)))
            .flat_map(|frame| self.piece(frame))
            .collect()
    }
}

fn instant(seconds: f64) -> Instant {
    Instant::from_micros((seconds * 1e6).round() as u64)
}

/// The frames and the speed of every reading among `events`.
fn readings(events: &[Event]) -> Vec<(f64, f64)> {
    events
        .iter()
        .filter_map(|event| match *event {
            Event::Reading { time, speed, .. } => Some((time.frames, speed)),
            _ => None,
        })
        .collect()
}

fn started(events: &[Event]) -> Vec<f64> {
    events
        .iter()
        .filter_map(|event| match *event {
            Event::Started { time, .. } => Some(time.frames),
            _ => None,
        })
        .collect()
}

/// RP-004 p.4: from VITC a set may be one frame past the last, or none. A source at three
/// quarters of speed goes 2, 1, 2, 2, 0, 2, and is read at the mean of its labels.
#[test]
fn vitc_steps_read_as_their_mean_advance() {
    // The frames come at the rate's spacing; it is the labels that fall behind.
    let mut cable = Cable::new(1.0 / 120.0);
    let mut label = 1000;
    let counts: Vec<u64> = [2, 1, 2, 2, 0, 2]
        .into_iter()
        .cycle()
        .take(96)
        .map(|step| {
            let now = label;
            label += step;
            now
        })
        .collect();
    let events = cable.sets(Rate::Fps30, counts);
    assert_eq!(started(&events).len(), 1);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Stopped { .. })),
        "{events:?}"
    );
    // The labels less a line of 1.5 frames a set are 0, ½, 0, ½, 1, −½: a quarter frame ahead
    // on average, which is where the source is read, to a hundredth of a frame.
    let all = readings(&events);
    for (number, &(frames, speed)) in all.iter().enumerate().skip(all.len() - 48) {
        // The first reading is the sixteenth piece's.
        let piece = number + 15;
        let expected = 1000.25 + 0.75 * piece as f64 / 4.0;
        assert!((frames - expected).abs() < 0.01, "{piece}: {frames}");
        assert!((speed - 0.75).abs() < 0.001, "{speed}");
    }
    assert_eq!(cable.follower.counts().discarded_sets.total(), 0);
}

/// Type 3 labels at 29.97, as some send them: the speed reads 1000/1001, and the time is the
/// labels'.
#[test]
fn non_drop_labels_at_29_97_read_a_thousandth_slow() {
    let mut cable = Cable::new(1001.0 / 120_000.0);
    let events = cable.sets(Rate::Fps30, (0..60).map(|n| 300 + 2 * n));
    let (frames, speed) = *readings(&events).last().unwrap();
    assert!((speed - 1000.0 / 1001.0).abs() < 1e-4, "{speed}");
    assert!((frames - (300.0 + 118.0 + 1.75)).abs() < 6e-4, "{frames}");
}

/// A drop-frame day has 2 589 408 frames: the set after `23:59:59:28` states `00:00:00:00`
/// and runs on.
#[test]
fn a_drop_frame_source_runs_on_past_midnight() {
    let day = 2_589_408;
    let rate = Rate::Fps30DropFrame;
    let mut cable = Cable::new(1001.0 / 120_000.0);
    let events = cable.sets(rate, [day - 4, day - 2, 0, 2]);
    assert_eq!(started(&events).len(), 1);
    assert_eq!(events.len(), readings(&events).len() + 1);
    let (frames, _) = *readings(&events).last().unwrap();
    assert!((frames - 3.75).abs() < 1e-3, "{frames}");

    // Against an origin of midnight a time is taken the nearer way round the day.
    let midnight = Labels {
        hours: 0,
        minutes: 0,
        seconds: 0,
        frames: 0,
    };
    for (frames, from_origin) in [
        (day as f64 - 0.25, -0.25),
        ((day / 2) as f64 + 5.75, -((day / 2) as f64) + 5.75),
    ] {
        let time = Moment { rate, frames };
        let seconds = time.seconds_since(midnight).get();
        assert!((seconds - from_origin * 1001.0 / 30_000.0).abs() < 1e-9);
    }
}

/// Quarter Frames of 29.97 frames a second, 400.4 frames of 48 kHz apart, each stamped on the
/// first frame at or after its time: a stamp is up to `late` behind.
///
/// A least-squares line through `n` such stamps has its slope out by at most `late` times the
/// sum of the slope's positive weights, `(i - (n+1)/2) / (n(n^2-1)/12)`, and its place at the
/// last out by at most `late` times the sum of the place's, `(6i - 2(n+1)) / (n(n+1))`.
#[test]
fn jittered_stamps_give_the_speed_and_place_of_a_fitted_line() {
    let period = 1001.0 / 120_000.0;
    let late = 1.0 / 48_000.0 + 1e-6;
    let stamp = |time: f64| (time * 48_000.0).ceil() / 48_000.0;
    let rate = Rate::Fps30DropFrame;
    // Starts at each fifth of a frame: the stamps' pattern repeats every five pieces.
    for start in 0..5 {
        let start = 1.0 + f64::from(start) / 240_000.0;
        let mut follower = Follower::new();
        let mut events = Vec::new();
        let cue = TimeCode::from_frame_count(0, rate);
        follower.receive_full_message(cue, instant(0.5), &mut events);
        let frames = (0..2).flat_map(|n| set(TimeCode::from_frame_count(2 * n, rate)));
        for (i, frame) in frames.enumerate() {
            let time = start + i as f64 * period;
            events.clear();
            follower.receive_quarter_frame(frame, instant(stamp(time)), &mut events);
            if i == 0 {
                continue;
            }
            let &[
                Event::Reading {
                    time: read, speed, ..
                },
            ] = &events[..]
            else {
                panic!("piece {i}: {events:?}");
            };
            let n = i + 1;
            let count = n as f64;
            let positive = |weight: &dyn Fn(f64) -> f64| {
                (1..=n).map(|i| weight(i as f64).max(0.0)).sum::<f64>()
            };
            let slope =
                positive(&|i| (i - (count + 1.0) / 2.0) / (count * (count * count - 1.0) / 12.0));
            let place = positive(&|i| (6.0 * i - 2.0 * (count + 1.0)) / (count * (count + 1.0)));
            // An instant is whole microseconds: half of one is left in the stamp.
            assert!(
                (1.0 / speed - 1.0).abs() * period <= slope * late,
                "piece {n}: speed {speed}"
            );
            let truth = i as f64 + (stamp(time) - stamp(start) + stamp(start) - time) / period;
            assert!(
                ((read.frames * 4.0 - truth) * period).abs() <= place * late,
                "piece {n}: {} for {truth}",
                read.frames * 4.0
            );
        }
    }
}

/// A Full Message names an odd frame, so the sets begin on the next: piece 0 states which.
#[test]
fn a_set_may_begin_on_a_frame_after_the_one_cued() {
    let mut fed = FedFollower::new();
    let cued = TimeCode::from_frame_count(example() + 1, Rate::Fps30);
    fed.follower
        .receive_full_message(cued, instant_of_quarter(0), &mut fed.events);
    fed.take();
    let first = TimeCode::from_frame_count(example() + 2, Rate::Fps30);
    fed.follower
        .receive_quarter_frame(set(first)[0], instant_of_quarter(5), &mut fed.events);
    let [Event::Started { time, .. }] = fed.take()[..] else {
        panic!("time runs");
    };
    assert_eq!(time.frames, (example() + 2) as f64);
}

/// An input stalls for one period: the pieces after it are all late alike, and the line moves to
/// them instead of bending.
#[test]
fn a_stall_moves_the_line_and_not_the_speed() {
    let mut cable = Cable::new(0.01);
    cable.sets(Rate::Fps25, [100, 102, 104, 106]);
    cable.time += 0.01;
    let events = cable.sets(Rate::Fps25, [108, 110]);
    let (frames, speed) = *readings(&events).last().unwrap();
    assert!((speed - 1.0).abs() < 1e-6, "{speed}");
    assert!((frames - 111.75).abs() < 1e-5, "{frames}");
    assert_eq!(cable.follower.counts().late_pieces, 3);
}

/// A piece that does not arrive is counted, and its set with it.
#[test]
fn a_missing_piece_is_counted_as_lost() {
    let mut cable = Cable::new(0.01);
    cable.sets(Rate::Fps25, [100, 102]);
    for (number, frame) in set(TimeCode::from_frame_count(104, Rate::Fps25))
        .into_iter()
        .enumerate()
    {
        if number == 3 {
            cable.time += 0.01;
        } else {
            cable.piece(frame);
        }
    }
    let counts = cable.follower.counts();
    assert_eq!(
        (counts.missed_pieces.lost, counts.discarded_sets.lost),
        (1, 1)
    );
}

#[test]
fn it_runs_from_its_start_until_it_stops_or_is_lost() {
    let mut fed = FedFollower::new();
    fed.feed_set(example(), 0);
    assert!(!fed.follower.is_running());
    fed.feed_set(example(), 1);
    assert!(fed.follower.is_running());
    let deadline = fed.follower.deadline().unwrap();
    fed.follower.on_timeout(deadline, &mut fed.events);
    assert!(!fed.follower.is_running());

    // Two sets with no advance: it stands.
    let mut fed = FedFollower::new();
    fed.feed_set(example(), 0);
    fed.feed_set(example(), 1);
    fed.feed_set(example() - 2, 2);
    fed.feed_set(example() - 4, 3);
    assert!(!fed.follower.is_running());
}
