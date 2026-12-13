use tutti_midi1::channel_voice::Rpn;
use tutti_midi1::{MidiChannel, U7};

use super::super::*;
use tutti_midi_ci::testing::{channel, profile_table};
use tutti_midi_ci::*;

#[test]
fn the_profile_id_is_7e_22_00_01_01() {
    // M2-122 Table 4.
    assert_eq!(
        RotarySpeaker::PROFILE.to_bytes(),
        [0x7E, 0x22, 0x00, 0x01, 0x01]
    );
}

/// M2-122 Table 5 and Table 6, one row per Registered Controller: the index
/// under bank 0x60, the default value.
const CONTROLS: [(RotaryControl, u8, u32); 14] = [
    (RotaryControl::Speed, 0x20, 0x0000_0000),
    (RotaryControl::Effect, 0x21, 0xFFFF_FFFF),
    (RotaryControl::Brake, 0x22, 0x0000_0000),
    (RotaryControl::HornSlowSpeed, 0x23, 0x8000_0000),
    (RotaryControl::HornFastSpeed, 0x24, 0x8000_0000),
    (RotaryControl::WooferSlowSpeed, 0x25, 0x8000_0000),
    (RotaryControl::WooferFastSpeed, 0x26, 0x8000_0000),
    (RotaryControl::HornAccelerateTime, 0x27, 0x8000_0000),
    (RotaryControl::HornDecelerateTime, 0x28, 0x8000_0000),
    (RotaryControl::WooferAccelerateTime, 0x29, 0x8000_0000),
    (RotaryControl::WooferDecelerateTime, 0x2A, 0x8000_0000),
    (RotaryControl::HornLevel, 0x2B, 0xC800_0000),
    (RotaryControl::WooferLevel, 0x2C, 0xC800_0000),
    (RotaryControl::Overdrive, 0x2D, 0x0000_0000),
];

#[test]
fn each_control_matches_its_row_of_the_tables() {
    assert_eq!(CONTROLS.map(|r| r.0), RotaryControl::ALL);
    for (control, index, default) in CONTROLS {
        let rc = Rpn::new(U7::new(0x60).unwrap(), U7::new(index).unwrap());
        assert_eq!(control.controller(), rc, "{control:?}");
        assert_eq!(RotaryControl::of_controller(rc), Some(control));
        assert_eq!(control.default_value().get(), default, "{control:?}");
    }
    assert_eq!(
        RotaryControl::of_controller(Rpn::new(U7::new(0x60).unwrap(), U7::new(0x2E).unwrap())),
        None
    );
    assert_eq!(
        RotaryControl::of_controller(Rpn::new(U7::new(0x61).unwrap(), U7::new(0x20).unwrap())),
        None
    );
}

#[test]
fn only_speed_is_required_and_the_value_kinds_follow_the_tables() {
    // §3.2.1: the speed; §3.2.2: the rest are optional.
    let required: Vec<_> = RotaryControl::ALL
        .into_iter()
        .filter(|c| c.is_required())
        .collect();
    assert_eq!(required, [RotaryControl::Speed]);
    let kinds = [
        RotaryValue::Switch(SwitchMeaning::SlowFast),
        RotaryValue::Switch(SwitchMeaning::OffOn),
        RotaryValue::Switch(SwitchMeaning::RotateStop),
        RotaryValue::Speed,
        RotaryValue::Speed,
        RotaryValue::Speed,
        RotaryValue::Speed,
        RotaryValue::Speed,
        RotaryValue::Speed,
        RotaryValue::Speed,
        RotaryValue::Speed,
        RotaryValue::Level,
        RotaryValue::Level,
        RotaryValue::Level,
    ];
    assert_eq!(RotaryControl::ALL.map(RotaryControl::value_kind), kinds);
}

#[test]
fn the_profile_is_per_channel_and_only_an_enabled_one_counts() {
    let on = profile_table(channel(2), RotarySpeaker::PROFILE, true);
    assert!(RotarySpeaker::enabled_on(&on, MidiChannel::new(2).unwrap()));
    assert!(!RotarySpeaker::enabled_on(
        &on,
        MidiChannel::new(3).unwrap()
    ));
    let off = profile_table(channel(2), RotarySpeaker::PROFILE, false);
    assert!(!RotarySpeaker::enabled_on(
        &off,
        MidiChannel::new(2).unwrap()
    ));
    let group = profile_table(CiDeviceId::Group, RotarySpeaker::PROFILE, true);
    assert!(!RotarySpeaker::enabled_on(
        &group,
        MidiChannel::new(2).unwrap()
    ));
}

/// M2-122 §4.2.3.1 (§3.2.3.1 of the body): Reset All Controllers sets every control to its
/// default of Tables 5 and 6.
/// Spec: m2-122/3.2.3.1#1
#[test]
fn reset_all_controllers_sets_each_control_to_its_default() {
    let reset: Vec<(RotaryControl, u32)> = RotarySpeaker::reset_all_controllers()
        .map(|(control, value)| (control, value.get()))
        .collect();
    let table: Vec<(RotaryControl, u32)> = CONTROLS.iter().map(|r| (r.0, r.2)).collect();
    assert_eq!(reset, table);
}
