//! The rows of M1-100 Appendix E and section 2 that say what a receiver takes and ignores.

use tutti_midi1::channel_voice::Message;
use tutti_midi1::control_change::ControllerNumber;
use tutti_ump::midi2::{ChannelVoice, ControlValue};

use crate::support::*;

/// A Pitch Bend Sensitivity of 0 and one of 96 semitones bend a zone's note by that much, on the
/// Manager Channel and on the Member Channels.
///
/// Spec: m1-100/2.1#range
#[test]
fn a_sensitivity_of_0_and_of_96_semitones_is_used() {
    for (manager, member) in [(96, 0), (0, 96)] {
        let mut rig = Rig::lower_zone(3);
        rig.registered(0, 0, manager);
        rig.registered(1, 0, member);
        let id = rig.strike(1, 12);
        rig.send(1, bend(0x3FFF));
        assert_eq!(rig.pitch(id), Some(12.0 + f64::from(member)));
        rig.send(1, bend(0x2000));
        rig.send(0, bend(0x3FFF));
        assert_eq!(rig.pitch(id), Some(12.0 + f64::from(manager)));
    }
}

/// In Mode 4 the Program Changes of the Manager and Member Channels apply in the order they
/// arrive.
///
/// Spec: m1-100/2.3.3#3
#[test]
fn program_changes_apply_in_order_in_mode_4() {
    let mut rig = Rig::lower_zone(3);
    rig.send(1, control_change(126, 1));
    let mut program = |on, number| {
        rig.send(on, Message::ProgramChange(u7(number)));
        [0, 1, 2, 3].map(|on| {
            let program = rig.receiver.general_midi().program(channel(on));
            program.number.get()
        })
    };
    assert_eq!(program(0, 10), [10, 10, 10, 10]);
    assert_eq!(program(1, 20), [10, 20, 10, 10]);
    assert_eq!(program(0, 30), [30, 30, 30, 30]);
    assert_eq!(program(2, 40), [30, 30, 40, 30]);
}

/// In Mode 3 a Bank Select on a Member Channel is ignored, as MIDI 1.0 sends it and as the
/// Control Change of MIDI 2.0.
///
/// Spec: m1-100/e#bank-select
#[test]
fn a_member_channels_bank_select_is_ignored_in_mode_3() {
    let mut rig = Rig::lower_zone(3);
    let before = rig.state(1);
    for controller in [0, 32] {
        rig.send(1, control_change(controller, 3));
        let controller = ControllerNumber::new(controller).unwrap();
        let value = ControlValue::from(u7(3));
        let voice = ChannelVoice::control_change(controller, value);
        assert_eq!(rig.receiver.read(channel(1), voice, 0), []);
    }
    assert_eq!(rig.state(1), before);
    // In Mode 4 a Program Change of that Channel then has none of it.
    rig.send(1, control_change(126, 1));
    rig.send(1, Message::ProgramChange(u7(5)));
    let bank = rig.receiver.general_midi().program(channel(1)).bank;
    assert_eq!(bank.msb.get(), 121);
}

/// Omni On is ignored on every Channel of a zone: it releases no note.
///
/// Spec: m1-100/e#omni-on-rx
#[test]
fn omni_on_is_ignored_on_every_channel_of_a_zone() {
    let mut rig = Rig::lower_zone(3);
    let ids = [1, 2, 3].map(|on| rig.strike(on, 60));
    for on in 0..=3 {
        assert_eq!(rig.send(on, control_change(125, 0)), [], "{on}");
    }
    assert_eq!(ids.map(|id| rig.zone_note(id)), [true; 3]);
}

/// A Manager Channel ignores Mono Mode On and Poly Mode On: no note is released, and the zone's
/// mode stays.
///
/// Spec: m1-100/e#mode-select
#[test]
fn a_manager_channel_ignores_mono_and_poly_mode_on() {
    for (switched, ignored, survives) in [(None, 126, true), (Some(126), 127, false)] {
        let mut rig = Rig::lower_zone(3);
        if let Some(controller) = switched {
            rig.send(1, control_change(controller, 1));
        }
        let first = rig.strike(1, 60);
        assert_eq!(rig.send(0, control_change(ignored, 1)), [], "{ignored}");
        assert!(rig.zone_note(first));
        rig.strike(1, 62);
        assert_eq!(rig.zone_note(first), survives, "{ignored}");
    }
}
