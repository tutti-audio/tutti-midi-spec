//! A fresh receiver given a chase and the parser state of the MIDI 1.0 input reads what follows
//! as the one that read everything does, over seeded streams in either Protocol.

use super::checkpoint::{Step, apply, end_notes};
use super::protocol::{SEEDS, chase, feed, history, small, tunings};
use super::returns::paced;
use super::*;
use tutti_ump::Ump;
use tutti_ump::midi2::BendValue;
use tutti_ump::stream::Protocol;
use tutti_universal_sysex::tuning::{FrequencyData, KeyTable, Name, NonRealTime};

/// The chase of `receiver` without the Control Changes that write the value a channel starts
/// with: a drum channel keeps that such a number was told, and no chase has to say so.
fn says_something(receiver: &Receiver<u32>) -> Vec<Ump> {
    let fresh = Receiver::<u32>::new(Group::MIN, small(config()));
    let fresh = fresh.universal_receiver().channel_voice_receiver();
    let mut packets = chase(receiver);
    packets.retain(|ump| match ump.decode() {
        Ok(tutti_ump::Message::Midi2ChannelVoice(
            address,
            ChannelVoice::ControlChange { controller, value },
        )) => fresh.channel(address.channel).controller(controller) != value,
        _ => true,
    });
    packets
}

/// A successor given the chase and the parser state at a split reads what follows as the one
/// that read everything does: their chases agree packet for packet afterwards.
fn a_successor_reads_on(midi1: bool) {
    for seed in 0..SEEDS {
        let steps = history(seed, midi1);
        // A step's id is its place, so every id is below the count.
        let ids = u32::try_from(steps.len()).unwrap();
        for split in (40..steps.len() - 60).step_by(37) {
            let mut full = {
                let mut full = Receiver::new(Group::MIN, small(config()));
                for (id, step) in (0..).zip(&steps[..split]) {
                    apply(&mut full, step, id);
                }
                full
            };
            end_notes(&mut full, ids);
            let mut successor = Receiver::new(Group::MIN, small(config()));
            feed(&mut successor, &chase(&full), midi1);
            successor.restore_parser_state(&full.parser_state());
            for (id, step) in (0..).zip(&steps).skip(split).take(60) {
                apply(&mut successor, step, id);
                apply(&mut full, step, id);
            }
            end_notes(&mut successor, ids);
            end_notes(&mut full, ids);
            assert_eq!(
                says_something(&successor),
                says_something(&full),
                "MIDI 1.0 {midi1}, seed {seed}, at {split}"
            );
        }
    }
}

#[test]
fn a_successor_with_the_parser_state_reads_on_in_midi2() {
    a_successor_reads_on(false);
}

#[test]
fn a_successor_with_the_parser_state_reads_on_in_midi1() {
    a_successor_reads_on(true);
}

/// Each Master setting, at the ID it was set on, is what a successor has after the chase: after
/// the System On, which would return those of the All Call ID.
#[test]
fn a_successor_has_the_master_settings() {
    let own = Recipient::Device(DeviceId::DEFAULT);
    let value = |value| U14::new(value).unwrap();
    let mut receiver = Receiver::<u32>::new(Group::MIN, config());
    for (device_id, message) in [
        (ALL, general_midi(gm::Mode::Level2SystemOn)),
        (
            ALL,
            device_message(device_control::Message::MasterVolume(value(100))),
        ),
        (
            own,
            device_message(device_control::Message::MasterVolume(value(200))),
        ),
        (
            ALL,
            device_message(device_control::Message::MasterBalance(value(300))),
        ),
        (
            own,
            device_message(device_control::Message::MasterBalance(value(400))),
        ),
        (
            ALL,
            device_message(device_control::Message::MasterFineTuning(value(500))),
        ),
        (ALL, coarse_tuning(0x42)),
    ] {
        receiver.receive_universal(Addressed { device_id, message });
    }
    let mut successor = Receiver::<u32>::new(Group::MIN, config());
    feed(&mut successor, &chase(&receiver), false);
    assert_eq!(
        successor.universal_receiver().master(),
        receiver.universal_receiver().master()
    );
}

