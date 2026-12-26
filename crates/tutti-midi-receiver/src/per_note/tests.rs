use core::sync::atomic::{AtomicU32, Ordering};

use tutti_midi1::MidiChannel;
use tutti_midi1::control_change::ControllerNumber;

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
    PerNoteState::new(GroupsSpanned::new(2).unwrap(), Semitones::new(48.0))
}

fn send_note_pitch(
    s: &mut PerNoteState<u32>,
    a: Address,
    n: u8,
    value: u32,
) -> Vec<NoteEvent<u32>> {
    s.receive(
        a,
        ChannelVoice::RegisteredPerNoteController {
            note: NoteNumber::new(n).unwrap(),
            controller: MaybeReserved::Value(RegisteredPerNoteController::Pitch7_25),
            value: ControlValue::new(value),
        },
    )
    .to_vec()
}

fn bend(s: &mut PerNoteState<u32>, a: Address, n: u8, value: u32) -> Vec<NoteEvent<u32>> {
    s.receive(
        a,
        ChannelVoice::PerNotePitchBend {
            note: NoteNumber::new(n).unwrap(),
            value: BendValue::new(value),
        },
    )
    .to_vec()
}

fn management(
    s: &mut PerNoteState<u32>,
    a: Address,
    n: u8,
    management: PerNoteManagement,
) -> Vec<NoteEvent<u32>> {
    s.receive(
        a,
        ChannelVoice::PerNoteManagement {
            note: NoteNumber::new(n).unwrap(),
            management,
        },
    )
    .to_vec()
}

