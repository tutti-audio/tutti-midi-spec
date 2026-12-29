//! The per-note messages of the notes a receiver keeps.

use tutti_midi_receiver::{
    LIVE_NOTES, PerNote, PerNoteCapacity, ResetList, ResetLists, ResetValues, Unlisted,
};
use tutti_midi1::channel_mode::Mode;
use tutti_midi1::parameter_number::Rpn;
use tutti_ump::midi2::{PerNoteManagement, Pitch, RegisteredPerNoteController};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::{Message, Ump};
use tutti_units::Losses;

use super::*;
use core::num::NonZeroUsize;

/// 60.0 as a Registered Per-Note Controller #3 word (Q7.25).
const PITCH_60: u32 = 60 << 25;

fn controller(number: u8, which: RegisteredPerNoteController, value: u32) -> ChannelVoice {
    ChannelVoice::RegisteredPerNoteController {
        note: key(number),
        controller: MaybeReserved::Value(which),
        value: ControlValue::new(value),
    }
}

fn pitch_7_25(number: u8) -> ChannelVoice {
    controller(number, RegisteredPerNoteController::Pitch7_25, PITCH_60)
}

fn per_note_bend(number: u8, value: u32) -> ChannelVoice {
    ChannelVoice::PerNotePitchBend {
        note: key(number),
        value: BendValue::new(value),
    }
}

fn management(number: u8, management: PerNoteManagement) -> ChannelVoice {
    management.voice(key(number))
}

fn pressure(number: u8, value: u32) -> ChannelVoice {
    ChannelVoice::PolyPressure {
        note: key(number),
        value: ControlValue::new(value),
    }
}

/// M2-104 section 7.4.3: Poly Pressure reaches the notes of its number on its channel, at 32
/// bits, and no other.
///
/// Spec: m2-104/rx/poly-pressure
#[test]
fn poly_pressure_acts_on_the_addressed_note() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    rig.send(0, note_on(62));
    rig.send(1, note_on(60));
    let events = rig.send(0, pressure(60, 0x8000_0001));
    assert_eq!(
        events,
        [Event::PerNote(NoteEvent::Control {
            id: 1,
            note: key(60),
            control: NoteControl::Pressure(ControlValue::new(0x8000_0001)),
        })]
    );
}

/// M2-104 section 7.4.4: a Registered Per-Note Controller number Appendix A reserves moves no
/// note, and a later note is told nothing.
///
/// Spec: m2-104/rx/reserved-per-note-numbers
#[test]
fn a_reserved_per_note_controller_number_moves_no_note() {
    let reserved = |number: u8| {
        let word = 0x4002_0000 | 5 << 8 | u32::from(number);
        match Ump::masked([word, 1 << 30, 0, 0]).decode() {
            Ok(Message::Midi2ChannelVoice(_, voice)) => voice,
            other => panic!("{other:?}"),
        }
    };
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(5));
    for number in [0u8, 4, 9, 13, 69, 80, 96, 255] {
        assert_eq!(rig.send(0, reserved(number)), [], "{number}");
    }
    rig.send(0, note_off(5));
    assert!(controlled(&rig.send(0, note_on(5))).is_empty());
}

/// M2-104 section 7.4.15.2 and Appendix C.3: a Pitch 7.25 that arrives before its Note On is
/// what the note starts with.
#[test]
fn a_pitch_sent_before_its_note_on_is_what_the_note_starts_with() {
    let mut rig = Rig::new(POLY);
    rig.send(0, management(0, PerNoteManagement::DetachAndReset));
    rig.send(0, pitch_7_25(0));
    let [Event::Note(midi1::Event::Start(note))] = rig.send(0, note_on(0))[..] else {
        panic!("one start");
    };
    assert_eq!(note.data.pitch.key, Semitones::new(60.0));
    assert_eq!(note.data.pitch.per_note_bend, Semitones::new(0.0));
}

/// M2-104 section 7.4.5: a tail follows a value with the note that replaced it, until a
/// Detach.
///
/// Spec: m2-104/7.4.5#1
#[test]
fn a_tail_follows_a_per_note_value_until_a_detach() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(5));
    rig.send(0, note_off(5));
    rig.send(0, note_on(5));
    let events = rig.send(0, per_note_bend(5, 0xC000_0000));
    assert_eq!(controlled(&events), [1, 2]);
    rig.send(0, management(5, PerNoteManagement::Detach));
    assert!(controlled(&rig.send(0, per_note_bend(5, 0x4000_0000))).is_empty());
}

