//! Controller Destination Setting (CA-022): the routings, the controller that does their work,
//! and the pitch they give.

use core::ops::ControlFlow;
use tutti_midi1::channel_voice::Message as Midi1;
use tutti_ump::Message;
use tutti_ump::reserved::MaybeReserved;
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlSource, ControlledParameter, Destination,
};
use tutti_universal_sysex::receiver::{ChaseCursor, Checkpoint};

use super::*;
use tutti_midi_ci::device::{Device, Event as CiEvent};
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::header::{DeviceId, Header};
use tutti_midi_ci::message::{self, Decoded};
use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
use tutti_midi_ci::profile_configuration::{self, NumberOfChannels, State, id};
use tutti_midi_ci::{Action, Muid};
use tutti_midi_receiver::{NoteControl, NoteEvent};
use tutti_midi_set::Set;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_midi1::receiver::PedalsAndModes;
use tutti_ump::Instant;
use tutti_ump::midi2::RegisteredPerNoteController;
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

/// Whether the notes have the pedal or switch `controller` of channel `on` down.
fn is_down(receiver: &Receiver<u32>, on: u8, controller: ControllerNumber) -> bool {
    let notes = receiver.channel_voice_receiver().channel_notes();
    let on = channel(on);
    match controller {
        ControllerNumber::DAMPER_PEDAL => notes.is_damper_down(on),
        ControllerNumber::PORTAMENTO_ON_OFF => notes.is_portamento_on(on),
        ControllerNumber::SOSTENUTO => notes.is_sostenuto_down(on),
        ControllerNumber::SOFT_PEDAL => notes.is_soft_down(on),
        ControllerNumber::LEGATO_FOOTSWITCH => notes.is_legato_on(on),
        _ => notes.is_hold_2_down(on),
    }
}

/// The ids of the notes `events` release.
fn releases(events: &[Event<u32>]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Note(channel_voice::midi1::receiver::Event::Release { id, .. }) => Some(*id),
            _ => None,
        })
        .collect()
}

/// General MIDI 2 section 4.6.2: a routed controller controls its destinations alone, so each
/// pedal and switch that was on goes where [`Receiver::acting_controller`] has it at the
/// routing, the channel's start: the notes a pedal kept are released there, and a message of it
/// afterwards moves the position alone. A start that has one on keeps it on.
#[test]
fn routing_a_pedal_puts_it_where_it_acts() {
    for controller in tutti_midi1::control_change::SWITCH_CONTROLLERS {
        for starts_on in [false, true] {
            let what = format!("CC {} from {starts_on}", controller.get());
            let mut receiver = receiver();
            if starts_on {
                let start = INITIAL.with_midi1(controller, U7::MAX);
                receiver.set_start(channel(0), &start);
            }
            read(&mut receiver, note_on(60), 1);
            read(&mut receiver, full(controller.get(), true), 2);
            let off = ChannelVoice::note_off(key(60), Velocity::CENTER);
            let lifted = releases(&read(&mut receiver, off, 3));
            let keeps = lifted.is_empty();

            set(&mut receiver, routing(control(controller.get()), 0, 0));
            receiver.receive_universal(routing(control(controller.get()), 0, 0));
            receiver.set_routed_channels(Set::EMPTY);
            receiver.set_routed_channels(MidiChannel::all().collect());
            let acting = receiver.acting_controller(channel(0), controller);
            assert_eq!(acting.to_u7().is_on(), starts_on, "{what}");
            assert_eq!(is_down(&receiver, 0, controller), starts_on, "{what}");
            let sent = releases(&read(&mut receiver, full(controller.get(), false), 4));
            assert_eq!(sent, [0; 0], "{what}");
            assert_eq!(is_down(&receiver, 0, controller), starts_on, "{what}");
            // The damper and the sostenuto are the ones that keep a note from its release.
            assert_eq!(keeps, matches!(controller.get(), 64 | 66), "{what}");
        }
    }
}

/// The notes a pedal kept are released at the routing, not at a later let-up, and are told so
/// there; the value the channel was told stays.
#[test]
fn routing_a_pedal_lets_its_notes_go() {
    let damper = ControllerNumber::DAMPER_PEDAL;
    for controller in [64, 66] {
        let mut receiver = receiver();
        read(&mut receiver, note_on(60), 1);
        read(&mut receiver, full(controller, true), 2);
        let off = ChannelVoice::note_off(key(60), Velocity::CENTER);
        read(&mut receiver, off, 3);
        receiver.receive_universal(routing(control(controller), 0, 0));
        assert_eq!(releases(&receiver.events()), [1], "CC {controller}");
    }

    let mut receiver = receiver();
    read(&mut receiver, full(64, true), 1);
    set(&mut receiver, routing(control(64), 0, 0));
    let had = receiver.channel_voice_receiver().channel(channel(0));
    assert_eq!(had.controller(damper), ControlValue::MAX);
}