fn sensitivity(s: &mut PerNoteState<u32>, a: Address, semitones: u32) -> Vec<NoteEvent<u32>> {
    s.receive(
        a,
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
    s: &mut PerNoteState<u32>,
    a: Address,
    n: u8,
    attribute: Attribute,
) -> Vec<NoteEvent<u32>> {
    s.start(a, key(n), attribute, next_id()).to_vec()
}

fn start(s: &mut PerNoteState<u32>, a: Address, n: u8) -> Vec<NoteEvent<u32>> {
    start_with(s, a, n, Attribute::NoAttributeData)
}

fn key(n: u8) -> NoteNumber {
    NoteNumber::new(n).unwrap()
}

fn started(events: &[NoteEvent<u32>]) -> u32 {
    match events.first() {
        Some(NoteEvent::Started { id, .. }) => *id,
        other => panic!("not a start: {other:?}"),
    }
}

fn pitch_event(id: u32, note: u8, hcu: u32) -> NoteEvent<u32> {
    NoteEvent::Control {
        id,
        note: NoteNumber::new(note).unwrap(),
        control: NoteControl::Pitch(Pitch::from_q7_25(hcu << 25)),
    }
}

/// The sounding pitch of a `Pitch` event, as a fractional note number.
fn sounding(e: &NoteEvent<u32>) -> f64 {
    match e {
        NoteEvent::Control {
            control: NoteControl::Pitch(p),
            ..
        } => p.to_semitones().get(),
        other => panic!("not a pitch: {other:?}"),
    }
}

/// M2-104 section 7.4.15.2 and Appendix C.3: a Pitch 7.25 told before the
/// Note On, with no note to address, is stored, and the note that starts is
/// handed it.
/// Spec: m2-104/rx/per-note-controllers
#[test]
fn a_value_told_before_the_note_on_starts_the_note() {
    let mut s = state();
    assert_eq!(send_note_pitch(&mut s, address(0, 0), 0, PITCH_60), vec![]);
    let e = start(&mut s, address(0, 0), 0);
    let id = started(&e);
    assert_eq!(e.len(), 2, "{e:?}");
    assert_eq!(e[1], pitch_event(id, 0, 60));
}

/// M2-104 section 7.4.5, Detach: the current note stops taking per-note
/// values, and later ones are for future notes: the Pitch told after the
/// Detach reaches the next note, under another id.
/// Spec: m2-104/7.4.5#1, m2-104/7.4.5#5, m2-104/rx/per-note-detach
#[test]
fn a_detach_ends_the_notes_values_and_the_next_note_has_its_own() {
    let mut s = state();
    let a = address(0, 0);
    let old = started(&start(&mut s, a, 5));
    assert_eq!(management(&mut s, a, 5, PerNoteManagement::Detach), vec![]);
    assert_eq!(
        send_note_pitch(&mut s, a, 5, PITCH_60),
        vec![],
        "the old note is deaf"
    );
    let e = start(&mut s, a, 5);
    let new = started(&e);
    assert_ne!(new, old);
    assert_eq!(e[1], pitch_event(new, 5, 60));
    // Only the new note answers now.
    let e = bend(&mut s, a, 5, 0xC000_0000);
    assert!(
        matches!(e[..], [NoteEvent::Control { id, .. }] if id == new),
        "{e:?}"
    );
}

/// M2-104 section 7.4.5: only a Detach makes previous notes on the
/// referenced Note Number stop responding. A Note On on a number whose
/// earlier note has not been detached leaves both responding.
/// Spec: m2-104/7.4.5#1
#[test]
fn a_number_moves_every_live_note_until_a_detach() {
    let mut s = state();
    let a = address(0, 0);
    let first = started(&start(&mut s, a, 5));
    let second = started(&start(&mut s, a, 5));
    let e = bend(&mut s, a, 5, 0xC000_0000);
    let ids: Vec<u32> = e
        .iter()
        .map(|e| match e {
            NoteEvent::Control { id, .. } => *id,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(ids, vec![first, second]);
    // A Reset reaches both, too, and the Detach after it none.
    assert_eq!(
        management(&mut s, a, 5, PerNoteManagement::Reset),
        vec![
            NoteEvent::Reset { id: first },
            NoteEvent::Reset { id: second }
        ]
    );
    management(&mut s, a, 5, PerNoteManagement::Detach);
    assert_eq!(bend(&mut s, a, 5, 0xC000_0000), vec![]);
}

/// `end` is for the owner that knows a note is over: that note stops
/// responding and the others of its number go on; a Note Off is not an
/// end.
#[test]
fn an_ended_note_stops_responding_and_a_note_off_does_not_end_it() {
    let mut s = state();
    let a = address(0, 0);
    let first = started(&start(&mut s, a, 5));
    let second = started(&start(&mut s, a, 5));
    s.receive(
        a,
        ChannelVoice::NoteOff {
            note: NoteNumber::new(5).unwrap(),
            velocity: Velocity::MIN,
            attribute: Attribute::NoAttributeData,
        },
    );
    assert_eq!(bend(&mut s, a, 5, 0xC000_0000).len(), 2);
    s.end(a, key(5), first);
    let e = bend(&mut s, a, 5, 0xC000_0000);
    assert!(
        matches!(e[..], [NoteEvent::Control { id, .. }] if id == second),
        "{e:?}"
    );
}

/// The live notes of a number are bounded (`LIVE_NOTES`): past it the
/// oldest stops responding.
#[test]
fn a_number_keeps_a_bounded_set_of_live_notes() {
    let mut s = state();
    let a = address(0, 0);
    let ids: Vec<u32> = (0..=LIVE_NOTES)
        .map(|_| started(&start(&mut s, a, 5)))
        .collect();
    let e = bend(&mut s, a, 5, 0xC000_0000);
    assert_eq!(e.len(), LIVE_NOTES);
    assert!(
        !e.iter()
            .any(|e| matches!(e, NoteEvent::Control { id, .. } if *id == ids[0]))
    );
}

/// M2-104 section 7.4.5: with D and S the Detach is first, so the current
/// note is not reset (it keeps its values) and the next starts at defaults.
/// Spec: m2-104/7.4.5#2, m2-104/7.4.5#4, m2-104/7.4.5#5, m2-104/c.3#2, m2-104/rx/per-note-detach-and-reset
#[test]
fn detach_and_reset_together_leave_the_note_and_default_the_next() {
    let mut s = state();
    let a = address(0, 0);
    start(&mut s, a, 5);
    bend(&mut s, a, 5, 0xC000_0000);
    assert_eq!(
        management(&mut s, a, 5, PerNoteManagement::DetachAndReset),
        vec![]
    );
    assert_eq!(start(&mut s, a, 5).len(), 1, "the next note is at its key");
}

/// M2-104 section 7.4.5, Reset alone: the current note is reset, and the
/// next note starts at defaults.
/// Spec: m2-104/7.4.5#3, m2-104/7.4.5#5, m2-104/rx/per-note-reset
#[test]
fn a_reset_resets_the_note_and_defaults_the_next() {
    let mut s = state();
    let a = address(0, 0);
    let id = started(&start(&mut s, a, 5));
    bend(&mut s, a, 5, 0xC000_0000);
    assert_eq!(
        management(&mut s, a, 5, PerNoteManagement::Reset),
        vec![NoteEvent::Reset { id }]
    );
    assert_eq!(start(&mut s, a, 5).len(), 1);
}

/// M2-104 section 7.4.13: the sensitivity is one channel's. Half the wheel
/// is half of that channel's range.
/// Spec: m2-104/rx/per-note-bend-sensitivity, m2-104/7.4.13.1#1
#[test]
fn the_bend_sensitivity_is_one_channels() {
    let mut s = state();
    sensitivity(&mut s, address(0, 0), 12);
    start(&mut s, address(0, 0), 5);
    start(&mut s, address(0, 1), 5);
    let on_0 = sounding(&bend(&mut s, address(0, 0), 5, 0xC000_0000)[0]);
    let on_1 = sounding(&bend(&mut s, address(0, 1), 5, 0xC000_0000)[0]);
    assert!((on_0 - 11.0).abs() < 1e-3, "{on_0}");
    assert!((on_1 - 29.0).abs() < 1e-3, "{on_1}");
}

/// M2-104 section 7.4.13: a bend is a position over the sensitivity, so a
/// new sensitivity hands the note that has one its new size.
/// Spec: m2-104/rx/per-note-bend-sensitivity
#[test]
fn a_new_sensitivity_resizes_the_stored_bends() {
    let mut s = state();
    let a = address(0, 0);
    let id = started(&start(&mut s, a, 5));
    bend(&mut s, a, 5, 0xC000_0000);
    let e = sensitivity(&mut s, a, 2);
    assert!(
        matches!(e[..], [NoteEvent::Control { id: i, .. }] if i == id),
        "{e:?}"
    );
    assert!((sounding(&e[0]) - 6.0).abs() < 1e-3, "key 5 plus 1");
}

/// M2-104 section 7.4.8: a Relative Registered Controller adds a two's
/// complement delta to RPN 0/7 as to any Registered Controller, and the
/// stored bends take the new sensitivity: 48 semitones less 46 is 2, and a
/// delta past either end of the word stays there.
/// Spec: m2-104/rx/relative-registered
#[test]
fn a_relative_sensitivity_resizes_the_stored_bends() {
    let mut s = state();
    let a = address(0, 0);
    let id = started(&start(&mut s, a, 5));
    bend(&mut s, a, 5, 0xC000_0000);
    let relative = |s: &mut PerNoteState<u32>, data| {
        s.receive(
            a,
            ChannelVoice::RelativeRegisteredController {
                controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
                data,
            },
        )
        .to_vec()
    };
    let e = relative(&mut s, -(46 << 25));
    assert!(
        matches!(e[..], [NoteEvent::Control { id: i, .. }] if i == id),
        "{e:?}"
    );
    assert!((sounding(&e[0]) - 6.0).abs() < 1e-3, "key 5 plus half of 2");
    let e = relative(&mut s, i32::MIN);
    assert!((sounding(&e[0]) - 5.0).abs() < 1e-3, "no range left");
}

/// M2-104 section 7.4.15.3: Attribute Pitch 7.9 is that note's pitch, and
/// is not valid for any subsequent Notes. The note number is an index: the
/// pitch is the attribute's whole, an integer part on the semitone scale.
/// Spec: m2-104/7.4.14#11, m2-104/7.4.15.3#1, m2-104/rx/attribute-pitch
#[test]
fn an_attribute_pitch_is_for_that_note_alone() {
    let mut s = state();
    let a = address(0, 0);
    let e = start_with(&mut s, a, 0, Attribute::Pitch7_9(Pitch::from_q7_9(60 << 9)));
    let id = started(&e);
    assert_eq!(e.last(), Some(&pitch_event(id, 0, 60)));
    assert_eq!(start(&mut s, a, 0).len(), 1, "the key's");
}

/// M2-104 section 7.4.14: the data of a Profile Specific attribute is the
/// Profile's, and a device that does not know the Profile ignores it: a
/// note with one is at its key, with no pitch of the attribute's.
/// Spec: m2-104/7.4.14#6, m2-104/rx/attribute-unknown
#[test]
fn a_profile_attribute_is_ignored() {
    let mut s = state();
    let a = address(0, 0);
    let e = start_with(&mut s, a, 5, Attribute::ProfileSpecific(60 << 9));
    assert_eq!(e.len(), 1, "a start and no pitch: {e:?}");
    started(&e);
}

/// M2-104 section 7.4.5: a controller addresses the Note Number on the
/// referenced channel: neither another key nor another channel hears it.
/// Spec: m2-104/rx/per-note-pitch-bend
#[test]
fn a_controller_addresses_one_channel_and_key() {
    let mut s = state();
    let ids = [(0, 5), (0, 6), (1, 5)].map(|(c, n)| started(&start(&mut s, address(0, c), n)));
    let e = bend(&mut s, address(0, 0), 5, 0xC000_0000);
    assert!(
        matches!(e[..], [NoteEvent::Control { id, .. }] if id == ids[0]),
        "{e:?}"
    );
    for (c, n) in [(0, 6), (1, 5), (1, 6)] {
        assert_eq!(start(&mut s, address(0, c), n).len(), 1, "({c}, {n})");
    }
}

/// M2-104 section 2.1.2: each Group's channels are separate. A value, a
/// Detach and a sensitivity told in Group 1 are not Group 0's.
/// Spec: m2-104/2.1.2#2
#[test]
fn two_groups_are_independent() {
    let mut s = state();
    // The value is stored in Group 1 only.
    send_note_pitch(&mut s, address(1, 0), 5, PITCH_60);
    assert_eq!(start(&mut s, address(0, 0), 5).len(), 1);
    assert_eq!(sounding(&start(&mut s, address(1, 0), 5)[1]), 60.0);
    // A sensitivity of one Group leaves the other's.
    sensitivity(&mut s, address(1, 0), 12);
    let on_0 = sounding(&bend(&mut s, address(0, 0), 5, 0xC000_0000)[0]);
    let on_1 = sounding(&bend(&mut s, address(1, 0), 5, 0xC000_0000)[0]);
    assert!(
        (on_0 - 29.0).abs() < 1e-3 && (on_1 - 66.0).abs() < 1e-3,
        "{on_0} {on_1}"
    );
    // A Detach in Group 1 leaves Group 0's note answering.
    let g0 = started(&start(&mut s, address(0, 0), 7));
    start(&mut s, address(1, 0), 7);
    management(&mut s, address(1, 0), 7, PerNoteManagement::Detach);
    let e = bend(&mut s, address(0, 0), 7, 0xC000_0000);
    assert!(
        matches!(e[..], [NoteEvent::Control { id, .. }] if id == g0),
        "{e:?}"
    );
}

/// The id of each event is the one the caller started the note with.
#[test]
fn a_note_has_the_id_it_was_started_with() {
    let mut s = state();
    let a = address(0, 0);
    for wanted in [u32::MAX, 0, 1 << 31] {
        let e = s
            .start(a, key(5), Attribute::NoAttributeData, wanted)
            .to_vec();
        assert_eq!(started(&e), wanted);
    }
    let e = bend(&mut s, a, 5, 0xC000_0000);
    let ids: Vec<u32> = e.iter().map(control_id).collect();
    assert_eq!(ids, vec![u32::MAX, 0, 1 << 31]);
}

/// A Note Off names no id: it is the oldest note of the number that has had
/// none, and a note ended is matched no more.
#[test]
fn a_note_off_is_for_the_oldest_note_without_one() {
    let mut s = state();
    let a = address(0, 0);
    let ids = [0; 3].map(|_| started(&start(&mut s, a, 5)));
    let other = started(&start(&mut s, address(0, 1), 5));
    assert_eq!(s.note_off(a, key(5)), Some(ids[0]));
    assert_eq!(s.note_off(a, key(5)), Some(ids[1]));
    // A new note does not come before an older one still without its Note Off.
    let late = started(&start(&mut s, a, 5));
    s.end(a, key(5), ids[2]);
    assert_eq!(s.note_off(a, key(5)), Some(late));
    assert_eq!(s.note_off(a, key(5)), None);
    assert_eq!(s.note_off(address(0, 1), key(5)), Some(other));
    assert_eq!(s.note_off(a, key(6)), None);
}

/// M2-104 section 7.4.5: a detached note hears no per-note value, and still
/// sounds, so a Note Off is matched to it; past the bound it goes first.
/// Spec: m2-104/7.4.5#1
#[test]
fn a_detached_note_still_takes_its_note_off() {
    let mut s = state();
    let a = address(0, 0);
    let old = started(&start(&mut s, a, 5));
    management(&mut s, a, 5, PerNoteManagement::Detach);
    let new = started(&start(&mut s, a, 5));
    assert_eq!(s.note_off(a, key(5)), Some(old));
    assert_eq!(s.note_off(a, key(5)), Some(new));
    let more: Vec<u32> = (1..LIVE_NOTES)
        .map(|_| started(&start(&mut s, a, 5)))
        .collect();
    let heard: Vec<u32> = bend(&mut s, a, 5, 0xC000_0000)
        .iter()
        .map(control_id)
        .collect();
    assert_eq!(heard, [&[new][..], &more[..]].concat());
}

/// The id of a controller's event.
fn control_id(e: &NoteEvent<u32>) -> u32 {
    match e {
        NoteEvent::Control { id, .. } => *id,
        other => panic!("not a control: {other:?}"),
    }
}

/// Reset All Controllers, a Note Off and any other message that is not
/// per-note leave the state alone (Appendix B.2).
/// Spec: m2-104/rx/reset-all-controllers-per-note
#[test]
fn messages_that_are_not_per_note_change_nothing() {
    let mut s = state();
    let a = address(0, 0);
    send_note_pitch(&mut s, a, 5, PITCH_60);
    for m in [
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
        assert_eq!(s.receive(a, m), &[], "{m:?}");
    }
    assert_eq!(sounding(&start(&mut s, a, 5)[1]), 60.0);
}

/// `clear` drops the stored values, the current notes (they stop being
/// addressed) and every sensitivity.
#[test]
fn clear_drops_values_notes_and_sensitivities() {
    let mut s = state();
    let a = address(0, 0);
    send_note_pitch(&mut s, a, 5, PITCH_60);
    sensitivity(&mut s, a, 12);
    start(&mut s, a, 6);
    s.clear();
    assert_eq!(bend(&mut s, a, 6, 0xC000_0000), vec![], "no current note");
    assert_eq!(start(&mut s, a, 5).len(), 1, "the value is gone");
    let e = bend(&mut s, a, 5, 0xC000_0000);
    assert!(
        (sounding(&e[0]) - 29.0).abs() < 1e-3,
        "the default sensitivity"
    );
}

/// M2-104 section 7.4.15.2: Per-Note Pitch Bend acts as an offset from the
/// pitch set by Registered Per-Note Controller #3. A pitch told to a live
/// note and then a bend sounds as their sum.
#[test]
fn a_pitch_then_a_bend_sounds_as_the_sum() {
    let mut s = state();
    let a = address(0, 0);
    let id = started(&start(&mut s, a, 5));
    let e = send_note_pitch(&mut s, a, 5, PITCH_60 + (1 << 24));
    assert_eq!(e.len(), 1);
    assert_eq!(sounding(&e[0]), 60.5);
    // Half the wheel up over 48 semitones: +24.
    let e = bend(&mut s, a, 5, 0xC000_0000);
    assert!(matches!(e[..], [NoteEvent::Control { id: i, .. }] if i == id));
    assert_eq!(sounding(&e[0]), 84.5, "{e:?}");
}

/// A Pitch 7.25 keeps at least nine fractional bits: each of the 512
/// steps of a semitone's fraction sounds as itself.
/// Spec: m2-104/7.4.15.2#2, m2-104/rx/default-temperament
#[test]
fn a_pitch_keeps_nine_fractional_bits() {
    let mut s = state();
    let a = address(0, 0);
    start(&mut s, a, 5);
    for step in (1..512u32).step_by(7) {
        let e = send_note_pitch(&mut s, a, 5, PITCH_60 + (step << 16));
        let want = 60.0 + f64::from(step) / 512.0;
        assert_eq!(sounding(&e[0]), want, "{step}: {e:?}");
    }
}

/// The same two messages in the other order sound the same: the sum does
/// not depend on which arrived last.
#[test]
fn a_bend_then_a_pitch_sounds_as_the_sum_too() {
    let mut s = state();
    let a = address(0, 0);
    start(&mut s, a, 5);
    let e = bend(&mut s, a, 5, 0xC000_0000);
    assert!((sounding(&e[0]) - 29.0).abs() < 1e-4, "key 5 plus 24");
    let e = send_note_pitch(&mut s, a, 5, PITCH_60 + (1 << 24));
    assert_eq!(sounding(&e[0]), 84.5, "{e:?}");
    // And a note that starts after both is handed the sum at once.
    let e = start(&mut s, a, 5);
    assert!((sounding(&e[1]) - 84.5).abs() < 1e-4, "{e:?}");
}

/// M2-104 section 7.4.15.3: Per-Note Pitch Bend offsets from the Attribute
/// Pitch, and the attribute wins over the number's stored Pitch 7.25.
/// Spec: m2-104/c.3#1, m2-104/rx/both-per-note-pitch-methods
#[test]
fn a_later_bend_offsets_from_the_attribute_pitch() {
    let mut s = state();
    let a = address(0, 0);
    send_note_pitch(&mut s, a, 5, PITCH_60);
    let e = start_with(&mut s, a, 5, Attribute::Pitch7_9(Pitch::from_q7_9(70 << 9)));
    assert!((sounding(e.last().unwrap()) - 70.0).abs() < 1e-4, "{e:?}");
    let e = bend(&mut s, a, 5, 0xC000_0000);
    assert!((sounding(&e[0]) - 94.0).abs() < 1e-4, "{e:?}");
}

/// M2-104 section 7.4.13: the bend is a position over the sensitivity, so a
/// new sensitivity re-sends the rescaled sum of the told pitch and the bend.
#[test]
fn a_new_sensitivity_resends_the_rescaled_sum() {
    let mut s = state();
    let a = address(0, 0);
    start(&mut s, a, 5);
    send_note_pitch(&mut s, a, 5, PITCH_60);
    bend(&mut s, a, 5, 0xC000_0000);
    let e = sensitivity(&mut s, a, 4);
    assert_eq!(e.len(), 1);
    assert!(
        (sounding(&e[0]) - 62.0).abs() < 1e-4,
        "60 plus half of 4: {e:?}"
    );
}

/// M2-104 section 7.4.5, Reset: the note's controllers return to their
/// defaults, so its pitch is its key's: the next note and the one reset
/// (by the consumer, on the `Reset` event) are at the key; a bend told after
/// the Reset is an offset from the key.
/// Spec: m2-104/7.4.5#3
#[test]
fn a_reset_returns_the_sounding_pitch_to_the_key() {
    let mut s = state();
    let a = address(0, 0);
    let id = started(&start(&mut s, a, 5));
    send_note_pitch(&mut s, a, 5, PITCH_60);
    bend(&mut s, a, 5, 0xC000_0000);
    assert_eq!(
        management(&mut s, a, 5, PerNoteManagement::Reset),
        vec![NoteEvent::Reset { id }]
    );
    let e = bend(&mut s, a, 5, 0xC000_0000);
    assert!(
        (sounding(&e[0]) - 29.0).abs() < 1e-4,
        "key 5 plus 24: {e:?}"
    );
}

/// M2-104 section 7.4.5, Detach: the note keeps what it has, so a pitch, a
/// bend and a sensitivity after it send that note nothing.
/// Spec: m2-104/7.4.5#1
#[test]
fn a_detached_note_hears_no_pitch_bend_or_sensitivity() {
    let mut s = state();
    let a = address(0, 0);
    start(&mut s, a, 5);
    management(&mut s, a, 5, PerNoteManagement::Detach);
    assert_eq!(send_note_pitch(&mut s, a, 5, PITCH_60), vec![]);
    assert_eq!(bend(&mut s, a, 5, 0xC000_0000), vec![]);
    assert_eq!(sensitivity(&mut s, a, 12), vec![]);
}

/// The sum saturates at the ends of the pitch range (Q7.25 spans 0 to
/// just under 128): a full bend down from key 5 over 48 semitones is 0.
#[test]
fn a_sum_past_the_range_saturates() {
    let mut s = state();
    let a = address(0, 0);
    start(&mut s, a, 5);
    let e = bend(&mut s, a, 5, 0);
    assert_eq!(sounding(&e[0]), 0.0);
}

/// The state allocates nothing after `new`: its event buffer never outgrows
/// its capacity, on the longest answers (every note of a channel resized).
#[test]
fn step_never_grows_its_buffer() {
    let mut s = state();
    let a = address(0, 0);
    let cap = s.out.capacity();
    for n in 0..128u8 {
        start(&mut s, a, n);
        bend(&mut s, a, n, 0xC000_0000);
    }
    assert_eq!(sensitivity(&mut s, a, 12).len(), 128);
    assert_eq!(s.out.capacity(), cap);
    assert_eq!(s.clone().out.capacity(), cap);
}

fn start_tuned(s: &mut PerNoteState<u32>, a: Address, n: u8, tuning: f64) -> Vec<NoteEvent<u32>> {
    let tuning = Semitones::new(tuning);
    s.start_tuned(a, key(n), Attribute::NoAttributeData, tuning, next_id())
        .to_vec()
}

/// M2-104 section 7.4.15: Per-Note Pitch Bend is an offset from the note's current pitch,
/// which a tuning may have set. A quarter of the word above centre over 48 semitones is +24.
///
/// Spec: m2-104/rx/pitch-offsets
#[test]
fn a_per_note_bend_is_an_offset_from_the_tuned_pitch() {
    let mut s = state();
    let a = address(0, 0);
    let e = start_tuned(&mut s, a, 60, 0.5);
    let id = started(&e);
    assert_eq!(
        e.len(),
        1,
        "a tuned note with nothing told is sent no pitch"
    );
    let e = bend(&mut s, a, 60, 0xC000_0000);
    assert!((sounding(&e[0]) - 84.5).abs() < 1e-6, "{e:?}");

    let e = s.retune(a, key(60), id, Semitones::new(-0.25)).to_vec();
    assert!((sounding(&e[0]) - 83.75).abs() < 1e-6, "{e:?}");
    assert_eq!(s.retune(a, key(60), id, Semitones::new(-0.25)), []);
}

/// M2-104 section 7.4.15: a Pitch 7.25 overrides the tuning, so a later tuning moves
/// nothing; a note with no bend follows its own tuning with no event.
///
/// Spec: m2-104/rx/pitch-precedence, m2-104/7.4.15.2#1
#[test]
fn a_told_pitch_overrides_the_tuning_and_an_unbent_note_needs_no_event() {
    let mut s = state();
    let a = address(0, 0);
    send_note_pitch(&mut s, a, 60, PITCH_60);
    let e = start_tuned(&mut s, a, 60, 0.5);
    let told = started(&e);
    assert_eq!(e[1], pitch_event(told, 60, 60), "told over the tuning");
    assert_eq!(s.retune(a, key(60), told, Semitones::new(0.25)), []);
    let plain = started(&start_tuned(&mut s, a, 61, 0.5));
    assert_eq!(s.retune(a, key(61), plain, Semitones::new(0.25)), []);
}

/// A detached note keeps the bend it had (section 7.4.5) and still follows its tuning.
///
/// Spec: m2-104/rx/pitch-offsets
#[test]
fn a_detached_note_follows_its_tuning_with_the_bend_it_had() {
    let mut s = state();
    let a = address(0, 0);
    let id = started(&start(&mut s, a, 60));
    bend(&mut s, a, 60, 0xC000_0000);
    management(&mut s, a, 60, PerNoteManagement::Detach);
    bend(&mut s, a, 60, 0x8000_0000);
    let e = s.retune(a, key(60), id, Semitones::new(0.5)).to_vec();
    assert!((sounding(&e[0]) - 84.5).abs() < 1e-6, "{e:?}");
}

/// A controller value or a note that a full table pushes out is counted, and `clear` keeps
/// the count.
#[test]
fn what_a_full_table_pushes_out_is_counted() {
    let mut s = state();
    let a = address(0, 0);
    for controller in 0..=NOTE_CONTROLS as u8 {
        assert_eq!(s.losses(), Losses::ZERO);
        let message = ChannelVoice::AssignablePerNoteController {
            note: key(5),
            controller,
            value: ControlValue::MAX,
        };
        s.receive(a, message);
    }
    assert_eq!(s.losses(), Losses::evicted(1));
    for _ in 0..=LIVE_NOTES {
        start(&mut s, a, 6);
    }
    assert_eq!(s.losses(), Losses::evicted(2));
    s.clear();
    assert_eq!(s.losses(), Losses::evicted(2));
}

/// A Note Off takes the oldest note still down, so a full number's oldest note
/// is a released one whenever any is: it goes, uncounted, and the note still down
/// keeps its values and takes its own Note Off.
#[test]
fn a_full_number_pushes_out_a_released_note_uncounted() {
    let mut s = state();
    let a = address(0, 0);
    let ids: Vec<u32> = (0..LIVE_NOTES)
        .map(|_| started(&start(&mut s, a, 5)))
        .collect();
    for released in &ids[..LIVE_NOTES - 1] {
        assert_eq!(s.note_off(a, key(5)), Some(*released));
    }
    let newest = started(&start(&mut s, a, 5));
    assert_eq!(s.losses(), Losses::ZERO);
    let heard: Vec<u32> = bend(&mut s, a, 5, 0xC000_0000)
        .iter()
        .map(control_id)
        .collect();
    assert_eq!(heard, [&ids[1..][..], &[newest][..]].concat());
    assert_eq!(s.note_off(a, key(5)), Some(ids[LIVE_NOTES - 1]));
    assert_eq!(s.note_off(a, key(5)), Some(newest));
}

/// A full number whose notes are all down pushes out the oldest and counts it:
/// its Note Off now finds the next note.
#[test]
fn a_full_number_of_notes_still_down_counts_the_one_it_pushes_out() {
    let mut s = state();
    let a = address(0, 0);
    let ids: Vec<u32> = (0..LIVE_NOTES)
        .map(|_| started(&start(&mut s, a, 5)))
        .collect();
    management(&mut s, a, 5, PerNoteManagement::Detach);
    started(&start(&mut s, a, 5));
    assert_eq!(s.losses(), Losses::evicted(1));
    assert_eq!(s.note_off(a, key(5)), Some(ids[1]));
}
