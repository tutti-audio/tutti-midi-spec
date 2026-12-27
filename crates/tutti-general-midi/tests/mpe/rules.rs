//! M1-100's receive rules, with the figures of its examples.

use tutti_midi_receiver::Event;
use tutti_midi1::channel_voice::Message;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver as midi1;
use tutti_ump::midi2::{Attribute, ChannelVoice, Pitch, Velocity};

use crate::support::*;

fn assert_near(pitch: Option<f64>, semitones: f64) {
    let pitch = pitch.unwrap();
    assert!((pitch - semitones).abs() < 0.001, "{pitch} for {semitones}");
}

/// The Note On Setup Example of section 2.4.1, with a third dimension and a pressure sent
/// twice: a new note takes the latest of what was sent before its Note On, and its Start says
/// the pressure. The example calls the bend a quarter tone, but 0x2B 0x41 is 8363, which section C.5
/// makes one semitone at a sensitivity of 48.
///
/// Spec: m1-100/rx/initial-values, m1-100/rx/new-note-latest-values, m1-100/c.1#1
#[test]
fn a_new_note_takes_the_latest_values_sent_before_its_note_on() {
    let mut rig = Rig::lower_zone(15);
    rig.send(2, bend(0x3FFF));
    rig.send(2, bend((0x41 << 7) | 0x2B));
    for (pressed, moved) in [(20, 10), (30, 100)] {
        rig.send(2, pressure(pressed));
        rig.send(2, control_change(74, moved));
    }
    let events = rig.send(2, note_on(60));
    let id = 1;
    assert!((rig.pitch(id).unwrap() - 61.0).abs() < 0.01);
    assert_eq!(rig.pressure_and_timbre(id), Some((30, 100)));
    // Its Start has the pressure; the third dimension is read.
    let pressed = events.iter().find_map(|event| match event {
        Event::Note(midi1::Event::Start(note)) => Some(note.data.pressure.to_u7().get()),
        _ => None,
    });
    assert_eq!(pressed, Some(30), "{events:?}");
}

/// The Receiver Example of section C.6 (2 semitones of Manager bend and 7 of Member bend make
/// 9), and the pressure and third dimension of both channels on each note. The example's words
/// are 16383 and 9387, which section C.5 reads as 2 semitones and 48 * 1195 / 8191: 9387 is the
/// word section C.4 rounds 7 semitones to (9386.67), and 9386 would read 0.006 lower.
///
/// Spec: m1-100/rx/combine-manager-and-member, m1-100/c.6, m1-100/c.1, m1-100/c.1#1, m1-100/d
#[test]
fn manager_and_member_values_combine_for_each_note() {
    let mut rig = Rig::lower_zone(7);
    let first = rig.strike(1, 60);
    let second = rig.strike(2, 64);
    rig.send(1, bend(9387));
    rig.send(0, bend(16383));
    let member = 48.0 * 1195.0 / 8191.0;
    assert_near(rig.pitch(first), 60.0 + member + 2.0);
    assert_near(rig.pitch(second), 66.0);

    rig.send(1, pressure(80));
    rig.send(2, pressure(10));
    rig.send(0, pressure(30));
    rig.send(1, control_change(74, 84));
    rig.send(0, control_change(74, 54));
    assert_eq!(rig.pressure_and_timbre(first), Some((80, 74)));
    assert_eq!(rig.pressure_and_timbre(second), Some((30, 54)));
    rig.send(1, control_change(74, 0));
    assert_eq!(rig.pressure_and_timbre(first), Some((80, 0)));
}

/// Polyphonic Key Pressure on the Manager Channel reaches the note it names there, and no note
/// of a Member Channel.
///
/// Spec: m1-100/rx/no-poly-pressure-on-members, m1-100/2.2.7#2
#[test]
fn polyphonic_key_pressure_on_the_manager_channel_reaches_its_own_note() {
    let mut rig = Rig::lower_zone(7);
    let member = rig.strike(1, 60);
    let manager = rig.strike(0, 60);
    let poly = Message::PolyphonicKeyPressure {
        note: key(60),
        pressure: u7(90),
    };
    assert_eq!(rig.send(1, poly), []);
    rig.send(0, poly);
    let notes = rig.receiver.general_midi().universal_receiver();
    let pressure = |id| {
        let notes = notes.channel_voice_receiver();
        notes.note_pressure(id).unwrap().to_u7().get()
    };
    assert_eq!((pressure(member), pressure(manager)), (0, 90));
}

/// A Note On on the Manager Channel plays, with the Manager Channel's values alone.
///
/// Spec: m1-100/rx/notes-on-manager
#[test]
fn a_note_on_the_manager_channel_follows_the_manager_channel() {
    let mut rig = Rig::lower_zone(7);
    rig.send(0, bend(16383));
    rig.send(1, bend(16383));
    let id = rig.strike(0, 60);
    assert_near(rig.pitch(id), 62.0);
}

