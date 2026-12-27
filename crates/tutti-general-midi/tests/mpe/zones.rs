//! Changes of zone, and the System messages.

use tutti_general_midi::channel::Role;
use tutti_general_midi::mpe::Receiver;
use tutti_general_midi::system_message::Status;
use tutti_midi_set::Set;
use tutti_mpe::Zones;
use tutti_mpe::zone::{Configuration, Kind, MemberCount};
use tutti_ump::{Group, Message};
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
    rig.receiver.set_layout(Some(lower(3)));
    let events = rig.receiver.events();
    assert_eq!(stopped(&events), [before]);
    let id = rig.strike(1, 60);
    rig.send(1, bend(0x3FFF));
    assert_eq!(rig.pitch(id), Some(108.0));
    rig.receiver.set_layout(None);
    let events = rig.receiver.events();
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
    let mut rig = Rig::general_midi_zone(15);
    rig.registered(1, 0, 12);
    rig.send(1, bend(0x3FFF));
    let old = rig.strike(1, 60);
    rig.universal(Universal::NonRealTime(universal::NonRealTime::GeneralMidi(
        gm::Mode::Level2SystemOn,
    )));
    assert_eq!(rig.receiver.expression(old), None);
    assert_eq!(
        rig.receiver.layout().map(|zones| zones.zones().count()),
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
    let mut rig = Rig::general_midi_zone(7);
    rig.send(1, bend(0x3FFF));
    let old = rig.strike(1, 60);
    rig.receiver.forget_notes();
    assert_eq!(rig.receiver.expression(old), None);
    let id = rig.strike(1, 60);
    assert_eq!(rig.pitch(id), Some(108.0));
    rig.receiver.reset();
    assert_eq!(rig.receiver.layout(), None);
    assert_eq!(rig.receiver.general_midi().role(channel(9)), Role::Rhythm);
    let plain = rig.strike(1, 60);
    assert_eq!(rig.receiver.expression(plain), None);
}

/// A device may be in MPE mode at power-up (M1-100 section 2.2.2), and `reset` is that fresh
/// start: the zones the instrument configured are back, with their default sensitivities,
/// whatever a message or a caller has put in force since. GM System On leaves the zones in
/// force.
/// Spec: m1-100/2.2.2
#[test]
fn reset_returns_to_the_zones_the_instrument_configured() {
    let mut rig = Rig::new(config());
    rig.receiver = Receiver::new(Group::MIN, config()).with_initialized_layout(Some(lower(7)));
    assert_eq!(rig.receiver.layout(), Some(lower(7)));

    rig.registered(1, 0, 12);
    rig.configure(0, 3);
    rig.universal(Universal::NonRealTime(universal::NonRealTime::GeneralMidi(
        gm::Mode::Level2SystemOn,
    )));
    assert_eq!(rig.receiver.layout(), Some(lower(3)));

    rig.receiver.reset();
    assert_eq!(rig.receiver.layout(), Some(lower(7)));
    assert_eq!(rig.receiver.general_midi().role(channel(7)), Role::Melody);
    let id = rig.strike(7, 60);
    rig.send(7, bend(0x3FFF));
    assert_eq!(rig.pitch(id), Some(108.0));

    // A configuration that turns every zone off is undone as well.
    rig.configure(0, 0);
    rig.receiver.reset();
    assert_eq!(rig.receiver.layout(), Some(lower(7)));
}

