//! What a Manager Channel says to its whole zone.

use tutti_general_midi::channel::{PERCUSSION_BANK, Role};
use tutti_general_midi::mpe::Scope;

use crate::support::*;

/// The Manager Channel's damper keeps the notes of every Member Channel after their Note Offs,
/// which still freeze their Member Channel's values, and a damper on a Member Channel does
/// nothing.
///
/// Spec: m1-100/rx/zone-messages-on-members, m1-100/rx/released-note
#[test]
fn the_managers_damper_keeps_every_member_channels_notes() {
    let mut rig = Rig::lower_zone(7);
    let first = rig.strike(1, 60);
    let second = rig.strike(2, 62);
    rig.send(0, control_change(64, 127));
    assert_eq!(rig.lift(1, 60), [] as [u32; 0]);
    assert_eq!(rig.lift(2, 62), [] as [u32; 0]);
    rig.send(1, bend(0x3FFF));
    assert_eq!(rig.pitch(first), Some(60.0));
    rig.send(0, bend(0x3FFF));
    assert_eq!(rig.pitch(first), Some(62.0));
    assert_eq!(
        released(&rig.send(0, control_change(64, 0))),
        [first, second]
    );
    let third = rig.strike(3, 64);
    rig.send(3, control_change(64, 127));
    assert_eq!(rig.lift(3, 64), [third]);
}

/// The Manager Channel's Sostenuto captures the Member Channels' keys that are down.
///
/// Spec: m1-100/rx/zone-messages-on-members
#[test]
fn the_managers_sostenuto_captures_every_member_channels_keys() {
    let mut rig = Rig::lower_zone(7);
    let captured = rig.strike(1, 60);
    rig.send(0, control_change(66, 127));
    let late = rig.strike(2, 62);
    assert_eq!(rig.lift(1, 60), [] as [u32; 0]);
    assert_eq!(rig.lift(2, 62), [late]);
    assert_eq!(released(&rig.send(0, control_change(66, 0))), [captured]);
}

/// All Notes Off on the Manager Channel is each note's Note Off: a note under the damper goes
/// on sounding.
///
/// Spec: m1-100/rx/mode-messages-per-channel
#[test]
fn all_notes_off_on_the_manager_is_a_key_up_that_the_damper_holds_on() {
    let mut rig = Rig::lower_zone(7);
    let first = rig.strike(1, 60);
    let second = rig.strike(2, 62);
    assert_eq!(
        released(&rig.send(0, control_change(123, 0))),
        [first, second]
    );
    // General MIDI 2's re-damper would catch them again while they sound.
    rig.receiver.end(first);
    rig.receiver.end(second);
    let third = rig.strike(1, 64);
    rig.send(0, control_change(64, 127));
    assert_eq!(
        released(&rig.send(0, control_change(123, 0))),
        [] as [u32; 0]
    );
    assert_eq!(released(&rig.send(0, control_change(64, 0))), [third]);
}

/// Reset All Controllers on a Member Channel resets that channel and leaves the pedal, which is
/// the Manager's; on the Manager Channel it lifts the pedal of every channel.
///
/// Spec: m1-100/rx/mode-messages-per-channel
#[test]
fn a_member_channels_reset_leaves_the_managers_damper() {
    let mut rig = Rig::lower_zone(7);
    let id = rig.strike(1, 60);
    rig.send(0, control_change(64, 127));
    assert_eq!(rig.lift(1, 60), [] as [u32; 0]);
    assert_eq!(
        released(&rig.send(1, control_change(121, 0))),
        [] as [u32; 0]
    );
    assert!(rig.channel_notes().is_damper_down(channel(1)));
    assert_eq!(released(&rig.send(0, control_change(121, 0))), [id]);
    assert!(!rig.channel_notes().is_damper_down(channel(1)));
}

