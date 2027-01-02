//! A receiver restored from a checkpoint is, apart from its notes, the one that read the
//! whole stream.

use assert_no_alloc::assert_no_alloc;
use tutti_general_midi::slot_path;
use tutti_midi_receiver::{Reset, ResetList, ResetLists, ResetValues, Unlisted};
use tutti_midi1::channel_voice::Message as Midi1;
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::{Message, Ump};
use tutti_universal_sysex::controller_destination_setting::ControlSource;
use tutti_universal_sysex::receiver::CapacityMismatch;
use tutti_universal_sysex::tuning::Count;

use super::destinations::{routed, setting};
use super::effects::global_parameters;
use super::keys::key_message;
use super::*;
use tutti_general_midi::receiver::Changes;
use tutti_general_midi::receiver::ChaseCursor;
use tutti_ump::stream::Protocol;
use tutti_universal_sysex::Addressed;
use tutti_universal_sysex::Recipient;

/// What a stream does to a receiver.
#[derive(Clone, Debug)]
pub(super) enum Step {
    /// A MIDI 2.0 message.
    Voice(u8, ChannelVoice),
    /// A MIDI 1.0 message, read through `translate`.
    Midi1(u8, Midi1),
    Universal(Box<Universal>),
    /// To the device's own ID.
    Own(Box<Universal>),
}

fn midi1_control(controller: u8, value: u8) -> Midi1 {
    Midi1::ControlChange {
        controller: ControllerNumber::new(controller).unwrap(),
        value: u7(value),
    }
}

/// `length` steps on a Melody Channel and the two switchable ones, the keys from `lowest` up,
/// picked by a linear congruential generator from `seed`: notes, Program Changes that move a
/// Channel's role, controllers, pedals and modes, registered parameters and their MIDI 1.0
/// halves, Controller Destination Settings, Key-Based Instrument Controls, the Reverb and
/// Chorus, Master Tuning and System messages.
pub(super) fn stream(mut seed: u64, length: usize, lowest: u8) -> Vec<Step> {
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
            let on = pick!([0, 9, 10]);
            let number = lowest + random(6) as u8;
            let word = random(1 << 32) as u32;
            let seven = random(128) as u8;
            match random(22) {
                0..=2 => Step::Voice(on, note_on(number)),
                3 => Step::Voice(on, note_off(number)),
                4 => {
                    let bank = pick!([PERCUSSION_BANK, SOUND_SET_BANK]);
                    Step::Voice(on, program_change(pick!([0, 8, 48, 56]), Some(bank)))
                }
                5 | 6 => {
                    let controller = pick!([
                        1, 2, 5, 7, 8, 10, 11, 64, 65, 66, 67, 68, 71, 74, 84, 91, 93
                    ]);
                    let value = match controller {
                        84 => number,
                        64..=68 => pick!([0, 127]),
                        _ => seven,
                    };
                    Step::Voice(on, control_change(controller, value))
                }
                7 => {
                    let controller = pick!([121, 123, 126, 127]);
                    let value = if controller == 126 { 1 } else { 0 };
                    Step::Voice(on, control_change(controller, value))
                }
                8 => Step::Voice(
                    on,
                    pick!([
                        ChannelVoice::PitchBend(BendValue::new(word)),
                        ChannelVoice::ChannelPressure(ControlValue::new(word)),
                    ]),
                ),
                9 => {
                    let select = pick!([(101, 0), (100, 0), (100, 1), (100, 5), (99, 120)]);
                    Step::Midi1(on, midi1_control(select.0, select.1))
                }
                10 | 11 => {
                    let controller = pick!([6, 38, 96, 97, 0, 32, 88]);
                    Step::Midi1(on, midi1_control(controller, seven))
                }
                12 => Step::Midi1(on, Midi1::ProgramChange(u7(seven))),
                13 => {
                    let source = pick!([
                        ControlSource::ChannelPressure,
                        routed(1),
                        routed(2),
                        routed(71),
                    ]);
                    let pair = (random(6) as u8, 0x40 + random(8) as u8);
                    Step::Universal(Box::new(setting(source, on, &[pair])))
                }
                14 => {
                    let control = (pick!([7, 10, 91, 93]), seven);
                    Step::Universal(Box::new(key_message(
                        on,
                        lowest + random(6) as u8,
                        &[control],
                    )))
                }
                15 => Step::Universal(Box::new(global_parameters(
                    slot_path::reverb(),
                    &[(random(2) as u8, pick!([0, 1, 2, 3, 4, 8]))],
                ))),
                16 => Step::Universal(Box::new(global_parameters(
                    slot_path::chorus(),
                    &[(random(5) as u8, random(6) as u8)],
                ))),
                17 => Step::Universal(Box::new(coarse_tuning(0x3C + random(8) as u8))),
                18 if random(6) == 0 => Step::Universal(Box::new(general_midi(pick!([
                    gm::Mode::SystemOn,
                    gm::Mode::Level2SystemOn,
                    gm::Mode::SystemOff,
                ])))),
                _ => Step::Voice(on, note_on(number)),
            }
        })
        .collect()
}

