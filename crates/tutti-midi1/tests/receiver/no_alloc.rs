//! Nothing allocates after `new`, on the receiver or on its clone.

use core::num::NonZeroUsize;

use assert_no_alloc::assert_no_alloc;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::receiver::Receiver;
use tutti_units::Losses;

use super::*;

/// Every entry point, past capacity: notes, pedals, modes, returns and ends. A linear
/// congruential generator with a fixed seed picks them.
fn play(receiver: &mut Receiver<u32>) -> usize {
    let mut seed = 0x2545_F491_u64;
    let mut random = |below: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    let controllers = [64, 66, 65, 68, 84, 120, 121, 123, 126, 127];
    let max = receiver.config().max_events();
    let mut events = 0;
    let mut add = |count: usize| {
        assert!(count <= max, "{count} events of at most {max}");
        events += count;
    };
    for id in 0..20_000_u32 {
        let on = channel(random(2) as u8);
        let number = key(60 + random(8) as u8);
        match random(16) {
            0..=6 => add(receiver.note_on(on, number, VELOCITY, id).events.len()),
            7..=11 => add(receiver.note_off(on, number, VELOCITY, last).events.len()),
            12 | 13 => {
                let number = controllers[random(controllers.len() as u64) as usize];
                let controller = ControllerNumber::new(number).unwrap();
                let value = U7::new(if number == 126 { 1 } else { random(128) as u8 }).unwrap();
                add(receiver.control_change(on, controller, value).len());
            }
            14 => receiver.release(id.saturating_sub(random(16) as u32)),
            _ => receiver.end(id.saturating_sub(random(16) as u32)),
        }
        add(receiver.recapture(on).len());
        let _: Option<(u32, MidiChannel, _)> = receiver.sounding_notes().next();
    }
    receiver.forget_notes();
    receiver.reset();
    events
}

#[test]
fn no_message_allocates() {
    let config = Config::new(NonZeroUsize::new(12).unwrap());
    let mut receiver = Receiver::<u32>::new(config);
    let mut copy = receiver.clone();
    let (events, copied) = assert_no_alloc(|| (play(&mut receiver), play(&mut copy)));
    assert!(events > 1_000, "the stream does something: {events}");
    assert_eq!(copied, events);
    assert_ne!(receiver.losses(), Losses::ZERO, "and fills the receiver");
}
