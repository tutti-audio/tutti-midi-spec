//! What Controller Destination Setting routes a Channel's controllers to.

use tutti_general_midi::controller_destination_setting::Ranges;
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
    let routing = rig.receiver.controller_destinations(channel(on));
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
            .controller_destinations(channel(6))
            .channel_pressure,
        Ranges::default()
    );
    rig.universal(ALL, setting(ControlSource::PolyKeyPressure, 6, &example));
    assert_eq!(
        rig.receiver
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
