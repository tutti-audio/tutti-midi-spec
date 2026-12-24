//! The receiver allocates when it is built and never after.

use assert_no_alloc::assert_no_alloc;
use core::num::NonZeroUsize;

use tutti_mpe::receiver::Receiver;
use tutti_ump::Group;
use tutti_ump::midi2::Attribute;
use tutti_units::Losses;

use crate::support::{Mpe, channel, configure, control_change, key, pitch_bend, pressure, start};

/// Turning every voice off, resetting and chasing a full receiver allocate nothing either, and
/// the longest call, a zone's reset of 16 channels over its notes, stays within
/// [`Receiver::max_events`].
#[test]
fn the_longest_calls_stay_within_max_events() {
    let capacity = NonZeroUsize::new(4).unwrap();
    let mut receiver: Mpe = Receiver::new(Group::MIN, capacity);
    let max = Mpe::max_events(capacity);
    configure(&mut receiver, 1, 15);
    for id in 0..4 {
        start(&mut receiver, 2 + id, 60, u32::from(id));
    }
    let mut packets = 0;
    assert_no_alloc(|| {
        receiver.chase(|_| packets += 1);
        assert_eq!(receiver.turn_voices_off().len(), 4);
        let events = receiver.set_layout(None).len();
        assert_eq!(events, 4 + 16, "each note stopped and each channel reset");
        assert!(events <= max, "{max}");
        receiver.reset_controls();
        receiver.forget_notes();
    });
    configure(&mut receiver, 1, 15);
    for id in 0..4 {
        start(&mut receiver, 2 + id, 60, u32::from(id));
    }
    assert_no_alloc(|| {
        assert_eq!(receiver.system_reset().len(), 4 + 16);
    });
}

/// A copy keeps the zones and notes and has the original's room.
#[test]
fn a_copy_allocates_nothing_after_it_is_made() {
    let mut receiver: Mpe = Receiver::new(Group::MIN, NonZeroUsize::new(4).unwrap());
    configure(&mut receiver, 1, 15);
    start(&mut receiver, 2, 60, 1);
    let mut copy = receiver.clone();
    assert_eq!(copy.expression(1), receiver.expression(1));
    assert_no_alloc(|| {
        for id in 2..5 {
            copy.start(
                channel(id),
                key(60),
                Attribute::NoAttributeData,
                u32::from(id),
            );
        }
        assert_eq!(copy.set_layout(None).len(), 4 + 16);
    });
}

#[test]
fn a_full_receiver_allocates_nothing() {
    let mut receiver: Mpe = Receiver::new(Group::MIN, NonZeroUsize::new(4).unwrap());
    assert_no_alloc(|| {
        for members in [15, 3, 15] {
            for message in [
                control_change(101, 0),
                control_change(100, 6),
                control_change(6, members),
            ] {
                if let Some(voice) = receiver.translate(channel(1), message) {
                    receiver.receive(channel(1), voice);
                }
            }
            for id in 0..6 {
                receiver.start(channel(2), key(60), Attribute::NoAttributeData, id);
            }
            for message in [
                pitch_bend(0x3FFF),
                pressure(64),
                control_change(74, 100),
                control_change(121, 0),
                control_change(123, 0),
            ] {
                if let Some(voice) = receiver.translate(channel(1), message) {
                    assert!(receiver.receive(channel(1), voice).scope.is_some());
                }
            }
        }
    });
    // It was full: notes that had had no Note Off were dropped.
    assert_ne!(receiver.losses(), Losses::ZERO);
}
