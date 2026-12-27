//! A listener that only writes the events of pitch into what it keeps of each note.

use std::collections::BTreeMap;

use tutti_midi_receiver::{NoteControl, NoteEvent, NotePitch};
use tutti_ump::midi2::{
    Attribute, BendValue, PerNoteManagement, Pitch, RegisteredPerNoteController,
};
use tutti_ump::reserved::MaybeReserved;
use tutti_universal_sysex::controller_destination_setting as setting;

use super::*;

/// What a listener keeps: each note's channel and the four parts of its pitch.
#[derive(Default)]
struct Listener {
    notes: BTreeMap<u32, (MidiChannel, NotePitch)>,
}

impl Listener {
    fn hear(&mut self, events: &[Event<u32>]) {
        for &event in events {
            match event {
                Event::Retune { id, key } => {
                    if let Some((_, pitch)) = self.notes.get_mut(&id) {
                        pitch.key = key;
                    }
                }
                Event::Note(
                    midi1::Event::Start(note)
                    | midi1::Event::Retarget { to: note, .. }
                    | midi1::Event::Retrigger { to: note, .. },
                ) => {
                    self.notes.insert(note.id, (note.channel, note.data.pitch));
                }
                Event::PerNote(
                    NoteEvent::Control { id, control, .. } | NoteEvent::Cleared { id, control, .. },
                ) => {
                    if let NoteControl::Pitch { key, per_note_bend } = control
                        && let Some((_, pitch)) = self.notes.get_mut(&id)
                    {
                        pitch.key = key;
                        pitch.per_note_bend = per_note_bend;
                    }
                }
                Event::ChannelPitch {
                    channel,
                    channel_tuning,
                    channel_bend,
                } => {
                    for (of, pitch) in self.notes.values_mut() {
                        if *of == channel {
                            pitch.channel_tuning = channel_tuning;
                            pitch.channel_bend = channel_bend;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Asserts that each note the receiver still has a pitch of has the parts kept here.
    fn check(&self, rig: &Rig, step: &str) {
        let voice = rig.receiver.channel_voice_receiver();
        for (&id, &(_, kept)) in &self.notes {
            // No step ends a note's sound, so every note kept has a pitch to compare.
            let now = voice
                .note_pitch(id)
                .unwrap_or_else(|| panic!("{step}: note {id} has no pitch"));
            let parts = |pitch: NotePitch| {
                [
                    pitch.key,
                    pitch.per_note_bend,
                    pitch.channel_tuning,
                    pitch.channel_bend,
                ]
                .map(Semitones::get)
            };
            let near = parts(kept)
                .iter()
                .zip(parts(now))
                .all(|(a, b)| (a - b).abs() < 1e-9);
            assert!(near, "{step}: note {id} kept {kept:?}, is {now:?}");
        }
    }
}

fn per_note(number: u8, controller: RegisteredPerNoteController, value: u32) -> ChannelVoice {
    ChannelVoice::RegisteredPerNoteController {
        note: key(number),
        controller: MaybeReserved::Value(controller),
        value: ControlValue::new(value),
    }
}

fn per_note_bend(number: u8, value: u32) -> ChannelVoice {
    ChannelVoice::PerNotePitchBend {
        note: key(number),
        value: BendValue::new(value),
    }
}

fn management(number: u8, action: PerNoteManagement) -> ChannelVoice {
    ChannelVoice::PerNoteManagement {
        note: key(number),
        management: action,
    }
}

/// A sound that is no note, such as a release sample, is where a note of its key would be:
/// in the scale's and the tuning program's tuning of the key, and at a given pitch in place
/// of both.
#[test]
fn a_sound_of_a_retuned_key_has_the_keys_tuning() {
    let mut rig = Rig::new(config(poly(16)));
    rig.universal(note_change(
        Timing::RealTime,
        None,
        0,
        &[key_change(60, frequency_data(61, 0))],
    ));
    rig.universal(scale_octave(Timing::RealTime, 0xFFFF, cents(&[(4, 50)])));
    rig.send(0, ChannelVoice::PitchBend(BendValue::MAX));
    let of = |rig: &Rig, number| rig.receiver.pitch_of_key(channel(0), key(number));
    assert_eq!(of(&rig, 60).key, Semitones::new(61.0));
    assert!((of(&rig, 64).key.get() - 64.5).abs() < 1e-9);
    assert_eq!(of(&rig, 60).channel_bend, Semitones::new(2.0));
    // What a note struck now starts with.
    let id = rig.strike(0, 60);
    let voice = rig.receiver.channel_voice_receiver();
    assert_eq!(voice.note_pitch(id), Some(of(&rig, 60)));

    let given = RegisteredPerNoteController::Pitch7_25;
    rig.send(0, per_note(64, given, 70 << 25));
    assert_eq!(of(&rig, 64).key, Semitones::new(70.0));
}

/// Every kind of message that moves a pitch, each followed by a read of every note: an event
/// about pitch replaces whole parts, so writing each in is all a listener does.
///
/// Spec: m2-104/rx/pitch-offsets
#[test]
fn a_listener_that_writes_the_events_into_the_four_parts_has_each_notes_pitch() {
    let sensitivity = Rpn::PITCH_BEND_SENSITIVITY;
    let per_note_sensitivity = Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND;
    let mut attribute = note_on(65);
    if let ChannelVoice::NoteOn { attribute, .. } = &mut attribute {
        *attribute = Attribute::Pitch7_9(Pitch::from_q7_9(70 << 9));
    }
    let pitch_7_25 = RegisteredPerNoteController::Pitch7_25;
    let steps: Vec<(&str, u8, ChannelVoice)> = vec![
        ("a note", 0, note_on(60)),
        ("a note on another channel", 1, note_on(64)),
        ("Pitch Bend", 0, ChannelVoice::PitchBend(BendValue::MAX)),
        ("a note into a bent channel", 0, note_on(62)),
        ("its sensitivity", 0, registered(sensitivity, 7 << 25)),
        (
            "Channel Coarse Tuning",
            0,
            registered(Rpn::CHANNEL_COARSE_TUNING, 0x42 << 25),
        ),
        (
            "Channel Fine Tuning",
            0,
            registered(Rpn::CHANNEL_FINE_TUNING, 0x50 << 25),
        ),
        ("Per-Note Pitch Bend", 0, per_note_bend(60, 0xC000_0000)),
        (
            "its sensitivity",
            0,
            registered(per_note_sensitivity, 12 << 25),
        ),
        (
            "Pitch 7.25 of a sounding note",
            0,
            per_note(62, pitch_7_25, 63 << 25),
        ),
        (
            "Pitch 7.25 before its note",
            0,
            per_note(67, pitch_7_25, 68 << 25),
        ),
        ("its Note On", 0, note_on(67)),
        ("an Attribute Pitch", 0, attribute),
        ("Detach", 0, management(60, PerNoteManagement::Detach)),
        ("a bend after a Detach", 0, per_note_bend(60, 0x4000_0000)),
        (
            "Per-Note Management Reset",
            0,
            management(62, PerNoteManagement::Reset),
        ),
        (
            "Reset All Controllers",
            0,
            control_change(ControllerNumber::RESET_ALL_CONTROLLERS, 0),
        ),
    ];
    let mut rig = Rig::new(config(poly(16)));
    let mut listener = Listener::default();
    for (step, on, message) in steps {
        listener.hear(&rig.send(on, message));
        listener.check(&rig, step);
    }
    let changes: [(&str, Universal); 4] = [
        (
            "a Single Note Tuning Change",
            note_change(
                Timing::RealTime,
                None,
                0,
                &[
                    key_change(60, frequency_data(61, 0)),
                    key_change(64, frequency_data(63, 0)),
                ],
            ),
        ),
        (
            "a Scale/Octave Tuning",
            scale_octave(Timing::RealTime, 0xFFFF, cents(&[(0, 50), (4, -20)])),
        ),
        ("Master Coarse Tuning", coarse_tuning(0x41)),
        ("Master Fine Tuning", fine_tuning(0x3000)),
    ];
    for (step, message) in changes {
        listener.hear(&rig.universal(message));
        listener.check(&rig, step);
    }
    // Channel Pressure routed to Pitch Control, three semitones down at full.
    let routed = setting::Message::new(setting::ControlSource::ChannelPressure, channel(0))
        .with_destination(setting::Destination {
            parameter: MaybeReserved::Value(setting::ControlledParameter::Pitch),
            range: U7::new(0x40 - 3).unwrap(),
        })
        .unwrap();
    let routed = universal::RealTime::ControllerDestinationSetting(routed);
    listener.hear(&rig.universal(Universal::RealTime(routed)));
    listener.hear(&rig.send(0, ChannelVoice::ChannelPressure(ControlValue::MAX)));
    listener.check(&rig, "a Pitch Control");
    // Program 1 of the Tuning Program holds what a non-real-time change stored in it.
    let stored = note_change(
        Timing::NonRealTime,
        Some(0),
        1,
        &[key_change(64, frequency_data(66, 0))],
    );
    listener.hear(&rig.universal(stored));
    listener.hear(&rig.select(1, Rpn::TUNING_PROGRAM_SELECT, 1));
    listener.check(&rig, "a Tuning Program Select");
    // A note that starts with every part moved, and one taking over another's sound.
    listener.hear(&rig.send(0, control_change(ControllerNumber::PORTAMENTO_CONTROL, 67)));
    listener.hear(&rig.send(0, note_on(69)));
    listener.check(&rig, "a Portamento Control");
    listener.hear(&rig.send(0, note_on(60)));
    listener.check(&rig, "a note into a tuned, bent channel");
    assert_eq!(listener.notes.len(), 7);
}
