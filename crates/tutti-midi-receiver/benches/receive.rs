//! The time one call of `Receiver::receive` takes, and of a paced chase.

use core::ops::ControlFlow;
use std::hint::black_box;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use tutti_midi_receiver::ChannelSettings;
use tutti_midi_receiver::{ChaseCursor, Checkpoint, Config, Receiver};
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver as midi1;
use tutti_ump::Group;
use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Velocity};
use tutti_units::Semitones;

const INITIAL: ChannelSettings = ChannelSettings::DEFAULT;

fn receiver() -> Receiver<u32> {
    let notes = midi1::Config {
        notes: core::num::NonZeroUsize::new(64).unwrap(),
        basic_channels: midi1::BasicChannels::Each { mono: false },
        mono_overlap: midi1::Overlap::Retrigger,
        sostenuto: true,
    };
    Receiver::new(Group::new(0).unwrap(), Config::new(notes, INITIAL))
}

/// The time of one of `messages`, sent in turn after `first`, with `at_full` semitones of Pitch
/// Control at full Poly Pressure.
fn run_pressed(
    criterion: &mut Criterion,
    name: &str,
    first: &[ChannelVoice],
    messages: &[ChannelVoice],
    at_full: f64,
) {
    let channel = MidiChannel::new(0).unwrap();
    let mut receiver = receiver();
    receiver.set_poly_key_pressure_pitch_control(channel, Semitones::new(at_full));
    for &message in first {
        receiver.receive(channel, message, 1, |_| None);
    }
    let mut i = 0;
    criterion.bench_function(name, |bencher| {
        bencher.iter(|| {
            let message = messages[i % messages.len()];
            i += 1;
            receiver.receive(channel, black_box(message), 2, |_| None);
            black_box(core::iter::from_fn(|| receiver.next_event()).count())
        })
    });
}

fn receive(criterion: &mut Criterion) {
    let channel = MidiChannel::new(0).unwrap();
    let note = NoteNumber::new(tutti_midi1::U7::new(60).unwrap().into());
    let mut run = |name: &str, messages: &[ChannelVoice]| {
        let mut receiver = receiver();
        let mut n = 0u32;
        let mut i = 0;
        criterion.bench_function(name, |bencher| {
            bencher.iter(|| {
                let message = messages[i % messages.len()];
                i += 1;
                n += 1;
                let note = receiver.receive(channel, black_box(message), n, |mut keys| {
                    keys.next().map(|key| key.id)
                });
                black_box((note, core::iter::from_fn(|| receiver.next_event()).count()))
            })
        });
    };
    let control_change = |value| {
        ChannelVoice::control_change(ControllerNumber::CHANNEL_VOLUME, ControlValue::new(value))
    };
    run(
        "receive/control_change",
        &[control_change(1 << 30), control_change(1 << 31)],
    );
    run(
        "receive/pitch_bend",
        &[
            ChannelVoice::PitchBend(BendValue::new(1 << 30)),
            ChannelVoice::PitchBend(BendValue::new(3 << 30)),
        ],
    );
    run(
        "receive/registered",
        &[
            ChannelVoice::RegisteredController {
                controller: Rpn::CHANNEL_FINE_TUNING,
                value: ControlValue::new(1 << 30),
            },
            ChannelVoice::RegisteredController {
                controller: Rpn::CHANNEL_FINE_TUNING,
                value: ControlValue::new(3 << 30),
            },
        ],
    );
    let velocity = Velocity::new(0x8000);
    run(
        "receive/note_on_off",
        &[
            ChannelVoice::NoteOn {
                note: note.unwrap(),
                velocity,
                attribute: Attribute::NoAttributeData,
            },
            ChannelVoice::NoteOff {
                note: note.unwrap(),
                velocity,
                attribute: Attribute::NoAttributeData,
            },
        ],
    );
    let pressure = |value| ChannelVoice::PolyPressure {
        note: note.unwrap(),
        value: ControlValue::new(value),
    };
    let on = ChannelVoice::note_on(note.unwrap(), velocity);
    // A sounding note pressed harder and softer, without a Pitch Control for it and with one.
    run_pressed(
        criterion,
        "receive/poly_pressure",
        &[on],
        &[pressure(1 << 30), pressure(1 << 31)],
        0.0,
    );
    run_pressed(
        criterion,
        "receive/poly_pressure_to_pitch",
        &[on],
        &[pressure(1 << 30), pressure(1 << 31)],
        12.0,
    );
}