/// A note the caller ended takes none of its number's room, so a tail still sounding follows
/// after more strikes than the bound.
#[test]
fn ended_notes_leave_room_for_a_tail_that_still_sounds() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(5));
    rig.send(0, note_off(5));
    for id in 2..=(LIVE_NOTES as u32 + 2) {
        rig.send(0, note_on(5));
        rig.send(0, note_off(5));
        rig.receiver.end(id);
    }
    rig.send(0, note_on(5));
    let events = rig.send(0, per_note_bend(5, 0xC000_0000));
    assert!(controlled(&events).contains(&1), "{events:?}");
}

/// `reset` forgets what a number was told; `forget_notes` keeps it.
#[test]
fn reset_forgets_the_per_note_values_and_forgetting_the_notes_keeps_them() {
    let mut rig = Rig::new(POLY);
    rig.send(0, pitch_7_25(5));
    rig.receiver.forget_notes();
    assert_eq!(controlled(&rig.send(0, note_on(5))), [1]);
    rig.receiver.reset();
    assert!(controlled(&rig.send(0, note_on(5))).is_empty());
}

/// M2-104 section 7.4.5, Detach: notes of the number stop responding, and later values are
/// for future notes.
///
/// Spec: m2-104/7.4.5#5, m2-125/6.1#3
#[test]
fn after_a_detach_the_next_pitch_is_for_the_next_note_alone() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(5));
    assert_eq!(rig.send(0, management(5, PerNoteManagement::Detach)), []);
    assert_eq!(rig.send(0, pitch_7_25(5)), []);
    let events = rig.send(0, note_on(5));
    assert_eq!(note_pitches(&events), [(2, 60.0)]);
    let events = rig.send(0, per_note_bend(5, 0xC000_0000));
    assert_eq!(controlled(&events), [2]);
    assert_eq!(rig.pitch(1), Some(5.0));
}

/// M2-104 section 7.4.5: with D and S the Detach comes first, so the playing note keeps its
/// values and the defaults are for future notes.
///
/// Spec: m2-104/7.4.5#2, m2-104/7.4.5#4
#[test]
fn detach_and_reset_together_freeze_the_note_and_default_the_next() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(5));
    rig.send(0, per_note_bend(5, 0xC000_0000));
    let bent = rig.pitch(1);
    let both = management(5, PerNoteManagement::DetachAndReset);
    assert_eq!(rig.send(0, both), []);
    assert_eq!(rig.pitch(1), bent);
    assert_eq!(rig.send(0, note_on(5)), [start(2, 0, 5)]);
}

/// M2-104 section 7.4.5, Reset: the playing note returns to the defaults, and the next one
/// starts with them.
///
/// Spec: m2-104/7.4.5#3, m2-104/7.4.5#5
#[test]
fn a_reset_returns_the_playing_note_and_the_next_one_to_defaults() {
    let mut rig = Rig::new(POLY);
    rig.send(
        0,
        controller(5, RegisteredPerNoteController::Volume, 1 << 30),
    );
    rig.send(0, per_note_bend(5, 0xC000_0000));
    rig.send(0, note_on(5));
    let told = |control| {
        Event::PerNote(NoteEvent::Cleared {
            id: 1,
            note: key(5),
            control,
        })
    };
    let volume = RegisteredPerNoteController::Volume;
    assert_eq!(
        rig.send(0, management(5, PerNoteManagement::Reset)),
        [
            told(NoteControl::Pitch {
                key: Semitones::new(5.0),
                per_note_bend: Semitones::new(0.0),
            }),
            told(NoteControl::Registered(volume, ControlValue::MAX)),
        ]
    );
    assert_eq!(rig.pitch(1), Some(5.0));
    assert!(controlled(&rig.send(0, note_on(5))).is_empty());
}

/// M2-104 Appendix B.2: Reset All Controllers does not reset per-note controllers.
#[test]
fn reset_all_controllers_leaves_per_note_controllers() {
    let mut rig = Rig::new(POLY);
    rig.send(0, pitch_7_25(5));
    rig.send(0, control_change(121, 0));
    assert_eq!(controlled(&rig.send(0, note_on(5))), [1]);
}

/// RP-015: polyphonic pressure for all notes resets to 0, and the per-note controllers
/// M2-104 Appendix B.2 names do not.
#[test]
fn reset_all_controllers_zeroes_poly_pressure_and_leaves_the_other_per_note_values() {
    let mut rig = Rig::new(POLY);
    rig.send(0, pressure(60, 1 << 31));
    rig.send(
        0,
        controller(60, RegisteredPerNoteController::Volume, 1 << 30),
    );
    rig.send(0, note_on(60));
    let events = rig.send(0, control_change(121, 0));
    let cleared: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::PerNote(NoteEvent::Cleared { control, .. }) => Some(*control),
            _ => None,
        })
        .collect();
    assert_eq!(cleared, [NoteControl::Pressure(ControlValue::MIN)]);
}

