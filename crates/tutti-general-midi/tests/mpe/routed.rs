//! Controller Destination Setting in a zone (CA-022, General MIDI 2 section 4.6).

use tutti_general_midi::receiver::Config;
use tutti_midi_receiver::Event;
use tutti_midi_receiver::{NoteControl, NoteEvent};
use tutti_midi1::control_change::ControllerNumber;
use tutti_ump::midi2::{ChannelVoice, ControlValue};
use tutti_ump::reserved::MaybeReserved;
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlSource, ControlledParameter, Destination,
};
use tutti_universal_sysex::tuning::{Capacity, Count};
use tutti_universal_sysex::{Universal, universal as universal_message};

use crate::support::*;

/// A Controller Destination Setting that routes `source` of channel `on` to Pitch Control,
/// 12 semitones at the source's full value.
fn to_pitch(on: u8, source: ControlSource) -> Universal {
    let destination = Destination {
        parameter: MaybeReserved::Value(ControlledParameter::Pitch),
        range: u7(0x4C),
    };
    let message = setting::Message::new(source, channel(on))
        .with_destination(destination)
        .unwrap();
    let message = universal_message::RealTime::ControllerDestinationSetting(message);
    Universal::RealTime(message)
}

fn cc(number: u8) -> ControlSource {
    ControlSource::ControlChange(setting::ControllerNumber::new(number).unwrap())
}

fn assert_near(pitch: Option<f64>, semitones: f64) {
    let pitch = pitch.unwrap();
    assert!((pitch - semitones).abs() < 0.001, "{pitch} for {semitones}");
}

/// Where the routed controller of note `id` is, as a 7-bit value.
fn routed_position(rig: &Rig, id: u32) -> Option<u8> {
    rig.receiver
        .routed_control(id)
        .map(|routed| routed.position.to_u7().get())
}

/// Whether an event tells a note's third dimension.
fn tells_timbre(events: &[Event<u32>]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            Event::PerNote(NoteEvent::Control {
                control: NoteControl::Registered(..),
                ..
            })
        )
    })
}

/// A CC 74 the Manager Channel's setting routes moves no note's third dimension, which is at its
/// start from the routing on, from the Manager Channel or a Member Channel, and each note's
/// routed position is the two Channels' combined. A zone that routes none has its third
/// dimension move.
///
/// Spec: gm2/rx/routed-controller, m1-100/rx/routed-third-dimension
#[test]
fn a_routed_cc_74_is_not_the_third_dimension() {
    let mut rig = Rig::routing_zone(3);
    rig.send(1, control_change(74, 90));
    let id = rig.strike(1, 60);
    assert_eq!(rig.pressure_and_timbre(id), Some((0, 90)));
    assert_eq!(rig.receiver.routed_control(id), None);
    // The routing takes the third dimension's controller, which leaves it at its start.
    let events = rig.universal(to_pitch(0, cc(74)));
    assert!(tells_timbre(&events), "{events:?}");
    assert_eq!(rig.pressure_and_timbre(id), Some((0, 64)));
    for (on, value) in [(1, 30), (0, 100)] {
        let events = rig.send(on, control_change(74, value));
        assert!(!tells_timbre(&events), "{on}: {events:?}");
        assert_eq!(rig.pressure_and_timbre(id), Some((0, 64)), "{on}");
    }
    // 30 on the Member Channel, 36 above the centre on the Manager Channel.
    assert_eq!(routed_position(&rig, id), Some(66));
    let plain = rig.strike(5, 60);
    assert_eq!(rig.receiver.routed_control(plain), None);

    let mut unrouted = Rig::routing_zone(3);
    let id = unrouted.strike(1, 60);
    let events = unrouted.send(1, control_change(74, 30));
    assert!(tells_timbre(&events), "{events:?}");
    assert_eq!(unrouted.pressure_and_timbre(id), Some((0, 30)));
}

