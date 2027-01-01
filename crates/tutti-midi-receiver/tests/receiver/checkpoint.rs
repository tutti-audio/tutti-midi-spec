//! A receiver restored from a checkpoint is, apart from its notes and their values, the one
//! that read the whole stream.

use assert_no_alloc::assert_no_alloc;
use tutti_midi1::channel_voice::Message as Midi1;
use tutti_ump::Ump;
use tutti_ump::midi2::BendValue;

use tutti_midi_set::Set;
use tutti_midi1::parameter_number::Nrpn;

use super::*;
use tutti_midi_receiver::ChaseCursor;
use tutti_midi_receiver::{CapacityMismatch, Checkpoint, PerNote, PerNoteCapacity};
use tutti_midi_receiver::{Reset, ResetList, ResetLists, ResetValues, Unlisted};
use tutti_midi1::control_change::ControllerNumber;
use tutti_ump::stream::Protocol;

/// What a stream does to a receiver.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// A MIDI 2.0 message.
    Voice(u8, ChannelVoice),
    /// A MIDI 1.0 message, read through `translate`.
    Midi1(u8, Midi1),
    /// A Master Tuning of the channels whose bits are set.
    MasterTuning(f64, u16),
    PitchControl(u8, f64),
}

fn midi1_control(controller: u8, value: u8) -> Midi1 {
    Midi1::ControlChange {
        controller: ControllerNumber::new(controller).unwrap(),
        value: U7::new(value).unwrap(),
    }
}

/// `length` steps on three Channels, the keys from `lowest` up, picked by a linear
/// congruential generator from `seed`: notes and per-note values, controllers, pedals, modes,
/// registered and assignable parameters both as MIDI 2.0 and as the halves MIDI 1.0 sends
/// them in (SoundFont's among them), Bank Select, the velocity prefix and tuning.
fn stream(mut seed: u64, length: usize, lowest: u8) -> Vec<Step> {
    let mut random = move |below: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    macro_rules! pick {
        ($values:expr) => {{
            let values = $values;
            values[random(values.len() as u64) as usize]
        }};
    }
    (0..length)
        .map(|_| {
            let on = random(3) as u8;
            let number = lowest + random(6) as u8;
            let word = random(1 << 32) as u32;
            let seven = random(128) as u8;
            match random(20) {
                0 | 1 => Step::Voice(on, note_on(number)),
                2 => Step::Voice(on, note_off(number)),
                3 => Step::Midi1(
                    on,
                    Midi1::NoteOn {
                        note: key(number),
                        velocity: U7::new(seven).unwrap(),
                    },
                ),
                4 => {
                    // Portamento Control names a key, a switch takes a side.
                    let controller = pick!([1, 7, 10, 11, 64, 65, 66, 67, 68, 69, 71, 84, 91]);
                    let value = match controller {
                        84 => number,
                        64..=69 => pick!([0, 127]),
                        _ => seven,
                    };
                    Step::Voice(on, control_change(controller, value))
                }
                5 => {
                    let controller = pick!([121, 123, 126, 127]);
                    let value = if controller == 126 { 1 } else { 0 };
                    Step::Voice(on, control_change(controller, value))
                }
                6 => Step::Voice(
                    on,
                    pick!([
                        ChannelVoice::PitchBend(BendValue::new(word)),
                        ChannelVoice::ChannelPressure(ControlValue::new(word)),
                        ChannelVoice::PolyPressure {
                            note: key(number),
                            value: ControlValue::new(word),
                        },
                        ChannelVoice::PerNotePitchBend {
                            note: key(number),
                            value: BendValue::new(word),
                        },
                    ]),
                ),
                7 => Step::Voice(
                    on,
                    ChannelVoice::RegisteredController {
                        // The bend sensitivity, the tunings, the tuning selection and the
                        // Per-Note Pitch Bend's sensitivity.
                        controller: Rpn::new(
                            U7::MIN,
                            U7::new(pick!([0, 1, 2, 3, 4, 5, 7])).unwrap(),
                        ),
                        value: ControlValue::new(word),
                    },
                ),
                8 => Step::Voice(
                    on,
                    ChannelVoice::AssignableController {
                        controller: Nrpn::new(U7::new(120).unwrap(), U7::new(number).unwrap()),
                        value: ControlValue::new(word),
                    },
                ),
                // A select's half.
                9 | 10 => {
                    let (controller, value) = pick!([
                        (101, 0),
                        (100, 0),
                        (100, 1),
                        (99, 120),
                        (99, 3),
                        (98, 8),
                        (98, 100),
                    ]);
                    Step::Midi1(on, midi1_control(controller, value))
                }
                // Data Entry's halves and steps, Bank Select's and the velocity prefix.
                11..=14 => {
                    let controller = pick!([6, 38, 96, 97, 0, 32, 88]);
                    Step::Midi1(on, midi1_control(controller, seven))
                }
                15 => Step::Midi1(on, Midi1::ProgramChange(U7::new(seven).unwrap())),
                16 => Step::Midi1(on, midi1_control(pick!([7, 64, 65, 121]), seven)),
                17 => Step::MasterTuning(f64::from(seven) / 100.0, random(8) as u16),
                18 => Step::PitchControl(on, f64::from(seven) / 10.0),
                _ => Step::Voice(on, note_on(number)),
            }
        })
        .collect()
}

