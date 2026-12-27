//! Key-Based Instrument Control (CA-023): the values of single keys.

use tutti_universal_sysex::key_based_instrument_control::{
    Control, ControllerNumber as KeyController, Message,
};
use tutti_universal_sysex::receiver::{CapacityMismatch, KeyValueCapacity};

use super::*;

fn value(controller: KeyController, value: u8) -> Control {
    Control {
        controller,
        value: U7::new(value).unwrap(),
    }
}

/// A message that gives `controls` to `number` of channel `on`.
fn given(on: u8, number: u8, controls: &[Control]) -> Addressed {
    let message = controls
        .iter()
        .try_fold(
            Message::new(channel(on), key(number)),
            |message, &control| message.with_control(control),
        )
        .unwrap();
    Addressed {
        device_id: Recipient::AllCall,
        message: Universal::RealTime(universal::RealTime::KeyBasedInstrumentControl(message)),
    }
}

fn values(receiver: &Receiver<u32>, on: u8, number: u8) -> Vec<Control> {
    receiver.key_values(channel(on), key(number)).collect()
}

fn receiver(config: Config) -> Receiver<u32> {
    Receiver::new(Group::MIN, config)
}

fn program(receiver: &mut Receiver<u32>, on: u8, program: u8) {
    let message = ChannelVoice::ProgramChange {
        program: U7::new(program).unwrap(),
        bank: None,
    };
    receiver.receive(channel(on), message, 0, |_| None);
}

/// CA-023: each pair of a message is its key's alone, and a later one for the same controller
/// replaces it. 78H and 79H are Fine and Coarse Tuning here, and kept like the others.
#[test]
fn a_key_has_the_values_its_messages_gave() {
    let mut receiver = receiver(config(poly(16)));
    let pan = KeyController::PAN;
    receiver.receive_universal(given(
        9,
        36,
        &[value(KeyController::COARSE_TUNING, 66), value(pan, 1)],
    ));
    receiver.receive_universal(given(9, 36, &[value(pan, 127)]));
    assert_eq!(
        values(&receiver, 9, 36),
        [value(pan, 127), value(KeyController::COARSE_TUNING, 66)]
    );
    assert_eq!(receiver.key_value(channel(9), key(36), pan), U7::new(127));
    assert_eq!(values(&receiver, 9, 37), []);
    assert_eq!(values(&receiver, 8, 36), []);
    assert_eq!(receiver.take_changes().keys, Set::from([channel(9)]));
}

/// CA-023: a new sound set starts with its own values. The same program again is no new one.
#[test]
fn another_program_returns_the_keys_to_the_instrument_s_own() {
    let mut receiver = receiver(config(poly(16)));
    let one = value(KeyController::REVERB_SEND, 9);
    program(&mut receiver, 9, 1);
    receiver.receive_universal(given(9, 36, &[one]));
    program(&mut receiver, 9, 1);
    receiver.receive(
        channel(9),
        ChannelVoice::ChannelPressure(ControlValue::MAX),
        0,
        |_| None,
    );
    assert_eq!(values(&receiver, 9, 36), [one]);
    let _ = receiver.take_changes();
    program(&mut receiver, 9, 2);
    assert_eq!(values(&receiver, 9, 36), []);
    assert!(receiver.take_changes().keys.contains(channel(9)));
}

/// A channel's values are cleared alone, and said to have changed where it had any.
#[test]
fn a_channel_s_key_values_are_cleared() {
    let mut receiver = receiver(config(poly(16)));
    let one = value(KeyController::REVERB_SEND, 9);
    receiver.receive_universal(given(9, 36, &[one]));
    receiver.receive_universal(given(8, 36, &[one]));
    let _ = receiver.take_changes();
    assert!(receiver.has_key_values(channel(9)));
    receiver.clear_key_values(channel(9));
    receiver.clear_key_values(channel(7));
    assert!(!receiver.has_key_values(channel(9)));
    assert_eq!(values(&receiver, 8, 36), [one]);
    assert_eq!(receiver.take_changes().keys, Set::from([channel(9)]));
}

/// A channel that is not keyed ignores the message.
#[test]
fn a_channel_that_is_not_keyed_takes_no_values() {
    let mut receiver = receiver(config(poly(16)));
    let one = value(KeyController::CHORUS_SEND, 9);
    receiver.set_keyed_channels(Set::from([channel(9)]));
    receiver.receive_universal(given(0, 36, &[one]));
    receiver.receive_universal(given(9, 36, &[one]));
    receiver.set_keyed_channels(MidiChannel::all().collect());
    assert_eq!(values(&receiver, 0, 36), []);
    assert_eq!(values(&receiver, 9, 36), [one]);
}

/// A reset and a cleared channel have no values, RP-015's Reset All Controllers leaves them, a
/// copied channel has its source's and a checkpoint brings them back.
#[test]
fn the_values_are_saved_copied_and_reset() {
    let mut receiver = receiver(config(poly(16)));
    let one = value(KeyController::NOTE_VOLUME, 9);
    receiver.receive_universal(given(9, 36, &[one]));
    receiver.reset_controllers(channel(9));
    receiver.copy_channel(channel(9), channel(2));
    assert_eq!(values(&receiver, 2, 36), [one]);
    let saved = receiver.checkpoint();
    receiver.clear_channel(channel(9));
    assert_eq!(values(&receiver, 9, 36), []);
    receiver.restore(&saved).unwrap();
    assert_eq!(values(&receiver, 9, 36), [one]);
    receiver.reset();
    assert_eq!(values(&receiver, 9, 36), []);
    assert_eq!(values(&receiver, 2, 36), []);
}

/// A value there is no room for is refused and counted, one already kept still takes a new
/// value, and a checkpoint of other room is not taken.
#[test]
fn a_value_with_no_room_is_counted() {
    let small = Config {
        key_values: KeyValueCapacity::new(1).unwrap(),
        ..config(poly(16))
    };
    let mut receiver = receiver(small);
    let pan = KeyController::PAN;
    receiver.receive_universal(given(9, 36, &[value(pan, 1)]));
    let before = receiver.losses();
    receiver.receive_universal(given(9, 37, &[value(pan, 2)]));
    receiver.receive_universal(given(9, 36, &[value(pan, 3)]));
    assert_eq!(values(&receiver, 9, 37), []);
    assert_eq!(values(&receiver, 9, 36), [value(pan, 3)]);
    assert_eq!(receiver.losses().refused - before.refused, 1);

    let other = Receiver::<u32>::new(Group::MIN, config(poly(16))).checkpoint();
    assert!(matches!(
        receiver.restore(&other),
        Err(CapacityMismatch::KeyValues { .. })
    ));
    assert_eq!(values(&receiver, 9, 36), [value(pan, 3)]);
}
