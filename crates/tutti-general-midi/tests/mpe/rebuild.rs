//! A receiver rebuilt part way through a stream, from the chase of the one that read it and its
//! [parser state](tutti_general_midi::mpe::Receiver::parser_state), reads the rest of the
//! stream as that one does; and a record taken from a receiver brings it back.
//!
//! The rebuilt receiver is one that has read something else, then `reset` and `clear_tunings`.

use tutti_midi1::channel_voice::Message as Midi1;
use tutti_midi1::control_change::ControllerNumber;

use crate::replay::{Random, Step, assert_same, play, step};
use crate::support::*;

/// One thing of a stream: a step, or one MIDI 1.0 message, a half of a sequence among them.
#[derive(Debug)]
enum Read {
    Step(Step),
    Midi1(u8, Midi1),
}

/// What a MIDI 1.0 stream leaves waiting, which no chase writes: the Bank Select of the next
/// Program Change, the parameter Data Entry goes to, the first byte of a Data Entry and the
/// High Resolution Velocity Prefix. Among them the halves of an MPE Configuration Message and
/// of a Pitch Bend Sensitivity.
fn waiting(random: &mut Random) -> Read {
    let on = random.pick(&[0, 0, 1, 2, 15]);
    let value = random.pick(&[0, 3, 5, 7, 24, 48]);
    let number = random.pick(&[0, 6, 6, 32, 38, 88, 98, 99, 100, 100, 101, 101]);
    let value = match number {
        0 => random.pick(&[0x78, 0x79]),
        100 => random.pick(&[0, 6, 127]),
        101 => random.pick(&[0, 0, 127]),
        _ => value,
    };
    Read::Midi1(on, control_change(number, value))
}

fn read(random: &mut Random) -> Read {
    match random.below(3) {
        0 => waiting(random),
        _ => Read::Step(step(random)),
    }
}

fn apply(rig: &mut Rig, read: &Read) {
    match read {
        Read::Step(step) => play(rig, step),
        Read::Midi1(on, message) => {
            rig.send(*on, *message);
        }
    }
}

/// `used`, emptied, then fed `source`'s chase and parser state.
fn rebuild(mut used: Rig, source: &Rig) -> Rig {
    used.receiver.reset();
    used.receiver.clear_tunings();
    source.feed_chase(&mut used);
    used.receiver
        .restore_parser_state(&source.receiver.parser_state());
    used
}

#[test]
fn a_rebuilt_receiver_reads_on_as_the_one_that_read_the_stream() {
    for seed in 0..300u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut history = Rig::new(config());
        let mut used = Rig::new(config());
        for _ in 0..30 {
            apply(&mut used, &read(&mut random));
        }
        let steps: Vec<Read> = (0..random.below(40)).map(|_| read(&mut random)).collect();
        for step in &steps {
            apply(&mut history, step);
        }
        let mut rebuilt = rebuild(used, &history);
        let rest: Vec<Read> = (0..random.below(20)).map(|_| read(&mut random)).collect();
        for step in &rest {
            apply(&mut history, step);
            apply(&mut rebuilt, step);
        }
        let case = format!("seed {seed}: {steps:?} then {rest:?}");
        assert_same(&mut rebuilt, &mut history, &case);
    }
}

/// An MPE Configuration Message half sent at the point of the rebuild takes effect with its
/// other half.
#[test]
fn a_configuration_half_sent_is_read_on() {
    let mut history = Rig::new(config());
    history.send(0, control_change(101, 0));
    history.send(0, control_change(100, 6));
    let mut rebuilt = rebuild(Rig::new(config()), &history);
    for rig in [&mut history, &mut rebuilt] {
        rig.send(0, control_change(6, 7));
        let members = rig.receiver.layout().map(|zones| zones.zones().count());
        assert_eq!(members, Some(1));
    }
    assert_eq!(rebuilt.receiver.layout(), history.receiver.layout());
}

/// What a controller number was last sent, which an instrument reads by number, has the reach
/// of its message: sent to a Manager Channel, every Channel of the zone was sent it; sent to a
/// Member Channel, that one only.
#[test]
fn a_number_sent_to_a_manager_channel_is_told_to_the_zone() {
    let mut rig = Rig::lower_zone(3);
    for number in [0, 32, 99, 98, 6, 38, 88, 96, 97] {
        rig.send(0, control_change(number, number / 2 + 1));
    }
    rig.send(2, control_change(6, 100));
    let told = |rig: &Rig, on, number| {
        let number = ControllerNumber::new(number).unwrap();
        rig.state(on)
            .last_received(number)
            .map(|value| value.to_u7().get())
    };
    for number in [0, 32, 99, 98, 38, 88, 96, 97] {
        for on in 0..4 {
            assert_eq!(
                told(&rig, on, number),
                Some(number / 2 + 1),
                "{number} {on}"
            );
        }
        assert_eq!(told(&rig, 4, number), None, "{number}");
    }
    assert_eq!(told(&rig, 1, 6), Some(4));
    assert_eq!(told(&rig, 2, 6), Some(100));
}

/// A record taken from a receiver brings it back to the zones and the values it had.
#[test]
fn a_restored_record_returns_the_zones_and_their_values() {
    let mut rig = Rig::lower_zone(5);
    rig.send(0, control_change(7, 40));
    rig.send(2, bend(0x3000));
    let record = rig.receiver.checkpoint();
    let mut before = Rig::lower_zone(5);
    before.send(0, control_change(7, 40));
    before.send(2, bend(0x3000));
    rig.configure(15, 9);
    rig.send(0, control_change(7, 90));
    rig.receiver.restore(&record).unwrap();
    assert_same(&mut rig, &mut before, "restored");
}
