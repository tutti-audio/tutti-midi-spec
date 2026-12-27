//! A zone note's pitch, pressure and third dimension, and the tuning under them.

use tutti_midi_receiver::Event;
use tutti_midi_set::Set;
use tutti_midi1::U7;
use tutti_midi1::parameter_number::Rpn;
use tutti_ump::midi2::{ChannelVoice, ControlValue};
use tutti_units::Semitones;
use tutti_universal_sysex::tuning::{FrequencyData, KeyTable, Offsets, RealTime, ScaleOctave};
use tutti_universal_sysex::{Universal, device_control, universal};

use crate::support::*;

/// A pitch within the resolution of Pitch 7.9.
fn assert_near(pitch: Option<f64>, semitones: f64) {
    let pitch = pitch.unwrap();
    assert!((pitch - semitones).abs() < 0.001, "{pitch} for {semitones}");
}

/// The tuning `events` give channel `on`, which is under the pitch of its notes.
fn tuned(events: &[Event<u32>], on: u8) -> Option<f64> {
    events.iter().find_map(|event| match event {
        Event::ChannelPitch {
            channel: of,
            channel_tuning,
            ..
        } if *of == channel(on) => Some(channel_tuning.get()),
        _ => None,
    })
}

/// Member and Manager bends add on the note, pressure and CC 74 reach it, and nothing a Member
/// Channel says moves another Channel or its notes.
///
/// Spec: m1-100/rx/combine-manager-and-member, m1-100/rx/zone-messages-on-members
#[test]
fn a_member_channels_values_reach_the_zone_alone() {
    let mut rig = Rig::lower_zone(7);
    let id = rig.strike(1, 60);
    let other = rig.strike(2, 60);
    let others = |rig: &Rig| [rig.state(0), rig.state(2), rig.state(8)];
    let before = others(&rig);
    assert_eq!(pitches(&rig.send(1, bend(0x3FFF))), [(id, 108.0)]);
    rig.send(1, pressure(77));
    rig.send(1, control_change(74, 90));
    assert_eq!(others(&rig), before);
    assert_eq!(rig.pitch(other), Some(60.0));
    assert_eq!(rig.pressure_and_timbre(other), Some((0, 64)));
    assert_eq!(
        pitches(&rig.send(0, bend(0x3FFF))),
        [(id, 110.0), (other, 62.0)]
    );
    assert_eq!(rig.pitch(id), Some(110.0));
    assert_eq!(rig.pressure_and_timbre(id), Some((77, 90)));
}

/// A note takes the values its Member Channel had before its Note On, and its pitch is told.
///
/// Spec: m1-100/rx/initial-values
#[test]
fn a_new_note_is_told_the_bend_its_channel_already_had() {
    let mut rig = Rig::lower_zone(7);
    rig.send(1, bend(0x0000));
    let events = rig.send(1, note_on(60));
    assert_eq!(pitches(&events), [(1, 12.0)]);
}

/// A scale tuning, a Channel Coarse Tuning on the Manager Channel and the Master Coarse Tuning
/// are under the bends of a zone note as under any note, and moving one tells the note's pitch.
/// Spec: rp-037/rx/real-time-scale-octave
#[test]
fn a_zone_note_is_tuned_as_any_note_and_bent_on_top() {
    let mut offsets = [u7(0x40); 12];
    offsets[0] = u7(0x40 + 5);
    let scale = Universal::RealTime(universal::RealTime::MidiTuningStandard(
        RealTime::ScaleOctaveTuning1Byte(ScaleOctave {
            channels: Set::masked(0xFFFF),
            offsets: Offsets(offsets),
        }),
    ));
    let mut rig = Rig::lower_zone(7);
    rig.universal(scale);
    let id = rig.strike(1, 60);
    assert_near(rig.pitch(id), 60.05);
    let plus_two = ChannelVoice::RegisteredController {
        controller: Rpn::CHANNEL_COARSE_TUNING,
        value: ControlValue::new(0x42 << 25),
    };
    let events = rig.receiver.read(channel(0), plus_two, 99);
    assert_near(tuned(&events, 1), 2.0);
    assert_near(rig.pitch(id), 62.05);
    let events = rig.universal(real_time(device_control::Message::MasterCoarseTuning(u7(
        0x41,
    ))));
    assert_near(tuned(&events, 1), 3.0);
    assert_near(rig.pitch(id), 63.05);
    rig.send(1, bend(0x3FFF));
    assert_near(rig.pitch(id), 111.05);
    let values = rig.receiver.expression(id).unwrap();
    assert_near(Some(values.pitch.get()), 111.05);
}

