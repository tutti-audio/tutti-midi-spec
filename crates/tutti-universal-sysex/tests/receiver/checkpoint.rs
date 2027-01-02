//! A receiver restored from a checkpoint is, apart from its notes, the one that read the
//! whole stream.

use assert_no_alloc::assert_no_alloc;
use tutti_universal_sysex::DeviceId;
use tutti_universal_sysex::receiver::CapacityMismatch;
use tutti_universal_sysex::tuning::Name;

use super::*;
use tutti_ump::Ump;
use tutti_ump::stream::Protocol;
use tutti_universal_sysex::Addressed;
use tutti_universal_sysex::Recipient;
use tutti_universal_sysex::receiver::ChaseCursor;

/// What a stream does to a receiver.
#[derive(Clone, Debug)]
enum Step {
    Voice(u8, ChannelVoice),
    /// Boxed: a tuning dump is large.
    Universal(Box<Universal>),
    Name(u8, u8, u8),
    TunedChannels(u16),
    Reset,
}

/// Room for 16 notes and two banks of four programs.
fn room() -> Config {
    with_room(2, 4)
}

/// `length` steps on three Channels, the keys from `lowest` up, picked by a linear
/// congruential generator from `seed`: notes, Tuning Program and Bank Select, stores into the
/// programs and their names, Scale/Octave offsets, the Master settings, the tuned channels and
/// now and then a reset.
fn stream(mut seed: u64, length: usize, lowest: u8) -> Vec<Step> {
    let mut random = move |below: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    (0..length)
        .map(|_| {
            let on = random(3) as u8;
            let number = lowest + random(6) as u8;
            let program = random(4) as u8;
            let bank = random(2) as u8;
            let seven = random(128) as u8;
            match random(24) {
                0..=5 => Step::Voice(on, note_on(number)),
                6 => Step::Voice(on, ChannelVoice::note_off(key(number), Velocity::CENTER)),
                7 => Step::Voice(
                    on,
                    registered(Rpn::TUNING_PROGRAM_SELECT, u32::from(program) << 25),
                ),
                8 => Step::Voice(
                    on,
                    registered(Rpn::TUNING_BANK_SELECT, u32::from(bank) << 25),
                ),
                9 => Step::Voice(on, control_change(ControllerNumber::DAMPER_PEDAL, seven)),
                10 => Step::Voice(
                    on,
                    registered(Rpn::CHANNEL_FINE_TUNING, u32::from(seven) << 25),
                ),
                11..=13 => {
                    let change = key_change(
                        lowest + random(6) as u8,
                        frequency_data(seven, random(1 << 14) as u16),
                    );
                    let timing = if random(2) == 0 {
                        Timing::RealTime
                    } else {
                        Timing::NonRealTime
                    };
                    Step::Universal(Box::new(note_change(
                        timing,
                        Some(bank),
                        program,
                        &[change],
                    )))
                }
                14 => Step::Universal(Box::new(scale_octave(
                    Timing::RealTime,
                    random(8) as u16,
                    cents(&[(random(12) as usize, random(100) as i8 - 50)]),
                ))),
                15 => Step::Universal(Box::new(fine_tuning(random(1 << 14) as u16))),
                16 => Step::Universal(Box::new(coarse_tuning(0x3C + random(8) as u8))),
                17 => Step::Universal(Box::new(device_control(
                    device_control::Message::MasterVolume(
                        U14::new(random(1 << 14) as u16).unwrap(),
                    ),
                ))),
                18 => Step::Universal(Box::new(device_control(
                    device_control::Message::MasterBalance(
                        U14::new(random(1 << 14) as u16).unwrap(),
                    ),
                ))),
                19 => Step::Name(bank, program, seven),
                20 => Step::TunedChannels(random(8) as u16),
                21 if random(8) == 0 => Step::Reset,
                _ => Step::Voice(on, note_on(number)),
            }
        })
        .collect()
}

/// Applies `step`, a Note On as the strike `id`, and writes down what came of it.
fn apply(rig: &mut Rig, step: &Step, id: u32) -> String {
    let receiver = &mut rig.receiver;
    match step.clone() {
        Step::Voice(on, message) => {
            rig.next = id;
            format!("{:?}", rig.send(on, message))
        }
        Step::Universal(message) => format!("{:?}", rig.universal(*message)),
        Step::Name(bank, program, letter) => {
            let name = Name::new([U7::new(letter).unwrap(); 16]);
            let named = receiver.set_name(U7::new(bank).unwrap(), U7::new(program).unwrap(), name);
            format!("{named:?}")
        }
        Step::TunedChannels(channels) => {
            receiver.set_tuned_channels(Set::masked(channels));
            format!("{:?}", receiver.events())
        }
        Step::Reset => {
            receiver.reset();
            format!("reset {:?}", receiver.events())
        }
    }
}

