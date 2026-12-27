use core::sync::atomic::{AtomicU32, Ordering};

use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7};

use super::*;
use tutti_ump::Group;
use tutti_ump::midi2::Velocity;

const PITCH_60: u32 = 60 << 25;

fn address(group: u8, channel: u8) -> Address {
    Address {
        group: Group::new(group).unwrap(),
        channel: MidiChannel::new(channel).unwrap(),
    }
}

fn state() -> PerNoteState<u32> {
    PerNoteState::new(
        GroupsSpanned::new(2).unwrap(),
        Semitones::new(48.0),
        PerNoteCapacity::DEFAULT,
    )
}

fn assignable(number: u8, index: u8, value: u32) -> ChannelVoice {
    ChannelVoice::AssignablePerNoteController {
        note: key(number),
        controller: index,
        value: ControlValue::new(value),
    }
}

fn registered(number: u8, controller: RegisteredPerNoteController, value: u32) -> ChannelVoice {
    ChannelVoice::RegisteredPerNoteController {
        note: key(number),
        controller: MaybeReserved::Value(controller),
        value: ControlValue::new(value),
    }
}

fn pressure(number: u8, value: u32) -> ChannelVoice {
    ChannelVoice::PolyPressure {
        note: key(number),
        value: ControlValue::new(value),
    }
}

/// The controls `events` cleared, in order; every event must be a `Cleared`.
fn cleared(events: &[NoteEvent<u32>]) -> Vec<NoteControl> {
    events
        .iter()
        .map(|event| match event {
            NoteEvent::Cleared { control, .. } => *control,
            other => panic!("{other:?}"),
        })
        .collect()
}

/// The controls of `events`, in order.
fn controls(events: &[NoteEvent<u32>]) -> Vec<NoteControl> {
    events
        .iter()
        .filter_map(|event| match event {
            NoteEvent::Control { control, .. } => Some(*control),
            _ => None,
        })
        .collect()
}

fn send_note_pitch(
    notes: &mut PerNoteState<u32>,
    target: Address,
    number: u8,
    value: u32,
) -> Vec<NoteEvent<u32>> {
    notes
        .receive(
            target,
            ChannelVoice::RegisteredPerNoteController {
                note: NoteNumber::new(number).unwrap(),
                controller: MaybeReserved::Value(RegisteredPerNoteController::Pitch7_25),
                value: ControlValue::new(value),
            },
        )
        .to_vec()
}

fn bend(
    notes: &mut PerNoteState<u32>,
    target: Address,
    number: u8,
    value: u32,
) -> Vec<NoteEvent<u32>> {
    notes
        .receive(
            target,
            ChannelVoice::PerNotePitchBend {
                note: NoteNumber::new(number).unwrap(),
                value: BendValue::new(value),
            },
        )
        .to_vec()
}

fn management(
    notes: &mut PerNoteState<u32>,
    target: Address,
    number: u8,
    management: PerNoteManagement,
) -> Vec<NoteEvent<u32>> {
    notes
        .receive(
            target,
            ChannelVoice::PerNoteManagement {
                note: NoteNumber::new(number).unwrap(),
                management,
            },
        )
        .to_vec()
}

fn sensitivity(
    notes: &mut PerNoteState<u32>,
    target: Address,
    semitones: u32,
) -> Vec<NoteEvent<u32>> {
    notes
        .receive(
            target,
            ChannelVoice::RegisteredController {
                controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
                value: ControlValue::new(semitones << 25),
            },
        )
        .to_vec()
}

/// The next id a test hands out.
fn next_id() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn start_with(
    notes: &mut PerNoteState<u32>,
    target: Address,
    number: u8,
    attribute: Attribute,
) -> Vec<NoteEvent<u32>> {
    notes
        .start(target, key(number), attribute, next_id())
        .to_vec()
}

fn start(notes: &mut PerNoteState<u32>, target: Address, number: u8) -> Vec<NoteEvent<u32>> {
    start_with(notes, target, number, Attribute::NoAttributeData)
}

fn key(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

fn started(events: &[NoteEvent<u32>]) -> u32 {
    events
        .iter()
        .find_map(|event| match event {
            NoteEvent::Started { id, .. } => Some(*id),
            _ => None,
        })
        .unwrap_or_else(|| panic!("not a start: {events:?}"))
}

fn pitch_event(id: u32, note: u8, hcu: u32) -> NoteEvent<u32> {
    NoteEvent::Control {
        id,
        note: NoteNumber::new(note).unwrap(),
        control: unbent(hcu),
    }
}

/// The `Cleared` of a note's pitch, back at `semitones`.
fn cleared_pitch(id: u32, note: u8, semitones: u32) -> NoteEvent<u32> {
    NoteEvent::Cleared {
        id,
        note: NoteNumber::new(note).unwrap(),
        control: unbent(semitones),
    }
}

/// The pitch of a note at `semitones` with no Per-Note Pitch Bend.
fn unbent(semitones: u32) -> NoteControl {
    NoteControl::Pitch {
        key: Semitones::new(f64::from(semitones)),
        per_note_bend: Semitones::new(0.0),
    }
}

/// The sounding pitch of a `Pitch` event, as a fractional note number.
fn sounding(events: &NoteEvent<u32>) -> f64 {
    match events {
        NoteEvent::Control {
            control: NoteControl::Pitch { key, per_note_bend },
            ..
        } => (*key + *per_note_bend).get(),
        other => panic!("not a pitch: {other:?}"),
    }
}

/// M2-104 section 7.4.15.2 and Appendix C.3: a Pitch 7.25 told before the
/// Note On, with no note to address, is stored, and the note that starts is
/// handed it.
/// Spec: m2-104/rx/per-note-controllers
#[test]
fn a_value_sent_before_the_note_on_starts_the_note() {
    let mut notes = state();
    assert_eq!(
        send_note_pitch(&mut notes, address(0, 0), 0, PITCH_60),
        vec![]
    );
    let events = start(&mut notes, address(0, 0), 0);
    let id = started(&events);
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[1], pitch_event(id, 0, 60));
}

