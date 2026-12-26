//! Parameters kept by number (MIDI 1.0, Registered and Non-Registered Parameter Numbers;
//! M2-104 section 7.4.7).

use tutti_midi_receiver::{
    CapacityMismatch, ChannelItem, ChannelValue, Checkpoint, Parameter, ParameterCapacity,
};
use tutti_midi1::channel_voice::Message as Midi1;
use tutti_midi1::parameter_number::{Nrpn, Rpn};
use tutti_ump::Message;
use tutti_units::Losses;

use tutti_midi_set::Set;

use super::*;

const NRPNS: Config = Config {
    reads_nrpn: true,
    ..POLY
};

fn number(bank: u8, index: u8) -> (U7, U7) {
    (U7::new(bank).unwrap(), U7::new(index).unwrap())
}

fn registered_parameter(bank: u8, index: u8) -> Parameter {
    let (bank, index) = number(bank, index);
    Parameter::try_from(Rpn::new(bank, index)).unwrap()
}

fn assignable_parameter(bank: u8, index: u8) -> Parameter {
    let (bank, index) = number(bank, index);
    Parameter::try_from(Nrpn::new(bank, index)).unwrap()
}

fn assignable(bank: u8, index: u8, value: u32) -> ChannelVoice {
    let (bank, index) = number(bank, index);
    ChannelVoice::AssignableController {
        controller: Nrpn::new(bank, index),
        value: ControlValue::new(value),
    }
}

/// Feeds MIDI 1.0 Control Changes, and returns each value they set.
fn midi1(rig: &mut Rig, changes: &[(u8, u8)]) -> Vec<ChannelVoice> {
    let mut read = Vec::new();
    for &(controller, value) in changes {
        let message = Midi1::ControlChange {
            controller: ControllerNumber::new(controller).unwrap(),
            value: U7::new(value).unwrap(),
        };
        if let Some(voice) = rig.receiver.translate(channel(0), message) {
            rig.send(0, voice);
            read.push(voice);
        }
    }
    read
}

fn value(rig: &Rig, parameter: Parameter) -> Option<u32> {
    rig.receiver
        .parameter(channel(0), parameter)
        .map(ControlValue::get)
}

#[test]
fn a_parameter_kept_by_number_goes_through_every_operation() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    let fresh = receiver.clone();
    let (on, other) = (channel(0), channel(1));
    let registered_one = registered_parameter(0x3D, 2);
    let own = assignable_parameter(3, 4);
    receiver.receive(on, assignable(3, 4, 77), 1, |_| None);
    let changes = receiver.take_changes();
    assert_eq!(changes.parameters, Set::from([on]));
    assert!(changes.items.is_empty());
    let message = ChannelVoice::RegisteredController {
        controller: registered_one.rpn().unwrap(),
        value: ControlValue::new(5),
    };
    let _ = receiver.receive(on, message, 1, |_| None);
    let chased: Vec<_> = receiver.parameters(on).collect();
    assert_eq!(
        chased,
        [
            (registered_one, ControlValue::new(5)),
            (own, ControlValue::new(77))
        ]
    );
    assert_eq!(receiver.parameters(other).count(), 0);

    let saved = receiver.checkpoint();
    let mut into = Checkpoint::new(POLY);
    receiver.checkpoint_into(&mut into).unwrap();
    assert_eq!(into, saved);
    receiver.reset();
    assert_eq!(receiver.parameters(on).count(), 0);
    receiver.restore(&into).unwrap();
    assert_eq!(receiver.parameters(on).collect::<Vec<_>>(), chased);

    receiver.copy_channel(on, other, |_, _| Semitones::new(0.0));
    assert_eq!(receiver.parameters(other).collect::<Vec<_>>(), chased);

    let mut successor = fresh.clone();
    let mut messages = Vec::new();
    receiver.chase(|ump| messages.push(ump));
    for ump in messages {
        let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() else {
            panic!("a chase message is MIDI 2.0 channel voice");
        };
        let _ = successor.receive(address.channel, voice, 2, |_| None);
    }
    assert_eq!(successor.parameters(on).collect::<Vec<_>>(), chased);

    receiver.return_item(on, own, &POLY.start, |_, _| Semitones::new(0.0));
    assert_eq!(receiver.parameter(on, own), None);
    assert_eq!(receiver.parameters(on).count(), 1);
    receiver.reset_channel(on, &POLY.start);
    assert_eq!(receiver.parameters(on).count(), 0);
    assert_eq!(receiver.parameters(other).count(), 2);
}

