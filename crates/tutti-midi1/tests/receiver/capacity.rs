//! A full receiver.

use core::num::NonZeroUsize;

use tutti_midi1::receiver::Event;
use tutti_units::Losses;

use super::*;

fn room_for_two() -> Config {
    Config::new(NonZeroUsize::new(2).unwrap())
}

/// The oldest released note gives way first, and is no loss; then the oldest note, which is
/// told to stop and counted.
#[test]
fn a_full_receiver_gives_up_a_released_note_then_the_oldest() {
    let mut rig = Rig::new(room_for_two());
    rig.note_on(0, 60);
    rig.note_on(0, 61);
    rig.note_off(0, 61);
    assert_eq!(rig.note_on(0, 62), [start(3, 0, 62)]);
    assert_eq!(rig.receiver.losses(), Losses::ZERO);
    assert_eq!(rig.note_on(0, 63), [Event::Stop(1), start(4, 0, 63)]);
    assert_eq!(rig.receiver.losses(), Losses::evicted(1));
    assert_eq!(rig.note_off(0, 60), [], "its key is forgotten");
}

/// A key with no sound that gives way is counted and has nothing to stop.
#[test]
fn a_key_with_no_sound_is_given_up_without_a_stop() {
    let mut rig = Rig::new(room_for_two());
    rig.control_change(0, 126, 1);
    rig.note_on(0, 60);
    rig.note_on(0, 61);
    let events = rig.note_on(0, 62);
    assert!(
        matches!(events[..], [Event::Retarget { from: 2, .. }]),
        "{events:?}"
    );
    assert_eq!(rig.receiver.losses(), Losses::evicted(1));
    let down: Vec<u32> = rig.receiver.keys_down(channel(0)).map(|k| k.id).collect();
    assert_eq!(down, [2, 3]);
}

/// No call reports more than [`Config::max_events`]: with room for one note or sixteen, the
/// longest calls are a release of every note and a strike that stops one note to start another.
#[test]
fn no_call_reports_more_than_max_events() {
    for notes in [1, 16] {
        let mut rig = Rig::new(Config::new(NonZeroUsize::new(usize::from(notes)).unwrap()));
        let max = rig.receiver.config().max_events();
        for number in 0..notes {
            rig.note_on(0, number);
        }
        let lifted = rig.control_change(0, 123, 0);
        assert_eq!(lifted.len(), usize::from(notes));
        assert!(lifted.len() <= max, "{} of {max}", lifted.len());
        for number in 0..notes {
            rig.note_on(0, number);
        }
        let evicting = rig.note_on(0, 100);
        assert_eq!(evicting.len(), 2);
        assert!(evicting.len() <= max, "{} of {max}", evicting.len());
    }
}

/// A faded or taken-over sound that is never ended is forgotten once there are more than
/// [`Config::notes`] of them: All Sound Off no longer names it, so it is counted. One the
/// caller ends makes room and is no loss.
#[test]
fn a_forgotten_faded_or_taken_over_sound_is_counted() {
    let mut rig = Rig::new(room_for_two());
    for (id, number) in (1..).zip(60..63) {
        rig.note_on(0, number);
        rig.note_off(0, number);
        rig.receiver.stop_fading(id);
    }
    assert_eq!(rig.receiver.losses(), Losses::evicted(1));
    assert_eq!(
        rig.control_change(0, 120, 0),
        [Event::Stop(2), Event::Stop(3)]
    );

    // A Mono takeover leaves the sound of the note it took over, its key up.
    let mut rig = Rig::new(Config {
        notes: NonZeroUsize::new(2).unwrap(),
        ..MONO
    });
    for number in 60..63 {
        rig.note_on(0, number);
        rig.note_off(0, number);
    }
    assert_eq!(rig.receiver.losses(), Losses::ZERO);
    rig.note_on(0, 63);
    assert_eq!(rig.receiver.losses(), Losses::evicted(1));
}
