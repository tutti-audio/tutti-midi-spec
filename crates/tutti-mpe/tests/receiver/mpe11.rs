//! M1-100's receive rules, with the figures of its examples.

use core::num::NonZeroUsize;
use tutti_units::Semitones;

use tutti_midi_receiver::{NoteControl, NoteEvent};
use tutti_midi1::channel_voice;
use tutti_mpe::receiver::{Event, Receiver, Scope};
use tutti_ump::Group;
use tutti_ump::midi2::{Attribute, ChannelVoice, Pitch, RegisteredPerNoteController};
use tutti_units::Losses;

use crate::support::{
    Mpe, channel, configure, control_change, feed, key, lower_zone, pitch, pitch_bend, pressure,
    pressure_of, release, released, reset_channels, sensitivity, start, stopped, timbre_of, u7,
};

/// A zone change stops the notes and resets the controls of the channels that enter or leave
/// MPE control, and no others.
///
/// Spec: m1-100/rx/zone-change-stops-notes
#[test]
fn a_zone_change_stops_the_notes_of_the_channels_that_enter_or_leave() {
    let mut receiver = lower_zone(7);
    start(&mut receiver, 2, 60, 1);
    start(&mut receiver, 8, 62, 2);
    feed(&mut receiver, 8, pressure(90));

    let events = configure(&mut receiver, 1, 3);
    assert_eq!(stopped(&events), [2]);
    assert_eq!(reset_channels(&events), [5, 6, 7, 8]);
    assert!(receiver.expression(1).is_some());
    assert!(receiver.expression(2).is_none());

    // Channel 8 enters again, with its controls at their defaults.
    let events = configure(&mut receiver, 1, 7);
    assert_eq!(reset_channels(&events), [5, 6, 7, 8]);
    start(&mut receiver, 8, 62, 3);
    assert_eq!(pressure_of(&receiver, 3), 0);

    // No Member Channels: the zone and its Manager Channel leave.
    let events = configure(&mut receiver, 1, 0);
    assert_eq!(stopped(&events), [1, 3]);
    assert_eq!(reset_channels(&events), [1, 2, 3, 4, 5, 6, 7, 8]);
    assert!(receiver.layout().is_none());
}

/// Mode 3 is the default, where a Member Channel plays any number of notes; in Mode 4 a new
/// note stops the older one.
///
/// Spec: m1-100/rx/channel-modes
#[test]
fn a_member_channel_plays_many_notes_in_mode_3_and_one_in_mode_4() {
    let mut receiver = lower_zone(7);
    start(&mut receiver, 3, 60, 1);
    assert!(stopped(&start(&mut receiver, 3, 64, 2)).is_empty());

    feed(&mut receiver, 2, control_change(126, 1));
    start(&mut receiver, 3, 65, 3);
    assert_eq!(stopped(&start(&mut receiver, 3, 67, 4)), [3]);
    assert!(receiver.expression(3).is_none());
}

/// Mono Mode On and Poly Mode On switch a zone when they arrive on its lowest numbered Member
/// Channel, and not on another or on the Manager Channel.
///
/// Spec: m1-100/rx/mode-switch
#[test]
fn a_mode_message_on_the_lowest_member_channel_switches_the_zone() {
    let mut receiver = lower_zone(7);
    for elsewhere in [1, 3] {
        feed(&mut receiver, elsewhere, control_change(126, 1));
    }
    start(&mut receiver, 4, 60, 1);
    assert!(stopped(&start(&mut receiver, 4, 62, 2)).is_empty());

    feed(&mut receiver, 2, control_change(126, 1));
    start(&mut receiver, 4, 64, 3);
    assert_eq!(stopped(&start(&mut receiver, 4, 65, 4)), [3]);

    feed(&mut receiver, 2, control_change(127, 0));
    start(&mut receiver, 5, 60, 5);
    assert!(stopped(&start(&mut receiver, 5, 62, 6)).is_empty());

    // The Upper Zone's lowest numbered Member Channel is its last one down from 15.
    configure(&mut receiver, 16, 3);
    feed(&mut receiver, 13, control_change(126, 1));
    start(&mut receiver, 15, 60, 7);
    assert_eq!(stopped(&start(&mut receiver, 15, 62, 8)), [7]);
}