/// Applies `step`, a Note On as the strike `id`, and writes down what came of it.
fn apply(receiver: &mut Receiver<u32>, step: Step, id: u32) -> String {
    let choose = |mut keys: midi1::KeysDown<'_, u32, NoteData>| keys.next_back().map(|key| key.id);
    // What an earlier step or a restore left is not this step's.
    let _ = (receiver.events(), receiver.take_changes());
    let said = match step {
        Step::Voice(on, message) => {
            format!("{:?}", receiver.receive(channel(on), message, id, choose))
        }
        Step::Midi1(on, message) => match receiver.translate(channel(on), message) {
            Some(voice) => format!(
                "{voice:?} {:?}",
                receiver.receive(channel(on), voice, id, choose)
            ),
            None => "kept".into(),
        },
        Step::MasterTuning(semitones, channels) => {
            receiver.set_master_tuning(Semitones::new(semitones), Set::masked(channels));
            "tuned".into()
        }
        Step::PitchControl(on, semitones) => {
            receiver.set_pitch_control(channel(on), Semitones::new(semitones));
            "controlled".into()
        }
    };
    format!(
        "{said} {:?} {:?}",
        receiver.events(),
        receiver.take_changes()
    )
}

fn after(steps: &[Step], first: u32) -> Receiver<u32> {
    let mut receiver = Receiver::new(Group::MIN, POLY);
    for (id, &step) in (first..).zip(steps) {
        apply(&mut receiver, step, id);
    }
    receiver
}

/// Lifts every key and ends every sound of the ids below `ids`.
fn end_notes(receiver: &mut Receiver<u32>, ids: u32) {
    for on in MidiChannel::all() {
        let down: Vec<NoteNumber> = receiver
            .channel_notes()
            .keys_down(on)
            .map(|down| down.key)
            .collect();
        for number in down {
            let off = ChannelVoice::note_off(number, DATA.velocity);
            receiver.receive(on, off, ids, |_| None);
        }
    }
    for id in 0..ids {
        receiver.end(id);
    }
}

/// What the receiver says of its channels, and what it would tell a fresh one.
fn sent(receiver: &Receiver<u32>) -> (Vec<String>, Vec<Ump>) {
    let channels = MidiChannel::all()
        .map(|on| {
            let notes = receiver.channel_notes();
            format!(
                "{:?}",
                (
                    receiver.channel(on),
                    receiver.channel_pitch(on),
                    receiver.pitch_control(on),
                    receiver.master_tuning(on),
                    receiver.selected_registered(on),
                    notes.mode(on),
                    notes.is_damper_down(on),
                    notes.is_sostenuto_down(on),
                    notes.portamento_source(on),
                )
            )
        })
        .collect();
    let mut chase = Vec::new();
    receiver.chase(|ump| chase.push(ump));
    (channels, chase)
}

/// Controllers, pedals, modes, parameters and their half-sent sequences, tuning and the
/// per-note bend's sensitivity, after a jump.
#[test]
fn a_restored_receiver_goes_on_as_the_one_that_read_everything() {
    const PREFIX: u32 = 1_200;
    let steps = stream(1, PREFIX as usize, 40);
    // Keys the prefix never named, whose per-note values are untold on both.
    let follow_up = stream(2, 400, 90);
    for split in (0..PREFIX as usize).step_by(79) {
        let mut full = after(&steps[..split], 0);
        let checkpoint = full.checkpoint();
        // One that was elsewhere, with notes sounding.
        let mut jumped = after(&stream(3 + split as u64, 100, 40), 0);
        let sounding = jumped.channel_notes().sounding_notes().count();
        let stops = assert_no_alloc(|| {
            jumped.restore(&checkpoint).unwrap();
            jumped.count_events()
        });
        assert!(stops >= sounding, "{stops} of {sounding}");
        assert_eq!(jumped.channel_notes().sounding_notes().count(), 0);
        assert_eq!(jumped.checkpoint(), checkpoint);
        end_notes(&mut full, PREFIX);
        assert_eq!(sent(&jumped), sent(&full), "at {split}");
        for (id, &step) in (PREFIX + 1..).zip(&follow_up) {
            assert_eq!(
                apply(&mut jumped, step, id),
                apply(&mut full, step, id),
                "{step:?} after {split}"
            );
        }
    }
}