/// M2-104 sections 7.4.8 and 7.4.13: a relative change of RPN 00/07 moves a bent note.
#[test]
fn a_relative_per_note_sensitivity_moves_the_bent_note() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    rig.send(0, per_note_bend(60, 0xC000_0000));
    let change = ChannelVoice::RelativeRegisteredController {
        controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
        data: -(24 << 25),
    };
    let events = rig.send(0, change);
    let pitches = note_pitches(&events);
    assert!((pitches[0].1 - 72.0).abs() < 1e-6, "{events:?}");
    let absolute = ChannelVoice::RegisteredController {
        controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
        value: ControlValue::new(12 << 25),
    };
    let pitches = note_pitches(&rig.send(0, absolute));
    assert!((pitches[0].1 - 66.0).abs() < 1e-6, "{pitches:?}");
}

/// A value the receiver has no room for is a loss it reports, and no note is told it.
#[test]
fn a_per_note_value_with_no_room_is_counted() {
    let mut rig = Rig::new(Config {
        per_note_values: PerNoteCapacity::new(1).unwrap(),
        ..POLY
    });
    rig.send(0, note_on(60));
    rig.send(0, pressure(60, 1));
    assert_eq!(rig.receiver.losses(), Losses::ZERO);
    assert_eq!(rig.send(0, pitch_7_25(60)), []);
    assert_eq!(rig.receiver.losses(), Losses::refused(1));
}

/// A note put out to make room for a new one of its number is named before the new note's
/// start.
#[test]
fn a_dropped_note_is_named_before_the_start_that_needed_its_place() {
    let mut rig = Rig::new(POLY);
    for _ in 0..LIVE_NOTES {
        rig.send(0, note_on(5));
    }
    let next = LIVE_NOTES as u32 + 1;
    assert_eq!(
        rig.send(0, note_on(5)),
        [
            Event::PerNote(NoteEvent::Dropped {
                id: 1,
                note: key(5),
                released: false,
            }),
            start(next, 0, 5),
        ]
    );
}

/// M2-104 section 7.4.15: a Per-Note Pitch Bend is an offset from the pitch the key is tuned
/// to, and follows a later tuning.
///
/// Spec: m2-104/rx/pitch-offsets
#[test]
fn a_per_note_bend_is_added_to_the_keys_tuning() {
    let mut rig = Rig::new(POLY);
    let tuning = |_, _| Semitones::new(0.5);
    rig.receiver
        .receive_tuned(channel(0), note_on(60), 1, tuning, |_| None);
    assert_eq!(rig.pitch(1), Some(60.5));
    // A quarter of the word above the centre, of 48 semitones: 24.
    let events = rig.send(0, per_note_bend(60, 0xC000_0000));
    assert!(
        (note_pitches(&events)[0].1 - 84.5).abs() < 1e-6,
        "{events:?}"
    );
    let events = {
        rig.receiver.retune(1, Semitones::new(-0.25));
        rig.receiver.events()
    };
    // The bend is a part of its own: the retune moves the key alone.
    assert_eq!(
        events,
        [Event::Retune {
            id: 1,
            key: Semitones::new(59.75)
        }]
    );
    assert!((rig.pitch(1).expect("sounding") - 83.75).abs() < 1e-6);
}

/// M2-104 section 7.4.5 (p. 51): only a Detach stops the notes of a number responding, so the
/// sound a Mono Channel moved away from follows its number while it fades: until the caller
/// ends it, or a Detach.
///
/// Spec: m2-104/7.4.5#1
#[test]
fn a_note_moved_away_from_follows_its_number_until_it_is_ended_or_detached() {
    for (attack, legato) in [(false, 127), (true, 0)] {
        let config = Config {
            channel_notes: POLY
                .channel_notes
                .with_basic_channels(midi1::BasicChannels::Each { mono: true })
                .with_mono_overlap(midi1::Overlap::Retrigger),
            ..POLY
        };
        let mut rig = Rig::new(config);
        rig.send(0, control_change(68, legato));
        rig.send(0, note_on(60));
        let events = rig.send(0, note_on(62));
        let retriggered = matches!(events[..], [Event::Note(midi1::Event::Retrigger { .. })]);
        assert_eq!(retriggered, attack, "{events:?}");
        let events = rig.send(0, per_note_bend(60, 0xC000_0000));
        assert_eq!(controlled(&events), [1], "{attack}");
        // The key returns: its note starts again, and is told a value once.
        rig.send(0, note_off(62));
        let events = rig.send(0, per_note_bend(60, 0x4000_0000));
        assert_eq!(controlled(&events), [1], "{attack}");

        rig.send(0, note_on(64));
        rig.receiver.end(1);
        let events = rig.send(0, per_note_bend(60, 0xC000_0000));
        assert!(controlled(&events).is_empty(), "{attack}");

        rig.send(0, note_on(65));
        assert_eq!(
            controlled(&rig.send(0, per_note_bend(64, 0xC000_0000))),
            [3],
            "{attack}"
        );
        rig.send(0, management(64, PerNoteManagement::Detach));
        let events = rig.send(0, per_note_bend(64, 0x4000_0000));
        assert!(controlled(&events).is_empty(), "{attack}");
    }
}