/// M2-104 section 7.4.5, Detach: the current note stops taking per-note
/// values, and later ones are for future notes: the Pitch told after the
/// Detach reaches the next note, under another id.
/// Spec: m2-104/7.4.5#1, m2-104/7.4.5#5, m2-104/rx/per-note-detach
#[test]
fn a_detach_ends_the_notes_values_and_the_next_note_has_its_own() {
    let mut notes = state();
    let target = address(0, 0);
    let old = started(&start(&mut notes, target, 5));
    assert_eq!(
        management(&mut notes, target, 5, PerNoteManagement::Detach),
        vec![]
    );
    assert_eq!(
        send_note_pitch(&mut notes, target, 5, PITCH_60),
        vec![],
        "the old note is deaf"
    );
    let events = start(&mut notes, target, 5);
    let new = started(&events);
    assert_ne!(new, old);
    assert_eq!(events[1], pitch_event(new, 5, 60));
    // Only the new note answers now.
    let events = bend(&mut notes, target, 5, 0xC000_0000);
    assert!(
        matches!(events[..], [NoteEvent::Control { id, .. }] if id == new),
        "{events:?}"
    );
}

/// M2-104 section 7.4.5: a note goes on following its number's controllers until a Detach. A
/// second Note On of the number without one leaves the first note following too.
/// Spec: m2-104/7.4.5#1
#[test]
fn a_number_moves_every_live_note_until_a_detach() {
    let mut notes = state();
    let target = address(0, 0);
    let first = started(&start(&mut notes, target, 5));
    let second = started(&start(&mut notes, target, 5));
    let events = bend(&mut notes, target, 5, 0xC000_0000);
    let ids: Vec<u32> = events
        .iter()
        .map(|events| match events {
            NoteEvent::Control { id, .. } => *id,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(ids, vec![first, second]);
    // A Reset reaches both, too, and the Detach after it none.
    assert_eq!(
        management(&mut notes, target, 5, PerNoteManagement::Reset),
        vec![cleared_pitch(first, 5, 5), cleared_pitch(second, 5, 5)]
    );
    management(&mut notes, target, 5, PerNoteManagement::Detach);
    assert_eq!(bend(&mut notes, target, 5, 0xC000_0000), vec![]);
}

/// `end` is for the owner that knows a note is over: that note stops
/// responding and the others of its number go on; a Note Off is not an
/// end.
#[test]
fn an_ended_note_stops_responding_and_a_note_off_does_not_end_it() {
    let mut notes = state();
    let target = address(0, 0);
    let first = started(&start(&mut notes, target, 5));
    let second = started(&start(&mut notes, target, 5));
    notes.receive(
        target,
        ChannelVoice::NoteOff {
            note: NoteNumber::new(5).unwrap(),
            velocity: Velocity::MIN,
            attribute: Attribute::NoAttributeData,
        },
    );
    assert_eq!(bend(&mut notes, target, 5, 0xC000_0000).len(), 2);
    notes.end(target, key(5), first);
    let events = bend(&mut notes, target, 5, 0xC000_0000);
    assert!(
        matches!(events[..], [NoteEvent::Control { id, .. }] if id == second),
        "{events:?}"
    );
}

/// The live notes of a number are bounded (`LIVE_NOTES`): past it the
/// oldest stops responding.
#[test]
fn a_number_keeps_a_bounded_set_of_live_notes() {
    let mut notes = state();
    let target = address(0, 0);
    let ids: Vec<u32> = (0..=LIVE_NOTES)
        .map(|_| started(&start(&mut notes, target, 5)))
        .collect();
    let events = bend(&mut notes, target, 5, 0xC000_0000);
    assert_eq!(events.len(), LIVE_NOTES);
    assert!(
        !events
            .iter()
            .any(|events| matches!(events, NoteEvent::Control { id, .. } if *id == ids[0]))
    );
}

/// M2-104 section 7.4.5: with D and S the Detach is first, so the current
/// note is not reset (it keeps its values) and the next starts at defaults.
/// Spec: m2-104/7.4.5#2, m2-104/7.4.5#4, m2-104/7.4.5#5, m2-104/c.3#2, m2-104/rx/per-note-detach-and-reset
#[test]
fn detach_and_reset_together_leave_the_note_and_default_the_next() {
    let mut notes = state();
    let target = address(0, 0);
    start(&mut notes, target, 5);
    bend(&mut notes, target, 5, 0xC000_0000);
    assert_eq!(
        management(&mut notes, target, 5, PerNoteManagement::DetachAndReset),
        vec![]
    );
    assert_eq!(
        start(&mut notes, target, 5).len(),
        1,
        "the next note is at its key"
    );
}

/// M2-104 section 7.4.5, Reset alone: the current note is reset, and the
/// next note starts at defaults.
/// Spec: m2-104/7.4.5#3, m2-104/7.4.5#5, m2-104/rx/per-note-reset
#[test]
fn a_reset_resets_the_note_and_defaults_the_next() {
    let mut notes = state();
    let target = address(0, 0);
    let id = started(&start(&mut notes, target, 5));
    bend(&mut notes, target, 5, 0xC000_0000);
    assert_eq!(
        management(&mut notes, target, 5, PerNoteManagement::Reset),
        vec![cleared_pitch(id, 5, 5)]
    );
    assert_eq!(start(&mut notes, target, 5).len(), 1);
}

/// M2-104 section 7.4.13: the sensitivity is one channel's. Half a Pitch Bend
/// is half of that channel's range.
/// Spec: m2-104/rx/per-note-bend-sensitivity, m2-104/7.4.13.1#1
#[test]
fn the_bend_sensitivity_is_one_channels() {
    let mut notes = state();
    sensitivity(&mut notes, address(0, 0), 12);
    start(&mut notes, address(0, 0), 5);
    start(&mut notes, address(0, 1), 5);
    let first_pitch = sounding(&bend(&mut notes, address(0, 0), 5, 0xC000_0000)[0]);
    let second_pitch = sounding(&bend(&mut notes, address(0, 1), 5, 0xC000_0000)[0]);
    assert!((first_pitch - 11.0).abs() < 1e-3, "{first_pitch}");
    assert!((second_pitch - 29.0).abs() < 1e-3, "{second_pitch}");
}

/// M2-104 section 7.4.13: a bend is a position over the sensitivity, so a
/// new sensitivity hands the note that has one its new size.
/// Spec: m2-104/rx/per-note-bend-sensitivity
#[test]
fn a_new_sensitivity_resizes_the_stored_bends() {
    let mut notes = state();
    let target = address(0, 0);
    let id = started(&start(&mut notes, target, 5));
    bend(&mut notes, target, 5, 0xC000_0000);
    let events = sensitivity(&mut notes, target, 2);
    assert!(
        matches!(events[..], [NoteEvent::Control { id: i, .. }] if i == id),
        "{events:?}"
    );
    assert!((sounding(&events[0]) - 6.0).abs() < 1e-3, "key 5 plus 1");
}

/// M2-104 section 7.4.8: a Relative Registered Controller adds a two's
/// complement delta to RPN 0/7 as to any Registered Controller, and the
/// stored bends take the new sensitivity: 48 semitones less 46 is 2, and a
/// delta past either end of the word stays there.
/// Spec: m2-104/rx/relative-registered
#[test]
fn a_relative_sensitivity_resizes_the_stored_bends() {
    let mut notes = state();
    let target = address(0, 0);
    let id = started(&start(&mut notes, target, 5));
    bend(&mut notes, target, 5, 0xC000_0000);
    let relative = |notes: &mut PerNoteState<u32>, data| {
        notes
            .receive(
                target,
                ChannelVoice::RelativeRegisteredController {
                    controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
                    data,
                },
            )
            .to_vec()
    };
    let events = relative(&mut notes, -(46 << 25));
    assert!(
        matches!(events[..], [NoteEvent::Control { id: i, .. }] if i == id),
        "{events:?}"
    );
    assert!(
        (sounding(&events[0]) - 6.0).abs() < 1e-3,
        "key 5 plus half of 2"
    );
    let events = relative(&mut notes, i32::MIN);
    assert!((sounding(&events[0]) - 5.0).abs() < 1e-3, "no range left");
}

/// M2-104 section 7.4.15.3: a pitch given as Attribute Pitch 7.9 belongs to the note that
/// carries it and to none after it. The note number only picks the note; the attribute gives
/// the whole pitch, in semitones and a fraction.
/// Spec: m2-104/7.4.14#11, m2-104/7.4.15.3#1, m2-104/rx/attribute-pitch
#[test]
fn an_attribute_pitch_is_for_that_note_alone() {
    let mut notes = state();
    let target = address(0, 0);
    let events = start_with(
        &mut notes,
        target,
        0,
        Attribute::Pitch7_9(Pitch::from_q7_9(60 << 9)),
    );
    let id = started(&events);
    assert_eq!(events.last(), Some(&pitch_event(id, 0, 60)));
    assert_eq!(start(&mut notes, target, 0).len(), 1, "the key's");
}

/// M2-104 section 7.4.14: the data of a Profile Specific attribute is the
/// Profile's, and a device that does not know the Profile ignores it: a
/// note with one is at its key, with no pitch of the attribute's.
/// Spec: m2-104/7.4.14#6, m2-104/rx/attribute-unknown
#[test]
fn a_profile_attribute_is_ignored() {
    let mut notes = state();
    let target = address(0, 0);
    let events = start_with(&mut notes, target, 5, Attribute::ProfileSpecific(60 << 9));
    assert_eq!(events.len(), 1, "a start and no pitch: {events:?}");
    started(&events);
}

/// M2-104 section 7.4.5: a controller addresses the Note Number on the
/// referenced channel: neither another key nor another channel hears it.
/// Spec: m2-104/rx/per-note-pitch-bend
#[test]
fn a_controller_addresses_one_channel_and_key() {
    let mut notes = state();
    let ids = [(0, 5), (0, 6), (1, 5)].map(|(channel_number, number)| {
        started(&start(&mut notes, address(0, channel_number), number))
    });
    let events = bend(&mut notes, address(0, 0), 5, 0xC000_0000);
    assert!(
        matches!(events[..], [NoteEvent::Control { id, .. }] if id == ids[0]),
        "{events:?}"
    );
    for (channel_number, number) in [(0, 6), (1, 5), (1, 6)] {
        assert_eq!(
            start(&mut notes, address(0, channel_number), number).len(),
            1,
            "({channel_number}, {number})"
        );
    }
}

/// M2-104 section 2.1.2: each Group's channels are separate. A value, a
/// Detach and a sensitivity told in Group 1 are not Group 0's.
/// Spec: m2-104/2.1.2#2
#[test]
fn two_groups_are_independent() {
    let mut notes = state();
    // The value is stored in Group 1 only.
    send_note_pitch(&mut notes, address(1, 0), 5, PITCH_60);
    assert_eq!(start(&mut notes, address(0, 0), 5).len(), 1);
    assert_eq!(sounding(&start(&mut notes, address(1, 0), 5)[1]), 60.0);
    // A sensitivity of one Group leaves the other's.
    sensitivity(&mut notes, address(1, 0), 12);
    let first_pitch = sounding(&bend(&mut notes, address(0, 0), 5, 0xC000_0000)[0]);
    let second_pitch = sounding(&bend(&mut notes, address(1, 0), 5, 0xC000_0000)[0]);
    assert!(
        (first_pitch - 29.0).abs() < 1e-3 && (second_pitch - 66.0).abs() < 1e-3,
        "{first_pitch} {second_pitch}"
    );
    // A Detach in Group 1 leaves Group 0's note answering.
    let first_id = started(&start(&mut notes, address(0, 0), 7));
    start(&mut notes, address(1, 0), 7);
    management(&mut notes, address(1, 0), 7, PerNoteManagement::Detach);
    let events = bend(&mut notes, address(0, 0), 7, 0xC000_0000);
    assert!(
        matches!(events[..], [NoteEvent::Control { id, .. }] if id == first_id),
        "{events:?}"
    );
}

/// The id of each event is the one the caller started the note with.
#[test]
fn a_note_has_the_id_it_was_started_with() {
    let mut notes = state();
    let target = address(0, 0);
    for wanted in [u32::MAX, 0, 1 << 31] {
        let events = notes
            .start(target, key(5), Attribute::NoAttributeData, wanted)
            .to_vec();
        assert_eq!(started(&events), wanted);
    }
    let events = bend(&mut notes, target, 5, 0xC000_0000);
    let ids: Vec<u32> = events.iter().map(control_id).collect();
    assert_eq!(ids, vec![u32::MAX, 0, 1 << 31]);
}

/// A Note Off names no id: it is the oldest note of the number that has had
/// none, and a note ended is matched no more.
#[test]
fn a_note_off_is_for_the_oldest_note_without_one() {
    let mut notes = state();
    let target = address(0, 0);
    let ids = [0; 3].map(|_| started(&start(&mut notes, target, 5)));
    let other = started(&start(&mut notes, address(0, 1), 5));
    assert_eq!(notes.receive_note_off(target, key(5)), Some(ids[0]));
    assert_eq!(notes.receive_note_off(target, key(5)), Some(ids[1]));
    // A new note does not come before an older one still without its Note Off.
    let late = started(&start(&mut notes, target, 5));
    notes.end(target, key(5), ids[2]);
    assert_eq!(notes.receive_note_off(target, key(5)), Some(late));
    assert_eq!(notes.receive_note_off(target, key(5)), None);
    assert_eq!(notes.receive_note_off(address(0, 1), key(5)), Some(other));
    assert_eq!(notes.receive_note_off(target, key(6)), None);
}

/// M2-104 section 7.4.5: a detached note hears no per-note value, and still
/// sounds, so a Note Off is matched to it; past the bound it goes first.
/// Spec: m2-104/7.4.5#1
#[test]
fn a_detached_note_still_takes_its_note_off() {
    let mut notes = state();
    let target = address(0, 0);
    let old = started(&start(&mut notes, target, 5));
    management(&mut notes, target, 5, PerNoteManagement::Detach);
    let new = started(&start(&mut notes, target, 5));
    assert_eq!(notes.receive_note_off(target, key(5)), Some(old));
    assert_eq!(notes.receive_note_off(target, key(5)), Some(new));
    let more: Vec<u32> = (1..LIVE_NOTES)
        .map(|_| started(&start(&mut notes, target, 5)))
        .collect();
    let heard: Vec<u32> = bend(&mut notes, target, 5, 0xC000_0000)
        .iter()
        .map(control_id)
        .collect();
    assert_eq!(heard, [&[new][..], &more[..]].concat());
}

/// The id of a controller's event.
fn control_id(events: &NoteEvent<u32>) -> u32 {
    match events {
        NoteEvent::Control { id, .. } => *id,
        other => panic!("not a control: {other:?}"),
    }
}

/// Reset All Controllers, a Note Off and any other message that is not
/// per-note leave the state alone (Appendix B.2).
/// Spec: m2-104/rx/reset-all-controllers-per-note
#[test]
fn messages_that_are_not_per_note_change_nothing() {
    let mut notes = state();
    let target = address(0, 0);
    send_note_pitch(&mut notes, target, 5, PITCH_60);
    for message in [
        ChannelVoice::ControlChange {
            controller: ControllerNumber::RESET_ALL_CONTROLLERS,
            value: ControlValue::MIN,
        },
        ChannelVoice::NoteOff {
            note: NoteNumber::new(5).unwrap(),
            velocity: Velocity::MIN,
            attribute: Attribute::NoAttributeData,
        },
        ChannelVoice::PitchBend(BendValue::MAX),
    ] {
        assert_eq!(notes.receive(target, message), &[], "{message:?}");
    }
    assert_eq!(sounding(&start(&mut notes, target, 5)[1]), 60.0);
}

/// `clear` drops the stored values, the current notes (they stop being
/// addressed) and every sensitivity.
#[test]
fn clear_drops_values_notes_and_sensitivities() {
    let mut notes = state();
    let target = address(0, 0);
    send_note_pitch(&mut notes, target, 5, PITCH_60);
    sensitivity(&mut notes, target, 12);
    start(&mut notes, target, 6);
    notes.clear();
    assert_eq!(
        bend(&mut notes, target, 6, 0xC000_0000),
        vec![],
        "no current note"
    );
    assert_eq!(start(&mut notes, target, 5).len(), 1, "the value is gone");
    let events = bend(&mut notes, target, 5, 0xC000_0000);
    assert!(
        (sounding(&events[0]) - 29.0).abs() < 1e-3,
        "the default sensitivity"
    );
}

/// M2-104 section 7.4.15.2: a Per-Note Pitch Bend moves a note from the pitch Registered
/// Per-Note Controller #3 gave it, so a live note told a pitch and then bent sounds at the two
/// added.
#[test]
fn a_pitch_then_a_bend_sounds_as_the_sum() {
    let mut notes = state();
    let target = address(0, 0);
    let id = started(&start(&mut notes, target, 5));
    let events = send_note_pitch(&mut notes, target, 5, PITCH_60 + (1 << 24));
    assert_eq!(events.len(), 1);
    assert_eq!(sounding(&events[0]), 60.5);
    // Pitch Bend half way up over 48 semitones: +24.
    let events = bend(&mut notes, target, 5, 0xC000_0000);
    assert!(matches!(events[..], [NoteEvent::Control { id: i, .. }] if i == id));
    assert!((sounding(&events[0]) - 84.5).abs() < 1e-6, "{events:?}");
}

/// A Pitch 7.25 keeps at least nine fractional bits: each of the 512
/// steps of a semitone's fraction sounds as itself.
/// Spec: m2-104/7.4.15.2#2, m2-104/rx/default-temperament
#[test]
fn a_pitch_keeps_nine_fractional_bits() {
    let mut notes = state();
    let target = address(0, 0);
    start(&mut notes, target, 5);
    for step in (1..512u32).step_by(7) {
        let events = send_note_pitch(&mut notes, target, 5, PITCH_60 + (step << 16));
        let expected = 60.0 + f64::from(step) / 512.0;
        assert_eq!(sounding(&events[0]), expected, "{step}: {events:?}");
    }
}

/// The same two messages in the other order sound the same: the sum does
/// not depend on which arrived last.
#[test]
fn a_bend_then_a_pitch_sounds_as_the_sum_too() {
    let mut notes = state();
    let target = address(0, 0);
    start(&mut notes, target, 5);
    let events = bend(&mut notes, target, 5, 0xC000_0000);
    assert!((sounding(&events[0]) - 29.0).abs() < 1e-4, "key 5 plus 24");
    let events = send_note_pitch(&mut notes, target, 5, PITCH_60 + (1 << 24));
    assert!((sounding(&events[0]) - 84.5).abs() < 1e-6, "{events:?}");
    // And a note that starts after both is handed the sum at once.
    let events = start(&mut notes, target, 5);
    assert!((sounding(&events[1]) - 84.5).abs() < 1e-4, "{events:?}");
}

/// M2-104 section 7.4.15.3: Per-Note Pitch Bend offsets from the Attribute
/// Pitch, and the attribute wins over the number's stored Pitch 7.25.
/// Spec: m2-104/c.3#1, m2-104/rx/both-per-note-pitch-methods
#[test]
fn a_later_bend_offsets_from_the_attribute_pitch() {
    let mut notes = state();
    let target = address(0, 0);
    send_note_pitch(&mut notes, target, 5, PITCH_60);
    let events = start_with(
        &mut notes,
        target,
        5,
        Attribute::Pitch7_9(Pitch::from_q7_9(70 << 9)),
    );
    assert!(
        (sounding(events.last().unwrap()) - 70.0).abs() < 1e-4,
        "{events:?}"
    );
    let events = bend(&mut notes, target, 5, 0xC000_0000);
    assert!((sounding(&events[0]) - 94.0).abs() < 1e-4, "{events:?}");
}

/// M2-104 section 7.4.13: the bend is a position over the sensitivity, so a
/// new sensitivity re-sends the rescaled sum of the told pitch and the bend.
#[test]
fn a_new_sensitivity_resends_the_rescaled_sum() {
    let mut notes = state();
    let target = address(0, 0);
    start(&mut notes, target, 5);
    send_note_pitch(&mut notes, target, 5, PITCH_60);
    bend(&mut notes, target, 5, 0xC000_0000);
    let events = sensitivity(&mut notes, target, 4);
    assert_eq!(events.len(), 1);
    assert!(
        (sounding(&events[0]) - 62.0).abs() < 1e-4,
        "60 plus half of 4: {events:?}"
    );
}

/// M2-104 section 7.4.5, Reset: the note's controllers return to their
/// defaults, so its pitch is its key's: the next note and the one reset
/// (which the events after the `Reset` say) are at the key; a bend told after
/// the Reset is an offset from the key.
/// Spec: m2-104/7.4.5#3
#[test]
fn a_reset_returns_the_sounding_pitch_to_the_key() {
    let mut notes = state();
    let target = address(0, 0);
    let id = started(&start(&mut notes, target, 5));
    send_note_pitch(&mut notes, target, 5, PITCH_60);
    bend(&mut notes, target, 5, 0xC000_0000);
    assert_eq!(
        management(&mut notes, target, 5, PerNoteManagement::Reset),
        vec![cleared_pitch(id, 5, 5)]
    );
    let events = bend(&mut notes, target, 5, 0xC000_0000);
    assert!(
        (sounding(&events[0]) - 29.0).abs() < 1e-4,
        "key 5 plus 24: {events:?}"
    );
}

/// M2-104 section 7.4.5, Detach: the note keeps what it has, so a pitch, a
/// bend and a sensitivity after it send that note nothing.
/// Spec: m2-104/7.4.5#1
#[test]
fn a_detached_note_hears_no_pitch_bend_or_sensitivity() {
    let mut notes = state();
    let target = address(0, 0);
    start(&mut notes, target, 5);
    management(&mut notes, target, 5, PerNoteManagement::Detach);
    assert_eq!(send_note_pitch(&mut notes, target, 5, PITCH_60), vec![]);
    assert_eq!(bend(&mut notes, target, 5, 0xC000_0000), vec![]);
    assert_eq!(sensitivity(&mut notes, target, 12), vec![]);
}

/// The two parts are not limited to the range of a pitch (Q7.25 spans 0 to just under 128):
/// a full bend down from key 5 over 48 semitones is told as it is.
#[test]
fn a_bend_past_the_range_of_a_pitch_is_told_whole() {
    let mut notes = state();
    let target = address(0, 0);
    start(&mut notes, target, 5);
    let events = bend(&mut notes, target, 5, 0);
    assert_eq!(sounding(&events[0]), -43.0);
}

/// The state allocates nothing after `new`: its event buffer never outgrows
/// its capacity, on the longest answers (every note of a channel resized).
#[test]
fn step_never_grows_its_buffer() {
    let mut notes = state();
    let target = address(0, 0);
    let capacity = notes.out.capacity();
    for number in 0..128u8 {
        start(&mut notes, target, number);
        bend(&mut notes, target, number, 0xC000_0000);
    }
    assert_eq!(sensitivity(&mut notes, target, 12).len(), 128);
    assert_eq!(notes.out.capacity(), capacity);
    assert_eq!(notes.clone().out.capacity(), capacity);
}

fn start_tuned(
    notes: &mut PerNoteState<u32>,
    target: Address,
    number: u8,
    tuning: f64,
) -> Vec<NoteEvent<u32>> {
    let tuning = Semitones::new(tuning);
    notes
        .start_tuned(
            target,
            key(number),
            Attribute::NoAttributeData,
            tuning,
            next_id(),
        )
        .to_vec()
}

/// M2-104 section 7.4.15: Per-Note Pitch Bend is an offset from the note's current pitch,
/// which a tuning may have set. A quarter of the word above centre over 48 semitones is +24.
///
/// Spec: m2-104/rx/pitch-offsets
#[test]
fn a_per_note_bend_is_an_offset_from_the_tuned_pitch() {
    let mut notes = state();
    let target = address(0, 0);
    let events = start_tuned(&mut notes, target, 60, 0.5);
    let id = started(&events);
    assert_eq!(
        events.len(),
        1,
        "a tuned note with nothing told is sent no pitch"
    );
    let events = bend(&mut notes, target, 60, 0xC000_0000);
    assert!((sounding(&events[0]) - 84.5).abs() < 1e-6, "{events:?}");

    let events = notes
        .retune(target, key(60), id, Semitones::new(-0.25))
        .to_vec();
    assert!((sounding(&events[0]) - 83.75).abs() < 1e-6, "{events:?}");
    assert_eq!(notes.retune(target, key(60), id, Semitones::new(-0.25)), []);
}

/// M2-104 section 7.4.15: a Pitch 7.25 overrides the tuning, so a later tuning moves
/// nothing; a note with no bend follows its own tuning with no event.
///
/// Spec: m2-104/rx/pitch-precedence, m2-104/7.4.15.2#1
#[test]
fn an_attribute_pitch_overrides_the_tuning_and_an_unbent_note_needs_no_event() {
    let mut notes = state();
    let target = address(0, 0);
    send_note_pitch(&mut notes, target, 60, PITCH_60);
    let events = start_tuned(&mut notes, target, 60, 0.5);
    let retuned = started(&events);
    assert_eq!(
        events[1],
        pitch_event(retuned, 60, 60),
        "told over the tuning"
    );
    assert_eq!(
        notes.retune(target, key(60), retuned, Semitones::new(0.25)),
        []
    );
    let plain = started(&start_tuned(&mut notes, target, 61, 0.5));
    assert_eq!(
        notes.retune(target, key(61), plain, Semitones::new(0.25)),
        []
    );
}

/// A detached note keeps the bend it had (section 7.4.5) and still follows its tuning.
///
/// Spec: m2-104/rx/pitch-offsets
#[test]
fn a_detached_note_follows_its_tuning_with_the_bend_it_had() {
    let mut notes = state();
    let target = address(0, 0);
    let id = started(&start(&mut notes, target, 60));
    bend(&mut notes, target, 60, 0xC000_0000);
    management(&mut notes, target, 60, PerNoteManagement::Detach);
    bend(&mut notes, target, 60, 0x8000_0000);
    let events = notes
        .retune(target, key(60), id, Semitones::new(0.5))
        .to_vec();
    assert!((sounding(&events[0]) - 84.5).abs() < 1e-6, "{events:?}");
}

/// A Note Off takes the oldest note still down, so a full number's oldest note
/// is a released one whenever any is: it goes, uncounted, and the note still down
/// keeps its values and takes its own Note Off.
#[test]
fn a_full_number_pushes_out_a_released_note_uncounted() {
    let mut notes = state();
    let target = address(0, 0);
    let ids: Vec<u32> = (0..LIVE_NOTES)
        .map(|_| started(&start(&mut notes, target, 5)))
        .collect();
    for released in &ids[..LIVE_NOTES - 1] {
        assert_eq!(notes.receive_note_off(target, key(5)), Some(*released));
    }
    let newest = started(&start(&mut notes, target, 5));
    assert_eq!(notes.losses(), Losses::ZERO);
    let heard: Vec<u32> = bend(&mut notes, target, 5, 0xC000_0000)
        .iter()
        .map(control_id)
        .collect();
    assert_eq!(heard, [&ids[1..][..], &[newest][..]].concat());
    assert_eq!(
        notes.receive_note_off(target, key(5)),
        Some(ids[LIVE_NOTES - 1])
    );
    assert_eq!(notes.receive_note_off(target, key(5)), Some(newest));
}

/// A full number whose notes are all down pushes out the oldest and counts it:
/// its Note Off now finds the next note.
#[test]
fn a_full_number_of_notes_still_down_counts_the_one_it_pushes_out() {
    let mut notes = state();
    let target = address(0, 0);
    let ids: Vec<u32> = (0..LIVE_NOTES)
        .map(|_| started(&start(&mut notes, target, 5)))
        .collect();
    management(&mut notes, target, 5, PerNoteManagement::Detach);
    started(&start(&mut notes, target, 5));
    assert_eq!(notes.losses(), Losses::evicted(1));
    assert_eq!(notes.receive_note_off(target, key(5)), Some(ids[1]));
}

/// The room is shared by every Note Number. Past it a new value is refused and counted: it is
/// not stored and no note is told it. A value already stored takes a new one, and `clear` keeps
/// the count.
#[test]
fn a_value_with_no_room_is_refused_and_told_to_no_note() {
    let mut notes = PerNoteState::<u32>::new(
        GroupsSpanned::MIN,
        Semitones::new(48.0),
        PerNoteCapacity::new(2).unwrap(),
    );
    let target = address(0, 0);
    let note = started(&start(&mut notes, target, 5));
    notes.receive(target, assignable(5, 1, 10));
    notes.receive(target, assignable(6, 1, 20));
    assert_eq!(notes.losses(), Losses::ZERO);
    assert_eq!(notes.receive(target, assignable(5, 2, 30)), []);
    assert_eq!(notes.receive(target, pressure(5, 40)), []);
    assert_eq!(bend(&mut notes, target, 5, 0xC000_0000), []);
    assert_eq!(send_note_pitch(&mut notes, target, 5, PITCH_60), []);
    assert_eq!(notes.losses(), Losses::refused(4));
    let parts = notes.note_parts(target, key(5), note);
    assert_eq!(
        parts.map(|(key, bend)| (key.get(), bend.get())),
        Some((5.0, 0.0))
    );
    assert_eq!(notes.receive(target, assignable(5, 1, 50)).len(), 1);
    assert_eq!(
        controls(&start(&mut notes, target, 5)),
        [NoteControl::Assignable(1, ControlValue::new(50))]
    );
    notes.clear();
    assert_eq!(notes.losses(), Losses::refused(4));
    notes.receive(target, assignable(5, 2, 30));
    assert_eq!(notes.losses(), Losses::refused(4));
}

/// M2-104 sections 7.4.4, 7.4.5 and 7.4.12: every controller of a Note Number is its own, so
/// all of them are kept: the pitch, the 21 other registered ones Appendix A defines, the 256
/// assignable ones, the bend and the pressure.
#[test]
fn a_note_number_keeps_every_per_note_value() {
    let mut notes = state();
    let target = address(0, 0);
    let defined: Vec<_> = (0..=u8::MAX)
        .filter_map(|number| RegisteredPerNoteController::try_from(number).ok())
        .collect();
    assert_eq!(defined, RegisteredPerNoteController::ALL);
    for (value, &controller) in (1..).zip(&defined) {
        notes.receive(target, registered(60, controller, value << 20));
    }
    for index in 0..=u8::MAX {
        notes.receive(target, assignable(60, index, 1000 + u32::from(index)));
    }
    bend(&mut notes, target, 60, 0xC000_0000);
    notes.receive(target, pressure(60, 7));
    assert_eq!(notes.losses(), Losses::ZERO);
    assert_eq!(
        notes.values(target, key(60)).count(),
        defined.len() + 256 + 2
    );
    // Its pitch and pressure with the 21 and the 256.
    assert_eq!(controls(&start(&mut notes, target, 60)).len(), NOTE_VALUES);
    let listed: Vec<_> = notes
        .values(target, key(60))
        .map(|(which, _)| which)
        .collect();
    assert_eq!(
        listed[..3],
        [
            PerNote::Bend,
            PerNote::Pressure,
            PerNote::Registered(defined[0])
        ]
    );
    assert_eq!(listed.last(), Some(&PerNote::Assignable(255)));
    assert_eq!(
        notes.value(target, key(60), PerNote::Assignable(255)),
        Some(ControlValue::new(1255))
    );
}

/// The order a start and a Reset name a note's values in: the pitch, the pressure, the
/// registered controllers by number, then the assignable ones by number, whatever order they
/// arrived in. A Reset clears each, with the value that stands in its place.
#[test]
fn a_start_and_a_reset_name_the_values_in_one_order() {
    use RegisteredPerNoteController as C;
    let mut notes = state();
    let target = address(0, 0);
    for message in [
        assignable(60, 9, 90),
        registered(60, C::Expression, 11),
        pressure(60, 5),
        assignable(60, 2, 20),
        registered(60, C::Volume, 7),
    ] {
        notes.receive(target, message);
    }
    send_note_pitch(&mut notes, target, 60, 62 << 25);
    let id = started(&start(&mut notes, target, 61));
    notes.end(target, key(61), id);
    let pitch = unbent;
    let at = |value| ControlValue::new(value);
    assert_eq!(
        controls(&start(&mut notes, target, 60)),
        [
            pitch(62),
            NoteControl::Pressure(at(5)),
            NoteControl::Registered(C::Volume, at(7)),
            NoteControl::Registered(C::Expression, at(11)),
            NoteControl::Assignable(2, at(20)),
            NoteControl::Assignable(9, at(90)),
        ]
    );
    let events = management(&mut notes, target, 60, PerNoteManagement::Reset);
    assert_eq!(
        cleared(&events),
        [
            pitch(60),
            NoteControl::Pressure(ControlValue::MIN),
            NoteControl::Registered(C::Volume, ControlValue::MAX),
            NoteControl::Registered(C::Expression, ControlValue::MAX),
            NoteControl::Assignable(2, ControlValue::MIN),
            NoteControl::Assignable(9, ControlValue::MIN),
        ]
    );
    assert_eq!(notes.values(target, key(60)).count(), 0);
    let again = management(&mut notes, target, 60, PerNoteManagement::Reset);
    assert_eq!(again, [], "a note with no value of its own is told nothing");
}

/// The value each cleared control carries: the pitch is the key's, the pressure 0, and for the
/// controllers, which M2-104 Appendix A gives no default, the table of `NoteEvent::Cleared`.
#[test]
fn a_cleared_control_carries_its_neutral_value() {
    use RegisteredPerNoteController as C;
    let mut notes = state();
    let target = address(0, 0);
    start(&mut notes, target, 60);
    for controller in C::ALL {
        notes.receive(target, registered(60, controller, 61 << 25));
    }
    notes.receive(target, assignable(60, 74, 1));
    notes.receive(target, pressure(60, 1));
    let events = management(&mut notes, target, 60, PerNoteManagement::Reset);
    let told = cleared(&events);
    assert_eq!(told.len(), C::ALL.len() + 2);
    for control in told {
        let (value, expected) = match control {
            NoteControl::Pitch { .. } => {
                assert_eq!(control, unbent(60));
                continue;
            }
            NoteControl::Pressure(value) => (value.get(), 0),
            NoteControl::Assignable(_, value) => (value.get(), 0),
            NoteControl::Registered(controller, value) => {
                let expected = match u8::from(controller) {
                    7 | 11 => u32::MAX,
                    8 | 10 | 74 => 0x8000_0000,
                    _ => 0,
                };
                (value.get(), expected)
            }
        };
        assert_eq!(value, expected, "{control:?}");
    }
}

/// Reset All Controllers leaves a note with no key pressure (RP-015): the value is gone, not a
/// told 0, and the other values stay.
#[test]
fn a_reset_of_pressure_removes_it() {
    let mut notes = state();
    let target = address(0, 0);
    let note = key(60);
    let id = started(&start(&mut notes, target, 60));
    notes.receive(target, assignable(60, 1, 5));
    notes.receive(target, pressure(60, 0));
    let control = NoteControl::Pressure(ControlValue::MIN);
    assert_eq!(
        notes.reset_pressure(target),
        [NoteEvent::Cleared { id, note, control }]
    );
    assert_eq!(notes.value(target, note, PerNote::Pressure), None);
    assert_eq!(notes.values(target, note).count(), 1);
    assert_eq!(notes.reset_pressure(target), []);
    assert_eq!(
        controls(&start(&mut notes, target, 60)),
        [NoteControl::Assignable(1, ControlValue::new(5))]
    );
}

/// A full Note Number puts its oldest note out before the new one starts, and says whether it
/// had had its Note Off.
#[test]
fn a_note_put_out_is_named_before_the_start_that_needed_its_place() {
    let mut notes = state();
    let target = address(0, 0);
    let note = key(5);
    let ids: Vec<u32> = (0..LIVE_NOTES)
        .map(|_| started(&start(&mut notes, target, 5)))
        .collect();
    notes.receive_note_off(target, note);
    let events = start(&mut notes, target, 5);
    let dropped = |id, released| NoteEvent::Dropped { id, note, released };
    assert_eq!(events[0], dropped(ids[0], true));
    assert!(matches!(events[1], NoteEvent::Started { .. }), "{events:?}");
    let events = start(&mut notes, target, 5);
    assert_eq!(events[0], dropped(ids[1], false));
}

/// A release of a channel gives a Note Off to each of its notes that had none, by note number
/// and then the oldest first. They stay and follow their numbers, and no other channel's note
/// is touched.
#[test]
fn a_release_of_a_channel_releases_its_notes_that_are_down() {
    let mut notes = state();
    let target = address(0, 0);
    let other = address(1, 0);
    assert!(!notes.has_notes_down());
    let high = started(&start(&mut notes, target, 70));
    let first = started(&start(&mut notes, target, 5));
    let second = started(&start(&mut notes, target, 5));
    let third = started(&start(&mut notes, target, 5));
    let elsewhere = started(&start(&mut notes, other, 5));
    assert_eq!(notes.receive_note_off(target, key(5)), Some(first));
    let released = |id, number| NoteEvent::Released {
        id,
        note: key(number),
    };
    assert_eq!(
        notes.release_channel(target),
        [released(second, 5), released(third, 5), released(high, 70)]
    );
    assert_eq!(notes.release_channel(target), []);
    assert!(notes.has_notes_down());
    assert_eq!(bend(&mut notes, target, 5, 0xC000_0000).len(), 3);
    assert_eq!(notes.receive_note_off(other, key(5)), Some(elsewhere));
    assert!(!notes.has_notes_down());
}

/// The walk the lookup by id is compared with: every number of every channel of the first
/// Group, for the note.
pub(crate) fn walked(notes: &PerNoteState<u32>, id: u32) -> Option<(MidiChannel, NoteNumber)> {
    (0..CHANNELS * KEYS)
        .find(|&at| {
            notes
                .live
                .get(at)
                .is_some_and(|live| live.notes.iter().flatten().any(|stored| stored.id == id))
        })
        .and_then(|at| {
            let channel = u8::try_from(at / KEYS).ok().and_then(MidiChannel::new)?;
            let number = u8::try_from(at % KEYS).ok().and_then(U7::new)?;
            Some((channel, NoteNumber::from(number)))
        })
}

/// The lookup by id forgets a note wherever the walk over the notes does: at the end of its
/// channel, at a clear, and at the note's own end.
#[test]
fn a_note_ended_with_its_channel_is_no_longer_found() {
    let mut notes = state();
    let (first, second) = (address(0, 0), address(0, 1));
    let start = |notes: &mut PerNoteState<u32>, on: Address, id: u32| {
        notes.start(on, key(60), Attribute::NoAttributeData, id);
    };
    let places = |notes: &PerNoteState<u32>| [1, 2].map(|id| notes.place_of(id));
    let walks = |notes: &PerNoteState<u32>| [1, 2].map(|id| walked(notes, id));

    start(&mut notes, first, 1);
    start(&mut notes, second, 2);
    notes.end_channel(first);
    assert_eq!(places(&notes), [None, Some((second.channel, key(60)))]);
    assert_eq!(places(&notes), walks(&notes));

    start(&mut notes, first, 1);
    notes.clear_channel(second);
    assert_eq!(places(&notes), [Some((first.channel, key(60))), None]);
    assert_eq!(places(&notes), walks(&notes));

    notes.clear();
    assert_eq!(places(&notes), [None, None]);

    // Every node is free again: the state takes as many notes as it did at first.
    for round in 0..3 {
        for id in 0..4 {
            start(&mut notes, first, id);
        }
        notes.end_channel(first);
        assert_eq!(notes.place_of(3), None, "round {round}");
    }
}