/// Applies `step`, a Note On as the strike `id`, and writes down what came of it.
pub(super) fn apply(receiver: &mut Receiver<u32>, step: &Step, id: u32) -> String {
    let voice = |receiver: &mut Receiver<u32>, on, message| {
        let note = receiver.receive(channel(on), message, id, |mut keys| {
            keys.next_back().map(|key| key.id)
        });
        format!("{note:?} {:?}", all(receiver))
    };
    match step.clone() {
        Step::Voice(on, message) => voice(receiver, on, message),
        Step::Midi1(on, message) => match receiver.translate(channel(on), message) {
            Some(message) => format!("{message:?} {}", voice(receiver, on, message)),
            None => "kept".into(),
        },
        Step::Universal(message) => heard(receiver, ALL, *message),
        Step::Own(message) => heard(receiver, Recipient::Device(DeviceId::DEFAULT), *message),
    }
}

fn heard(receiver: &mut Receiver<u32>, device_id: Recipient, message: Universal) -> String {
    let reply = receiver.receive_universal(Addressed { device_id, message });
    format!("{reply:?} {:?}", all(receiver))
}

/// Everything the last call reports: what it changed, and its events.
fn all(receiver: &mut Receiver<u32>) -> (Changes, Vec<tutti_midi_receiver::Event<u32>>) {
    let changes = receiver.take_changes();
    let events = core::iter::from_fn(|| receiver.next_event()).collect();
    (changes, events)
}

pub(super) fn after(steps: &[Step], first: u32) -> Receiver<u32> {
    let mut receiver = Receiver::new(Group::MIN, config());
    for (id, step) in (first..).zip(steps) {
        apply(&mut receiver, step, id);
    }
    receiver
}

/// Lifts every key and ends every sound of the ids below `ids`.
pub(super) fn end_notes(receiver: &mut Receiver<u32>, ids: u32) {
    for on in MidiChannel::all() {
        let down: Vec<NoteNumber> = receiver
            .universal_receiver()
            .channel_voice_receiver()
            .channel_notes()
            .keys_down(on)
            .map(|down| down.key)
            .collect();
        for number in down {
            let off = ChannelVoice::note_off(number, Velocity::CENTER);
            receiver.receive(on, off, ids, |_| None);
        }
    }
    for id in 0..ids {
        receiver.end(id);
    }
}

/// What the receiver says of its Channels and effects, and what it would tell a fresh one.
fn told(receiver: &Receiver<u32>) -> (Vec<String>, Vec<Ump>) {
    let mut channels = vec![format!(
        "{:?} {:?} {:?}",
        receiver.reverb(),
        receiver.chorus(),
        receiver.universal_receiver().master()
    )];
    for on in MidiChannel::all() {
        let keys: Vec<_> = (0..128)
            .map(|number| receiver.key_controls(on, key(number)))
            .collect();
        let voice = receiver.universal_receiver().channel_voice_receiver();
        channels.push(format!(
            "{:?} {keys:?}",
            (
                receiver.role(on),
                receiver.program(on),
                receiver.universal_receiver().controller_destinations(on),
                receiver.universal_receiver().selected_registered(on),
                voice.channel(on),
                voice.channel_pitch(on),
            )
        ));
    }
    let mut chase = Vec::new();
    receiver.chase(|ump| chase.push(ump));
    (channels, chase)
}

