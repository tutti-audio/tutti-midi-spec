//! The time one call of `Receiver::receive` takes, and of a paced chase.

use core::ops::ControlFlow;
use core::time::Duration;
use std::hint::black_box;
use std::time::Instant;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use tutti_midi_receiver::ChannelSettings;
use tutti_midi_receiver::{ChaseCursor, Checkpoint, Config, Receiver};
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver as midi1;
use tutti_ump::Group;
use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Velocity};
use tutti_ump::stream::Protocol;
use tutti_units::Semitones;

const INITIAL: ChannelSettings = ChannelSettings::DEFAULT;

fn receiver() -> Receiver<u32> {
    let notes = midi1::Config {
        notes: core::num::NonZeroUsize::new(64).unwrap(),
        basic_channels: midi1::BasicChannels::Each { mono: false },
        mono_overlap: midi1::Overlap::Retrigger,
        sostenuto: true,
        pedals_and_modes: midi1::PedalsAndModes::Apply,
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

/// A receiver told by MIDI 1.0 what a song sets up: on each channel a bank and a program, the
/// mixer's controllers, a pedal, a bend range and a bend.
fn usual_song() -> Receiver<u32> {
    let mut receiver = receiver();
    for channel in MidiChannel::all() {
        let mut send = |message| {
            if let Some(message) = receiver.translate(channel, message) {
                receiver.receive(channel, message, 0, |_| None);
            }
        };
        let seven = |value| tutti_midi1::U7::new(value).unwrap();
        let control = |number, value| {
            let number = ControllerNumber::new(number).unwrap();
            channel_voice::Message::control_change(number, seven(value))
        };
        send(control(0, 121));
        send(control(32, 1));
        send(channel_voice::Message::ProgramChange(seven(30)));
        for (number, value) in [(7, 90), (10, 40), (11, 110), (91, 50), (93, 20), (64, 127)] {
            send(control(number, value));
        }
        for (number, value) in [(101, 0), (100, 0), (6, 12), (38, 0)] {
            send(control(number, value));
        }
        send(channel_voice::Message::PitchBend(
            tutti_midi1::U14::new(9000).unwrap(),
        ));
    }
    receiver
}

fn song(criterion: &mut Criterion) {
    let source = usual_song();
    let fresh = Checkpoint::new(source.config());
    let chase = |told: &mut Checkpoint, protocol| {
        source.chase_paced(told, &mut ChaseCursor::new(protocol), |packet| {
            black_box(packet);
            ControlFlow::Continue(())
        })
    };
    for (name, protocol) in [("midi1", Protocol::Midi1), ("midi2", Protocol::Midi2)] {
        criterion.bench_function(&format!("song/{name}_to_a_fresh_target"), |bencher| {
            bencher.iter_batched_ref(
                || fresh.clone(),
                |told| chase(told, protocol),
                BatchSize::SmallInput,
            )
        });
        let mut told = fresh.clone();
        let _ = chase(&mut told, protocol);
        criterion.bench_function(&format!("song/{name}_with_nothing_to_send"), |bencher| {
            bencher.iter(|| chase(&mut told, protocol))
        });
    }
}

fn checkpoint(criterion: &mut Criterion) {
    let source = usual_song();
    let mut into = source.checkpoint();
    criterion.bench_function("checkpoint/into", |bencher| {
        bencher.iter(|| source.checkpoint_into(black_box(&mut into)))
    });
    criterion.bench_function("checkpoint/clone", |bencher| {
        bencher.iter(|| black_box(&into).clone())
    });
}

/// A Manager Channel with Member Channels, and one note on each Member Channel or all sixteen on
/// the first.
fn zone(criterion: &mut Criterion) {
    let manager = MidiChannel::new(0).unwrap();
    let member = MidiChannel::new(1).unwrap();
    let velocity = Velocity::new(0x8000);
    let note = |number: u8| NoteNumber::new(number).unwrap();
    let mut run = |name: &str, notes: &[(u8, u8)], on: MidiChannel| {
        let mut receiver = receiver();
        for channel in MidiChannel::all() {
            receiver.set_manager(channel, Some(manager));
        }
        for &(channel, number) in notes {
            let channel = MidiChannel::new(channel).unwrap();
            let message = ChannelVoice::note_on(note(number), velocity);
            receiver.receive(channel, message, u32::from(number), |_| None);
        }
        let bends = [1 << 30, 3 << 30].map(|v| ChannelVoice::PitchBend(BendValue::new(v)));
        let mut i = 0;
        criterion.bench_function(name, |bencher| {
            bencher.iter(|| {
                i += 1;
                receiver.receive(on, black_box(bends[i % 2]), 0, |_| None);
                black_box(core::iter::from_fn(|| receiver.next_event()).count())
            })
        });
    };
    let sixteen: Vec<(u8, u8)> = (0..16).map(|n| (1, 40 + n)).collect();
    let each: Vec<(u8, u8)> = (1..16).map(|n| (n, 40 + n)).collect();
    run("zone/member_bend_1_note", &[(1, 60)], member);
    run("zone/member_bend_16_notes", &sixteen, member);
    run("zone/manager_bend_15_members", &each, manager);
}

/// The pitch of one note by its id, among 16, 64 and 256 notes sounding, each in turn.
fn lookup(criterion: &mut Criterion) {
    for notes in [16_u32, 64, 256] {
        let config = midi1::Config::new(core::num::NonZeroUsize::new(512).unwrap());
        let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(config, INITIAL));
        for id in 0..notes {
            let channel = MidiChannel::new(u8::try_from(id / 64).unwrap()).unwrap();
            let key = tutti_midi1::U7::new(u8::try_from(id % 64).unwrap() + 30).unwrap();
            let on = ChannelVoice::note_on(NoteNumber::from(key), Velocity::CENTER);
            receiver.receive(channel, on, id, |_| None);
        }
        let mut id = 0;
        criterion.bench_function(&format!("note pitch by id, {notes} notes"), |bencher| {
            bencher.iter(|| {
                id = (id + 7) % notes;
                black_box(receiver.note_pitch(black_box(id)))
            })
        });
    }
}

/// One Note Off with `notes` keys down, and one Note On of a note number the receiver has no room
/// for, with room for `notes` notes and four notes on every number it has room for. The Note Off and the drain around each are not timed, and
/// the timer's own cost is in every figure.
fn room(criterion: &mut Criterion) {
    let velocity = Velocity::new(0x8000);
    // Numbers 30 to 93 of every Channel: more than any room here holds.
    let place = |n: u32| {
        let channel = MidiChannel::new(u8::try_from(n / 64 % 16).unwrap()).unwrap();
        let key = tutti_midi1::U7::new(u8::try_from(n % 64).unwrap() + 30).unwrap();
        (channel, NoteNumber::from(key))
    };
    for notes in [16_u32, 128] {
        let config = midi1::Config::new(core::num::NonZeroUsize::new(notes as usize).unwrap());
        let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(config, INITIAL));
        for id in 0..notes {
            let (channel, key) = place(id);
            let on = ChannelVoice::note_on(key, velocity);
            receiver.receive(channel, on, id, |_| None);
        }
        let mut id = 0;
        criterion.bench_function(&format!("room/note_off, {notes} notes"), |bencher| {
            bencher.iter_custom(|iterations| {
                let mut time = Duration::ZERO;
                for _ in 0..iterations {
                    id = (id + 7) % notes;
                    let (channel, key) = place(id);
                    let off = ChannelVoice::note_off(key, velocity);
                    let start = Instant::now();
                    receiver.receive(channel, black_box(off), id, |_| None);
                    time += start.elapsed();
                    receiver.end(id);
                    let on = ChannelVoice::note_on(key, velocity);
                    receiver.receive(channel, on, id, |_| None);
                }
                time
            })
        });
        // Each number is struck four times, and every note is let go and left fading: the room
        // stays full, and the next number drops four notes.
        let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(config, INITIAL));
        let (mut numbers, mut struck) = (0, 0);
        let mut strike = |receiver: &mut Receiver<u32>| {
            let (channel, key) = place(numbers);
            numbers += 1;
            let on = ChannelVoice::note_on(key, velocity);
            let off = ChannelVoice::note_off(key, velocity);
            let mut first = Duration::ZERO;
            for strike in 0..4 {
                struck += 1;
                let start = Instant::now();
                receiver.receive(channel, black_box(on), struck, |_| None);
                if strike == 0 {
                    first = start.elapsed();
                }
                black_box(core::iter::from_fn(|| receiver.next_event()).count());
                receiver.receive(channel, off, struck, |_| None);
            }
            first
        };
        for _ in 0..2048 {
            strike(&mut receiver);
        }
        criterion.bench_function(&format!("room/note_on_full, {notes} notes"), |bencher| {
            bencher.iter_custom(|iterations| (0..iterations).map(|_| strike(&mut receiver)).sum())
        });
    }
}

criterion_group!(
    benches, receive, chase, song, checkpoint, zone, lookup, room
);
criterion_main!(benches);
