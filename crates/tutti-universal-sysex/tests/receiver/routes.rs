//! Controller Destination Setting (CA-022): the routings, the controller that does their work,
//! and the pitch they give.

use tutti_midi1::channel_voice::Message as Midi1;
use tutti_ump::reserved::MaybeReserved;
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlSource, ControlledParameter, Destination,
};

use super::*;

/// The `rr` byte of a Pitch Control of `semitones` (General MIDI 2 section 4.6: 40H is none).
fn pitch_range(semitones: i8) -> U7 {
    U7::new(0x40_u8.saturating_add_signed(semitones)).unwrap()
}

/// A message that routes `source` of channel `on` to `semitones` of pitch.
fn routing(source: ControlSource, on: u8, semitones: i8) -> Addressed {
    let message = setting::Message::new(source, channel(on))
        .with_destination(Destination {
            parameter: MaybeReserved::Value(ControlledParameter::Pitch),
            range: pitch_range(semitones),
        })
        .unwrap();
    Addressed {
        device_id: Recipient::AllCall,
        message: Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message)),
    }
}

fn control(number: u8) -> ControlSource {
    ControlSource::ControlChange(setting::ControllerNumber::new(number).unwrap())
}

fn number(number: u8) -> ControllerNumber {
    ControllerNumber::new(number).unwrap()
}

/// A Control Change of `value` at full 32-bit scale or none.
fn full(controller: u8, on: bool) -> ChannelVoice {
    let value = if on {
        ControlValue::MAX
    } else {
        ControlValue::MIN
    };
    ChannelVoice::control_change(number(controller), value)
}

fn receiver() -> Receiver<u32> {
    Receiver::new(Group::MIN, config(poly(16)))
}

fn read(receiver: &mut Receiver<u32>, message: ChannelVoice, id: u32) -> Vec<Event<u32>> {
    receiver.receive(channel(0), message, id, |_| None);
    receiver.events()
}

fn set(receiver: &mut Receiver<u32>, message: Addressed) {
    receiver.receive_universal(message);
    receiver.events();
}

fn volume(receiver: &Receiver<u32>) -> ControlValue {
    receiver
        .channel_voice_receiver()
        .channel(channel(0))
        .controller(ControllerNumber::CHANNEL_VOLUME)
}

fn position(receiver: &Receiver<u32>) -> ControlValue {
    receiver
        .controller_destinations(channel(0))
        .control_change
        .unwrap()
        .position
}

fn pitch(receiver: &Receiver<u32>, id: u32) -> f64 {
    receiver.channel_voice_receiver().pitch(id).unwrap().get()
}

/// General MIDI 2 section 4.6.2: a routed controller does only what its message says. Routed
/// Channel Volume leaves the volume, and moves the pitch by its range times its position.
#[test]
fn a_routed_controller_does_its_destinations_alone() {
    let mut receiver = receiver();
    let start = volume(&receiver);
    read(&mut receiver, note_on(60), 1);
    set(&mut receiver, routing(control(7), 0, 12));
    assert_eq!(position(&receiver), start);
    let _ = receiver.take_changes();

    read(&mut receiver, full(7, true), 2);
    assert_eq!(volume(&receiver), start);
    assert_eq!(position(&receiver), ControlValue::MAX);
    assert_eq!(pitch(&receiver, 1), 72.0);
    let changes = receiver.take_changes();
    assert!(changes.routes.contains(channel(0)));
    assert!(changes.base.controllers.contains(number(7)));

    read(&mut receiver, full(7, false), 3);
    assert_eq!(pitch(&receiver, 1), 60.0);
}

/// Channel Pressure's range and the controller's add, each times its own input.
#[test]
fn pressure_and_the_controller_add_their_pitch() {
    let mut receiver = receiver();
    read(&mut receiver, note_on(60), 1);
    set(
        &mut receiver,
        routing(ControlSource::ChannelPressure, 0, -5),
    );
    set(&mut receiver, routing(control(1), 0, 12));
    read(&mut receiver, full(1, true), 2);
    assert_eq!(pitch(&receiver, 1), 72.0);
    read(
        &mut receiver,
        ChannelVoice::ChannelPressure(ControlValue::MAX),
        3,
    );
    assert_eq!(pitch(&receiver, 1), 67.0);
}

/// A poly pressure's range moves the note of that key alone, by the key's own pressure.
#[test]
fn a_poly_pressure_range_moves_its_key() {
    let mut receiver = receiver();
    read(&mut receiver, note_on(60), 1);
    read(&mut receiver, note_on(62), 2);
    set(&mut receiver, routing(ControlSource::PolyKeyPressure, 0, 2));
    let pressure = ChannelVoice::PolyPressure {
        note: key(60),
        value: ControlValue::MAX,
    };
    read(&mut receiver, pressure, 3);
    assert_eq!([pitch(&receiver, 1), pitch(&receiver, 2)], [62.0, 62.0]);
    set(&mut receiver, routing(ControlSource::PolyKeyPressure, 0, 0));
    assert_eq!(pitch(&receiver, 1), 60.0);
}