/// A note's key pitch and its Per-Note Pitch Bend are read apart, with nothing of the
/// channel's. A note's own pitch stands for key and tuning: M2-104 section 7.4.15.2 has Pitch
/// 7.25 override what the MIDI Tuning Standard set, and section 7.4.15.3 the Attribute.
///
/// Spec: m2-104/rx/pitch-offsets
#[test]
fn a_notes_key_pitch_and_its_bend_are_read_apart() {
    let mut rig = Rig::new(POLY);
    let tuning = |_, _| Semitones::new(0.5);
    let parts = |rig: &Rig, id| {
        let pitch = rig.receiver.note_pitch(id);
        (
            pitch.map(|pitch| pitch.key.get()),
            pitch.map(|pitch| pitch.per_note_bend.get()),
        )
    };
    rig.send(0, registered(2, 65 << 25));
    rig.send(0, bend(u32::MAX));
    rig.receiver
        .receive_tuned(channel(0), note_on(60), 1, tuning, |_| None);
    assert_eq!(parts(&rig, 1), (Some(60.5), Some(0.0)));
    // A quarter of the word above the centre, of 48 semitones: 24.
    rig.send(0, per_note_bend(60, 0xC000_0000));
    let (own, moved) = parts(&rig, 1);
    assert_eq!(own, Some(60.5));
    assert!((moved.unwrap() - 24.0).abs() < 1e-6, "{moved:?}");
    // The channel's 3: the bend of 2 and the coarse tuning of 1.
    assert!((rig.pitch(1).unwrap() - 87.5).abs() < 1e-6);

    rig.send(
        0,
        controller(60, RegisteredPerNoteController::Pitch7_25, 62 << 25),
    );
    assert_eq!(parts(&rig, 1).0, Some(62.0));
    rig.receiver.retune(1, Semitones::new(-0.25));
    assert_eq!(parts(&rig, 1).0, Some(62.0));

    let on = ChannelVoice::NoteOn {
        note: key(64),
        velocity: Velocity::new(0x8000),
        attribute: Attribute::Pitch7_9(Pitch::from_q7_9((65 << 9) | 128)),
    };
    rig.receiver
        .receive_tuned(channel(0), on, 2, tuning, |_| None);
    assert_eq!(parts(&rig, 2), (Some(65.25), Some(0.0)));

    assert_eq!(parts(&rig, 9), (None, None));
}

/// The pitch of a note's own parts, as the last event of each told it.
fn pitched(events: &[Event<u32>]) -> Vec<(u32, f64)> {
    events
        .iter()
        .filter_map(|event| match *event {
            Event::PerNote(
                NoteEvent::Control {
                    id,
                    control: NoteControl::Pitch { per_note_bend, .. },
                    ..
                }
                | NoteEvent::Cleared {
                    id,
                    control: NoteControl::Pitch { per_note_bend, .. },
                    ..
                },
            ) => Some((id, per_note_bend.get())),
            _ => None,
        })
        .collect()
}

fn assert_pitched(events: &[Event<u32>], expected: &[(u32, f64)]) {
    let got = pitched(events);
    assert_eq!(
        got.iter().map(|&(id, _)| id).collect::<Vec<_>>(),
        expected.iter().map(|&(id, _)| id).collect::<Vec<_>>(),
        "{events:?}"
    );
    for (&(id, got), &(_, want)) in got.iter().zip(expected) {
        assert!((got - want).abs() < 1e-6, "note {id}: {got}, not {want}");
    }
}

fn own_part(rig: &Rig, id: u32) -> f64 {
    rig.receiver.note_pitch(id).unwrap().per_note_bend.get()
}