/// RPN 0 on the Manager Channel sets its own sensitivity, and on any one Member Channel every
/// Member Channel's; a sounding note moves with it, and the configuration puts both back.
///
/// Spec: m1-100/rx/default-sensitivity, m1-100/2.2.5, m1-100/2.2.5#1, m1-100/2.2.5#3
#[test]
fn a_sensitivity_on_one_member_channel_applies_to_every_member_channel() {
    let mut rig = Rig::lower_zone(7);
    rig.send(1, bend(16383));
    rig.send(0, bend(16383));
    let id = rig.strike(1, 60);
    assert_near(rig.pitch(id), 110.0);

    rig.registered(4, 0, 12);
    assert_near(rig.pitch(id), 74.0);
    rig.registered(0, 0, 7);
    assert_near(rig.pitch(id), 79.0);
    // Its LSB follows: 7 semitones and 50 cents.
    rig.send(0, control_change(38, 50));
    assert_near(rig.pitch(id), 79.5);
    // Data Increment steps the parameter the channel has selected (RP-018).
    rig.send(0, control_change(96, 0));
    assert_near(rig.pitch(id), 79.51);

    rig.configure(0, 7);
    assert_near(rig.pitch(id), 110.0);
}

/// A MIDI 2.0 Relative Registered Controller moves the sensitivity, and Attribute Pitch is the
/// note's own pitch before any bend.
#[test]
fn a_midi_2_sensitivity_and_pitch_attribute_are_read() {
    let mut rig = Rig::lower_zone(7);
    rig.send(0, bend(16383));
    let on = ChannelVoice::NoteOn {
        note: key(60),
        velocity: Velocity::CENTER,
        attribute: Attribute::Pitch7_9(Pitch::from_q7_9((61 << 9) | 256)),
    };
    rig.receiver.read(channel(1), on, 1);
    assert_near(rig.pitch(1), 63.5);
    let up_one_semitone = ChannelVoice::RelativeRegisteredController {
        controller: Rpn::PITCH_BEND_SENSITIVITY,
        data: 1 << 25,
    };
    rig.receiver.read(channel(0), up_one_semitone, 0);
    assert_near(rig.pitch(1), 64.5);
}

/// Mono Mode On and Poly Mode On switch a zone when they arrive on its lowest numbered Member
/// Channel, which is the last one down from 15 in the Upper Zone, and not on another.
///
/// Spec: m1-100/rx/mode-switch
#[test]
fn a_mode_message_on_the_lowest_member_channel_alone_switches_the_zone() {
    let mut rig = Rig::lower_zone(7);
    rig.send(2, control_change(126, 1));
    let first = rig.strike(3, 60);
    rig.strike(3, 62);
    assert!(rig.zone_note(first));

    rig.send(1, control_change(126, 1));
    let third = rig.strike(3, 64);
    rig.strike(3, 65);
    assert!(!rig.zone_note(third));
    rig.send(1, control_change(127, 0));
    let fifth = rig.strike(4, 60);
    rig.strike(4, 62);
    assert!(rig.zone_note(fifth));

    rig.configure(15, 3);
    rig.send(12, control_change(126, 1));
    let seventh = rig.strike(14, 60);
    rig.strike(14, 62);
    assert!(!rig.zone_note(seventh));
}

/// Zones given after a System Reset start as on a new receiver: at the sensitivities they are
/// given with, in Mode 3, with nothing a channel was told before.
///
/// Spec: m1/rx/system-reset
#[test]
fn zones_given_after_a_system_reset_carry_nothing_over() {
    let mut rig = Rig::lower_zone(7);
    let given = rig.receiver.layout();
    rig.registered(0, 0, 12);
    rig.registered(1, 0, 12);
    rig.send(1, control_change(126, 1));
    rig.send(1, bend(0x3FFF));
    rig.send(0, pressure(90));

    rig.receiver.system_reset();
    rig.receiver.set_layout(given);
    let id = rig.strike(1, 60);
    rig.strike(1, 62);
    assert!(rig.zone_note(id), "Mode 3");
    assert_eq!(rig.pitch(id), Some(60.0));
    assert_eq!(rig.pressure_and_timbre(id), Some((0, 64)));
    rig.send(1, bend(0x3FFF));
    assert_eq!(rig.pitch(id), Some(108.0));
    rig.send(0, bend(0x3FFF));
    assert_eq!(rig.pitch(id), Some(110.0));
}

/// A High Resolution Velocity Prefix from before a System Reset gives no later note its bits.
///
/// Spec: m1/rx/system-reset
#[test]
fn a_system_reset_forgets_a_velocity_prefix() {
    let mut rig = Rig::lower_zone(7);
    rig.send(1, control_change(88, 127));
    rig.receiver.system_reset();
    let on = Message::note_on(key(60), u7(64));
    assert_eq!(
        rig.receiver.translate(channel(1), on),
        Some(ChannelVoice::note_on(key(60), Velocity::new(0x8000)))
    );
}
