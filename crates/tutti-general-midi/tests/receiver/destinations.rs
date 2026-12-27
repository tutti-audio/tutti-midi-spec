//! What Controller Destination Setting routes a Channel's controllers to.

use tutti_universal_sysex::controller_destination_setting::Ranges;
use tutti_universal_sysex::controller_destination_setting::{
    ControlSource, ControllerNumber as Routed, Destination, Message as Setting,
};

use super::*;

/// A Controller Destination Setting of `pairs` of `(pp, rr)` for `source` on channel `on`.
pub(super) fn setting(source: ControlSource, on: u8, pairs: &[(u8, u8)]) -> Universal {
    let message = pairs.iter().fold(
        Setting::new(source, channel(on)),
        |message, &(parameter, range)| {
            let destination = Destination {
                parameter: tutti_ump::reserved::MaybeReserved::from_raw(parameter),
                range: u7(range),
            };
            message.with_destination(destination).unwrap()
        },
    );
    Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message))
}

/// The source that is Control Change `number`.
pub(super) fn routed(number: u8) -> ControlSource {
    ControlSource::ControlChange(Routed::new(number).unwrap())
}

fn pressure(word: u32) -> ChannelVoice {
    ChannelVoice::ChannelPressure(ControlValue::new(word))
}

/// The controller channel `on` routes, its Pitch Control and where it is.
fn control_route(rig: &Rig, on: u8) -> Option<(u8, f64, u32)> {
    let routing = rig
        .receiver
        .universal_receiver()
        .controller_destinations(channel(on));
    routing.control_change.map(|c| {
        let pitch = c.ranges.pitch_offset().get();
        (c.controller.get(), pitch, c.position.get())
    })
}

/// GM2 section 4.6, the specification's example: Channel Pressure on channel 6 reaches Pitch
/// Control at +2 semitones, Filter Cutoff at +4800 cents and LFO Amplitude Depth at 25 %, and
/// the pitch of the sounding notes follows the pressure. The last message alone is active, and
/// one with no pairs clears.
///
/// Spec: gm2/rx/controller-destinations
#[test]
fn channel_pressure_reaches_its_destinations() {
    let mut rig = Rig::new(config());
    let id = rig.strike(6, 60);
    rig.send(6, pressure(u32::MAX));
    assert_eq!(rig.pitch(id), Some(60.0), "nothing is routed at first");
    let example = [(0, 0x42), (1, 0x60), (5, 0x20)];
    let events = rig.universal(ALL, setting(ControlSource::ChannelPressure, 6, &example));
    assert_eq!(pitches(&events), [(6, 2.0)]);
    let ranges = rig
        .receiver
        .universal_receiver()
        .controller_destinations(channel(6))
        .channel_pressure;
    assert_eq!(
        (
            ranges.pitch_offset().get(),
            ranges.filter_cutoff_offset().get(),
            ranges.lfo_amplitude_depth.get()
        ),
        (2.0, 4800.0, 32)
    );
    assert_eq!(rig.pitch(id), Some(62.0));
    assert_eq!(pitches(&rig.send(6, pressure(0))), [(6, 0.0)]);
    rig.send(6, pressure(u32::MAX));
    rig.universal(
        ALL,
        setting(ControlSource::ChannelPressure, 6, &[(1, 0x50)]),
    );
    assert_eq!(
        rig.pitch(id),
        Some(60.0),
        "the last message is the only one"
    );
    rig.universal(ALL, setting(ControlSource::ChannelPressure, 6, &[]));
    assert_eq!(
        rig.receiver
            .universal_receiver()
            .controller_destinations(channel(6))
            .channel_pressure,
        Ranges::default()
    );
    rig.universal(ALL, setting(ControlSource::PolyKeyPressure, 6, &example));
    assert_eq!(
        rig.receiver
            .universal_receiver()
            .controller_destinations(channel(6))
            .channel_pressure,
        Ranges::default(),
        "Poly Key Pressure is not required"
    );
}

