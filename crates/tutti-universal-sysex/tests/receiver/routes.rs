//! Controller Destination Setting (CA-022): the routings, the controller that does their work,
//! and the pitch they give.

use tutti_midi1::channel_voice::Message as Midi1;
use tutti_ump::reserved::MaybeReserved;
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlSource, ControlledParameter, Destination,
};

use super::*;
use tutti_midi_ci::device::{Device, Event as CiEvent};
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::header::{DeviceId, Header};
use tutti_midi_ci::message::{self, Decoded};
use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
use tutti_midi_ci::profile_configuration::{self, NumberOfChannels, State, id};
use tutti_midi_ci::{Action, Muid};
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::Instant;
use tutti_universal_sysex::controller_destination_setting::Routing;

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

/// Turning a Profile on resets the Control Change destinations of its Channels: what a MIDI-CI
/// responder says it turned on, the receiver clears.
///
/// Spec: m2-102/3.6.1#3
#[test]
fn a_profile_turned_on_resets_the_destinations_of_its_channels() {
    let profile = id::Id::from_bytes([0x7E, 1, 2, 3, 4]).unwrap();
    let channels = NumberOfChannels::new(2).unwrap();
    let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    let now = Instant::from_micros(0);
    let mut actions = Vec::new();
    let mut device = Device::builder(IdentityReply::MIDI2_NON_COMMERCIAL, size, 8).start(
        || 0x0100_0001,
        now,
        &mut actions,
    );
    let at = DeviceId::Channel(channel(0));
    let offer = SupportedProfiles::try_from(vec![(at, profile, SupportedProfile::new(channels))]);
    device.set_supported_profiles(&offer.unwrap(), &mut actions);

    let mut receiver = receiver();
    for on in [0, 1, 2] {
        set(&mut receiver, routing(control(7), on, 12));
        set(
            &mut receiver,
            routing(ControlSource::ChannelPressure, on, 2),
        );
    }
    read(&mut receiver, note_on(60), 1);
    read(&mut receiver, full(7, true), 0);
    assert!(pitch(&receiver, 1) > 71.0);
    receiver.take_changes();

    let mut header = Header::new(Muid::new(0x0200_0002).unwrap());
    header.device_id = at;
    let on = profile_configuration::SetProfileOn {
        header,
        channels: Some(channels),
        destination: device.muid(),
        profile,
    };
    let on = profile_configuration::Message::SetProfileOn(on);
    actions.clear();
    device.on_message(
        &Decoded::Message(message::Message::ProfileConfiguration(on)),
        now,
        &mut actions,
    );
    let turned_on = actions.iter().find_map(|action| match action {
        Action::Event(CiEvent::SetProfile {
            destination: profile_configuration::Destination::Channel { channel, channels },
            state: State::Enabled,
            ..
        }) => Some((channel.get(), channels.get())),
        _ => None,
    });
    let (first, count) = turned_on.expect("the Profile is turned on");
    for on in (first..).take(usize::from(count)) {
        receiver.clear_controller_destinations(channel(on));
        let changes = receiver.take_changes();
        assert!(changes.routes.contains(channel(on)), "{on}");
    }

    for on in [0, 1] {
        assert_eq!(
            receiver.controller_destinations(channel(on)),
            Routing::default()
        );
    }
    assert_ne!(
        receiver.controller_destinations(channel(2)),
        Routing::default()
    );
    assert_eq!(pitch(&receiver, 1), 60.0);
    // Channel Volume is a volume again.
    read(&mut receiver, full(7, true), 0);
    assert_eq!(volume(&receiver), ControlValue::MAX);
    assert_eq!(pitch(&receiver, 1), 60.0);
}