fn set_range(rig: &mut Rig, semitones: f64) -> Vec<Event<u32>> {
    rig.receiver
        .set_poly_key_pressure_pitch_control(channel(0), Semitones::new(semitones));
    rig.receiver.events()
}

/// A quarter of the way up a 32-bit value: of a range of 12 semitones, 3.
const QUARTER: u32 = 0x4000_0000;
/// Three quarters of a bend's way: of the default 48 semitones, 24.
const HALF_UP: u32 = 0xC000_0000;

/// CA-022 gives Polyphonic Key Pressure a Pitch Control: a note's share of it, by its own
/// pressure, is part of what bends it alone. With no range a pressure moves no pitch.
#[test]
fn a_poly_pressure_moves_its_note_by_its_share_of_the_range() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    rig.send(0, note_on(62));
    let events = rig.send(0, pressure(60, QUARTER));
    assert_eq!(events.len(), 1, "{events:?}");
    set_range(&mut rig, 12.0);
    let events = rig.send(0, pressure(60, u32::MAX));
    assert_eq!(events.len(), 2, "{events:?}");
    assert_pitched(&events, &[(1, 12.0)]);
    assert_eq!(rig.pitch(1), Some(72.0));
    assert_eq!(rig.pitch(2), Some(62.0));
    let events = rig.send(0, pressure(60, QUARTER));
    assert_pitched(&events, &[(1, 3.0)]);
}

/// A new range moves each note that has a pressure, once, and no other.
#[test]
fn a_change_of_the_range_moves_the_pressed_notes_once() {
    let mut rig = Rig::new(POLY);
    for number in [60, 62, 64] {
        rig.send(0, note_on(number));
    }
    rig.send(0, pressure(60, u32::MAX));
    rig.send(0, pressure(62, QUARTER));
    assert_pitched(&set_range(&mut rig, 12.0), &[(1, 12.0), (2, 3.0)]);
    assert_eq!(set_range(&mut rig, 12.0), []);
    assert_pitched(&set_range(&mut rig, -4.0), &[(1, -4.0), (2, -1.0)]);
    // Nothing is left of its own: each is told it is its key's again.
    let events = set_range(&mut rig, 0.0);
    assert_pitched(&events, &[(1, 0.0), (2, 0.0)]);
    assert!(
        events
            .iter()
            .all(|event| matches!(event, Event::PerNote(NoteEvent::Cleared { .. }))),
        "{events:?}"
    );
}

/// A note that starts under a stored pressure starts with its share, and a Per-Note Pitch Bend
/// after it is added to the share.
#[test]
fn a_note_starts_with_its_share_and_a_bend_keeps_it() {
    let mut rig = Rig::new(POLY);
    set_range(&mut rig, 12.0);
    rig.send(0, pressure(60, QUARTER));
    let events = rig.send(0, note_on(60));
    let start = events
        .iter()
        .find_map(|event| match event {
            Event::Note(midi1::Event::Start(note)) => Some(note.data.pitch),
            _ => None,
        })
        .unwrap();
    assert!((start.per_note_bend.get() - 3.0).abs() < 1e-6, "{start:?}");
    let sounds = rig.receiver.pitch_of_key(channel(0), key(60));
    assert!(
        (sounds.per_note_bend.get() - 3.0).abs() < 1e-6,
        "{sounds:?}"
    );
    let events = rig.send(0, per_note_bend(60, HALF_UP));
    assert_pitched(&events, &[(1, 27.0)]);
}

/// Where a per-note reset or a Reset All Controllers takes the pressure away, its share goes
/// with it, and a bend that stays does not; where a reset list keeps the pressure, the share
/// stays.
#[test]
fn a_reset_takes_the_share_where_it_takes_the_pressure() {
    static KEEPS_ON_127: ResetList = ResetList {
        controllers: &[],
        parameters: &[],
        settings: &[],
        unlisted: Unlisted::Start,
        values: ResetValues::Zero,
    };
    let pressed = |lists: ResetLists| {
        let mut rig = Rig::new(POLY);
        rig.receiver.set_reset_lists(channel(0), lists);
        set_range(&mut rig, 12.0);
        rig.send(0, note_on(60));
        rig.send(0, per_note_bend(60, HALF_UP));
        rig.send(0, pressure(60, QUARTER));
        rig
    };

    let mut rig = pressed(ResetLists::NONE);
    rig.send(0, control_change(121, 0));
    assert!((own_part(&rig, 1) - 24.0).abs() < 1e-6);

    let mut rig = pressed(ResetLists::NONE);
    rig.send(0, management(60, PerNoteManagement::Reset));
    assert_eq!(own_part(&rig, 1), 0.0);

    let mut lists = ResetLists::NONE;
    lists.push(&KEEPS_ON_127).unwrap();
    let mut rig = pressed(lists);
    rig.send(0, control_change(121, 127));
    assert!((own_part(&rig, 1) - 27.0).abs() < 1e-6);
}