/// Bend, pressure and Control Change 74 are tracked while no note plays, and a new note takes
/// the latest of them.
///
/// Spec: m1-100/rx/new-note-latest-values, m1-100/c.1#1
#[test]
fn a_new_note_takes_the_latest_values_sent_while_no_note_played() {
    let mut receiver = lower_zone(7);
    for bend in [0x3FFF, 0x2000 + 0x2000 / 48] {
        feed(&mut receiver, 2, pitch_bend(bend));
    }
    feed(&mut receiver, 2, pressure(20));
    feed(&mut receiver, 2, pressure(30));
    feed(&mut receiver, 2, control_change(74, 10));
    feed(&mut receiver, 2, control_change(74, 100));

    let events = start(&mut receiver, 2, 60, 1);
    assert!((pitch(&receiver, 1) - 61.0).abs() < 0.01);
    assert_eq!(pressure_of(&receiver, 1), 30);
    assert_eq!(timbre_of(&receiver, 1), 100);
    let controls: Vec<NoteControl> = events
        .iter()
        .filter_map(|event| match event {
            Event::Note(NoteEvent::Control { control, .. }) => Some(*control),
            _ => None,
        })
        .collect();
    let expression = receiver.expression(1).unwrap();
    let [NoteControl::Pitch { key, per_note_bend }, rest @ ..] = &controls[..] else {
        panic!("{controls:?}");
    };
    assert_eq!(*key, Semitones::new(60.0));
    let told = (*key + *per_note_bend).get();
    assert!(
        (told - expression.pitch.to_semitones().get()).abs() < 1e-6,
        "{told}"
    );
    assert_eq!(
        rest,
        [
            NoteControl::Pressure(expression.pressure),
            NoteControl::Registered(
                RegisteredPerNoteController::SoundController5,
                expression.timbre
            ),
        ]
    );
}

/// The Note On Setup Example of section 2.4.1: the values sent before the Note On are the
/// note's.
///
/// Spec: m1-100/rx/initial-values
#[test]
fn the_values_sent_before_a_note_on_are_the_notes_start() {
    let mut receiver = lower_zone(15);
    // E2 2B 41, B2 4A 40, D2 00, then 92 3C 38. The example calls the bend a quarter tone, but
    // 0x2B 0x41 is 8363, which section C.5 makes one semitone at a sensitivity of 48.
    feed(&mut receiver, 3, pitch_bend((0x41 << 7) | 0x2B));
    feed(&mut receiver, 3, control_change(74, 0x40));
    feed(&mut receiver, 3, pressure(0));
    start(&mut receiver, 3, 60, 1);
    assert!((pitch(&receiver, 1) - 61.0).abs() < 0.01);
    assert_eq!(timbre_of(&receiver, 1), 0x40);
    assert_eq!(pressure_of(&receiver, 1), 0);
}

/// After its Note Off a note ignores its Member Channel's bend, pressure and third dimension,
/// and goes on following the Manager Channel's.
///
/// Spec: m1-100/rx/released-note
#[test]
fn a_released_note_follows_the_manager_and_not_its_member_channel() {
    let mut receiver = lower_zone(7);
    feed(&mut receiver, 2, pressure(40));
    start(&mut receiver, 2, 60, 1);
    assert_eq!(release(&mut receiver, 2, 60), Some(1));

    for message in [pitch_bend(0x3FFF), pressure(100), control_change(74, 100)] {
        let (scope, events) = feed(&mut receiver, 2, message);
        assert_eq!(scope, Some(Scope::Member(channel(2))));
        assert!(events.is_empty());
    }
    assert_eq!(pitch(&receiver, 1), 60.0);
    assert_eq!(pressure_of(&receiver, 1), 40);
    assert_eq!(timbre_of(&receiver, 1), 64);

    feed(&mut receiver, 1, pitch_bend(0x3FFF));
    feed(&mut receiver, 1, pressure(50));
    feed(&mut receiver, 1, control_change(74, 74));
    assert!((pitch(&receiver, 1) - 62.0).abs() < 0.001);
    assert_eq!(pressure_of(&receiver, 1), 50);
    assert_eq!(timbre_of(&receiver, 1), 74);
}

