//! The receiver allocates when it is built and never after.

use assert_no_alloc::assert_no_alloc;
use core::num::NonZeroUsize;

use tutti_mpe::receiver::Receiver;
use tutti_ump::Group;
use tutti_ump::midi2::Attribute;
use tutti_units::Losses;

use crate::support::{Mpe, channel, control_change, key, pitch_bend, pressure};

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