/// GM2 section 4.6.2: one Control Change of a Channel has destinations at a time, another's
/// message taking its place, with Channel Pressure's left as it is. Where the controller was
/// before the setting counts. System On clears both.
///
/// Spec: gm2/rx/controller-destinations
#[test]
fn one_control_change_of_a_channel_has_destinations() {
    let mut rig = Rig::new(config());
    let id = rig.strike(0, 60);
    rig.universal(
        ALL,
        setting(ControlSource::ChannelPressure, 0, &[(0, 0x41)]),
    );
    rig.send(0, pressure(u32::MAX));
    rig.send(0, control_change(16, 127));
    rig.universal(ALL, setting(routed(16), 0, &[(0, 0x4C)]));
    let full = 127 << 25;
    assert_eq!(control_route(&rig, 0), Some((16, 12.0, full)));
    let high = |rig: &Rig| rig.pitch(id).unwrap();
    // 7 bits shifted up is just under the full word.
    assert!((high(&rig) - (61.0 + 12.0 * f64::from(full) / f64::from(u32::MAX))).abs() < 1e-9);
    rig.universal(ALL, setting(routed(17), 0, &[(0, 0x34)]));
    assert_eq!(control_route(&rig, 0), Some((17, -12.0, 0)));
    assert_eq!(high(&rig), 61.0, "16 is back to nothing, pressure stays");
    rig.send(
        0,
        ChannelVoice::control_change(
            ControllerNumber::GENERAL_PURPOSE_CONTROLLER_2,
            ControlValue::MAX,
        ),
    );
    assert_eq!(high(&rig), 49.0);
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    assert_eq!(control_route(&rig, 0), None);
    let id = rig.strike(0, 60);
    rig.send(0, pressure(u32::MAX));
    assert_eq!(rig.pitch(id), Some(60.0));
}

/// A routed Balance is at 64, its equal balance (MIDI 1.0 Detailed Specification p.13), before
/// any message of it, as the channel state has it, so it gives half of its Pitch Control.
///
/// Spec: gm2/rx/controller-destinations
#[test]
fn a_routed_balance_starts_at_its_centre() {
    let mut rig = Rig::new(config());
    let centre = ControlValue::CENTER;
    assert_eq!(rig.state(0).controller(ControllerNumber::BALANCE), centre);
    rig.universal(ALL, setting(routed(8), 0, &[(0, 0x4C)]));
    assert_eq!(control_route(&rig, 0), Some((8, 12.0, centre.get())));
}

/// Reset All Controllers returns a routed Modulation Wheel and the pressure, so their Pitch
/// Control goes, and leaves the routing (section 3.5.2 names no setting). A Rhythm Channel
/// does not respond to the message (section 4.6).
///
/// Spec: gm2/rx/controller-destinations
#[test]
fn a_reset_returns_the_sources_and_a_rhythm_channel_has_no_routing() {
    let mut rig = Rig::new(config());
    rig.universal(ALL, setting(routed(1), 0, &[(0, 0x42)]));
    rig.send(
        0,
        ChannelVoice::control_change(ControllerNumber::MODULATION_WHEEL, ControlValue::MAX),
    );
    assert_eq!(rig.channel_pitch(0), 2.0);
    rig.send(0, control_change(121, 0));
    assert_eq!(rig.channel_pitch(0), 0.0);
    assert_eq!(control_route(&rig, 0), Some((1, 2.0, 0)));
    rig.universal(ALL, setting(routed(1), 9, &[(0, 0x42)]));
    assert_eq!(control_route(&rig, 9), None);
    // A routing made while Channel 11 was melodic does nothing while it is a Rhythm Channel.
    rig.universal(ALL, setting(routed(16), 10, &[(0, 0x42)]));
    rig.send(10, control_change(16, 127));
    assert!(rig.channel_pitch(10) > 1.9);
    rig.drum_set(10, 0);
    assert_eq!(rig.channel_pitch(10), 0.0);
    assert_eq!(control_route(&rig, 10), None);
}