/// A restore returns each Note Number to the per-note values it had at the checkpoint, and
/// refuses a checkpoint with other room, changing nothing.
#[test]
fn a_checkpoint_keeps_the_per_note_values() {
    let note = key(60);
    let pressure = |value| ChannelVoice::PolyPressure {
        note,
        value: ControlValue::new(value),
    };
    let read = |rig: &Rig| {
        rig.receiver
            .per_note(channel(1), note, PerNote::Pressure)
            .map(ControlValue::get)
    };
    let mut rig = Rig::new(POLY);
    rig.send(1, pressure(7));
    let saved = rig.receiver.checkpoint();
    let mut into = Checkpoint::new(POLY);
    rig.receiver.checkpoint_into(&mut into).unwrap();
    assert_eq!(into, saved);
    rig.send(1, pressure(9));
    assert_ne!(rig.receiver.checkpoint(), saved);
    rig.receiver.restore(&saved).unwrap();
    assert_eq!(read(&rig), Some(7));

    let smaller = Config {
        per_note_values: PerNoteCapacity::new(1).unwrap(),
        ..POLY
    };
    let mut other = Rig::new(smaller);
    other.send(1, pressure(3));
    let mismatch = CapacityMismatch::PerNoteValues {
        checkpoint: POLY.per_note_values,
        receiver: smaller.per_note_values,
    };
    assert_eq!(other.receiver.restore(&saved), Err(mismatch));
    assert_eq!(read(&other), Some(3));
    let mut into = Checkpoint::new(smaller);
    assert!(rig.receiver.checkpoint_into(&mut into).is_err());
    assert_eq!(into, Checkpoint::new(smaller));
}

/// Which Profiles are on is the caller's to say, not the song's: a restore leaves the lists.
#[test]
fn a_restore_leaves_the_reset_lists_as_set() {
    static KEEPS_MODULATION: ResetList = ResetList {
        controllers: &[(ControllerNumber::MODULATION_WHEEL, Reset::Keep)],
        parameters: &[],
        settings: &[],
        unlisted: Unlisted::Rp015,
        values: ResetValues::Any,
    };
    let mut lists = ResetLists::NONE;
    lists.push(&KEEPS_MODULATION).unwrap();
    let mut rig = Rig::new(POLY);
    rig.receiver.set_reset_lists(channel(1), lists);
    let saved = rig.receiver.checkpoint();
    rig.receiver.set_reset_lists(channel(1), ResetLists::NONE);
    rig.receiver.restore(&saved).unwrap();
    assert_eq!(rig.receiver.reset_lists(channel(1)), ResetLists::NONE);
}

/// What `source` writes to `record`, and what it writes when asked again.
fn chases(
    source: &Receiver<u32>,
    mut record: tutti_midi_receiver::Checkpoint,
    protocol: Protocol,
) -> [Vec<Ump>; 2] {
    [(), ()].map(|()| {
        let mut packets = Vec::new();
        let _ = source
            .chase_paced(&mut record, &mut ChaseCursor::new(protocol), |packet| {
                packets.push(packet);
                core::ops::ControlFlow::Continue(())
            })
            .expect("the same capacity");
        packets
    })
}

/// A record of a target that was sent `steps`.
fn sent_record(steps: &[Step]) -> tutti_midi_receiver::Checkpoint {
    let mut record = tutti_midi_receiver::Checkpoint::new(POLY);
    for &step in steps {
        match step {
            Step::Voice(on, message) => record.record_sent(channel(on), message),
            Step::Midi1(on, message) => {
                if let Some(voice) = record.translate(channel(on), message) {
                    record.record_sent(channel(on), voice);
                }
            }
            Step::MasterTuning(..) | Step::PitchControl(..) => {}
        }
    }
    record
}

#[test]
fn a_record_that_forgot_the_instrument_is_sent_what_a_new_one_is() {
    let new = || tutti_midi_receiver::Checkpoint::for_unknown_instrument(POLY);
    for seed in 0..200 {
        let source = after(&stream(seed, 300, 40), 0);
        let mut forgot = sent_record(&stream(seed + 1000, 300, 40));
        // What a chase leaves in the record is forgotten too.
        if seed % 2 == 0 {
            let _ = source
                .chase_paced(&mut forgot, &mut ChaseCursor::default(), |_| {
                    core::ops::ControlFlow::Continue(())
                })
                .expect("the same capacity");
        }
        assert_no_alloc(|| forgot.forget_instrument());
        assert_eq!(forgot, new(), "seed {seed}");
        for protocol in [Protocol::Midi1, Protocol::Midi2] {
            assert_eq!(
                chases(&source, forgot.clone(), protocol),
                chases(&source, new(), protocol),
                "seed {seed} {protocol:?}"
            );
        }
    }
}
