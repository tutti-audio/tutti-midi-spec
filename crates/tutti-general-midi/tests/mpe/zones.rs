//! Changes of zone, and the System messages.

use tutti_general_midi::channel::Role;
use tutti_mpe::Zones;
use tutti_mpe::zone::{Configuration, Kind, MemberCount};
use tutti_universal_sysex::{Universal, gm, universal};

use crate::support::*;

fn lower(members: u8) -> Zones {
    let count = MemberCount::new(members).unwrap();
    Zones::from_zone(Configuration::new(Kind::Lower, count).into())
}

/// A configuration message stops the notes of the channels that enter or leave, keeps those
/// of the others, and returns each changed channel to the device's status.
///
/// Spec: m1-100/rx/zone-change-stops-notes
#[test]
fn a_zone_change_stops_the_changed_channels_notes_and_resets_them() {
    let mut rig = Rig::new(config());
    rig.send(2, control_change(7, 10));
    let initial = rig.state(3).volume();
    let entering = rig.strike(2, 60);
    let staying = rig.strike(8, 62);
    assert_eq!(stopped(&rig.configure(0, 3)), [entering]);
    assert_eq!(rig.state(2).volume(), initial);
    let member = rig.strike(3, 64);
    let events = rig.configure(0, 1);
    assert_eq!(stopped(&events), [member]);
    assert_eq!(rig.pitch(staying), Some(62.0));
}

/// Zones the MPE Profile or the application sets act as a configuration message does, and a
/// message then moves a note's pitch by the zone's sensitivity.
///
/// Spec: m2-120/3.3#1
#[test]
fn zones_set_by_the_application_stop_notes_and_take_their_sensitivity() {
    let mut rig = Rig::new(config());
    let before = rig.strike(1, 60);
    let events = rig.receiver.set_layout(Some(lower(3))).to_vec();
    assert_eq!(stopped(&events), [before]);
    let id = rig.strike(1, 60);
    rig.send(1, bend(0x3FFF));
    assert_eq!(rig.pitch(id), Some(108.0));
    let events = rig.receiver.set_layout(None).to_vec();
    assert_eq!(stopped(&events), [id]);
    let plain = rig.strike(1, 60);
    rig.send(1, bend(0x3FFF));
    assert_eq!(rig.pitch(plain), Some(62.0));
    assert_eq!(rig.receiver.expression(plain), None);
}

/// A GM System On stops the notes and resets the controllers as ever, and leaves the zones,
/// their sensitivities and their channels' roles.
#[test]
fn a_system_on_keeps_the_zones_and_forgets_what_they_were_told() {
    let mut rig = Rig::lower_zone(15);
    rig.registered(1, 0, 12);
    rig.send(1, bend(0x3FFF));
    let old = rig.strike(1, 60);
    rig.universal(Universal::NonRealTime(universal::NonRealTime::GeneralMidi(
        gm::Mode::Level2SystemOn,
    )));
    assert_eq!(rig.receiver.expression(old), None);
    assert_eq!(
        rig.receiver
            .zones()
            .layout()
            .map(|zones| zones.zones().count()),
        Some(1)
    );
    assert_eq!(rig.receiver.general_midi().role(channel(9)), Role::Melody);
    let id = rig.strike(1, 60);
    assert_eq!(rig.pitch(id), Some(60.0));
    rig.send(1, bend(0x3FFF));
    assert_eq!(rig.pitch(id), Some(72.0));
}

/// `reset` leaves no zone; `forget_notes` leaves the zones and what they were told.
#[test]
fn reset_leaves_no_zone_and_forgetting_notes_leaves_it() {
    let mut rig = Rig::lower_zone(7);
    rig.send(1, bend(0x3FFF));
    let old = rig.strike(1, 60);
    rig.receiver.forget_notes();
    assert_eq!(rig.receiver.expression(old), None);
    let id = rig.strike(1, 60);
    assert_eq!(rig.pitch(id), Some(108.0));
    rig.receiver.reset();
    assert_eq!(rig.receiver.zones().layout(), None);
    assert_eq!(rig.receiver.general_midi().role(channel(9)), Role::Rhythm);
    let plain = rig.strike(1, 60);
    assert_eq!(rig.receiver.expression(plain), None);
}