/// The Receiver Example of section C.6 (2 semitones of Manager bend and 7 of Member bend make
/// 9), and the pressure and third dimension of both channels on each note. The example's words
/// are 16383 and 9387, which section C.5 reads as 2 semitones and 48 * 1195 / 8191: 9387 is the
/// word section C.4 rounds 7 semitones to (9386.67), and 9386 would read 0.006 lower.
///
/// Spec: m1-100/rx/combine-manager-and-member, m1-100/c.6, m1-100/c.1, m1-100/c.1#1, m1-100/d
#[test]
fn manager_and_member_values_combine_for_each_note() {
    let mut receiver = lower_zone(7);
    start(&mut receiver, 2, 60, 1);
    start(&mut receiver, 3, 64, 2);
    feed(&mut receiver, 2, pitch_bend(9387));
    feed(&mut receiver, 1, pitch_bend(16383));
    let member = 48.0 * 1195.0 / 8191.0;
    assert!((pitch(&receiver, 1) - (60.0 + member + 2.0)).abs() < 0.001);
    assert!((pitch(&receiver, 2) - 66.0).abs() < 0.001);

    feed(&mut receiver, 2, pressure(80));
    feed(&mut receiver, 3, pressure(10));
    let (scope, events) = feed(&mut receiver, 1, pressure(30));
    assert_eq!(scope, Some(Scope::Zone(channel(1))));
    assert_eq!(events.len(), 2);
    assert_eq!(pressure_of(&receiver, 1), 80);
    assert_eq!(pressure_of(&receiver, 2), 30);

    feed(&mut receiver, 2, control_change(74, 84));
    feed(&mut receiver, 1, control_change(74, 54));
    assert_eq!(timbre_of(&receiver, 1), 74);
    assert_eq!(timbre_of(&receiver, 2), 54);
    feed(&mut receiver, 2, control_change(74, 0));
    assert_eq!(timbre_of(&receiver, 1), 0);
}

/// Polyphonic Key Pressure is not used on Member Channels; on the Manager Channel it reaches
/// the note it names there.
///
/// Spec: m1-100/rx/no-poly-pressure-on-members, m1-100/2.2.7#2
#[test]
fn polyphonic_key_pressure_is_ignored_on_a_member_channel() {
    let poly = channel_voice::Message::PolyphonicKeyPressure {
        note: key(60),
        pressure: u7(90),
    };
    let mut receiver = lower_zone(7);
    start(&mut receiver, 2, 60, 1);
    start(&mut receiver, 1, 60, 2);
    let (scope, events) = feed(&mut receiver, 2, poly);
    assert_eq!(scope, None);
    assert!(events.is_empty());
    assert_eq!(pressure_of(&receiver, 1), 0);

    feed(&mut receiver, 1, poly);
    assert_eq!(pressure_of(&receiver, 2), 90);
    assert_eq!(pressure_of(&receiver, 1), 0);
}