/// A setting that names a Member Channel routes that Channel's CC 74 alone.
///
/// Spec: m1-100/rx/routed-third-dimension
#[test]
fn a_member_channels_setting_routes_that_channel_alone() {
    let mut rig = Rig::routing_zone(3);
    rig.universal(to_pitch(1, cc(74)));
    let routed = rig.strike(1, 60);
    let free = rig.strike(2, 62);
    rig.send(1, control_change(74, 127));
    rig.send(2, control_change(74, 127));
    assert_eq!(rig.pressure_and_timbre(routed), Some((0, 64)));
    assert_eq!(rig.pressure_and_timbre(free), Some((0, 127)));
    assert_near(rig.pitch(routed), 72.0);
    assert_near(rig.pitch(free), 62.0);
}

/// Pitch Control of a routed CC 74 is each note's own, combined from its two Channels', and a
/// Member Channel's stops at the Note Off.
///
/// Spec: m1-100/rx/routed-third-dimension, m1-100/rx/released-note
#[test]
fn a_routed_cc_74_bends_each_note_by_its_own_channels() {
    let mut rig = Rig::routing_zone(3);
    rig.universal(to_pitch(0, cc(74)));
    let first = rig.strike(1, 60);
    let second = rig.strike(2, 62);
    let events = rig.send(1, control_change(74, 127));
    assert_eq!(pitches(&events).len(), 1, "{events:?}");
    assert_near(rig.pitch(first), 72.0);
    rig.send(2, control_change(74, 0));
    assert_near(rig.pitch(second), 62.0);
    rig.lift(1, 60);
    rig.send(1, control_change(74, 0));
    assert_near(rig.pitch(first), 72.0);
    // The Manager Channel's reaches the released note too: 64 below the centre.
    let events = rig.send(0, control_change(74, 0));
    assert!(
        pitches(&events).iter().any(|told| told.0 == first),
        "{events:?}"
    );
    assert_near(rig.pitch(first), 66.0);
    assert_eq!(routed_position(&rig, first), Some(63));
}

/// Channel Pressure that the Manager Channel's setting routes to Pitch Control bends each note
/// by the greater of its two Channels' pressures, and stays its pressure.
///
/// Spec: gm2/rx/controller-destinations, m1-100/rx/manager-destination-setting
#[test]
fn the_managers_routed_pressure_bends_every_note() {
    let mut rig = Rig::routing_zone(3);
    rig.universal(to_pitch(0, ControlSource::ChannelPressure));
    let member = rig.strike(1, 60);
    let manager = rig.strike(0, 62);
    let events = rig.send(0, pressure(127));
    assert_eq!(pitches(&events).len(), 2, "{events:?}");
    assert_near(rig.pitch(member), 72.0);
    assert_near(rig.pitch(manager), 74.0);
    rig.send(0, pressure(0));
    assert_near(rig.pitch(member), 60.0);
    let events = rig.send(1, pressure(127));
    assert_eq!(pitches(&events).len(), 1, "{events:?}");
    assert_near(rig.pitch(member), 72.0);
    assert_near(rig.pitch(manager), 62.0);
    assert_eq!(rig.pressure_and_timbre(member), Some((127, 64)));
}

/// A controller the Manager Channel's setting routes does its own job on no Channel of the
/// zone, and reaches the pitch of the notes of all of them.
///
/// Spec: gm2/rx/routed-controller, m1-100/rx/manager-destination-setting
#[test]
fn a_controller_the_manager_routes_does_only_that_on_every_channel() {
    let mut rig = Rig::routing_zone(3);
    rig.universal(to_pitch(0, cc(7)));
    let id = rig.strike(1, 60);
    let before: Vec<_> = (0..=3).map(|on| rig.state(on).volume()).collect();
    let events = rig.send(0, control_change(7, 127));
    let after: Vec<_> = (0..=3).map(|on| rig.state(on).volume()).collect();
    assert_eq!(before, after);
    assert_near(rig.pitch(id), 72.0);
    let tuned: Vec<(u8, f64)> = events
        .iter()
        .filter_map(|event| match event {
            Event::ChannelPitch {
                channel,
                channel_tuning,
                ..
            } => Some((channel.get(), channel_tuning.get())),
            _ => None,
        })
        .collect();
    assert_eq!(tuned, [(0, 12.0), (1, 12.0), (2, 12.0), (3, 12.0)]);
}

