//! The Per-Note Management a Sender owes before a key is struck again (M2-104 §7.4.5,
//! Appendix C.2 and C.3).

use assert_no_alloc::assert_no_alloc;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_ump::midi2::Tracker;
use tutti_ump::midi2::{self, Attribute, PerNoteManagement, RegisteredPerNoteController};
use tutti_ump::midi2::{BendValue, ControlValue, Velocity};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::{Address, Group};

const fn address(group: u8, channel: u8) -> Address {
    Address {
        group: Group::new(group).unwrap(),
        channel: MidiChannel::new(channel).unwrap(),
    }
}

const ADDRESS: Address = address(0, 0);

fn note_number(note: u8) -> NoteNumber {
    NoteNumber::new(note).unwrap()
}

fn note_on(note: u8) -> midi2::ChannelVoice {
    midi2::ChannelVoice::NoteOn {
        note: note_number(note),
        velocity: Velocity::MAX,
        attribute: Attribute::NoAttributeData,
    }
}

fn note_off(note: u8) -> midi2::ChannelVoice {
    midi2::ChannelVoice::NoteOff {
        note: note_number(note),
        velocity: Velocity::MIN,
        attribute: Attribute::NoAttributeData,
    }
}

fn pan(note: u8) -> midi2::ChannelVoice {
    midi2::ChannelVoice::RegisteredPerNoteController {
        note: note_number(note),
        controller: MaybeReserved::Value(RegisteredPerNoteController::Pan),
        value: ControlValue::MAX,
    }
}

/// A tracker asking for `choice`, which is one that detaches.
fn manager(choice: PerNoteManagement) -> Tracker {
    let tracker = Tracker::new();
    if choice.resets() {
        tracker.with_reset()
    } else {
        tracker
    }
}

/// What a sender sends for `script`, the management messages due put in.
fn send(m: &mut Tracker, script: &[midi2::ChannelVoice]) -> Vec<midi2::ChannelVoice> {
    script
        .iter()
        .flat_map(|&v| m.management_before(ADDRESS, &v).into_iter().chain([v]))
        .collect()
}

fn management(note: u8, management: PerNoteManagement) -> midi2::ChannelVoice {
    management.voice(note_number(note))
}

const DETACH_AND_RESET: PerNoteManagement = PerNoteManagement::DetachAndReset;

// Appendix C.2: "the Sender inserts a Per-Note Management message with Detach bit set before
// any new Note On message": the first note's setup controllers follow a management too.
// Changed oracle: the source had to send none for a first note with setup controllers
// (`a_first_note_with_its_setup_controllers_owes_nothing`).
#[test]
fn a_first_note_is_preceded_by_management_ahead_of_its_setup_controllers() {
    let mut m = manager(DETACH_AND_RESET);
    let sent = send(&mut m, &[pan(60), note_on(60), pan(60), note_off(60)]);
    assert_eq!(
        sent,
        [
            management(60, DETACH_AND_RESET),
            pan(60),
            note_on(60),
            pan(60),
            note_off(60)
        ]
    );
}

#[test]
fn the_next_notes_setup_is_preceded_by_management() {
    // Appendix C.2, Figure 91: management, the controller, the Note On, twice.
    let mut m = manager(DETACH_AND_RESET);
    let sent = send(
        &mut m,
        &[
            pan(60),
            note_on(60),
            pan(60),
            note_off(60),
            pan(60),
            note_on(60),
        ],
    );
    assert_eq!(
        sent,
        [
            management(60, DETACH_AND_RESET),
            pan(60),
            note_on(60),
            pan(60),
            note_off(60),
            management(60, DETACH_AND_RESET),
            pan(60),
            note_on(60)
        ]
    );
}

#[test]
fn a_restruck_key_that_still_sounds_is_managed_before_its_note_on() {
    let mut m = manager(PerNoteManagement::Detach);
    let d = PerNoteManagement::Detach;
    let sent = send(&mut m, &[note_on(60), pan(60), note_on(60)]);
    assert_eq!(
        sent,
        [
            management(60, d),
            note_on(60),
            pan(60),
            management(60, d),
            note_on(60)
        ]
    );
}