/// The Damper Pedal and other zone messages are ignored on a Member Channel, and on the
/// Manager Channel reach every note of the zone.
///
/// Spec: m1-100/rx/zone-messages-on-members
#[test]
fn a_zone_message_reaches_the_zone_from_the_manager_and_is_ignored_on_a_member() {
    let mut receiver = lower_zone(7);
    start(&mut receiver, 2, 60, 1);
    start(&mut receiver, 3, 62, 2);
    release(&mut receiver, 3, 62);
    for pedal in [64, 66, 67, 68, 69] {
        let message = control_change(pedal, 127);
        assert_eq!(feed(&mut receiver, 2, message).0, None);
        let (scope, _) = feed(&mut receiver, 1, message);
        assert_eq!(scope, Some(Scope::Zone(channel(1))));
        let notes: Vec<u32> = receiver.notes(scope.unwrap()).collect();
        assert_eq!(notes, [1, 2]);
    }
    // Volume is an ordinary message of its channel.
    let (scope, _) = feed(&mut receiver, 2, control_change(7, 100));
    assert_eq!(scope, Some(Scope::Member(channel(2))));
    assert_eq!(receiver.notes(scope.unwrap()).collect::<Vec<_>>(), [1]);
}

/// In Mode 3 a Program Change is taken on the Manager Channel and ignored on a Member Channel;
/// in Mode 4 both take it.
///
/// Spec: m1-100/rx/program-change-on-manager
#[test]
fn a_program_change_on_a_member_channel_is_ignored_in_mode_3() {
    let program = channel_voice::Message::ProgramChange(u7(5));
    let mut receiver = lower_zone(7);
    assert_eq!(feed(&mut receiver, 2, program).0, None);
    assert_eq!(
        feed(&mut receiver, 1, program).0,
        Some(Scope::Zone(channel(1)))
    );
    feed(&mut receiver, 2, control_change(126, 1));
    assert_eq!(
        feed(&mut receiver, 3, program).0,
        Some(Scope::Member(channel(3)))
    );
}

/// All Sound Off, Reset All Controllers and All Notes Off on a Member Channel act on that
/// channel alone. On the Manager Channel, Reset All Controllers and All Notes Off act on the
/// zone, and All Sound Off is prohibited.
///
/// Spec: m1-100/rx/mode-messages-per-channel, m1-100/e#sound-off
#[test]
fn a_mode_message_on_a_member_channel_acts_on_that_channel_alone() {
    let mut receiver = lower_zone(7);
    for (on, id) in [(2, 1), (3, 2), (4, 3)] {
        feed(&mut receiver, on, pressure(70));
        start(&mut receiver, on, 60, id);
    }

    feed(&mut receiver, 2, control_change(121, 0));
    assert_eq!(pressure_of(&receiver, 1), 0);
    assert_eq!(pressure_of(&receiver, 2), 70);

    assert_eq!(
        released(&feed(&mut receiver, 3, control_change(123, 0)).1),
        [2]
    );
    assert_eq!(release(&mut receiver, 3, 60), None);
    assert!(receiver.expression(2).is_some());

    assert_eq!(
        stopped(&feed(&mut receiver, 3, control_change(120, 0)).1),
        [2]
    );
    assert_eq!(feed(&mut receiver, 1, control_change(120, 0)).0, None);

    feed(&mut receiver, 1, control_change(121, 0));
    assert_eq!(pressure_of(&receiver, 3), 0);
    assert_eq!(
        released(&feed(&mut receiver, 1, control_change(123, 0)).1),
        [1, 3]
    );
}

/// A Note On on the Manager Channel plays, with the Manager Channel's values alone.
///
/// Spec: m1-100/rx/notes-on-manager
#[test]
fn a_note_on_the_manager_channel_follows_the_manager_channel() {
    let mut receiver = lower_zone(7);
    feed(&mut receiver, 1, pitch_bend(16383));
    feed(&mut receiver, 2, pitch_bend(16383));
    start(&mut receiver, 1, 60, 1);
    assert!((pitch(&receiver, 1) - 62.0).abs() < 0.001);
}