/// Mode 4, switched on the lowest Member Channel, has a new note stop the older one of its
/// channel; the channel stays Poly for every other rule.
///
/// Spec: m1-100/rx/channel-modes, m1-100/rx/mode-switch
#[test]
fn a_mono_zone_stops_the_older_note_and_leaves_the_mode_poly() {
    let mut rig = Rig::lower_zone(7);
    rig.send(1, control_change(126, 1));
    let first = rig.strike(1, 60);
    let events = rig.send(1, note_on(64));
    assert_eq!(stopped(&events), [first]);
    assert!(!rig.channel_notes().is_mono(channel(1)));
    assert_eq!(rig.channel_notes().sounding_notes().count(), 1);
    assert_eq!(rig.pitch(first), None);
}

/// A Mono Mode On on the lowest Member Channel is that channel's All Notes Off, which the
/// damper holds on to, and not the General MIDI 2 receiver's Mode 4.
///
/// Spec: m1-100/rx/mode-switch
#[test]
fn a_mode_message_releases_its_channels_notes() {
    let mut rig = Rig::lower_zone(7);
    let first = rig.strike(1, 60);
    rig.strike(2, 62);
    assert_eq!(released(&rig.send(1, control_change(126, 1))), [first]);
    assert!(!rig.channel_notes().is_mono(channel(1)));
}

/// The Legato Footswitch does not make a zone's channels Mono.
#[test]
fn the_legato_footswitch_leaves_a_zone_polyphonic() {
    let mut rig = Rig::lower_zone(7);
    rig.send(0, control_change(68, 127));
    rig.strike(1, 60);
    let events = rig.send(1, note_on(64));
    assert_eq!(stopped(&events), [] as [u32; 0]);
    assert_eq!(released(&events), [] as [u32; 0]);
    assert!(!rig.channel_notes().is_mono(channel(1)));
}

/// A Data Increment of RPN 0 steps the sensitivity the zone has, not the one General MIDI 2
/// started the channel with.
#[test]
fn a_data_increment_steps_the_zones_sensitivity() {
    let mut rig = Rig::lower_zone(7);
    let id = rig.strike(1, 60);
    rig.send(1, bend(0x3FFF));
    rig.send(1, control_change(101, 0));
    rig.send(1, control_change(100, 0));
    rig.send(1, control_change(97, 0));
    // One step of the Data Entry pair below 48 semitones: 47 semitones and 99 cents.
    let pitch = rig.pitch(id).unwrap();
    assert!((pitch - 107.99).abs() < 0.001, "{pitch}");
}

/// Clearing the stored tunings moves a zone's note with it, and says so.
#[test]
fn clearing_the_tunings_moves_a_zones_note() {
    let up = FrequencyData::nearest(Semitones::new(61.0));
    let mut rig = Rig::lower_zone(3);
    rig.receiver
        .set_table(U7::MIN, U7::MIN, KeyTable::new([up; 128]))
        .unwrap();
    let id = rig.strike(1, 60);
    assert_eq!(rig.pitch(id), Some(61.0));
    rig.receiver.clear_tunings();
    let events = rig.receiver.events();
    let key = Semitones::new(60.0);
    assert_eq!(events, [Event::Retune { id, key }]);
    assert_eq!(rig.pitch(id), Some(60.0));
}