fn after(steps: &[Step], first: u32) -> Rig {
    let mut rig = Rig::new(room());
    for (id, step) in (first..).zip(steps) {
        apply(&mut rig, step, id);
    }
    rig
}

/// Lifts every key and ends every sound of the ids below `ids`.
fn end_notes(rig: &mut Rig, ids: u32) {
    for on in MidiChannel::all() {
        let down: Vec<NoteNumber> = rig
            .receiver
            .channel_voice_receiver()
            .channel_notes()
            .keys_down(on)
            .map(|down| down.key)
            .collect();
        for number in down {
            let off = ChannelVoice::note_off(number, Velocity::CENTER);
            rig.receiver.receive(on, off, ids, |_| None);
        }
    }
    for id in 0..ids {
        rig.receiver.end(id);
    }
}

/// What the receiver says of its channels, its tunings and its Master settings.
fn told(rig: &Rig) -> Vec<String> {
    let receiver = &rig.receiver;
    let store = receiver.tuning();
    let mut told = vec![format!(
        "{:?} {:?}",
        receiver.master(),
        receiver.tuned_channels()
    )];
    for bank in 0..2 {
        for program in 0..4 {
            let (bank, program) = (U7::new(bank).unwrap(), U7::new(program).unwrap());
            told.push(format!(
                "{:?} {:?}",
                store.table(bank, program),
                store.name(bank, program)
            ));
        }
    }
    for on in MidiChannel::all() {
        let tunings: Vec<f64> = (0..128)
            .map(|number| receiver.key_tuning(on, key(number)).get())
            .collect();
        told.push(format!(
            "{:?} {:?} {tunings:?} {:?}",
            receiver.channel_voice_receiver().channel(on),
            receiver.channel_voice_receiver().channel_pitch(on),
            (0..12)
                .map(|class| store.scale_octave_offset(on, key(class)))
                .collect::<Vec<_>>(),
        ));
    }
    told
}

/// MIDI Tuning's programs, names, selections and Scale/Octave offsets, the equal temperament a
/// reset leaves, and the Master settings, after a jump.
#[test]
fn a_restored_receiver_goes_on_as_the_one_that_read_everything() {
    const PREFIX: u32 = 600;
    let steps = stream(1, PREFIX as usize, 40);
    let follow_up = stream(2, 200, 90);
    for split in (0..PREFIX as usize).step_by(43) {
        let mut full = after(&steps[..split], 0);
        let checkpoint = full.receiver.checkpoint();
        // One that was elsewhere, with notes sounding.
        let mut jumped = after(&stream(3 + split as u64, 100, 40), 0);
        assert_no_alloc(|| jumped.receiver.restore(&checkpoint)).expect("the same capacity");
        let notes = jumped.receiver.channel_voice_receiver().channel_notes();
        assert_eq!(notes.sounding_notes().count(), 0);
        end_notes(&mut full, PREFIX);
        assert_eq!(told(&jumped), told(&full), "at {split}");
        for (id, step) in (PREFIX + 1..).zip(&follow_up) {
            assert_eq!(
                apply(&mut jumped, step, id),
                apply(&mut full, step, id),
                "{step:?} after {split}"
            );
        }
    }
}

/// A checkpoint of a receiver with room for other tuning programs is refused by name, and
/// nothing moves.
#[test]
fn a_checkpoint_of_another_capacity_is_refused() {
    let checkpoint = Rig::new(with_room(1, 1)).receiver.checkpoint();
    let mut rig = Rig::new(room());
    rig.strike(0, 60);
    rig.universal(coarse_tuning(0x42));
    let before = told(&rig);
    assert_eq!(
        rig.receiver.restore(&checkpoint),
        Err(CapacityMismatch::Tuning {
            checkpoint: with_room(1, 1).tuning,
            receiver: room().tuning,
        })
    );
    assert_eq!(told(&rig), before);
    let notes = rig.receiver.channel_voice_receiver().channel_notes();
    assert_eq!(notes.sounding_notes().count(), 1);
}