/// A receiver that keeps its pedals moves no note by one, routed or not.
#[test]
fn routing_a_kept_pedal_releases_nothing() {
    let mut config = config(poly(16));
    let notes = config.channel_voice.channel_notes;
    config.channel_voice.channel_notes = notes.with_pedals_and_modes(PedalsAndModes::Keep);
    let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    read(&mut receiver, full(64, true), 1);
    read(&mut receiver, note_on(60), 2);
    let off = ChannelVoice::note_off(key(60), Velocity::CENTER);
    assert_eq!(releases(&read(&mut receiver, off, 3)), [2]);
    receiver.receive_universal(routing(control(64), 0, 0));
    assert_eq!(releases(&receiver.events()), [0; 0]);
}

/// A routing that releases every note there is room for reports no more than
/// [`Config::max_events`].
#[test]
fn the_releases_of_a_routing_are_within_max_events() {
    let config = config(poly(16));
    let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    read(&mut receiver, full(64, true), 100);
    for id in 0..16 {
        let number = 40 + id as u8;
        read(&mut receiver, note_on(number), id);
        let off = ChannelVoice::note_off(key(number), Velocity::CENTER);
        assert_eq!(releases(&read(&mut receiver, off, id)), [0; 0]);
    }
    receiver.receive_universal(routing(control(64), 0, 0));
    let events = receiver.events();
    assert_eq!(releases(&events).len(), 16, "{events:?}");
    assert!(events.len() <= config.max_events());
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

/// A message that routes `source` of channel `on` to every destination besides pitch, each at
/// the value given: cutoff, amplitude, and the three wobble depths.
fn modulating(source: ControlSource, on: u8, values: [u8; 5]) -> Addressed {
    let parameters = [
        ControlledParameter::FilterCutoff,
        ControlledParameter::Amplitude,
        ControlledParameter::LfoPitchDepth,
        ControlledParameter::LfoFilterDepth,
        ControlledParameter::LfoAmplitudeDepth,
    ];
    let message = parameters.into_iter().zip(values).fold(
        setting::Message::new(source, channel(on)),
        |message, (parameter, value)| {
            let destination = Destination {
                parameter: MaybeReserved::Value(parameter),
                range: u7(value),
            };
            message.with_destination(destination).unwrap()
        },
    );
    Addressed {
        device_id: Recipient::AllCall,
        message: Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message)),
    }
}

fn assert_near(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() < 1e-6, "{what}: {got} and not {want}");
}

/// CA-022's figures: a cutoff range of 00H is -9600 cents and 7FH is +9450, 150 to the step
/// from 40H; an amplitude range is its value over 40H; the wobble depths are up to 600 cents,
/// 2400 cents and all of the loudness.
#[test]
fn every_source_adds_to_what_a_note_has_besides_pitch() {
    let mut receiver = receiver();
    set(
        &mut receiver,
        modulating(ControlSource::ChannelPressure, 0, [0x7F, 0x60, 0x7F, 0, 0]),
    );
    set(
        &mut receiver,
        modulating(ControlSource::PolyKeyPressure, 0, [0x00, 0x20, 0, 0x7F, 0]),
    );
    set(
        &mut receiver,
        modulating(control(1), 0, [0x40, 0x40, 0x7F, 0, 0x7F]),
    );
    read(&mut receiver, note_on(60), 1);
    read(&mut receiver, note_on(62), 2);
    read(
        &mut receiver,
        ChannelVoice::ChannelPressure(ControlValue::MAX),
        3,
    );
    let poly = ChannelVoice::PolyPressure {
        note: key(60),
        value: ControlValue::MAX,
    };
    read(&mut receiver, poly, 4);
    read(&mut receiver, full(1, true), 5);

    let both = receiver.note_modulation(1).unwrap();
    assert_near(both.filter_cutoff.get(), 9450.0 - 9600.0, "cutoff");
    // 1.5 and 0.5 and 1, each as far from 1 as it is.
    assert_near(both.amplitude.get(), 1.0, "amplitude");
    assert_near(both.lfo_pitch.get(), 1200.0, "wobble of pitch");
    assert_near(both.lfo_filter.get(), 2400.0, "wobble of brightness");
    assert_near(both.lfo_amplitude.get(), 1.0, "wobble of loudness");

    let other = receiver.note_modulation(2).unwrap();
    assert_near(
        other.filter_cutoff.get(),
        9450.0,
        "no Poly Pressure of its own",
    );
    assert_near(other.amplitude.get(), 1.5, "no Poly Pressure of its own");
    assert_near(other.lfo_filter.get(), 0.0, "no Poly Pressure of its own");
    assert_eq!(receiver.note_modulation(3), None);
}