/// The tunings are all a successor has after the chase, at every place of a stream: the programs,
/// the Scale/Octave offsets and the equal temperament a System message leaves.
#[test]
fn a_successor_has_the_tunings() {
    for midi1 in [false, true] {
        for seed in 0..SEEDS {
            let steps = history(seed, midi1);
            let mut full = Receiver::new(Group::MIN, small(config()));
            for (id, step) in (0..).zip(&steps) {
                apply(&mut full, step, id);
                if id % 7 != 0 {
                    continue;
                }
                let packets = chase(&full);
                assert!(packets.len() <= small(config()).chase_messages());
                let mut successor = Receiver::new(Group::MIN, small(config()));
                feed(&mut successor, &packets, midi1);
                let case = || format!("MIDI 1.0 {midi1}, seed {seed}, after {id}");
                assert_eq!(tunings(&successor), tunings(&full), "{}", case());
            }
        }
    }
}

/// A store into program 0 of bank 0 ends the equal temperament a System message leaves, and a
/// selection ends it for its Channel: a successor has the Channels in it that the receiver has,
/// whichever of the three came last.
#[test]
fn a_successor_plays_equal_temperament_where_the_receiver_does() {
    let config = small(own_mode(true));
    let mut table = KeyTable::equal_temperament();
    table.set(key(60), FrequencyData::nearest(Semitones::new(60.5)));
    let dump = Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(
        NonRealTime::KeyBasedTuningDump {
            bank: U7::MIN,
            program: U7::MIN,
            name: Name::BLANK,
            table,
        },
    ));
    let select = ChannelVoice::RegisteredController {
        controller: Rpn::TUNING_PROGRAM_SELECT,
        value: ControlValue::MIN,
    };
    let stored = Step::Universal(Box::new(dump));
    let off = Step::Universal(Box::new(general_midi(gm::Mode::SystemOff)));
    let on = Step::Universal(Box::new(general_midi(gm::Mode::Level2SystemOn)));
    let select = Step::Voice(1, select);
    for steps in [
        vec![stored.clone(), off.clone()],
        vec![stored.clone(), on.clone()],
        vec![on.clone(), stored.clone()],
        vec![stored.clone(), off, select.clone()],
        vec![stored, on, select],
    ] {
        let mut full = Receiver::new(Group::MIN, config);
        for (id, step) in (0..).zip(&steps) {
            apply(&mut full, step, id);
        }
        let mut successor = Receiver::new(Group::MIN, config);
        feed(&mut successor, &chase(&full), false);
        assert_eq!(tunings(&successor), tunings(&full), "{}", steps.len());
    }
}

/// How far a note bent all the way up by its Per-Note Pitch Bend sounds from its key on
/// `receiver`: the Per-Note Pitch Bend Sensitivity.
fn per_note_reach(receiver: &mut Receiver<u32>) -> Option<Semitones> {
    let (note, id) = (key(60), 7);
    apply(receiver, &Step::Voice(0, note_on(60)), id);
    let bend = ChannelVoice::PerNotePitchBend {
        note,
        value: BendValue::new(u32::MAX),
    };
    apply(receiver, &Step::Voice(0, bend), id);
    receiver
        .universal_receiver()
        .channel_voice_receiver()
        .pitch(id)
}

/// The Per-Note Pitch Bend Sensitivity (RPN 00/07) is chased, and goes back with a return to the start.
#[test]
fn the_per_note_pitch_bend_sensitivity_is_chased_to_a_position_and_to_the_start() {
    let config = small(config());
    let range = ChannelVoice::RegisteredController {
        controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
        value: ControlValue::new(12 << 25),
    };
    let mut told = Receiver::new(Group::MIN, config);
    apply(&mut told, &Step::Voice(0, range), 0);

    let mut successor = Receiver::new(Group::MIN, config);
    feed(&mut successor, &chase(&told), false);
    assert_eq!(
        per_note_reach(&mut successor),
        per_note_reach(&mut told.clone())
    );

    let fresh = Receiver::new(Group::MIN, config);
    end_notes(&mut successor, 8);
    let back = paced(&fresh, &mut successor.checkpoint(), Protocol::Midi2, false);
    feed(&mut successor, &back, false);
    assert_eq!(
        per_note_reach(&mut successor),
        per_note_reach(&mut fresh.clone())
    );
}