/// A checkpoint is taken between messages: the reader says when one is part way through.
#[test]
fn the_reader_says_when_a_message_is_part_way_through() {
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    let bytes = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F, 0xF7];
    let message = tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap();
    let short: Vec<_> = message.packets(Group::MIN).collect();
    assert_eq!(short.len(), 1);
    let long = [[0xF0, 0x7E, 0x7F, 0x7D].as_slice(), &[1; 20], &[0xF7]].concat();
    let long = tutti_ump::sysex7::Message::try_from(&long[..]).unwrap();
    let open: Vec<bool> = long
        .packets(Group::MIN)
        .map(|packet| {
            reader.push(packet);
            reader.is_receiving()
        })
        .collect();
    assert!(open.len() > 1);
    assert_eq!(open.last(), Some(&false));
    assert!(open[..open.len() - 1].iter().all(|&open| open));
    reader.push(short[0]);
    assert!(!reader.is_receiving());
}

/// What is not yet taken is the receiver's state, so a copy made between a message and the
/// take has it: the events left of the list, and the changes.
#[test]
fn a_clone_keeps_what_is_not_taken() {
    let mut rig = Rig::new(room());
    rig.strike(0, 60);
    let _ = rig.receiver.take_changes();
    let _ = rig.receiver.receive_universal(Addressed {
        device_id: Recipient::AllCall,
        message: coarse_tuning(0x42),
    });
    assert!(rig.receiver.next_event().is_some());
    let mut copy = rig.receiver.clone();
    let left = rig.receiver.events();
    assert!(!left.is_empty());
    assert_eq!(copy.events(), left);
    let changes = rig.receiver.take_changes();
    assert!(changes.master && !changes.base.channels.contains(channel(0)));
    assert_eq!(copy.take_changes(), changes);
}

/// What `source` writes to `record`, and what it writes when asked again.
fn chases(
    source: &Rig,
    mut record: tutti_universal_sysex::receiver::Checkpoint,
    protocol: Protocol,
) -> [Vec<Ump>; 2] {
    [(), ()].map(|()| {
        let mut packets = Vec::new();
        let _ = source
            .receiver
            .chase_paced(&mut record, &mut ChaseCursor::new(protocol), |packet| {
                packets.push(packet);
                core::ops::ControlFlow::Continue(())
            })
            .expect("the same capacity");
        packets
    })
}

/// A record of a target that was sent `steps`.
fn sent_record(steps: &[Step]) -> tutti_universal_sysex::receiver::Checkpoint {
    let mut record = tutti_universal_sysex::receiver::Checkpoint::new(room());
    for step in steps {
        match step {
            Step::Voice(on, message) => record.record_sent(channel(*on), *message),
            Step::Universal(message) => record.record_sent_universal(&Addressed {
                device_id: Recipient::AllCall,
                message: **message,
            }),
            Step::Reset => record.reset(),
            Step::Name(..) | Step::TunedChannels(_) => {}
        }
    }
    record
}

#[test]
fn a_record_that_forgot_the_instrument_is_sent_what_a_new_one_is() {
    let new = || tutti_universal_sysex::receiver::Checkpoint::for_unknown_instrument(room());
    for seed in 0..200 {
        // The streams hold nothing that puts values back, so one Reset All Controllers ends the
        // source's, and the target was sent two.
        let reset_all = Step::Voice(
            0,
            control_change(ControllerNumber::RESET_ALL_CONTROLLERS, 0),
        );
        let mut steps = stream(seed, 300, 40);
        steps.push(reset_all.clone());
        let source = after(&steps, 0);
        let mut steps = stream(seed + 1000, 300, 40);
        steps.extend([reset_all.clone(), reset_all]);
        let mut forgot = sent_record(&steps);
        if seed % 2 == 0 {
            let _ = source
                .receiver
                .chase_paced(&mut forgot, &mut ChaseCursor::default(), |_| {
                    core::ops::ControlFlow::Continue(())
                })
                .expect("the same capacity");
        }
        assert_no_alloc(|| forgot.forget_instrument());
        assert!(forgot == new(), "seed {seed}");
        for protocol in [Protocol::Midi1, Protocol::Midi2] {
            assert_eq!(
                chases(&source, forgot.clone(), protocol),
                chases(&source, new(), protocol),
                "seed {seed} {protocol:?}"
            );
        }
    }
}
