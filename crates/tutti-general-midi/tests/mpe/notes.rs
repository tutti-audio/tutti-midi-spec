//! The note gate over zone notes, and the channels in no zone.

use tutti_general_midi::receiver::Receiver as Plain;
use tutti_general_midi::receiver::{InitializedMode, Modes};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::receiver::PedalsAndModes;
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
    rig.receiver.turn_voices_off();
    let events = rig.receiver.events();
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
        let beside = rig.send(8, message);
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

/// A device that keeps its pedals and mode messages: a pedal and an All Notes Off on the
/// Manager Channel move no note of the zone, and each Channel of it has the pedal's value.
#[test]
fn kept_pedals_and_mode_messages_move_no_note_of_the_zone() {
    let kept = Modes::Own(InitializedMode::PLAIN, PedalsAndModes::Keep);
    let mut rig = Rig::new(config().with_modes(kept));
    rig.configure(0, 7);
    let sounding = rig.strike(1, 60);
    let damped = rig.strike(2, 64);
    assert_eq!(released(&rig.send(0, control_change(64, 127))), []);
    assert_eq!(released(&rig.send(0, control_change(123, 0))), []);
    // The Note Off releases through the damper that is down.
    assert_eq!(rig.lift(2, 64), [damped]);
    assert_eq!(rig.lift(1, 60), [sounding]);
    for on in 0..8 {
        let damper = rig.state(on).controller(ControllerNumber::DAMPER_PEDAL);
        assert_eq!(damper.to_u7().get(), 127, "{on}");
    }
}