/// A detached note keeps what it had, its share too, by the rule for the pressure itself.
#[test]
fn a_detached_note_keeps_its_share() {
    let mut rig = Rig::new(POLY);
    set_range(&mut rig, 12.0);
    rig.send(0, note_on(60));
    rig.send(0, pressure(60, QUARTER));
    rig.send(0, management(60, PerNoteManagement::Detach));
    assert_eq!(pitched(&rig.send(0, pressure(60, u32::MAX))), []);
    assert_eq!(set_range(&mut rig, 4.0), []);
    assert!((own_part(&rig, 1) - 3.0).abs() < 1e-6);
}

/// A checkpoint keeps the range and the pressure, and a chase writes the pressure and the bend
/// apart: a receiver with the same range comes to the same pitch, and not to the sum twice.
#[test]
fn a_restore_and_a_chase_bring_the_share_back() {
    let mut rig = Rig::new(POLY);
    set_range(&mut rig, 12.0);
    rig.send(0, per_note_bend(60, HALF_UP));
    rig.send(0, pressure(60, QUARTER));
    let saved = rig.receiver.checkpoint();

    let mut chased = Rig::new(POLY);
    set_range(&mut chased, 12.0);
    let mut packets = Vec::new();
    rig.receiver.chase(|packet| packets.push(packet));
    let mut bends = Vec::new();
    for packet in packets {
        let Ok(Message::Midi2ChannelVoice(_, voice)) = packet.decode() else {
            continue;
        };
        if let ChannelVoice::PerNotePitchBend { value, .. } = voice {
            bends.push(value.get());
        }
        chased.receiver.receive(channel(0), voice, 0, |_| None);
    }
    assert_eq!(bends, [HALF_UP]);
    chased.send(0, note_on(60));
    assert!((own_part(&chased, 1) - 27.0).abs() < 1e-6);

    set_range(&mut rig, 0.0);
    assert_ne!(rig.receiver.checkpoint(), saved);
    rig.receiver.restore(&saved).unwrap();
    rig.send(0, note_on(60));
    assert!((own_part(&rig, 1) - 27.0).abs() < 1e-6);
}

/// M2-125 section 6.1: a Registered Per-Note Controller value is kept for every later note of
/// its number, not only the one that sounds when it comes.
///
/// Spec: m2-125/6.1#2
#[test]
fn a_per_note_controller_is_kept_for_all_later_notes() {
    let volume = RegisteredPerNoteController::Volume;
    let value = 0x4000_0001;
    let mut rig = Rig::new(POLY);
    rig.send(0, controller(60, volume, value));
    for _ in 0..3 {
        rig.send(0, note_on(60));
        let kept: Vec<_> = rig.receiver.per_note_values(channel(0), key(60)).collect();
        assert_eq!(
            kept,
            [(PerNote::Registered(volume), ControlValue::new(value))]
        );
        rig.send(0, ChannelVoice::note_off(key(60), Velocity::CENTER));
    }
}

/// M2-104 section 7.4.13.2: all seven integer bits of the Sensitivity of Per-Note Pitch Bend
/// count, so a full bend reaches as far as 127 semitones.
///
/// Spec: m2-104/7.4.13.2#1
#[test]
fn per_note_bend_sensitivity_takes_every_whole_semitone() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    for semitones in [1, 64, 127] {
        rig.send(
            0,
            ChannelVoice::RegisteredController {
                controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
                value: ControlValue::new(semitones << 25),
            },
        );
        rig.send(0, per_note_bend(60, u32::MAX));
        let bent = rig.pitch(1).unwrap() - 60.0;
        assert!(
            (bent - f64::from(semitones)).abs() < 1e-6,
            "{semitones}: {bent}"
        );
    }
}

/// M2-102 section 3.6: Attribute Type 02H is a Profile's own, and a device that knows no active
/// Profile takes nothing from its data.
///
/// Spec: m2-102/3.6#3
#[test]
fn a_profile_specific_attribute_changes_neither_pitch_nor_velocity() {
    let mut rig = Rig::new(POLY);
    for attribute in [
        Attribute::NoAttributeData,
        Attribute::ProfileSpecific(0xFFFF),
    ] {
        let message = ChannelVoice::NoteOn {
            note: key(60),
            velocity: Velocity::CENTER,
            attribute,
        };
        let events = rig.send(0, message);
        let [Event::Note(midi1::Event::Start(note))] = events[..] else {
            panic!("{events:?}");
        };
        assert_eq!((note.key, note.data.velocity), (key(60), Velocity::CENTER));
        assert_eq!(rig.pitch(note.id), Some(60.0));
    }
}

