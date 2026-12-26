//! MIDI 1.0 input, through the Default Translation.

use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::parameter_number::DataEntry;

use super::*;

fn midi1_control(controller: u8, value: u8) -> channel_voice::Message {
    channel_voice::Message::ControlChange {
        controller: ControllerNumber::new(controller).unwrap(),
        value: U7::new(value).unwrap(),
    }
}

impl Rig {
    /// Reads a MIDI 1.0 message on channel `on`.
    fn send_midi1(&mut self, on: u8, message: channel_voice::Message) -> Vec<Event<u32>> {
        match self.receiver.translate(channel(on), message) {
            Some(voice) => self.send(on, voice),
            None => Vec::new(),
        }
    }
}

/// M2-104 Appendix D.3: a MIDI 1.0 Note On at velocity 0 is a Note Off, and a Control Change
/// 88 gives the next velocity its low 7 bits (CA-031).
#[test]
fn a_midi1_note_is_translated() {
    let mut rig = Rig::new(POLY);
    rig.send_midi1(0, midi1_control(88, 1));
    let on = |velocity| channel_voice::Message::NoteOn {
        note: NoteNumber::new(60).unwrap(),
        velocity: U7::new(velocity).unwrap(),
    };
    let events = rig.send_midi1(0, on(64));
    let [Event::Note(midi1::Event::Start(note))] = events[..] else {
        panic!("{events:?}");
    };
    assert!(note.data.velocity > Velocity::CENTER);
    let events = rig.send_midi1(0, on(0));
    assert!(
        matches!(
            events[..],
            [Event::Note(midi1::Event::Release { id: 1, .. })]
        ),
        "{events:?}"
    );
}

/// MIDI 1.0 Detailed Specification 4.2.1: a registered parameter acts at its Data Entry MSB,
/// with the LSB after it, and stays; RP-018: a Data Increment moves it.
///
/// Spec: rp-018/rx/increment-and-decrement, m1/p.17#6, m1/p.19#6
#[test]
fn a_registered_parameter_acts_at_its_data_entry_and_steps() {
    let mut rig = Rig::new(POLY);
    rig.send(0, bend(u32::MAX));
    rig.send_midi1(0, midi1_control(101, 0));
    rig.send_midi1(0, midi1_control(100, 0));
    let events = rig.send_midi1(0, midi1_control(6, 12));
    assert_eq!(channel_pitches(&events), [(0, 12.0)]);
    let events = rig.send_midi1(0, midi1_control(38, 50));
    assert_eq!(channel_pitches(&events), [(0, 12.5)]);
    let events = rig.send_midi1(0, midi1_control(96, 0));
    assert!(
        (channel_pitches(&events)[0].1 - 12.51).abs() < 1e-9,
        "{events:?}"
    );
    rig.send_midi1(0, midi1_control(101, 0));
    rig.send_midi1(0, midi1_control(100, 3));
    rig.send_midi1(0, midi1_control(96, 0));
    assert_eq!(rig.receiver.channel(channel(0)).tuning_program().get(), 1);
    assert_eq!(
        rig.receiver
            .channel(channel(0))
            .registered_data(Rpn::PITCH_BEND_SENSITIVITY),
        Some(DataEntry::new(U7::new(12).unwrap(), U7::new(51).unwrap()))
    );
}

/// MIDI 1.0 Detailed Specification 4.2.1, Registered Parameter Numbers: a parameter's value
/// stays until it is changed: by selecting another, by the null number, by the notes and by
/// Reset All Controllers it is left as it was.
///
/// Spec: m1/rx/parameter-values-persist
#[test]
fn a_parameter_value_stays_until_it_is_changed() {
    let mut rig = Rig::new(POLY);
    for (controller, value) in [(101, 0), (100, 0), (6, 12), (101, 0), (100, 2), (6, 65)] {
        rig.send_midi1(0, midi1_control(controller, value));
    }
    for (controller, value) in [(101, 127), (100, 127), (6, 1), (121, 0), (123, 0)] {
        rig.send_midi1(0, midi1_control(controller, value));
    }
    rig.send(0, note_on(60));
    rig.send(0, note_off(60));
    // 12 semitones of sensitivity and 1 of coarse tuning.
    assert_eq!(channel_pitches(&rig.send(0, bend(u32::MAX))), [(0, 13.0)]);
}

/// Without a selected parameter a Data Increment is a Control Change that changes nothing.
#[test]
fn a_data_step_with_nothing_selected_changes_nothing() {
    let mut rig = Rig::new(POLY);
    let before = rig.receiver.items(channel(0));
    assert_eq!(rig.send_midi1(0, midi1_control(96, 0)), []);
    let changed = rig.receiver.items(channel(0)).differences(&before);
    assert!(changed.is_empty(), "{changed:?}");
}