/// General MIDI 2 section 4.6.2: a message for another controller returns the one before to its
/// default, and to its own job.
#[test]
fn another_controller_returns_the_one_before() {
    let mut receiver = receiver();
    let start = volume(&receiver);
    read(&mut receiver, full(7, false), 1);
    set(&mut receiver, routing(control(7), 0, 12));
    let _ = receiver.take_changes();
    set(&mut receiver, routing(control(1), 0, 12));
    assert_eq!(volume(&receiver), start);
    let changes = receiver.take_changes();
    assert!(changes.base.controllers.contains(number(7)));
    read(&mut receiver, full(7, false), 2);
    assert_eq!(volume(&receiver), ControlValue::MIN);
}

/// A routed pedal keeps no note, and one let up still lets go of what it kept before.
#[test]
fn a_routed_pedal_is_still_lifted() {
    let mut receiver = receiver();
    read(&mut receiver, full(64, true), 1);
    read(&mut receiver, note_on(60), 2);
    read(
        &mut receiver,
        ChannelVoice::note_off(key(60), Velocity::CENTER),
        3,
    );
    set(&mut receiver, routing(control(64), 0, 0));
    let events = read(&mut receiver, full(64, false), 4);
    assert!(
        events.iter().any(|event| matches!(
            event,
            Event::Note(channel_voice::midi1::receiver::Event::Release { id: 2, .. })
        )),
        "{events:?}"
    );
    assert!(
        !receiver
            .channel_voice_receiver()
            .channel_notes()
            .is_damper_down(channel(0))
    );
}

/// A routed Data Entry of a MIDI 1.0 stream is no part of a parameter sequence.
#[test]
fn a_routed_data_entry_is_read_as_itself() {
    let mut receiver = receiver();
    set(&mut receiver, routing(control(6), 0, 0));
    let message = Midi1::ControlChange {
        controller: number(6),
        value: U7::MAX,
    };
    assert_eq!(
        receiver.translate(channel(0), message),
        Some(ChannelVoice::control_change(number(6), U7::MAX.into()))
    );
}

/// RP-015 resets Modulation to 0, wherever it is kept: a routed one's position too.
#[test]
fn a_reset_all_controllers_returns_the_routed_position() {
    let mut receiver = receiver();
    read(&mut receiver, note_on(60), 1);
    set(&mut receiver, routing(control(1), 0, 12));
    read(&mut receiver, full(1, true), 2);
    read(&mut receiver, full(121, false), 3);
    assert_eq!(position(&receiver), ControlValue::MIN);
    assert_eq!(pitch(&receiver, 1), 60.0);

    read(&mut receiver, full(1, true), 4);
    receiver.reset_controllers(channel(0));
    receiver.events();
    assert_eq!(position(&receiver), ControlValue::MIN);
    assert_eq!(pitch(&receiver, 1), 60.0);
}

/// Returning a channel's controllers without its pedals leaves a routed damper down.
#[test]
fn a_controller_reset_without_pedals_leaves_a_routed_pedal() {
    let mut receiver = receiver();
    set(&mut receiver, routing(control(64), 0, 12));
    read(&mut receiver, full(64, true), 1);
    receiver.reset_controllers(channel(0));
    receiver.events();
    assert_eq!(position(&receiver), ControlValue::MAX);
}

/// A channel that is not routed ignores the message, and one that stops being routed loses the
/// pitch and keeps what it was given.
#[test]
fn a_channel_that_is_not_routed_takes_no_routing() {
    let mut receiver = receiver();
    let others: Set<MidiChannel> = MidiChannel::all().filter(|&at| at != channel(0)).collect();
    receiver.set_routed_channels(others);
    read(&mut receiver, note_on(60), 1);
    set(&mut receiver, routing(control(1), 0, 12));
    read(&mut receiver, full(1, true), 2);
    assert_eq!(pitch(&receiver, 1), 60.0);
    assert_eq!(
        receiver.controller_destinations(channel(0)).control_change,
        None
    );

    receiver.set_routed_channels(MidiChannel::all().collect());
    set(&mut receiver, routing(control(1), 0, 12));
    read(&mut receiver, full(1, true), 3);
    assert_eq!(pitch(&receiver, 1), 72.0);
    receiver.set_routed_channels(others);
    assert_eq!(pitch(&receiver, 1), 60.0);
    receiver.set_routed_channels(MidiChannel::all().collect());
    assert_eq!(pitch(&receiver, 1), 72.0);
}

/// A checkpoint brings the routing, the position and the pitch back; a reset and a cleared
/// channel have none; a copied channel has its source's.
#[test]
fn the_routing_is_saved_copied_and_reset() {
    let mut receiver = receiver();
    set(&mut receiver, routing(control(1), 0, 12));
    read(&mut receiver, full(1, true), 1);
    let saved = receiver.checkpoint();
    let routed = receiver.controller_destinations(channel(0));

    receiver.copy_channel(channel(0), channel(1));
    assert_eq!(
        receiver
            .controller_destinations(channel(1))
            .control_change
            .map(|c| c.ranges),
        routed.control_change.map(|c| c.ranges)
    );

    receiver.clear_channel(channel(0));
    assert_eq!(
        receiver.controller_destinations(channel(0)),
        Default::default()
    );

    receiver.restore(&saved).unwrap();
    assert_eq!(receiver.controller_destinations(channel(0)), routed);
    read(&mut receiver, note_on(60), 2);
    assert_eq!(pitch(&receiver, 2), 72.0);

    receiver.reset();
    assert_eq!(
        receiver.controller_destinations(channel(0)),
        Default::default()
    );
    read(&mut receiver, note_on(60), 3);
    assert_eq!(pitch(&receiver, 3), 60.0);
}