const DAMPER: u8 = 64;
const SOSTENUTO: u8 = 66;

/// A receiver with room for `notes` notes, so for the notes of twice as many numbers.
fn few(notes: usize) -> Rig {
    let notes = midi1::Config::new(NonZeroUsize::new(notes).unwrap());
    Rig::new(Config::new(notes, INITIAL))
}

/// The ids of the notes `events` report dropped.
fn dropped(events: &[Event<u32>]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match *event {
            Event::PerNote(NoteEvent::Dropped { id, .. }) => Some(id),
            _ => None,
        })
        .collect()
}

/// Strikes and lifts `numbers` in turn on `on`, and returns the ids dropped meanwhile.
fn run(rig: &mut Rig, on: u8, numbers: core::ops::Range<u8>) -> Vec<u32> {
    let mut gone = Vec::new();
    for number in numbers {
        gone.extend(dropped(&rig.send(on, note_on(number))));
        gone.extend(dropped(&rig.send(on, note_off(number))));
    }
    gone
}

#[test]
fn a_bass_on_the_sostenuto_pedal_stays_under_a_run() {
    let mut rig = few(16);
    rig.send(0, note_on(36));
    rig.send(0, control_change(SOSTENUTO, 127));
    rig.send(0, note_off(36));
    let gone = run(&mut rig, 0, 48..96);
    assert!(!gone.is_empty() && !gone.contains(&1), "{gone:?}");
    assert_eq!(rig.pitch(1), Some(36.0));
}

#[test]
fn a_note_on_the_damper_pedal_stays_under_a_run_on_another_channel() {
    let mut rig = few(16);
    rig.send(0, control_change(DAMPER, 127));
    rig.send(0, note_on(36));
    rig.send(0, note_off(36));
    let gone = run(&mut rig, 1, 48..96);
    assert!(!gone.is_empty() && !gone.contains(&1), "{gone:?}");
    assert_eq!(rig.pitch(1), Some(36.0));
}

/// Its age counts from when the pedal let it go, not from its Note Off.
#[test]
fn a_note_just_let_go_by_a_pedal_is_dropped_after_those_long_fading() {
    let lifts: [fn(&mut Rig); 4] = [
        |rig| {
            rig.send(0, control_change(DAMPER, 0));
        },
        // Reset All Controllers.
        |rig| {
            rig.send(0, control_change(121, 0));
        },
        |rig| rig.receiver.release(1),
        |rig| rig.receiver.stop_fading(1),
    ];
    for (nth, lift) in lifts.iter().enumerate() {
        let mut rig = few(2);
        rig.send(0, control_change(DAMPER, 127));
        rig.send(0, note_on(36));
        rig.send(0, note_off(36));
        // Three notes on another channel, without a pedal: they fade from here on.
        assert!(run(&mut rig, 1, 48..51).is_empty());
        lift(&mut rig);
        assert_eq!(run(&mut rig, 1, 51..55), [2, 3, 4, 1], "lift {nth}");
    }
}

/// A mode message can let go of notes of other channels than the one it is read on.
#[test]
fn a_mode_change_lets_go_of_the_notes_of_every_channel_it_releases() {
    let basic = midi1::Instrument::new(channel(0)).with_mode(Mode::OmniOffPoly);
    let notes = midi1::Config::new(NonZeroUsize::new(2).unwrap())
        .with_basic_channels(midi1::BasicChannels::One(basic));
    let mut rig = Rig::new(Config::new(notes, INITIAL));
    // Mono on Channels 1 and 2, and a note on the second.
    rig.send(0, control_change(126, 2));
    rig.send(1, note_on(36));
    // Poly, said on the Basic Channel.
    rig.send(0, control_change(127, 0));
    let gone = run(&mut rig, 0, 48..52);
    assert_eq!(gone, [1]);
}

#[test]
fn a_note_a_pedal_catches_again_stays() {
    let mut rig = few(2);
    rig.send(0, note_on(36));
    rig.send(0, note_off(36));
    rig.send(0, control_change(DAMPER, 127));
    rig.receiver.recapture(channel(0));
    let gone = run(&mut rig, 1, 48..56);
    assert!(!gone.is_empty() && !gone.contains(&1), "{gone:?}");
}

