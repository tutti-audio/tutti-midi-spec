//! Portamento On/Off and Portamento Control (M1 p.16).

use tutti_midi1::receiver::{Event, Note};

use super::*;

/// `note`, as the strike a Portamento Control named `source` for.
fn named(note: Note<u32>, source: u8) -> Note<u32> {
    Note {
        portamento_source: Some(key(source)),
        ..note
    }
}

/// The move to note `id` without a new attack, by a Portamento Control from `from_key`.
fn glide_to(from: u32, id: u32, number: u8, from_key: u8) -> Event<u32> {
    Event::Retarget {
        from,
        to: named(note(id, 0, number, Some(from_key)), from_key),
    }
}

/// The move to note `id` without a new attack, gliding from the key the sound leaves.
fn leave_for(from: u32, id: u32, number: u8, from_key: u8) -> Event<u32> {
    Event::Retarget {
        from,
        to: note(id, 0, number, Some(from_key)),
    }
}

/// M1 p.16, Example 2: `B0 54 3C` (from #60), `90 40 40` (#64) is #64 with glide from #60,
/// and a single Portamento Control affects only the next Note On of its channel. It glides
/// with Portamento off.
///
/// Spec: m1/rx/portamento-control, m1/rx/portamento-control-ignores-switch
#[test]
fn a_portamento_control_glides_the_next_note_only() {
    let mut rig = Rig::new(POLY);
    assert_eq!(rig.control_change(0, 84, 60), []);
    assert!(!rig.receiver.is_portamento_on(channel(0)));
    assert_eq!(
        rig.note_on(0, 64),
        [Event::Start(named(note(1, 0, 64, Some(60)), 60))]
    );
    assert_eq!(rig.note_on(0, 65), [start(2, 0, 65)]);
    // Another channel's note is not the one it is for.
    rig.control_change(0, 84, 60);
    assert_eq!(rig.note_on(1, 64), [start(3, 1, 64)]);
}

/// M1 p.16, Example 1: #60 on; `B0 54 3C` changes nothing; `90 40 40` re-tunes from #60 to
/// #64 and assigns no new voice; `80 3C 40` changes nothing; `80 40 40` turns #64 off.
///
/// Spec: m1/rx/portamento-control, m1/rx/portamento-control-note-off, m1/p.16#5
#[test]
fn a_portamento_control_from_a_sounding_key_retunes_that_voice() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    assert_eq!(rig.control_change(0, 84, 60), []);
    assert_eq!(rig.note_on(0, 64), [glide_to(1, 2, 64, 60)]);
    assert_eq!(rig.note_off(0, 60), []);
    assert_eq!(rig.note_off(0, 64), [release(2)]);
}

/// M1 p.16: in Mono mode, a new overlapped note jumps at once to the key the Portamento Control
/// names and glides from there: the move leaves that key, not the sounding one.
///
/// Spec: m1/rx/portamento-control
#[test]
fn a_legato_move_with_a_portamento_control_leaves_that_key() {
    let mut rig = Rig::new(LEGATO);
    rig.note_on(0, 60);
    rig.control_change(0, 84, 55);
    assert_eq!(rig.note_on(0, 64), [glide_to(1, 2, 64, 55)]);
}

/// M1 p.14 to 16, Portamento On/Off: off below 64. With it on a note glides from the key
/// struck before it, and a move and a return glide from the key the sound leaves.
///
/// Spec: m1/rx/portamento-switch
#[test]
fn portamento_on_glides_from_the_previous_key() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    assert_eq!(rig.note_on(0, 61), [start(2, 0, 61)], "off by default");
    rig.control_change(0, 65, 63);
    assert_eq!(rig.note_on(0, 62), [start(3, 0, 62)], "63 is still off");
    rig.control_change(0, 65, 64);
    assert_eq!(rig.note_on(0, 63), [Event::Start(note(4, 0, 63, Some(62)))]);

    let mut rig = Rig::new(LEGATO);
    rig.control_change(0, 65, 127);
    rig.note_on(0, 60);
    assert_eq!(rig.note_on(0, 67), [leave_for(1, 2, 67, 60)]);
    assert_eq!(rig.note_off(0, 67), [leave_for(2, 1, 60, 67)]);
}

/// M1 p.16: in every mode, the Note Off that ends a note is the one with its key number. A note the
/// damper keeps, moved by a Portamento Control, is the new key's: the damper coming up leaves it,
/// and the new key's Note Off releases it.
///
/// Spec: m1/rx/portamento-control, m1/rx/portamento-control-note-off
#[test]
fn a_portamento_control_gives_a_pedal_kept_voice_to_the_new_key() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    rig.control_change(0, 64, 127);
    assert_eq!(rig.note_off(0, 60), []);
    rig.control_change(0, 84, 60);
    assert_eq!(rig.note_on(0, 64), [glide_to(1, 2, 64, 60)]);
    assert_eq!(rig.control_change(0, 64, 0), [], "key 64 is down");
    assert!(rig.receiver.holds(2).unwrap().is_key_down());
    assert_eq!(rig.note_off(0, 64), [release(2)]);
}

/// M1 p.16: a currently sounding voice at the source note glides to the new pitch without
/// re-attacking, and no new voice is assigned. A note in its release still sounds, and one on
/// a Mono channel is no exception.
///
/// Spec: m1/rx/portamento-control
#[test]
fn a_portamento_control_moves_a_sounding_voice_in_every_mode() {
    for config in [POLY, MONO, LEGATO] {
        for released in [true, false] {
            let mut rig = Rig::new(config);
            rig.note_on(0, 60);
            if released {
                assert_eq!(rig.note_off(0, 60), [release(1)]);
            }
            rig.control_change(0, 84, 60);
            assert_eq!(
                rig.note_on(0, 64),
                [glide_to(1, 2, 64, 60)],
                "{config:?}, released {released}"
            );
            assert!(rig.receiver.holds(2).unwrap().is_key_down());
            if !released {
                // Example 1: `80 3C 40` changes nothing.
                assert_eq!(rig.note_off(0, 60), [], "{config:?}");
            }
            assert_eq!(rig.note_off(0, 64), [release(2)], "{config:?}");
        }
    }
}

/// M1 p.16: every currently sounding voice at the source note glides.
///
/// Spec: m1/rx/portamento-control
#[test]
fn a_portamento_control_moves_every_sounding_strike_of_its_source() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    rig.note_on(0, 60);
    rig.control_change(0, 84, 60);
    assert_eq!(
        rig.note_on(0, 64),
        [glide_to(1, 3, 64, 60), glide_to(2, 3, 64, 60)]
    );
}

/// M1 p.16: a Portamento Control names the source of the next Note On, and only of that one.
#[test]
fn a_portamento_source_waits_for_the_next_note_on() {
    let mut rig = Rig::new(POLY);
    assert_eq!(rig.receiver.portamento_source(channel(0)), None);
    rig.control_change(0, 84, 60);
    assert_eq!(rig.receiver.portamento_source(channel(0)), Some(key(60)));
    assert_eq!(rig.receiver.portamento_source(channel(1)), None);
    rig.note_on(0, 64);
    assert_eq!(rig.receiver.portamento_source(channel(0)), None);
}