#[test]
fn the_choice_is_what_is_sent() {
    for (choice, d, r) in [
        (PerNoteManagement::Detach, true, false),
        (DETACH_AND_RESET, true, true),
    ] {
        let mut m = manager(choice);
        let sent = send(&mut m, &[note_on(1), pan(1), note_on(1)]);
        assert_eq!(sent[0], management(1, choice));
        assert_eq!(sent[3], management(1, choice));
        assert_eq!((choice.detaches(), choice.resets()), (d, r));
    }
}

// Changed oracle: the source had to send nothing for a key struck with no controller sent
// (`a_key_struck_with_no_controller_sent_owes_nothing`); C.2 says "before any new Note On".
#[test]
fn every_note_on_is_preceded_by_management_even_with_no_controller_sent() {
    let mut m = manager(DETACH_AND_RESET);
    let sent = send(
        &mut m,
        &[note_on(60), note_off(60), note_on(60), note_on(60)],
    );
    assert_eq!(
        sent,
        [
            management(60, DETACH_AND_RESET),
            note_on(60),
            note_off(60),
            management(60, DETACH_AND_RESET),
            note_on(60),
            management(60, DETACH_AND_RESET),
            note_on(60)
        ]
    );
}

// Changed oracle: the source counted one management for [on, pan, off, pan, pan, on]
// (`management_is_due_once_per_strike`); the first Note On owes one too, so two.
#[test]
fn management_is_due_once_per_note() {
    let mut m = manager(DETACH_AND_RESET);
    let sent = send(
        &mut m,
        &[
            note_on(60),
            pan(60),
            note_off(60),
            pan(60),
            pan(60),
            note_on(60),
        ],
    );
    let managements = sent
        .iter()
        .filter(|v| matches!(v, midi2::ChannelVoice::PerNoteManagement { .. }))
        .count();
    assert_eq!(managements, 2);
}

// Changed oracle: the source expected this script unchanged
// (`keys_do_not_share_state`); each key's new note is managed, and only its own.
#[test]
fn keys_do_not_share_state() {
    // Per-Note Controllers are shared by the notes of one Note Number only.
    let mut m = manager(DETACH_AND_RESET);
    let sent = send(
        &mut m,
        &[note_on(60), note_off(60), note_on(61), pan(61), pan(62)],
    );
    assert_eq!(
        sent,
        [
            management(60, DETACH_AND_RESET),
            note_on(60),
            note_off(60),
            management(61, DETACH_AND_RESET),
            note_on(61),
            pan(61),
            management(62, DETACH_AND_RESET),
            pan(62)
        ]
    );
}

// Changed oracle: the source expected no management for the first Note On of each channel and
// one at the restrike of the first channel (`channels_and_groups_do_not_share_state`); each
// address owes its own management before its first Note On, once.
#[test]
fn channels_and_groups_do_not_share_state() {
    let mut m = manager(DETACH_AND_RESET);
    let other = [address(0, 1), address(1, 0)];
    let due = management(60, DETACH_AND_RESET);
    assert_eq!(m.management_before(ADDRESS, &note_on(60)), Some(due));
    for address in other {
        assert_eq!(
            m.management_before(address, &note_on(60)),
            Some(due),
            "{address:?}"
        );
    }
    assert_eq!(
        m.management_before(ADDRESS, &pan(60)),
        None,
        "A sounds, so its controller owes none"
    );
}

#[test]
fn a_management_the_sender_sends_is_the_one_due() {
    let mut m = manager(DETACH_AND_RESET);
    let script = [
        management(60, PerNoteManagement::Detach),
        note_on(60),
        pan(60),
        note_off(60),
        management(60, PerNoteManagement::Detach),
        pan(60),
        note_on(60),
    ];
    assert_eq!(send(&mut m, &script), script);
}

#[test]
fn every_per_note_controller_message_before_a_note_is_preceded_by_management() {
    // Appendix C names Poly Aftertouch and the Registered, Assignable and Pitch Bend ones.
    let touches = [
        midi2::ChannelVoice::PolyPressure {
            note: note_number(9),
            value: ControlValue::MAX,
        },
        midi2::ChannelVoice::AssignablePerNoteController {
            note: note_number(9),
            controller: 3,
            value: ControlValue::MAX,
        },
        midi2::ChannelVoice::PerNotePitchBend {
            note: note_number(9),
            value: BendValue::CENTER,
        },
        pan(9),
    ];
    for touch in touches {
        let mut m = manager(DETACH_AND_RESET);
        assert_eq!(
            send(&mut m, &[touch, note_on(9)])[0],
            management(9, DETACH_AND_RESET),
            "{touch:?}"
        );
    }
}

