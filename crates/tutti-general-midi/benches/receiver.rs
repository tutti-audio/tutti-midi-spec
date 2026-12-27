//! What General MIDI's layer costs over the universal receiver, on a device in a plain mode of
//! its own and on one in General MIDI: a Control Change, a note on and off, and a paced chase
//! with nothing to say.

use core::num::NonZeroUsize;
use core::ops::ControlFlow;
use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use tutti_general_midi::receiver::{ChaseCursor, Config, InitializedMode, Modes, Receiver};
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::receiver::PedalsAndModes;
use tutti_ump::Group;
use tutti_ump::midi2::{ChannelVoice, ControlValue, Velocity};
use tutti_units::Semitones;
use tutti_universal_sysex::receiver as universal_receiver;
use tutti_universal_sysex::tuning::Capacity;

fn config() -> Config {
    Config::new(
        NonZeroUsize::new(64).unwrap(),
        Semitones::new(48.0),
        Capacity::DEFAULT,
    )
}

fn control_change(value: u32) -> ChannelVoice {
    let volume = ControllerNumber::CHANNEL_VOLUME;
    ChannelVoice::control_change(volume, ControlValue::new(value))
}

fn receivers(c: &mut Criterion) {
    let plain = config().with_modes(Modes::Own(InitializedMode::PLAIN, PedalsAndModes::Apply));
    let mut universal = universal_receiver::Receiver::<u32>::new(
        Group::MIN,
        Receiver::<u32>::new(Group::MIN, plain)
            .universal_receiver()
            .config(),
    );
    let mut devices = [
        ("plain", Receiver::<u32>::new(Group::MIN, plain)),
        ("general_midi", Receiver::<u32>::new(Group::MIN, config())),
    ];
    let channel = MidiChannel::MIN;
    let key = NoteNumber::new(60).unwrap();
    let on = ChannelVoice::note_on(key, Velocity::CENTER);
    let off = ChannelVoice::note_off(key, Velocity::CENTER);

    let mut group = c.benchmark_group("control_change");
    let mut value = 0;
    group.bench_function("universal", |b| {
        b.iter(|| {
            value ^= 1 << 25;
            universal.receive(channel, black_box(control_change(value)), 1, |_| None);
            while black_box(universal.next_event()).is_some() {}
        });
    });
    for (name, receiver) in &mut devices {
        group.bench_function(*name, |b| {
            b.iter(|| {
                value ^= 1 << 25;
                receiver.receive(channel, black_box(control_change(value)), 1, |_| None);
                while black_box(receiver.next_event()).is_some() {}
            });
        });
    }
    group.finish();

    let mut group = c.benchmark_group("note_on_and_off");
    let mut id = 0_u32;
    group.bench_function("universal", |b| {
        b.iter(|| {
            id = id.wrapping_add(1);
            for message in [on, off] {
                universal.receive(channel, black_box(message), id, |_| None);
                while black_box(universal.next_event()).is_some() {}
            }
            universal.end(id);
        });
    });
    for (name, receiver) in &mut devices {
        group.bench_function(*name, |b| {
            b.iter(|| {
                id = id.wrapping_add(1);
                for message in [on, off] {
                    receiver.receive(channel, black_box(message), id, |_| None);
                    while black_box(receiver.next_event()).is_some() {}
                }
                receiver.end(id);
            });
        });
    }
    group.finish();

    let mut group = c.benchmark_group("chase_with_nothing_to_say");
    let mut told = universal.checkpoint();
    group.bench_function("universal", |b| {
        b.iter(|| {
            let mut cursor = universal_receiver::ChaseCursor::default();
            let done = universal.chase_paced(&mut told, &mut cursor, |_| ControlFlow::Break(()));
            black_box(done.unwrap())
        });
    });
    for (name, receiver) in &mut devices {
        let mut told = receiver.checkpoint();
        group.bench_function(*name, |b| {
            b.iter(|| {
                let mut cursor = ChaseCursor::default();
                let done = receiver.chase_paced(&mut told, &mut cursor, |_| ControlFlow::Break(()));
                let done = done.unwrap();
                assert!(done.is_continue());
                black_box(done)
            });
        });
    }
    // On the same state: what General MIDI's walk adds to the universal one it has inside.
    let under = devices[1].1.universal_receiver();
    let mut told = under.checkpoint();
    group.bench_function("universal_under_general_midi", |b| {
        b.iter(|| {
            let mut cursor = universal_receiver::ChaseCursor::default();
            let done = under.chase_paced(&mut told, &mut cursor, |_| ControlFlow::Break(()));
            black_box(done.unwrap())
        });
    });
    group.finish();
}

criterion_group!(benches, receivers);
criterion_main!(benches);