/// General MIDI 2's status, roles, programs, controllers, destinations, key controls and
/// effects, after a jump.
#[test]
fn a_restored_receiver_goes_on_as_the_one_that_read_everything() {
    const PREFIX: u32 = 900;
    let steps = stream(1, PREFIX as usize, 40);
    let follow_up = stream(2, 200, 40);
    for split in (0..PREFIX as usize).step_by(97) {
        let mut full = after(&steps[..split], 0);
        let checkpoint = full.checkpoint();
        // One that was elsewhere, with notes sounding.
        let mut jumped = after(&stream(3 + split as u64, 150, 40), 0);
        assert_no_alloc(|| jumped.restore(&checkpoint)).expect("the same room");
        let voice = jumped.universal_receiver().channel_voice_receiver();
        assert_eq!(voice.channel_notes().sounding_notes().count(), 0);
        end_notes(&mut full, PREFIX);
        let _ = (jumped.take_changes(), full.take_changes());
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
    let small = Capacity::new(Count::new(1).unwrap(), Count::new(1).unwrap());
    let other = Config {
        tuning: small,
        ..config()
    };
    let checkpoint = Receiver::<u32>::new(Group::MIN, other).checkpoint();
    let mut rig = Rig::new(config());
    rig.strike(0, 60);
    rig.drum_set(10, 8);
    let before = told(&rig.receiver);
    assert_eq!(
        rig.receiver.restore(&checkpoint),
        Err(CapacityMismatch::Tuning {
            checkpoint: small,
            receiver: config().tuning,
        })
    );
    assert_eq!(told(&rig.receiver), before);
}

/// What `source` writes to `record`, and what it writes when asked again.
fn chases(
    source: &Receiver<u32>,
    mut record: tutti_general_midi::receiver::Checkpoint,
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
fn sent_record(steps: &[Step]) -> tutti_general_midi::receiver::Checkpoint {
    let mut record = tutti_general_midi::receiver::Checkpoint::new(config());
    for step in steps {
        match step.clone() {
            Step::Voice(on, message) => record.record_sent(channel(on), message),
            Step::Midi1(on, message) => {
                if let Some(voice) = record.translate(channel(on), message) {
                    record.record_sent(channel(on), voice);
                }
            }
            Step::Universal(message) => record.record_sent_universal(&Addressed {
                device_id: ALL,
                message: *message,
            }),
            Step::Own(message) => record.record_sent_universal(&Addressed {
                device_id: Recipient::Device(DeviceId::DEFAULT),
                message: *message,
            }),
        }
    }
    record
}

#[test]
fn a_record_that_forgot_the_instrument_is_sent_what_a_new_one_is() {
    let new = || tutti_general_midi::receiver::Checkpoint::for_unknown_instrument(config());
    for seed in 0..200 {
        let source = after(&stream(seed, 300, 40), 0);
        let mut forgot = sent_record(&stream(seed + 1000, 300, 40));
        match seed % 3 {
            0 => {
                let _ = source
                    .chase_paced(&mut forgot, &mut ChaseCursor::default(), |_| {
                        core::ops::ControlFlow::Continue(())
                    })
                    .expect("the same capacity");
            }
            // A target that was reset, which the record keeps a count of.
            1 => forgot.reset(),
            _ => {}
        }
        assert_no_alloc(|| forgot.forget_instrument());
        for protocol in [Protocol::Midi1, Protocol::Midi2] {
            assert_eq!(
                chases(&source, forgot.clone(), protocol),
                chases(&source, new(), protocol),
                "seed {seed} {protocol:?}"
            );
        }
    }
}

/// What the target does on a Reset All Controllers, and what the record lost, are nothing it was
/// sent.
#[test]
fn a_record_that_forgot_the_instrument_keeps_its_reset_lists_and_losses() {
    static KEEPS_MODULATION: ResetList = ResetList {
        controllers: &[(ControllerNumber::MODULATION_WHEEL, Reset::Keep)],
        parameters: &[],
        settings: &[],
        unlisted: Unlisted::Rp015,
        values: ResetValues::Any,
    };
    let mut lists = ResetLists::NONE;
    lists.push(&KEEPS_MODULATION).unwrap();
    let config = config().with_nrpn();
    let mut record = tutti_general_midi::receiver::Checkpoint::new(config);
    record.set_reset_lists(channel(0), lists).unwrap();
    // More parameters than a receiver has room for.
    for bank in 0..32 {
        for index in 0..128 {
            let parameter = ChannelVoice::AssignableController {
                controller: Nrpn::new(u7(bank), u7(index)),
                value: ControlValue::MAX,
            };
            record.record_sent(channel(0), parameter);
        }
    }
    let lost = record.losses();
    assert_ne!(lost, Losses::ZERO);

    assert_no_alloc(|| record.forget_instrument());
    assert_eq!(record.losses(), lost);

    // The list keeps the Modulation Wheel over a Reset All Controllers, so a chase to a record
    // that was sent both has it still to write only if the list is gone.
    let modulation = ChannelVoice::control_change(
        ControllerNumber::MODULATION_WHEEL,
        ControlValue::new(0xC800_0000),
    );
    let reset =
        ChannelVoice::control_change(ControllerNumber::RESET_ALL_CONTROLLERS, ControlValue::MIN);
    record.record_sent(channel(0), modulation);
    record.record_sent(channel(0), reset);
    let mut source = Receiver::<u32>::new(Group::MIN, config);
    source.receive(channel(0), modulation, 0, |_| None);
    let written = chases(&source, record, Protocol::Midi2);
    let modulation = Ump::from(Message::midi2(
        tutti_ump::Address {
            group: Group::MIN,
            channel: channel(0),
        },
        modulation,
    ));
    assert!(!written[0].contains(&modulation), "{written:?}");
}