#[test]
fn a_message_that_is_not_per_note_owes_nothing_and_changes_nothing() {
    let mut m = manager(DETACH_AND_RESET);
    m.management_before(ADDRESS, &note_on(60));
    assert_eq!(
        m.management_before(
            ADDRESS,
            &midi2::ChannelVoice::ChannelPressure(ControlValue::MAX)
        ),
        None
    );
    assert_eq!(
        m.management_before(ADDRESS, &note_on(60)),
        Some(management(60, DETACH_AND_RESET))
    );
}

#[test]
fn clear_forgets_what_was_managed() {
    let mut m = manager(DETACH_AND_RESET);
    m.management_before(ADDRESS, &management(60, DETACH_AND_RESET));
    m.clear();
    assert_eq!(
        m.management_before(ADDRESS, &note_on(60)),
        Some(management(60, DETACH_AND_RESET))
    );
}

#[test]
fn every_note_is_managed_before_its_setup_even_the_first() {
    // Appendix C.3: management before every Note On, ahead of the setup
    // controllers, on a key nothing was sent to.
    let mut m = manager(DETACH_AND_RESET);
    let sent = send(
        &mut m,
        &[pan(0), note_on(0), pan(0), note_off(0), pan(1), note_on(1)],
    );
    assert_eq!(
        sent,
        [
            management(0, DETACH_AND_RESET),
            pan(0),
            note_on(0),
            pan(0),
            note_off(0),
            management(1, DETACH_AND_RESET),
            pan(1),
            note_on(1)
        ]
    );
}

#[test]
fn every_note_without_setup_controllers_is_managed_at_its_note_on() {
    let mut m = manager(PerNoteManagement::Detach);
    let d = PerNoteManagement::Detach;
    let sent = send(&mut m, &[note_on(5), note_off(5), note_on(5)]);
    assert_eq!(
        sent,
        [
            management(5, d),
            note_on(5),
            note_off(5),
            management(5, d),
            note_on(5)
        ]
    );
}

#[test]
fn every_note_is_managed_once_and_a_sounding_notes_controllers_owe_nothing() {
    let mut m = manager(DETACH_AND_RESET);
    let sent = send(&mut m, &[pan(7), pan(7), note_on(7), pan(7), pan(7)]);
    let due = sent
        .iter()
        .filter(|v| matches!(v, midi2::ChannelVoice::PerNoteManagement { .. }))
        .count();
    assert_eq!(due, 1);
}

/// Appendix C.2: a note sounds until as many Note Offs have come as Note Ons, so after one of two
/// its controller still belongs to it, and a management sent then would detach it.
#[test]
fn a_key_struck_twice_sounds_until_both_notes_are_off() {
    let mut m = manager(DETACH_AND_RESET);
    send(&mut m, &[note_on(60), note_on(60), note_off(60)]);
    assert_eq!(m.management_before(ADDRESS, &pan(60)), None);
    send(&mut m, &[note_off(60)]);
    assert_eq!(
        m.management_before(ADDRESS, &pan(60)),
        Some(management(60, DETACH_AND_RESET))
    );
}

/// Appendix C.2 and C.3: every message of a script is sent without allocating.
#[test]
fn per_note_management_allocates_nothing() {
    let mut sender = Tracker::new();
    let note_on = |number| midi2::ChannelVoice::note_on(note_number(number), Velocity::MAX);
    let note_off = |number| midi2::ChannelVoice::note_off(note_number(number), Velocity::MIN);
    let bend = midi2::ChannelVoice::PerNotePitchBend {
        note: note_number(60),
        value: BendValue::CENTER,
    };
    let mut due = 0;
    assert_no_alloc(|| {
        for message in [note_on(60), bend, note_off(60), note_on(60), note_on(61)] {
            due += usize::from(sender.management_before(ADDRESS, &message).is_some());
        }
        sender.clear();
    });
    // Every Note On is preceded by management.
    assert_eq!(due, 3);
}
