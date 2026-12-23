//! The mutually exclusive percussion timbres (GM2 section 2.8.1 and Appendix B).

use tutti_general_midi::percussion;

use super::*;

/// The groups of the Standard Set as section 2.8.1 lists them. Appendix B gives the Room,
/// Power, Electronic, Jazz and Brush Sets the Standard Set's instruments on these keys, and the
/// Analog Set three hi-hats of its own on the keys of the Standard Set's.
const STANDARD: &[&[u8]] = &[
    &[29, 30],
    &[42, 44, 46],
    &[71, 72],
    &[73, 74],
    &[78, 79],
    &[80, 81],
    &[86, 87],
];

/// The Orchestra Set: its hi-hats (section 2.8.1), and the Standard Set's instruments where
/// Appendix B gives it those.
const ORCHESTRA: &[&[u8]] = &[
    &[27, 28, 29],
    &[71, 72],
    &[73, 74],
    &[78, 79],
    &[80, 81],
    &[86, 87],
];

/// The SFX Set: the scratch, its one group.
const SFX: &[&[u8]] = &[&[41, 42]];

/// Each Drum Set's program number, the MIDI one, and its groups. Program 5 is no Drum Set and
/// plays as the Standard Set (section 2.6).
const SETS: [(u8, &[&[u8]]); 10] = [
    (0, STANDARD),
    (8, STANDARD),
    (16, STANDARD),
    (24, STANDARD),
    (25, STANDARD),
    (32, STANDARD),
    (40, STANDARD),
    (48, ORCHESTRA),
    (56, SFX),
    (5, STANDARD),
];

/// The notes told to stop, in order.
fn stopped(events: &[Event<u32>]) -> Vec<u32> {
    notes(events)
        .into_iter()
        .filter_map(|event| match event {
            midi1::Event::Stop(id) => Some(id),
            _ => None,
        })
        .collect()
}

/// A device whose Channel 10 plays the Drum Set `program`.
fn drums(program: u8) -> Rig {
    let mut rig = Rig::new(config());
    rig.drum_set(9, program);
    rig
}

/// The table is section 2.8.1's with Appendix B's, key by key.
#[test]
fn each_drum_set_has_the_specifications_exclusive_groups() {
    for (program, groups) in SETS {
        for number in 0..128 {
            let expected = groups.iter().find(|group| group.contains(&number));
            let actual = percussion::exclusive_group(u7(program), key(number))
                .map(|group| group.iter().map(|key| key.get()).collect::<Vec<_>>());
            assert_eq!(
                actual,
                expected.map(|group| group.to_vec()),
                "program {program}, key {number}"
            );
        }
    }
}

/// A note of a group mutes the group's sounding notes at once, before it starts.
///
/// Spec: gm2/rx/exclusive-percussion
#[test]
fn a_note_of_a_group_mutes_the_groups_sounding_notes() {
    for (program, groups) in SETS {
        for group in groups {
            for &first in *group {
                for &second in *group {
                    let mut rig = drums(program);
                    let sounding = rig.strike(9, first);
                    let events = rig.send(9, note_on(second));
                    assert!(
                        matches!(
                            notes(&events)[..],
                            [midi1::Event::Stop(id), midi1::Event::Start(_)] if id == sounding
                        ),
                        "program {program}, {first} then {second}: {events:?}"
                    );
                    assert_eq!(rig.channel_notes().sounding_notes().count(), 1);
                }
            }
        }
    }
}

/// A note outside a sounding note's group mutes nothing of it, in any Drum Set.
///
/// Spec: gm2/rx/exclusive-percussion
#[test]
fn a_note_outside_the_group_mutes_nothing() {
    for (program, groups) in SETS {
        for group in groups {
            for number in (0..128).filter(|number| !group.contains(number)) {
                let mut rig = drums(program);
                rig.strike(9, group[0]);
                let events = rig.send(9, note_on(number));
                assert_eq!(stopped(&events), [], "program {program}, key {number}");
            }
        }
    }
}

/// Every sounding note of the group is muted, one whose release has begun too, and one whose
/// sound has ended is not told again.
#[test]
fn every_sounding_note_of_the_group_is_muted() {
    let mut rig = drums(0);
    let releasing = rig.strike(9, 46);
    rig.send(9, control_change(123, 0));
    let next = rig.next;
    assert_eq!(stopped(&rig.send(9, note_on(44))), [releasing]);
    rig.receiver.end(next);
    assert_eq!(stopped(&rig.send(9, note_on(42))), []);
}

/// The groups are a Channel's own: a note on another Rhythm Channel goes on.
#[test]
fn a_note_on_another_channel_is_left_sounding() {
    let mut rig = drums(0);
    rig.drum_set(10, 0);
    let other = rig.strike(10, 46);
    assert_eq!(stopped(&rig.send(9, note_on(42))), []);
    assert_eq!(stopped(&rig.send(10, note_on(42))), [other]);
}

/// A Melody Channel's keys are pitches, and a note struck there goes on when the Channel
/// becomes a Rhythm Channel: it is no percussion timbre.
#[test]
fn a_melody_channels_notes_are_in_no_group() {
    let mut rig = Rig::new(config());
    rig.strike(0, 46);
    assert_eq!(stopped(&rig.send(0, note_on(42))), []);
    rig.strike(10, 46);
    rig.drum_set(10, 0);
    assert_eq!(stopped(&rig.send(10, note_on(42))), []);
}

/// A note's group is that of the Drum Set the Channel has when it is struck: a note that
/// sounds keeps its own, so it is muted by a note of the same group in another set and by no
/// other.
///
/// Spec: gm2/rx/exclusive-percussion
#[test]
fn a_notes_group_is_the_drum_sets_at_its_strike() {
    let mut rig = drums(0);
    let hi_hat = rig.strike(9, 29);
    assert_eq!(
        stopped(&rig.send(9, note_on(27))),
        [],
        "no hi-hat at 27 yet"
    );
    rig.drum_set(9, 48);
    // In the Standard Set 29 is Scratch Push, in the Orchestra Set a hi-hat.
    assert_eq!(stopped(&rig.send(9, note_on(28))), []);
    let whistle = rig.strike(9, 71);
    rig.drum_set(9, 0);
    let events = rig.send(9, note_on(72));
    assert_eq!(stopped(&events), [whistle]);
    assert!(
        rig.channel_notes()
            .sounding_notes()
            .any(|(id, ..)| id == hi_hat)
    );
}