/// All Sound Off on a Member Channel stops that channel's notes, in both.
#[test]
fn all_sound_off_stops_a_member_channels_notes_in_both() {
    let mut rig = Rig::lower_zone(7);
    let first = rig.strike(1, 60);
    let second = rig.strike(2, 62);
    assert_eq!(stopped(&rig.send(1, control_change(120, 0))), [first]);
    assert_eq!(rig.pitch(first), None);
    assert_eq!(rig.receiver.expression(first), None);
    assert_eq!(rig.pitch(second), Some(62.0));
}

/// The Manager Channel's Volume is every channel's of the zone, and of no other channel, and
/// a Member Channel's own is that channel's.
///
/// Spec: m1-100/rx/unzoned-channels
#[test]
fn the_managers_controllers_are_the_zones() {
    let mut rig = Rig::lower_zone(3);
    rig.send(0, control_change(7, 30));
    let volume = rig.state(0).volume();
    for on in 1..=3 {
        assert_eq!(rig.state(on).volume(), volume, "{on}");
    }
    assert_ne!(rig.state(4).volume(), volume);
    rig.send(2, control_change(7, 90));
    assert_ne!(rig.state(2).volume(), volume);
    assert_eq!(rig.state(1).volume(), volume);
}

/// The receiver says which notes a message reaches, for a caller that reads a Program Change or
/// a controller of its own: the zone's for one on the Manager Channel, and none for one a zone
/// ignores on a Member Channel.
///
/// Spec: m1-100/rx/program-change-on-manager
#[test]
fn a_program_change_reaches_the_zone_from_its_manager_alone() {
    let mut rig = Rig::lower_zone(3);
    let program = tutti_midi1::channel_voice::Message::ProgramChange(u7(48));
    let mut scope = |on| {
        let voice = rig.receiver.translate(channel(on), program).unwrap();
        rig.receiver.receive(channel(on), voice, 0, |_| None).scope
    };
    assert_eq!(scope(0), Some(Scope::Zone(channel(0))));
    assert_eq!(scope(1), None);
    assert_eq!(scope(8), Some(Scope::Conventional));
}

/// A zone's channels are Melody Channels: Channel 10 too, and a percussion Bank Select on the
/// Manager Channel changes no role. Out of the zone Channel 10 is a Rhythm Channel again.
#[test]
fn a_zones_channels_are_melody_channels() {
    let mut rig = Rig::new(config());
    assert_eq!(rig.receiver.general_midi().role(channel(9)), Role::Rhythm);
    rig.configure(0, 15);
    for on in 0..16 {
        assert_eq!(rig.receiver.general_midi().role(channel(on)), Role::Melody);
    }
    rig.send(0, control_change(0, PERCUSSION_BANK.get()));
    rig.send(0, tutti_midi1::channel_voice::Message::ProgramChange(u7(0)));
    for on in 0..16 {
        assert_eq!(rig.receiver.general_midi().role(channel(on)), Role::Melody);
    }
    rig.configure(0, 0);
    assert_eq!(rig.receiver.general_midi().role(channel(9)), Role::Rhythm);
}

/// Portamento Control names one channel's source, so the Manager Channel's is its own.
#[test]
fn portamento_control_stays_on_its_own_channel() {
    let mut rig = Rig::lower_zone(3);
    rig.send(0, control_change(84, 40));
    assert_eq!(
        rig.channel_notes().portamento_source(channel(0)),
        Some(key(40))
    );
    assert_eq!(rig.channel_notes().portamento_source(channel(1)), None);
}

/// All Sound Off stops a fading note once, in a zone and out of one.
#[test]
fn all_sound_off_stops_a_fading_note_once() {
    let mut rig = Rig::lower_zone(3);
    let member = rig.strike(1, 60);
    let plain = rig.strike(5, 62);
    rig.receiver.release(member);
    rig.receiver.fade(member);
    rig.receiver.fade(plain);
    assert_eq!(stopped(&rig.send(1, control_change(120, 0))), [member]);
    assert_eq!(stopped(&rig.send(5, control_change(120, 0))), [plain]);
}
