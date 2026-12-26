//! The time one call of `Receiver::receive` takes.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use tutti_midi_receiver::InitialValues;
use tutti_midi_receiver::{Config, Receiver};
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver as midi1;
use tutti_ump::Group;
use tutti_ump::midi2::{Attribute, ChannelVoice, ControlValue, Velocity};
use tutti_units::Semitones;

const INITIAL: InitialValues = InitialValues {
    volume: tutti_midi1::U7::new(100).unwrap(),
    pan: tutti_midi1::U7::new(64).unwrap(),
    expression: tutti_midi1::U7::MAX,
    reverb_send: tutti_midi1::U7::MIN,
    chorus_send: tutti_midi1::U7::MIN,
    bend_range: Semitones::new(2.0),
    modulation_range: tutti_units::Cents::new(50.0),
};

fn receiver() -> Receiver<u32> {
    let notes = midi1::Config {
        notes: core::num::NonZeroUsize::new(64).unwrap(),
        basic_channels: midi1::BasicChannels::Each { mono: false },
        mono_overlap: midi1::Overlap::Retrigger,
        sostenuto: true,
    };
    Receiver::new(
        Group::new(0).unwrap(),
        Config::new(notes, INITIAL, Semitones::new(48.0)),
    )
}

fn receive(c: &mut Criterion) {
    let channel = MidiChannel::new(0).unwrap();
    let note = NoteNumber::new(tutti_midi1::U7::new(60).unwrap().into());
    let mut run = |name: &str, messages: &[ChannelVoice]| {
        let mut receiver = receiver();
        let mut n = 0u32;
        let mut i = 0;
        c.bench_function(name, |b| {
            b.iter(|| {
                let message = messages[i % messages.len()];
                i += 1;
                n += 1;
                let received = receiver.receive(channel, black_box(message), n, |mut keys| {
                    keys.next().map(|key| key.id)
                });
                black_box(received.events.len())
            })
        });
    };
    let cc = |value| {
        ChannelVoice::control_change(ControllerNumber::CHANNEL_VOLUME, ControlValue::new(value))
    };
    run("receive/control_change", &[cc(1 << 30), cc(1 << 31)]);
    run(
        "receive/pitch_bend",
        &[
            ChannelVoice::PitchBend(tutti_ump::midi2::BendValue::new(1 << 30)),
            ChannelVoice::PitchBend(tutti_ump::midi2::BendValue::new(3 << 30)),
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
}

criterion_group!(benches, receive);
criterion_main!(benches);
