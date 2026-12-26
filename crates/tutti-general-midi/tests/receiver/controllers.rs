//! The controllers a receiver keeps for the instrument to read: how each starts, what it
//! takes and what returns it.

use super::*;

/// GM2 section 3.3.10: the Soft controller is off at first, values 0 to 63 are off and 64 to
/// 127 on; section 3.5.2 lists it at 0 after Reset All Controllers, and System On puts the
/// initial status back (section 4.9). A Rhythm Channel does not respond to it.
///
/// Spec: gm2/rx/soft-pedal
#[test]
fn the_soft_pedal_switches_at_64_and_starts_off() {
    let mut rig = Rig::new(config());
    let down = |rig: &Rig, on| rig.channel_notes().is_soft_down(channel(on));
    assert!(!down(&rig, 0));
    for (value, on) in [(63, false), (64, true), (127, true), (0, false)] {
        rig.send(0, control_change(67, value));
        assert_eq!(down(&rig, 0), on, "value {value}");
    }
    rig.send(0, control_change(67, 127));
    rig.send(0, control_change(121, 0));
    assert!(!down(&rig, 0), "Reset All Controllers");
    rig.send(0, control_change(67, 127));
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    assert!(!down(&rig, 0), "System On");
    rig.send(9, control_change(67, 127));
    assert!(!down(&rig, 9), "a Rhythm Channel");
}

/// A Control Change as a MIDI 1.0 value translates to it.
fn translated(controller: u8, value: u8) -> ChannelVoice {
    let controller = ControllerNumber::new(controller).unwrap();
    ChannelVoice::control_change(controller, ControlValue::from(u7(value)))
}

/// Where Sound Controller `number` of channel `on` moves a sound from its preset.
fn sound(rig: &Rig, on: u8, number: u8) -> f64 {
    let controller = ControllerNumber::new(number).unwrap();
    rig.state(on).sound_controller(controller).unwrap().get()
}

/// GM2 sections 3.3.11 to 3.3.18: each of CC 71 to 78 is 64, no change, at first, and moves
/// one way below it and the other above. RP-015 says Reset All Controllers does not reset the
/// Sound Controllers, CC 70 to 79; System On returns the initial status (section 4.9). A Rhythm
/// Channel does not respond.
///
/// Spec: gm2/rx/sound-controllers, m1/p.15#5, m1/p.16#1
#[test]
fn the_sound_controllers_start_at_no_change_and_only_system_on_returns_them() {
    let mut rig = Rig::new(config());
    for number in 71..=79 {
        assert_eq!(sound(&rig, 0, number), 0.0, "CC {number}");
        for (value, moved) in [(0, -1.0), (64, 0.0), (127, 1.0)] {
            rig.send(0, translated(number, value));
            assert_eq!(sound(&rig, 0, number), moved, "CC {number} {value}");
        }
    }
    rig.send(0, control_change(74, 32));
    assert_eq!(sound(&rig, 0, 74), -0.5);
    rig.send(0, control_change(121, 0));
    assert_eq!(sound(&rig, 0, 74), -0.5, "Reset All Controllers");
    assert_eq!(sound(&rig, 1, 74), 0.0, "another channel");
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    assert_eq!(sound(&rig, 0, 74), 0.0, "System On");
    rig.send(9, control_change(74, 127));
    assert_eq!(sound(&rig, 9, 74), 0.0, "a Rhythm Channel");
}

/// The Reverb and Chorus Send Levels of channel `on`, as 7-bit values.
fn sends(rig: &Rig, on: u8) -> [u8; 2] {
    let state = rig.state(on);
    [state.reverb_send(), state.chorus_send()].map(|value| value.to_u7().get())
}

/// GM2 sections 3.3.19 and 3.3.20: 40 and 0 at first, on every channel. Section 3.5.2: Reset
/// All Controllers does not reset them; System On returns the initial status (section 4.9).
///
/// Spec: gm2/rx/effect-sends
#[test]
fn the_effect_sends_are_kept_until_system_on() {
    let mut rig = Rig::new(config());
    for on in [0, 9] {
        assert_eq!(sends(&rig, on), [40, 0]);
        rig.send(on, translated(91, 100));
        rig.send(on, translated(93, 7));
        rig.send(on, translated(121, 0));
        assert_eq!(
            sends(&rig, on),
            [100, 7],
            "Reset All Controllers, channel {on}"
        );
    }
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    assert_eq!([sends(&rig, 0), sends(&rig, 9)], [[40, 0]; 2]);
}
