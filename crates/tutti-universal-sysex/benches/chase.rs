//! The time a paced chase of the universal receiver takes: a call that finds nothing, a call
//! of one packet, and a whole walk.

use core::num::NonZeroUsize;
use core::ops::ControlFlow;
use std::hint::black_box;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use tutti_midi_receiver as channel_voice;
use tutti_midi_receiver::ChannelSettings;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::{U7, U14, receiver as midi1};
use tutti_ump::Group;
use tutti_ump::midi2::{ChannelVoice, ControlValue};
use tutti_ump::stream::Protocol;
use tutti_universal_sysex::receiver::{ChaseCursor, Checkpoint, Config, Receiver};
use tutti_universal_sysex::tuning::{
    Capacity, FrequencyData, KeyChange, KeyChanges, NonRealTime, SingleNoteTuningChangeBank,
};
use tutti_universal_sysex::{Addressed, Recipient, Universal, universal};

fn config() -> Config {
    let notes = midi1::Config::new(NonZeroUsize::new(64).unwrap());
    let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    Config::new(channel_voice, Capacity::DEFAULT)
}

/// A receiver with `programs` programs retuned in 120 keys each.
fn retuned(programs: u8) -> Receiver<u32> {
    let mut receiver = Receiver::new(Group::MIN, config());
    for program in 0..programs {
        let mut changes = KeyChanges::new();
        for number in 0..120 {
            let key = NoteNumber::new(number).unwrap();
            let word =
                FrequencyData::from_parts(U7::new(number + 1).unwrap(), U14::new(0).unwrap());
            let change = KeyChange {
                key,
                frequency: word,
            };
            changes.push_within_capacity(change).unwrap();
        }
        let change = SingleNoteTuningChangeBank {
            bank: U7::MIN,
            program: U7::new(program).unwrap(),
            changes,
        };
        let message = NonRealTime::SingleNoteTuningChangeWithBank(change);
        let message = universal::NonRealTime::MidiTuningStandard(message);
        receiver.receive_universal(Addressed {
            device_id: Recipient::AllCall,
            message: Universal::NonRealTime(message),
        });
    }
    receiver
}

/// A usual song: each channel a program, volume, pan, two sends and a bend range.
fn song() -> Receiver<u32> {
    let mut receiver = Receiver::new(Group::MIN, config());
    for channel in MidiChannel::all() {
        let mut send = |message| {
            receiver.receive(channel, message, 0, |_| None);
        };
        send(ChannelVoice::ProgramChange {
            program: U7::new(24).unwrap(),
            bank: None,
        });
        for number in [7, 10, 91, 93] {
            let controller = ControllerNumber::new(number).unwrap();
            send(ChannelVoice::control_change(
                controller,
                ControlValue::new(3 << 29),
            ));
        }
        send(ChannelVoice::RegisteredController {
            controller: Rpn::PITCH_BEND_SENSITIVITY,
            value: ControlValue::new(12 << 25),
        });
    }
    receiver
}

fn walk(source: &Receiver<u32>, told: &mut Checkpoint, cursor: &mut ChaseCursor) -> usize {
    let mut packets = 0;
    let flow = source.chase_paced(told, cursor, |packet| {
        black_box(packet);
        packets += 1;
        ControlFlow::Continue(())
    });
    assert_eq!(flow, Ok(ControlFlow::Continue(())));
    packets
}

fn chase(criterion: &mut Criterion) {
    let source = song();
    let fresh = Checkpoint::new(config());
    criterion.bench_function("chase/song/first_call_of_a_fresh_target", |bencher| {
        bencher.iter_batched_ref(
            || fresh.clone(),
            |told| {
                source.chase_paced(told, &mut ChaseCursor::default(), |packet| {
                    black_box(packet);
                    ControlFlow::Break(())
                })
            },
            BatchSize::LargeInput,
        );
    });
    let mut told = fresh.clone();
    walk(&source, &mut told, &mut ChaseCursor::default());
    criterion.bench_function("chase/song/nothing_from_a_fresh_cursor", |bencher| {
        bencher.iter(|| walk(&source, &mut told, &mut ChaseCursor::default()));
    });
    for programs in [0, 128] {
        let source = retuned(programs);
        for (protocol, label) in [(Protocol::Midi2, "midi2"), (Protocol::Midi1, "midi1")] {
            let mut told = source.checkpoint();
            let fresh = ChaseCursor::new(protocol);
            let name = format!("chase/nothing_from_a_fresh_cursor/{programs}_programs/{label}");
            criterion.bench_function(&name, |bencher| {
                bencher.iter(|| walk(&source, &mut told, &mut black_box(fresh)));
            });
            let mut ended = fresh;
            walk(&source, &mut told, &mut ended);
            let name = format!("chase/nothing_from_an_ended_cursor/{programs}_programs/{label}");
            criterion.bench_function(&name, |bencher| {
                bencher.iter(|| walk(&source, &mut told, black_box(&mut ended)));
            });
        }
    }

    let source = retuned(128);
    let take = |told: &mut Checkpoint, cursor: &mut ChaseCursor| {
        let _ = source.chase_paced(told, cursor, |packet| {
            black_box(packet);
            ControlFlow::Break(())
        });
    };
    // The first packet of a dump, which compares the table and encodes it; one in the middle;
    // and the last, which the record reads.
    for (name, before) in [("first", 0), ("middle", 30), ("last", 67)] {
        let mut told = Checkpoint::new(config());
        let mut cursor = ChaseCursor::default();
        for _ in 0..before {
            take(&mut told, &mut cursor);
        }
        let name = format!("chase/one_packet/{name}");
        criterion.bench_function(&name, |bencher| {
            bencher.iter_batched_ref(
                || (told.clone(), cursor),
                |(told, cursor)| take(told, cursor),
                BatchSize::LargeInput,
            );
        });
    }
    criterion.bench_function("chase/whole_128_programs", |bencher| {
        bencher.iter_batched_ref(
            || Checkpoint::new(config()),
            |told| walk(&source, told, &mut ChaseCursor::default()),
            BatchSize::LargeInput,
        );
    });
}

criterion_group!(benches, chase);
criterion_main!(benches);
