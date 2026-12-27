//! What a Manager Channel says to its whole zone.

use tutti_general_midi::channel::{PERCUSSION_BANK, Role};
use tutti_midi_receiver::Event;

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
/// Spec: m1-100/rx/unzoned-channels, m1-100/a.4#2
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

/// A Program Change of the Manager Channel is the zone's, one on a Member Channel in Mode 3 is
/// ignored, and one of a channel in no zone is that channel's.
///
/// Spec: m1-100/rx/program-change-on-manager
#[test]
fn a_program_change_reaches_the_zone_from_its_manager_alone() {
    let mut rig = Rig::lower_zone(3);
    for (on, number) in [(0, 48), (1, 49), (8, 50)] {
        let program = tutti_midi1::channel_voice::Message::ProgramChange(u7(number));
        rig.send(on, program);
    }
    let program = |on| {
        rig.receiver
            .general_midi()
            .program(channel(on))
            .number
            .get()
    };
    assert_eq!([0, 1, 2, 3, 4, 8].map(program), [48, 48, 48, 48, 0, 50]);
}

/// A zone's channels are Melody Channels: Channel 10 too, and a percussion Bank Select on the
/// Manager Channel changes no role. Out of the zone Channel 10 is a Rhythm Channel again.
#[test]
fn a_zones_channels_are_melody_channels() {
    let mut rig = Rig::new(general_midi());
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
    rig.receiver.stop_fading(member);
    rig.receiver.stop_fading(plain);
    assert_eq!(stopped(&rig.send(1, control_change(120, 0))), [member]);
    assert_eq!(stopped(&rig.send(5, control_change(120, 0))), [plain]);
}

/// Each message both kinds of Channel have is combined for each note: Pitch Bends add, the
/// greater pressure is taken and the Manager Channel's CC 74 offsets the Member Channel's.
/// After the Note Off the Manager Channel's still reach the note, and its Member Channel's no
/// longer do.
///
/// Spec: m1-100/rx/combine-manager-and-member, m1-100/rx/released-note
#[test]
fn bend_pressure_and_cc_74_combine_for_each_note() {
    let mut rig = Rig::lower_zone(3);
    let id = rig.strike(1, 60);
    rig.send(1, pressure(30));
    rig.send(0, pressure(80));
    rig.send(1, control_change(74, 90));
    rig.send(0, control_change(74, 74));
    rig.send(0, bend(0x3FFF));
    assert_eq!(rig.pitch(id), Some(62.0));
    assert_eq!(rig.pressure_and_timbre(id), Some((80, 100)));
    rig.lift(1, 60);
    rig.send(1, pressure(127));
    rig.send(1, control_change(74, 0));
    rig.send(1, bend(0x3FFF));
    assert_eq!(rig.pressure_and_timbre(id), Some((80, 100)));
    rig.send(0, pressure(10));
    rig.send(0, control_change(74, 64));
    rig.send(0, bend(0x2000));
    assert_eq!(rig.pitch(id), Some(60.0));
    assert_eq!(rig.pressure_and_timbre(id), Some((30, 90)));
}

/// A Manager Channel's Control Change and Program Change replace what every Channel of the zone
/// had, and a Member Channel's later Control Change replaces it on that Channel. A Member
/// Channel's Program Change is ignored.
///
/// Spec: m1-100/rx/zone-messages-on-members, m1-100/rx/program-change-on-manager, m1-100/2.3.3#1
#[test]
fn the_managers_controllers_and_program_replace_the_members() {
    let program = |number| tutti_midi1::channel_voice::Message::ProgramChange(u7(number));
    let mut rig = Rig::lower_zone(3);
    rig.send(2, control_change(1, 20));
    rig.send(0, control_change(1, 90));
    rig.send(0, program(48));
    let modulation = rig.state(0).modulation();
    for on in 1..=3 {
        assert_eq!(rig.state(on).modulation(), modulation, "{on}");
        let now = rig.receiver.general_midi().program(channel(on));
        assert_eq!(now.number, u7(48), "{on}");
    }
    rig.send(2, control_change(1, 20));
    rig.send(2, program(5));
    assert_ne!(rig.state(2).modulation(), modulation);
    assert_eq!(rig.state(1).modulation(), modulation);
    let now = rig.receiver.general_midi().program(channel(2));
    assert_eq!(now.number, u7(48));
}

/// Poly Pressure on the Manager Channel is for the notes of that Channel alone, a Member
/// Channel's is ignored, and so are All Sound Off and Mono Mode On on the Manager Channel.
///
/// Spec: m1-100/rx/no-poly-pressure-on-members, m1-100/rx/mode-messages-per-channel
#[test]
fn what_a_channel_of_a_zone_ignores_reaches_no_note() {
    let poly = |number, value| tutti_midi1::channel_voice::Message::PolyphonicKeyPressure {
        note: key(number),
        pressure: u7(value),
    };
    let mut rig = Rig::lower_zone(3);
    let member = rig.strike(1, 60);
    let manager = rig.strike(0, 60);
    rig.send(0, poly(60, 50));
    rig.send(1, poly(60, 90));
    assert_eq!(rig.pressure_and_timbre(member), Some((0, 64)));
    assert_eq!(rig.pressure_and_timbre(manager), Some((50, 64)));
    let events = rig.send(0, control_change(120, 0));
    assert_eq!(stopped(&events), [] as [u32; 0]);
    rig.send(0, control_change(126, 1));
    let another = rig.strike(1, 64);
    assert_eq!(rig.pitch(member), Some(60.0));
    assert_eq!(rig.pitch(another), Some(64.0));
}

/// A zone's note you stop fading counts as let go: its Member Channel's later messages no
/// longer move it.
///
/// Spec: m1-100/rx/released-note
#[test]
fn a_fading_zone_note_no_longer_follows_its_member_channel() {
    let mut rig = Rig::lower_zone(3);
    let id = rig.strike(1, 60);
    rig.receiver.stop_fading(id);
    rig.send(1, bend(0x3FFF));
    assert_eq!(rig.pitch(id), Some(60.0));
}

/// The channels `events` cuts.
fn cuts(events: &[Event<u32>]) -> Vec<u8> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::SoundOff { channel } => Some(channel.get()),
            _ => None,
        })
        .collect()
}

/// Each call that ends sounds at once cuts their channels: All Sound Off on a Member Channel
/// and on a Channel of no zone, and a System Reset all 16. The Manager Channel ignores All
/// Sound Off (M1-100 Appendix E), so it cuts nothing.
///
/// Spec: m1-100/e#sound-off
#[test]
fn a_caller_that_cuts_by_sound_off_alone_has_nothing_left() {
    let mut rig = Rig::lower_zone(3);
    rig.strike(1, 60);
    rig.strike(5, 62);
    assert_eq!(cuts(&rig.send(0, control_change(120, 0))), [0u8; 0]);
    assert_eq!(cuts(&rig.send(1, control_change(120, 0))), [1]);
    assert_eq!(cuts(&rig.send(5, control_change(120, 0))), [5]);

    rig.strike(1, 60);
    rig.receiver.system_reset();
    let events = rig.receiver.events();
    let all: Vec<u8> = (0..16).collect();
    assert_eq!(cuts(&events), all);
}

/// A System Reset clears every channel, those of no zone too, and the changes name them all.
#[test]
fn a_system_reset_names_every_channel() {
    let mut rig = Rig::lower_zone(7);
    let _ = rig.receiver.take_changes();
    rig.receiver.system_reset();
    assert_eq!(rig.receiver.take_changes().reset.len(), 16);
}