/// A drum's Note Off ends no sound, so it lets nothing go.
#[test]
fn a_note_whose_note_off_is_ignored_stays() {
    let mut rig = few(2);
    rig.send(0, note_on(36));
    rig.receiver.receive_ignored_note_off(channel(0), key(36));
    let gone = run(&mut rig, 1, 48..56);
    assert!(!gone.is_empty() && !gone.contains(&1), "{gone:?}");
}

/// A receiver follows per-note messages on twice as many numbers as it has notes, so it drops no
/// note for another number's while a key or a pedal keeps it, whatever is left fading. A note
/// is let go once an event or a call of its own says so.
#[test]
fn a_receiver_drops_no_note_that_a_key_or_a_pedal_keeps() {
    let mut released = 0;
    for seed in 0..300 {
        let mut random = SplitMix64(seed);
        let notes = 1 + random.below(3) as usize;
        let mut rig = few(notes);
        // The notes started and not let go, each with its channel and number.
        let mut kept = std::collections::BTreeMap::new();
        // Where each note that started is.
        let mut started = std::collections::BTreeMap::new();
        // The keys struck and not yet lifted.
        let mut down = Vec::new();
        for _ in 0..600 {
            let mut on = random.below(3) as u8;
            // Few enough numbers for the pedals to keep, many enough to run out of room.
            let mut number = 60 + random.below(12) as u8;
            let id = 1 + random.below(u64::from(rig.next)) as u32;
            let pedal = if random.below(2) == 0 { 127 } else { 0 };
            let message = match random.below(16) {
                0..5 => {
                    down.push((on, number));
                    Some(note_on(number))
                }
                // Most keys are lifted soon, as a player lifts them.
                5..10 if !down.is_empty() => {
                    let at = down.len() - 1 - random.below(down.len().min(2) as u64) as usize;
                    (on, number) = down.remove(at);
                    Some(note_off(number))
                }
                10 => Some(control_change(DAMPER, pedal)),
                11 => Some(control_change(SOSTENUTO, pedal)),
                // All Sound Off, Reset All Controllers, All Notes Off, Mono and Poly.
                12 if number < 65 => {
                    let controller = [120, 121, 123, 126, 127][usize::from(number - 60)];
                    Some(control_change(controller, 0))
                }
                _ => None,
            };
            let mut caught = false;
            let events = if let Some(message) = message {
                rig.send(on, message)
            } else {
                match random.below(5) {
                    0 => {
                        rig.receiver.release(id);
                        kept.remove(&id);
                    }
                    1 => {
                        rig.receiver.stop_fading(id);
                        kept.remove(&id);
                    }
                    2 => {
                        rig.receiver.end(id);
                        kept.remove(&id);
                    }
                    3 => {
                        rig.receiver.stop(id);
                        kept.remove(&id);
                    }
                    _ => {
                        rig.receiver.recapture(channel(on));
                        caught = true;
                    }
                }
                // The other calls report nothing, and leave the last events to be read.
                if caught {
                    rig.receiver.events()
                } else {
                    Vec::new()
                }
            };
            for event in events {
                if let Event::Note(midi1::Event::Start(note)) = event {
                    started.insert(note.id, (note.channel, note.key));
                }
                if let Event::Note(
                    midi1::Event::Retarget { to, .. } | midi1::Event::Retrigger { to, .. },
                ) = event
                {
                    started.insert(to.id, (to.channel, to.key));
                }
                match event {
                    Event::Note(midi1::Event::Start(note)) => {
                        kept.insert(note.id, (note.channel, note.key));
                    }
                    Event::Note(
                        midi1::Event::Retarget { from, to } | midi1::Event::Retrigger { from, to },
                    ) => {
                        kept.remove(&from);
                        kept.insert(to.id, (to.channel, to.key));
                    }
                    Event::Note(midi1::Event::Recapture(id)) => {
                        if let Some(&of) = started.get(&id) {
                            kept.insert(id, of);
                        }
                    }
                    Event::Note(midi1::Event::Release { id, .. } | midi1::Event::Stop(id)) => {
                        kept.remove(&id);
                    }
                    Event::PerNote(NoteEvent::Dropped {
                        id,
                        note,
                        released: was,
                    }) => {
                        // A fifth note of a number puts out its first, whatever keeps it.
                        let fifth = matches!(message, Some(ChannelVoice::NoteOn { .. }))
                            && note == key(number)
                            && started.get(&id) == Some(&(channel(on), note));
                        assert!(kept.remove(&id).is_none() || fifth, "seed {seed}");
                        assert!(was || fifth, "seed {seed}");
                        released += 1;
                    }
                    _ => {}
                }
            }
        }
    }
    // The room did run out.
    assert!(released > 1000, "{released}");
}