/// A released note goes on following a routed controller, from the Manager Channel and from its
/// own Member Channel.
///
/// Spec: m1-100/rx/manager-destination-setting
#[test]
fn a_released_note_follows_the_managers_routed_controller() {
    let mut rig = Rig::routing_zone(3);
    rig.universal(to_pitch(0, cc(16)));
    rig.send(0, control_change(64, 127));
    let id = rig.strike(1, 60);
    rig.lift(1, 60);
    rig.send(0, control_change(16, 127));
    assert_near(rig.pitch(id), 72.0);
    rig.send(1, control_change(16, 0));
    assert_near(rig.pitch(id), 60.0);
}

/// Routing another controller gives CC 74 back: the third dimension, at its default, follows
/// CC 74 again.
///
/// Spec: gm2/rx/routed-controller-replaced, m1-100/rx/routed-third-dimension
#[test]
fn a_replaced_cc_74_is_the_third_dimension_again() {
    let mut rig = Rig::routing_zone(3);
    rig.send(1, control_change(74, 90));
    let id = rig.strike(1, 60);
    rig.universal(to_pitch(0, cc(74)));
    // At its start since the routing, so the replacement has nothing to tell.
    let events = rig.universal(to_pitch(0, cc(16)));
    assert!(!tells_timbre(&events), "{events:?}");
    assert_eq!(rig.pressure_and_timbre(id), Some((0, 64)));
    assert_near(rig.pitch(id), 60.0);
    rig.send(1, control_change(74, 30));
    assert_eq!(rig.pressure_and_timbre(id), Some((0, 30)));
}

/// A GM System message leaves nothing routed.
#[test]
fn a_system_on_returns_cc_74_to_the_third_dimension() {
    let mut rig = Rig::general_midi_zone(3);
    rig.universal(to_pitch(0, cc(74)));
    rig.universal(Universal::NonRealTime(
        universal_message::NonRealTime::GeneralMidi(
            tutti_universal_sysex::gm::Mode::Level2SystemOn,
        ),
    ));
    let id = rig.strike(1, 60);
    rig.send(1, control_change(74, 30));
    assert_eq!(rig.pressure_and_timbre(id), Some((0, 30)));
}

/// The chase of a routed zone gives a successor the routings of each Channel, the third
/// dimension each routed Channel was left with and where its CC 74 is, and the routing a
/// Member Channel has in place of its Manager Channel's.
#[test]
fn a_fresh_receiver_fed_the_chase_routes_as_the_original() {
    let mut original = Rig::routing_zone(3);
    original.send(1, control_change(74, 90));
    original.universal(to_pitch(0, ControlSource::ChannelPressure));
    original.universal(to_pitch(0, cc(74)));
    // Channel 3 routes no pressure, and channel 4 another controller.
    let nowhere = setting::Message::new(ControlSource::ChannelPressure, channel(2));
    original.universal(Universal::RealTime(
        universal_message::RealTime::ControllerDestinationSetting(nowhere),
    ));
    original.universal(to_pitch(3, cc(16)));
    original.send(1, control_change(74, 30));
    original.send(0, control_change(74, 70));
    original.send(3, control_change(16, 127));
    original.send(3, control_change(74, 10));
    original.send(2, pressure(127));
    let mut successor = original.successor(routing_config());
    let strike = |rig: &mut Rig| {
        [1, 2, 3, 0].map(|on| {
            let id = rig.strike(on, 60);
            let routed = rig.receiver.routed_control(id);
            (rig.pitch(id), rig.pressure_and_timbre(id), routed)
        })
    };
    assert_eq!(strike(&mut successor), strike(&mut original));
    for on in 0..4 {
        assert_eq!(
            successor
                .receiver
                .general_midi()
                .universal_receiver()
                .controller_destinations(channel(on)),
            original
                .receiver
                .general_midi()
                .universal_receiver()
                .controller_destinations(channel(on)),
            "{on}"
        );
    }
}