/// In a zone a note's Channel Pressure is the larger of its channel's and its Manager's, and its
/// Control Change 74 the Manager's offset on its own (M1-100 Appendix D), by its member
/// channel's routing.
#[test]
fn a_member_channels_note_takes_its_pressure_and_timbre_from_both_channels() {
    let mut receiver = receiver();
    receiver.set_manager(channel(0), Some(channel(0)));
    receiver.set_manager(channel(1), Some(channel(0)));
    set(
        &mut receiver,
        modulating(ControlSource::ChannelPressure, 1, [0x7F, 0x40, 0, 0, 0]),
    );
    set(
        &mut receiver,
        modulating(control(74), 1, [0x40, 0x40, 0x7F, 0, 0]),
    );
    receiver.receive(channel(1), note_on(60), 1, |_| None);

    let pressure = ChannelVoice::ChannelPressure(ControlValue::MAX);
    receiver.receive(channel(0), pressure, 2, |_| None);
    let from_manager = receiver.note_modulation(1).unwrap();
    assert_near(
        from_manager.filter_cutoff.get(),
        9450.0,
        "the Manager's pressure",
    );
    // The routed controller's position was the centre when it was routed.
    assert_near(from_manager.lfo_pitch.get(), 300.0, "both at the centre");

    let timbre = full(74, true);
    receiver.receive(channel(0), timbre, 3, |_| None);
    let offset = receiver.note_modulation(1).unwrap();
    assert_near(offset.lfo_pitch.get(), 600.0, "the Manager's offset");
}

/// A routed controller does its routing and nothing of its own, so it acts at its start,
/// whatever it was set to before.
#[test]
fn a_routed_controller_acts_at_its_start() {
    let mut receiver = receiver();
    let volume_number = ControllerNumber::CHANNEL_VOLUME;
    read(&mut receiver, full(7, false), 1);
    let acting = |receiver: &Receiver<u32>| receiver.acting_controller(channel(0), volume_number);
    assert_eq!(acting(&receiver), ControlValue::MIN);
    set(&mut receiver, routing(control(7), 0, 2));
    assert_eq!(volume(&receiver), ControlValue::MIN);
    assert_eq!(acting(&receiver), INITIAL.controller(volume_number));
    set(&mut receiver, routing(control(1), 0, 2));
    assert_eq!(acting(&receiver), INITIAL.controller(volume_number));
}

/// Whether a zone's Member Channel or its Manager routes Control Change 74, the Manager's moves
/// a Member's note (M1-100 section 2.2.8), which hears it as its own channel routes it: by the
/// wobble of pitch up to 600 cents where routed, and by the note's value where not.
#[test]
fn a_managers_control_change_74_reaches_a_member_whatever_either_routes() {
    let knob = RegisteredPerNoteController::SoundController5;
    let cases = [(false, false), (false, true), (true, false), (true, true)];
    for (member_routes, manager_routes) in cases {
        let what = format!("{member_routes} {manager_routes}");
        let mut receiver = receiver();
        receiver.set_manager(channel(0), Some(channel(0)));
        receiver.set_manager(channel(1), Some(channel(0)));
        for (on, routes) in [(1, member_routes), (0, manager_routes)] {
            if routes {
                let depths = modulating(control(74), on, [0x40, 0x40, 0x7F, 0, 0]);
                set(&mut receiver, depths);
            }
        }
        receiver.receive(channel(1), note_on(60), 1, |_| None);
        receiver.receive(channel(0), full(74, true), 2, |_| None);

        let notes = receiver.channel_voice_receiver();
        let value = notes.note_values(1).find_map(|control| match control {
            NoteControl::Registered(of, value) if of == knob => Some(value.get()),
            _ => None,
        });
        // Where routed it is no value of the note's, which stays at the centre; where not, the
        // offset is all the way up from there.
        let by_value = if member_routes { 1 << 31 } else { u32::MAX };
        assert_eq!(value, Some(by_value), "{what}");
        let wobble = receiver.note_modulation(1).unwrap().lfo_pitch.get();
        let want = if member_routes { 600.0 } else { 0.0 };
        assert_near(wobble, want, &what);
    }
}

