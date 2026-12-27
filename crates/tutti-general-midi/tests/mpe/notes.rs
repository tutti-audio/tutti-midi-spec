//! The note gate over zone notes, and the channels in no zone.

use tutti_general_midi::receiver::Receiver as Plain;
use tutti_ump::Group;

use crate::support::*;

/// Active Sensing's end releases every note, a zone's too.
///
/// Spec: gm2/rx/active-sensing
#[test]
fn turning_voices_off_releases_the_zones_notes_too() {
    let mut rig = Rig::lower_zone(7);
    let zoned = rig.strike(1, 60);
    let plain = rig.strike(9, 36);
    let events = rig.receiver.turn_voices_off().to_vec();
    let mut ids = released(&events);
    ids.sort_unstable();
    assert_eq!(ids, [zoned, plain]);
    rig.send(1, bend(0x3FFF));
    assert_eq!(rig.pitch(zoned), Some(60.0));
}

/// A release by the caller's own rule keeps the Member Channel's values, as a Note Off does,
/// and an ended note is kept by neither.
#[test]
fn the_callers_release_and_end_reach_both() {
    let mut rig = Rig::lower_zone(7);
    let id = rig.strike(1, 60);
    rig.send(1, bend(0x3FFF));
    rig.receiver.release(id);
    rig.send(1, bend(0x2000));
    assert_eq!(rig.pitch(id), Some(108.0));
    rig.receiver.end(id);
    assert_eq!(rig.receiver.expression(id), None);
    assert_eq!(rig.channel_notes().sounding_notes().count(), 0);
}

/// A channel in no zone behaves as on the General MIDI 2 receiver alone, the zone beside it or
/// not.
///
/// Spec: m1-100/rx/unzoned-channels
#[test]
fn a_channel_in_no_zone_is_the_general_midi_receivers() {
    let mut rig = Rig::lower_zone(3);
    let mut plain: Plain<u32> = Plain::new(Group::MIN, config());
    let mut id = 1;
    for message in [
        note_on(60),
        bend(0x3FFF),
        pressure(50),
        control_change(74, 20),
        control_change(64, 127),
        note_off(60),
        control_change(126, 1),
        control_change(64, 0),
    ] {
        let voice = plain.translate(channel(8), message).unwrap();
        plain.receive(channel(8), voice, id, |_| None);
        let alone: Vec<_> = core::iter::from_fn(|| plain.next_event()).collect();
        let beside: Vec<_> = rig
            .send(8, message)
            .into_iter()
            .map(|event| match event {
                tutti_general_midi::mpe::Event::GeneralMidi(event) => event,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(beside, alone, "{message:?}");
        if matches!(message, tutti_midi1::channel_voice::Message::NoteOn { .. }) {
            id += 1;
        }
    }
}

/// A Note Off freezes a zone note though the damper keeps it sounding, and a second strike of
/// its key on the same channel is its own note.
#[test]
fn a_key_struck_twice_has_two_notes() {
    let mut rig = Rig::lower_zone(7);
    rig.send(0, control_change(64, 127));
    let first = rig.strike(1, 60);
    rig.lift(1, 60);
    rig.send(1, bend(0x3FFF));
    let second = rig.strike(1, 60);
    assert_eq!(rig.pitch(first), Some(60.0));
    assert_eq!(rig.pitch(second), Some(108.0));
}