/// A full receiver takes new values of what it has and refuses, and counts, a new number.
#[test]
fn a_full_receiver_refuses_and_counts_a_new_number() {
    let config = Config {
        parameters: ParameterCapacity::new(2).unwrap(),
        ..POLY
    };
    let mut rig = Rig::new(config);
    rig.send(0, assignable(3, 1, 1));
    rig.send(1, assignable(3, 1, 2));
    rig.send(0, assignable(3, 2, 3));
    assert_eq!(value(&rig, assignable_parameter(3, 2)), None);
    assert_eq!(rig.receiver.losses(), Losses::lost(1));
    rig.send(0, assignable(3, 1, 4));
    assert_eq!(value(&rig, assignable_parameter(3, 1)), Some(4));
    assert_eq!(rig.receiver.losses(), Losses::lost(1));

    let mut roomier = Receiver::<u32>::new(Group::MIN, POLY);
    let mismatch = CapacityMismatch::Parameters {
        checkpoint: config.parameters,
        receiver: POLY.parameters,
    };
    assert_eq!(roomier.restore(&rig.receiver.checkpoint()), Err(mismatch));
    let mut into = Checkpoint::new(config);
    assert!(roomier.checkpoint_into(&mut into).is_err());
}

/// M2-104 section 7.4.8: a Relative Controller adds to the value, and stops at either end; a
/// number with no value yet steps from 0.
#[test]
fn a_relative_controller_steps_a_parameter() {
    let mut rig = Rig::new(POLY);
    let (bank, index) = number(3, 4);
    let step = |data| ChannelVoice::RelativeAssignableController {
        controller: Nrpn::new(bank, index),
        data,
    };
    rig.send(0, step(10));
    assert_eq!(value(&rig, assignable_parameter(3, 4)), Some(10));
    rig.send(0, step(-11));
    assert_eq!(value(&rig, assignable_parameter(3, 4)), Some(0));
    let (bank, index) = number(0x3D, 1);
    let step = ChannelVoice::RelativeRegisteredController {
        controller: Rpn::new(bank, index),
        data: 7,
    };
    rig.send(0, step);
    assert_eq!(value(&rig, registered_parameter(0x3D, 1)), Some(7));
}

/// RP-018: Data Increment and Decrement step the selected parameter's value by one of its 14
/// bits, the Per-Note Pitch Bend Sensitivity (RPN 00/07) and a number kept by itself alike.
#[test]
fn a_data_step_moves_a_parameter_kept_by_number_and_the_per_note_range() {
    let mut rig = Rig::new(NRPNS);
    midi1(&mut rig, &[(99, 3), (98, 4), (96, 0), (96, 0), (97, 0)]);
    assert_eq!(value(&rig, assignable_parameter(3, 4)), Some(1 << 18));
    midi1(&mut rig, &[(101, 0x3D), (100, 9), (96, 0)]);
    assert!(value(&rig, registered_parameter(0x3D, 9)).is_some_and(|value| value > 0));
    let before = rig
        .receiver
        .channel(channel(0))
        .per_note_pitch_bend_sensitivity();
    midi1(&mut rig, &[(101, 0), (100, 7), (97, 0)]);
    let after = rig
        .receiver
        .channel(channel(0))
        .per_note_pitch_bend_sensitivity();
    assert!(after < before, "{before:?} {after:?}");
}

/// M2-104 Appendix D.3.3 completes a lone CC 38 with the latest CC 6; a receiver knows the
/// selected parameter's value, so there the LSB fine-tunes that parameter.
#[test]
fn a_lone_data_entry_lsb_fine_tunes_the_selected_parameter() {
    let mut rig = Rig::new(NRPNS);
    // Fine Tuning 0x50 00, then a select of the Pitch Bend Sensitivity and its cents alone.
    midi1(&mut rig, &[(101, 0), (100, 1), (6, 0x50), (38, 0)]);
    midi1(&mut rig, &[(101, 0), (100, 0), (38, 50)]);
    let range = rig.receiver.channel(channel(0)).pitch_bend_sensitivity();
    assert_eq!(range, Semitones::new(2.5));
    // The same for a number kept by itself.
    midi1(&mut rig, &[(99, 3), (98, 4), (6, 0x20), (38, 0)]);
    midi1(&mut rig, &[(101, 0), (100, 1), (99, 3), (98, 4), (38, 1)]);
    assert_eq!(
        value(&rig, assignable_parameter(3, 4)),
        Some(ControlValue::from(tutti_midi1::U14::new((0x20 << 7) | 1).unwrap()).get())
    );
    assert!(
        rig.receiver
            .moved(channel(0))
            .contains(ChannelItem::Value(ChannelValue::FineTuning))
    );
}