/// A channel in no zone is for conventional use: the receiver keeps nothing of it.
///
/// Spec: m1-100/rx/unzoned-channels
#[test]
fn a_channel_in_no_zone_is_left_to_the_caller() {
    let mut receiver = lower_zone(7);
    let (scope, events) = feed(&mut receiver, 12, pitch_bend(0x3FFF));
    assert_eq!(scope, Some(Scope::Conventional));
    assert!(events.is_empty());
    let started = receiver.start(channel(12), key(60), Attribute::NoAttributeData, 1);
    assert_eq!(started.scope, Some(Scope::Conventional));
    assert!(started.events.is_empty());
    assert!(receiver.expression(1).is_none());
}

/// RPN 0 on the Manager Channel sets its own sensitivity, and on any one Member Channel every
/// Member Channel's; a sounding note moves with it.
///
/// Spec: m1-100/rx/default-sensitivity, m1-100/2.2.5, m1-100/2.2.5#1, m1-100/2.2.5#3
#[test]
fn a_sensitivity_on_one_member_channel_applies_to_every_member_channel() {
    let mut receiver = lower_zone(7);
    feed(&mut receiver, 2, pitch_bend(16383));
    feed(&mut receiver, 1, pitch_bend(16383));
    start(&mut receiver, 2, 60, 1);
    assert!((pitch(&receiver, 1) - 110.0).abs() < 0.001);

    let events = sensitivity(&mut receiver, 5, 12);
    assert_eq!(events.len(), 1);
    assert!((pitch(&receiver, 1) - 74.0).abs() < 0.001);
    sensitivity(&mut receiver, 1, 7);
    assert!((pitch(&receiver, 1) - 79.0).abs() < 0.001);
    // Its LSB follows: 7 semitones and 50 cents.
    feed(&mut receiver, 1, control_change(38, 50));
    assert!((pitch(&receiver, 1) - 79.5).abs() < 0.001);
    // Data Increment steps the parameter the channel has selected (RP-018).
    feed(&mut receiver, 1, control_change(96, 0));
    assert!((pitch(&receiver, 1) - 79.51).abs() < 0.001);

    // The configuration message puts both back.
    configure(&mut receiver, 1, 7);
    assert!((pitch(&receiver, 1) - 110.0).abs() < 0.001);
}

/// A MIDI 2.0 Relative Registered Controller moves the sensitivity, and Attribute Pitch is the
/// note's own pitch before any bend.
#[test]
fn a_midi_2_sensitivity_and_pitch_attribute_are_read() {
    let mut receiver = lower_zone(7);
    feed(&mut receiver, 1, pitch_bend(16383));
    let attribute = Attribute::Pitch7_9(Pitch::from_q7_9((61 << 9) | 256));
    receiver.start(channel(2), key(60), attribute, 1);
    assert!((pitch(&receiver, 1) - 63.5).abs() < 0.001);
    let up_one_semitone = ChannelVoice::RelativeRegisteredController {
        controller: tutti_midi1::parameter_number::Rpn::PITCH_BEND_SENSITIVITY,
        data: 1 << 25,
    };
    receiver.receive(channel(1), up_one_semitone);
    assert!((pitch(&receiver, 1) - 64.5).abs() < 0.001);
}

/// A full receiver forgets the oldest released note first, without a count; with none
/// released it stops the oldest note and counts it.
#[test]
fn a_full_receiver_drops_a_released_note_before_a_sounding_one() {
    let mut receiver: Mpe = Receiver::new(Group::MIN, NonZeroUsize::new(2).unwrap());
    configure(&mut receiver, 1, 7);
    start(&mut receiver, 2, 60, 1);
    start(&mut receiver, 3, 62, 2);
    release(&mut receiver, 3, 62);

    assert!(stopped(&start(&mut receiver, 4, 64, 3)).is_empty());
    assert!(receiver.expression(2).is_none());
    assert_eq!(receiver.losses(), Losses::ZERO);

    assert_eq!(stopped(&start(&mut receiver, 5, 65, 4)), [1]);
    assert_eq!(receiver.losses(), Losses::evicted(1));

    receiver.end(3);
    assert!(stopped(&start(&mut receiver, 6, 67, 5)).is_empty());
    assert_eq!(receiver.losses(), Losses::evicted(1));
}