/// A receiver told a value of every controller and a bend on each channel, and 2000 per-note
/// values.
fn dense() -> Receiver<u32> {
    let mut receiver = receiver();
    for channel in MidiChannel::all() {
        let mut send = |message| {
            receiver.receive(channel, message, 0, |_| None);
        };
        for number in (1..120).filter_map(ControllerNumber::new) {
            send(ChannelVoice::control_change(
                number,
                ControlValue::new(3 << 29),
            ));
        }
        send(ChannelVoice::PitchBend(BendValue::MAX));
        for key in (40..65).filter_map(NoteNumber::new) {
            send(ChannelVoice::PerNotePitchBend {
                note: key,
                value: BendValue::MAX,
            });
            send(ChannelVoice::PolyPressure {
                note: key,
                value: ControlValue::MAX,
            });
            for controller in 0..3 {
                send(ChannelVoice::AssignablePerNoteController {
                    note: key,
                    controller,
                    value: ControlValue::MAX,
                });
            }
        }
    }
    receiver
}

/// Takes at most `count` messages of the chase, one for each call, and returns how many came.
fn take(
    source: &Receiver<u32>,
    told: &mut Checkpoint,
    cursor: &mut ChaseCursor,
    count: usize,
) -> usize {
    let mut taken = 0;
    while taken < count {
        let flow = source.chase_paced(told, cursor, |packet| {
            black_box(packet);
            ControlFlow::Break(())
        });
        if flow.expect("the same room").is_continue() {
            break;
        }
        taken += 1;
    }
    taken
}

fn chase(criterion: &mut Criterion) {
    let source = dense();
    let fresh = Checkpoint::new(source.config());
    let messages = take(
        &source,
        &mut fresh.clone(),
        &mut ChaseCursor::default(),
        usize::MAX,
    );
    println!("the chase of the dense state is {messages} messages");
    let mut one = |name: &str, before: usize| {
        let mut told = fresh.clone();
        let mut cursor = ChaseCursor::default();
        take(&source, &mut told, &mut cursor, before);
        criterion.bench_function(name, |bencher| {
            bencher.iter_batched_ref(
                || (told.clone(), cursor),
                |(told, cursor)| take(&source, told, cursor, 1),
                BatchSize::PerIteration,
            )
        });
    };
    one("chase/one_message_first", 0);
    one("chase/one_message_middle", messages / 2);
    one("chase/one_message_last", messages - 1);
    criterion.bench_function("chase/whole_one_call", |bencher| {
        bencher.iter_batched_ref(
            || fresh.clone(),
            |told| {
                source.chase_paced(told, &mut ChaseCursor::default(), |packet| {
                    black_box(packet);
                    ControlFlow::Continue(())
                })
            },
            BatchSize::SmallInput,
        )
    });
    criterion.bench_function("chase/whole_one_message_a_call", |bencher| {
        bencher.iter_batched_ref(
            || fresh.clone(),
            |told| take(&source, told, &mut ChaseCursor::default(), usize::MAX),
            BatchSize::SmallInput,
        )
    });
    let mut told = fresh.clone();
    let mut ended = ChaseCursor::default();
    take(&source, &mut told, &mut ended, usize::MAX);
    let mut nothing = |name: &str, from: ChaseCursor| {
        criterion.bench_function(name, |bencher| {
            bencher.iter(|| take(&source, &mut told, &mut from.clone(), 1))
        });
    };
    nothing("chase/nothing_from_the_start", ChaseCursor::default());
    nothing("chase/nothing_after_the_end", ended);
}

criterion_group!(benches, receive, chase);
criterion_main!(benches);