/// Once routed, a controller controls only what its routing says (General MIDI 2 section 4.6.2),
/// so a note's value of a routed Control Change 74 is the channel's start, as
/// [`Receiver::acting_controller`] reads it, whatever the channel had when the routing came; the
/// note is told so once.
#[test]
fn a_notes_routed_control_change_74_is_what_the_controller_acts_at() {
    let knob = RegisteredPerNoteController::SoundController5;
    let number = ControllerNumber::SOUND_CONTROLLER_5;
    let mut receiver = receiver();
    receiver.set_manager(channel(0), Some(channel(0)));
    receiver.set_manager(channel(1), Some(channel(0)));
    let value = |receiver: &Receiver<u32>, id| {
        let notes = receiver.channel_voice_receiver();
        notes.note_values(id).find_map(|control| match control {
            NoteControl::Registered(of, value) if of == knob => Some(value),
            _ => None,
        })
    };
    let acting = |receiver: &Receiver<u32>| receiver.acting_controller(channel(1), number);
    let told = |events: Vec<Event<u32>>| {
        events
            .into_iter()
            .filter_map(|event| match event {
                Event::PerNote(NoteEvent::Control {
                    id: 1,
                    control: NoteControl::Registered(of, value),
                    ..
                }) if of == knob => Some(value),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let start = INITIAL.controller(number);
    let sent = ControlValue::new(0xA000_0000);

    receiver.receive(channel(1), note_on(60), 1, |_| None);
    let change = ChannelVoice::control_change(number, sent);
    receiver.receive(channel(1), change, 2, |_| None);
    assert_eq!((value(&receiver, 1), acting(&receiver)), (Some(sent), sent));

    receiver.receive_universal(routing(control(74), 1, 2));
    assert_eq!(told(receiver.events()), [start]);
    assert_eq!(
        (value(&receiver, 1), acting(&receiver)),
        (Some(start), start)
    );

    receiver.receive(channel(1), note_on(62), 3, |_| None);
    assert_eq!(value(&receiver, 3), Some(start));

    receiver.clear_controller_destinations(channel(1));
    assert_eq!(told(receiver.events()), []);
    assert_eq!(
        (value(&receiver, 1), acting(&receiver)),
        (Some(start), start)
    );
    assert_eq!(value(&receiver, 3), Some(start));
}

/// General MIDI 2 section 4.6.2: a routed Channel Volume does not also set the volume. The
/// settings as they act have it, and its LSB (CC 39), at their start, and every other value as
/// the channel has it; each controller reads as [`Receiver::acting_controller`] reads it.
#[test]
fn a_channel_acts_with_its_routed_controller_at_the_start() {
    let mut receiver = receiver();
    read(&mut receiver, full(7, false), 1);
    read(&mut receiver, full(39, false), 2);
    read(&mut receiver, full(10, true), 3);
    let start = ChannelSettings::DEFAULT;
    let settings = |receiver: &Receiver<u32>| {
        let has = *receiver.channel_voice_receiver().channel(channel(0));
        (has, receiver.acting_channel(channel(0)))
    };
    let (has, acts) = settings(&receiver);
    assert_eq!(acts, has, "nothing is routed");

    set(&mut receiver, routing(control(7), 0, 12));
    let (has, acts) = settings(&receiver);
    assert_eq!(
        has.controller(number(7)),
        ControlValue::MIN,
        "the value stays"
    );
    for moved in [7, 39] {
        let moved = number(moved);
        assert_eq!(acts.controller(moved), start.controller(moved), "{moved:?}");
    }
    assert_eq!(acts.controller(number(10)), ControlValue::MAX);
    assert_eq!(acts.pan_steps(), has.pan_steps());
    for every in 0..128 {
        let every = number(every);
        let alone = receiver.acting_controller(channel(0), every);
        assert_eq!(acts.controller(every), alone, "{every:?}");
    }
}

/// The value a controller had on its own job is read back, though it is routed.
#[test]
fn a_chase_brings_what_a_routed_controller_had_on_its_own_job() {
    let mut source = receiver();
    read(&mut source, full(16, true), 1);
    set(&mut source, routing(control(16), 0, 12));
    let records = [
        Checkpoint::new(config(poly(16))),
        Checkpoint::for_unknown_instrument(config(poly(16))),
    ];
    for mut told in records {
        let mut target = receiver();
        let mut reader =
            universal::Reader::new(Group::MIN, tutti_universal_sysex::DeviceId::DEFAULT);
        let flow = source.chase_paced(&mut told, &mut ChaseCursor::default(), |packet| {
            if let Ok(Message::Midi2ChannelVoice(address, message)) = packet.decode() {
                target.receive(address.channel, message, 0, |_| None);
            } else if let Some(universal::Received::Message(heard)) = reader.push(packet) {
                target.receive_universal(heard);
            }
            ControlFlow::Continue(())
        });
        assert_eq!(flow, Ok(ControlFlow::Continue(())));
        let own = |of: &Receiver<u32>| {
            let settings = of.channel_voice_receiver().channel(channel(0));
            settings.controller(number(16))
        };
        assert_eq!(own(&target), own(&source));
        assert_eq!(position(&target), position(&source));
    }
}