/// A System Reset returns the device to its power-up condition: every sounding note is
/// stopped, a zone's and another's, held by the damper or not, and the zones are those the
/// instrument is in at power-up (M1-100 section 2.2.2), with nothing a message set since.
///
/// Spec: gm2/rx/system-reset, m1/rx/system-reset
#[test]
fn a_system_reset_stops_every_note_and_returns_to_the_power_up_zones() {
    let mut rig = Rig::new(config());
    rig.receiver = Receiver::new(Group::MIN, config()).with_initialized_layout(Some(lower(7)));
    rig.configure(0, 3);
    rig.registered(1, 0, 12);
    rig.send(0, control_change(64, 127));
    let zoned = rig.strike(1, 60);
    let melody = rig.strike(5, 62);
    let rhythm = rig.strike(9, 38);
    rig.lift(5, 62);
    // RPN 6 is selected on the Manager Channel with no Data Entry yet.
    rig.send(0, control_change(101, 0));
    rig.send(0, control_change(100, 6));

    rig.receiver.system_reset();
    let events = rig.receiver.events();
    assert_eq!(stopped(&events), [zoned, melody, rhythm]);
    assert_eq!(rig.receiver.general_midi().status(), Status::Initialized);
    assert_eq!(rig.receiver.layout(), Some(lower(7)));
    for id in [zoned, melody, rhythm] {
        assert_eq!(rig.pitch(id), None);
    }
    rig.send(0, control_change(6, 2));
    assert_eq!(rig.receiver.layout(), Some(lower(7)));
    let id = rig.strike(1, 60);
    rig.send(1, bend(0x3FFF));
    assert_eq!(rig.pitch(id), Some(108.0));
    assert_eq!(released(&rig.send(1, note_off(60))), [id]);
}

/// An instrument that is in no MPE mode at power-up is in none after a System Reset.
///
/// Spec: gm2/rx/system-reset
#[test]
fn a_system_reset_of_an_instrument_with_no_initialized_zone_leaves_none() {
    let mut rig = Rig::general_midi_zone(7);
    let zoned = rig.strike(1, 60);
    rig.receiver.system_reset();
    assert_eq!(stopped(&rig.receiver.events()), [zoned]);
    assert_eq!(rig.receiver.layout(), None);
    assert_eq!(rig.receiver.general_midi().role(channel(9)), Role::Rhythm);
}

/// A successor built with the same initialized zones starts in them, so a chase turns off
/// those this receiver no longer has.
#[test]
fn a_chase_turns_off_the_initialized_zones_that_are_gone() {
    let fresh = || Receiver::new(Group::MIN, config()).with_initialized_layout(Some(lower(7)));
    let mut old = Rig::new(config());
    old.receiver = fresh();
    old.configure(0, 0);
    let mut successor = Rig::new(config());
    successor.receiver = fresh();
    old.receiver.chase(|ump| {
        if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() {
            successor
                .receiver
                .receive(address.channel, voice, 0, |_| None);
        }
    });
    let id = successor.strike(1, 60);
    assert_eq!(successor.receiver.expression(id), None);
}

/// A GM System message sets the zones up again though the device is in that status already:
/// the sensitivities stand, Channel 10 is a melody Channel, and the mode is the configured one.
#[test]
fn a_second_system_on_sets_the_zones_up_again() {
    let system_on = Universal::NonRealTime(universal::NonRealTime::GeneralMidi(
        gm::Mode::Level2SystemOn,
    ));
    let mut rig = Rig::general_midi_zone(15);
    rig.universal(system_on);
    rig.registered(0, 0, 12);
    rig.send(1, control_change(126, 1));
    rig.universal(system_on);
    assert_eq!(rig.receiver.general_midi().role(channel(9)), Role::Melody);
    let first = rig.strike(9, 60);
    rig.strike(9, 62);
    assert!(rig.zone_note(first), "Mode 4 is over");
    rig.send(0, bend(0x3FFF));
    assert_eq!(rig.pitch(first), Some(72.0));
}

/// Setting the zones in use again stops no note and clears no Channel.
#[test]
fn setting_the_same_zones_changes_nothing_of_their_channels() {
    let mut rig = Rig::lower_zone(3);
    let id = rig.strike(1, 60);
    rig.send(1, bend(0x3FFF));
    rig.send(0, control_change(7, 30));
    let before = [0, 1, 2, 3].map(|on| rig.state(on));
    rig.receiver.take_changes();
    rig.receiver.set_layout(Some(lower(3)));
    assert_eq!(rig.receiver.events(), []);
    assert_eq!(rig.receiver.take_changes().reset, Set::EMPTY);
    assert!(rig.zone_note(id));
    assert_eq!(rig.pitch(id), Some(108.0));
    assert_eq!([0, 1, 2, 3].map(|on| rig.state(on)), before);
}