/// [`config`] with room for one tuning program, for a test of many receivers.
fn small() -> Config {
    let one = Count::new(1).unwrap();
    Config {
        tuning: Capacity::new(one, one),
        ..routing_config()
    }
}

/// A successor fed the chase of a zone has each Channel's 14 bits of a pair as the receiver that
/// played the messages does: the Manager Channel's and a Member Channel's, over every three of
/// an MSB with bits below its top 7, one of another value and an LSB, on either, in a zone that
/// routes nothing, another controller, or this one; and each Channel's position of it.
#[test]
fn a_chase_of_a_zone_gives_a_pair_as_the_messages_made_it() {
    let number = |number| ControllerNumber::new(number).unwrap();
    let read = |rig: &Rig, controller: u8| {
        let lower = rig.receiver.general_midi().universal_receiver();
        [0, 1, 2].map(|on| {
            let state = lower.channel_voice_receiver().channel(channel(on));
            let value = |of| state.controller(number(of)).get();
            (value(controller), value(controller + 32))
        })
    };
    let mut differ = Vec::new();
    let mut positions = Vec::new();
    for (controller, route) in [3, 7].into_iter().flat_map(|controller| {
        // No routing first, a routing of another controller and one of this.
        [None, Some(16), Some(controller)].map(|route| (controller, route))
    }) {
        let messages = [0, 1].map(|on| {
            [
                (controller, 0x2345_6789),
                (controller, 0x9ABC_DEF1),
                (controller + 32, 0x9ABC_DEF1),
            ]
            .map(|(of, word)| {
                let value = ControlValue::new(word);
                (on, ChannelVoice::control_change(number(of), value))
            })
        });
        let messages = messages.as_flattened();
        for case in 0..messages.len().pow(3) {
            let sent = [case / 36, case / 6 % 6, case % 6];
            let mut played = Rig::new(small());
            played.configure(0, 2);
            if let Some(route) = route {
                played.universal(to_pitch(0, cc(route)));
            }
            for index in sent {
                let (on, voice) = messages[index];
                played.receiver.receive(channel(on), voice, 0, |_| None);
            }
            let successor = played.successor(small());
            let (want, got) = (read(&played, controller), read(&successor, controller));
            let (mut played, mut successor) = (played, successor);
            let position = |rig: &mut Rig| {
                [0, 1, 2].map(|on| {
                    rig.universal(to_pitch(on, cc(controller)));
                    let routing = rig
                        .receiver
                        .general_midi()
                        .universal_receiver()
                        .controller_destinations(channel(on));
                    routing.control_change.map(|c| c.position.get())
                })
            };
            let (a, b) = (position(&mut played), position(&mut successor));
            if a != b {
                positions.push((controller, sent, a, b));
            }
            if got != want {
                differ.push((controller, sent, want, got));
            }
        }
    }
    assert_eq!(positions.len(), 0, "{positions:?}");
    assert_eq!(differ.len(), 0, "{:?}", &differ[..differ.len().min(6)]);
}

/// General MIDI 2 section 4.6.2: one setting that routes the Damper Pedal on the Manager Channel
/// lifts it for the whole zone, releasing there every note it kept on every Member Channel,
/// within what [`Config::max_events`] promises.
///
/// Spec: gm2/rx/routed-controller
#[test]
fn routing_the_managers_damper_releases_every_note_it_kept() {
    let config = small();
    let mut rig = Rig::new(config);
    rig.configure(0, 7);
    rig.send(0, control_change(64, 127));
    let ids: Vec<_> = (0..8_u8)
        .map(|at| {
            let on = 1 + at % 7;
            let id = rig.strike(on, 40 + at);
            assert_eq!(rig.lift(on, 40 + at), []);
            id
        })
        .collect();
    let events = rig.universal(to_pitch(0, cc(64)));
    let mut lifted = released(&events);
    lifted.sort_unstable();
    assert_eq!(lifted, ids);
    assert!(events.len() <= config.max_events(), "{}", events.len());
}