/// Channel Volume at its full value.
fn full_volume() -> ChannelVoice {
    ChannelVoice::control_change(ControllerNumber::CHANNEL_VOLUME, ControlValue::MAX)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// GM2 section 4.6.2: a routed Control Change acts only on what the latest Controller Destination
/// Setting message names. Channel Volume, its LSB, the pans, the send and the damper routed to
/// Pitch Control move the pitch and leave their own jobs alone; a message with no destinations
/// leaves the controller doing nothing.
///
/// Spec: gm2/rx/routed-controller
#[test]
fn a_routed_controller_does_only_what_its_message_says() {
    let mut rig = Rig::new(config());
    let before = (rig.state(0), rig.state(0).volume().get());
    rig.universal(ALL, setting(routed(7), 0, &[(0, 0x4C)]));
    rig.send(0, control_change(7, 127));
    rig.send(0, control_change(39, 127));
    assert!(rig.channel_pitch(0) > 11.9);
    assert_eq!(rig.state(0), before.0, "the volume is as it was");
    rig.universal(ALL, setting(routed(7), 0, &[]));
    rig.send(0, control_change(7, 0));
    assert!(close(rig.state(0).volume().get(), before.1));
    for number in [1, 10, 11, 91, 93, 74] {
        let mut rig = Rig::new(config());
        let untouched = rig.state(0);
        rig.universal(ALL, setting(routed(number), 0, &[(0, 0x42)]));
        rig.send(0, control_change(number, 3));
        assert_eq!(rig.state(0), untouched, "CC {number}");
    }
    let mut rig = Rig::new(config());
    rig.universal(ALL, setting(routed(64), 0, &[(0, 0x42)]));
    let id = rig.strike(0, 60);
    rig.send(0, control_change(64, 127));
    assert!(!rig.channel_notes().is_damper_down(channel(0)));
    assert_eq!(rig.lift(0, 60), [id], "no damper keeps it");
    // Another channel's volume is its own.
    rig.universal(ALL, setting(routed(7), 0, &[(0, 0x42)]));
    rig.send(1, full_volume());
    assert!(close(rig.state(1).volume().get(), 1.0));
}

/// GM2 section 4.6.2: a routed controller controls its destinations alone, so a pedal that was
/// down before its controller was routed is lifted at the routing, and not put down again.
///
/// Spec: gm2/rx/routed-controller
#[test]
fn a_pedal_down_before_it_was_routed_is_lifted_by_the_routing() {
    let mut rig = Rig::new(config());
    rig.send(0, control_change(64, 127));
    let id = rig.strike(0, 60);
    assert_eq!(rig.lift(0, 60), []);
    let events = rig.universal(ALL, setting(routed(64), 0, &[(0, 0x42)]));
    assert_eq!(released(&events), [id]);
    assert_eq!(released(&rig.send(0, control_change(64, 0))), []);
    rig.send(0, control_change(64, 127));
    assert!(!rig.channel_notes().is_damper_down(channel(0)));
}

/// GM2 section 4.6.2: a Data Entry or a Control Change 88 that is routed is read as its
/// controller from a MIDI 1.0 input too, and is no Data Entry and no velocity prefix.
///
/// Spec: gm2/rx/routed-controller
#[test]
fn a_routed_data_entry_from_midi_1_sets_no_parameter() {
    use tutti_midi1::channel_voice::Message;
    let mut rig = Rig::new(config());
    let change = |controller: ControllerNumber, value| Message::ControlChange {
        controller,
        value: u7(value),
    };
    rig.universal(ALL, setting(routed(6), 0, &[(0, 0x4C)]));
    let input = |rig: &mut Rig, message| {
        if let Some(voice) = rig.receiver.translate(channel(0), message) {
            rig.send(0, voice);
        }
    };
    let untouched = rig.state(0);
    input(&mut rig, change(ControllerNumber::RPN_MSB, 0));
    input(&mut rig, change(ControllerNumber::RPN_LSB, 0));
    input(&mut rig, change(ControllerNumber::DATA_ENTRY_MSB, 12));
    input(&mut rig, change(ControllerNumber::DATA_ENTRY_LSB, 0));
    // The Translator was told the two selects, which is all that reads differently.
    let mut selected = untouched;
    selected.set_controller_midi1(ControllerNumber::RPN_MSB, u7(0));
    selected.set_controller_midi1(ControllerNumber::RPN_LSB, u7(0));
    assert_eq!(rig.state(0), selected, "no parameter is set");
    assert!(rig.channel_pitch(0) > 1.0, "it reaches Pitch Control");
    let prefix = change(ControllerNumber::new(88).unwrap(), 5);
    assert_eq!(rig.receiver.translate(channel(0), prefix), None);
    rig.universal(ALL, setting(routed(88), 0, &[(0, 0x42)]));
    assert!(matches!(
        rig.receiver.translate(channel(0), prefix),
        Some(ChannelVoice::ControlChange { .. })
    ));
}

/// GM2 section 4.6.2: when a setting takes the place of another controller's, that one goes back to
/// its default, Channel Pressure's setting excepted. The replaced controller takes the value a
/// Channel starts with and does its own job again; a message for the same controller, or for
/// Channel Pressure, resets nothing.
///
/// Spec: gm2/rx/routed-controller-replaced
#[test]
fn a_replaced_controller_returns_to_its_default() {
    let mut rig = Rig::new(config());
    rig.send(0, control_change(7, 20));
    rig.universal(ALL, setting(routed(7), 0, &[(0, 0x42)]));
    rig.universal(ALL, setting(routed(7), 0, &[(0, 0x43)]));
    rig.universal(
        ALL,
        setting(ControlSource::ChannelPressure, 0, &[(0, 0x41)]),
    );
    // 7 bits shifted up, as `control_change` sends them.
    let twenty = f64::from(20_u32 << 25) / f64::from(u32::MAX);
    assert!(close(rig.state(0).volume().get(), twenty));
    rig.universal(ALL, setting(routed(16), 0, &[(0, 0x42)]));
    let fresh = Rig::new(config());
    assert_eq!(rig.state(0).volume(), fresh.state(0).volume());
    rig.send(0, full_volume());
    assert!(close(rig.state(0).volume().get(), 1.0), "its own job again");
    assert_eq!(
        rig.receiver
            .universal_receiver()
            .controller_destinations(channel(0))
            .channel_pressure
            .pitch_offset()
            .get(),
        1.0
    );
}

/// GM2 section 4.6.2: the replaced controller's default is in force when the message returns:
/// a routed controller routed again later starts from its default. A damper it had down was
/// lifted at its own routing.
///
/// Spec: gm2/rx/routed-controller-replaced
#[test]
fn a_replaced_controller_starts_from_its_default() {
    let mut rig = Rig::new(config());
    rig.send(0, control_change(64, 127));
    let id = rig.strike(0, 60);
    assert_eq!(rig.lift(0, 60), []);
    let events = rig.universal(ALL, setting(routed(64), 0, &[(0, 0x42)]));
    assert_eq!(released(&events), [id]);
    rig.universal(ALL, setting(routed(11), 0, &[(0, 0x4C)]));
    assert!(!rig.channel_notes().is_damper_down(channel(0)));
    // Expression is at 127 by default: Pitch Control is full at once when routed back.
    rig.send(0, control_change(11, 0));
    rig.universal(ALL, setting(routed(16), 0, &[(0, 0x42)]));
    rig.universal(ALL, setting(routed(11), 0, &[(0, 0x4C)]));
    // Expression's 127 as a channel starts with it: a MIDI 1.0 MSB.
    let start = ControlValue::new(0xFE03_F01F);
    assert_eq!(control_route(&rig, 0), Some((11, 12.0, start.get())));
}

/// GM2 sections 4.9.1 and 4.9.2: GM1 and GM2 System On set the initial status, with no routing.
/// Section 3.5.2: Reset All Controllers lists no setting, so a routed controller stays routed and
/// keeps doing only its destinations. A System Reset is the caller's [`Receiver::reset`] (MIDI 1.0
/// Detailed Specification, System Reset: everything as at power-up), and section 4.9.3 takes a
/// device with a mode of its own back to it.
///
/// Spec: gm2/rx/routing-reset
#[test]
fn only_the_system_messages_and_a_reset_end_a_routing() {
    let routed_to_volume = |config| {
        let mut rig = Rig::new(config);
        rig.universal(ALL, setting(routed(7), 0, &[(0, 0x42)]));
        rig
    };
    // Whether Channel Volume does its own job.
    let volume_moves = |rig: &mut Rig| {
        rig.send(0, full_volume());
        close(rig.state(0).volume().get(), 1.0)
    };
    let mut rig = routed_to_volume(config());
    rig.send(0, control_change(121, 0));
    assert!(!volume_moves(&mut rig), "Reset All Controllers");
    rig.universal(ALL, general_midi(gm::Mode::SystemOff));
    assert!(!volume_moves(&mut rig), "a device that is exclusively GM");
    for on in [gm::Mode::SystemOn, gm::Mode::Level2SystemOn] {
        let mut rig = routed_to_volume(config());
        rig.universal(ALL, general_midi(on));
        assert_eq!(control_route(&rig, 0), None);
        assert!(volume_moves(&mut rig), "{on:?}");
    }
    let mut rig = routed_to_volume(own_mode(false));
    rig.universal(ALL, general_midi(gm::Mode::SystemOff));
    assert!(volume_moves(&mut rig), "System Off");
    let mut rig = routed_to_volume(config());
    rig.receiver.reset();
    assert_eq!(control_route(&rig, 0), None);
    assert!(volume_moves(&mut rig), "System Reset");
}

/// CA-022 leaves the response and the ranges to a recommended practice, and General MIDI 2
/// section 4.6 is the only one: a device without General MIDI takes no Controller Destination
/// Setting. Its controller stays where it was sent, nothing moves a note, and a chase writes it
/// no routing and writes none from it.
#[test]
fn a_device_without_general_midi_routes_nothing() {
    let own = Modes::Own(
        InitializedMode::PLAIN,
        tutti_midi1::receiver::PedalsAndModes::Apply,
    );
    let own = config().with_modes(own);
    let mut rig = Rig::new(own);
    let id = rig.strike(0, 60);
    rig.send(0, pressure(u32::MAX));
    rig.receiver.take_changes();
    let pitch_control = [(0, 0x42)];
    for source in [ControlSource::ChannelPressure, routed(16)] {
        rig.universal(ALL, setting(source, 0, &pitch_control));
    }
    rig.send(0, control_change(16, 127));
    assert_eq!(rig.pitch(id), Some(60.0));
    assert!(rig.receiver.take_changes().universal.routes.is_empty());
    let controller = ControllerNumber::new(16).unwrap();
    let universal = rig.receiver.universal_receiver();
    assert_eq!(rig.state(0).controller(controller).to_u7(), u7(127));
    assert_eq!(
        universal.acting_controller(channel(0), controller).to_u7(),
        u7(127)
    );

    // A device that routes, chased from and to.
    let mut routing = Rig::new(config());
    routing.universal(ALL, setting(routed(16), 0, &pitch_control));
    let routes = |packets: &[tutti_ump::Ump]| {
        // A Universal Real Time message with sub-ID 09H.
        let setting =
            |ump: &&tutti_ump::Ump| ump.words()[0] >> 28 == 3 && ump.words()[1] >> 24 == 0x09;
        packets.iter().filter(setting).count()
    };
    let chased = |from: &Rig, to: Config| {
        let mut record = tutti_general_midi::receiver::Checkpoint::new(to);
        returns::paced(
            &from.receiver,
            &mut record,
            tutti_ump::stream::Protocol::Midi2,
            false,
        )
    };
    assert_ne!(routes(&chased(&routing, config())), 0);
    assert_eq!(routes(&chased(&routing, own)), 0);
    assert_eq!(routes(&chased(&rig, config())), 0);
    let mut whole = Vec::new();
    rig.receiver.chase(|ump| whole.push(ump));
    assert_eq!(routes(&whole), 0);

    // A reset leaves no routing to read again either.
    rig.receiver.reset();
    assert!(rig.receiver.take_changes().universal.routes.is_empty());
}
