use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::reset_all_controllers;
use tutti_ump::midi2;
use tutti_ump::midi2::BendValue;
use tutti_ump::midi2::ControlValue;

use super::*;

#[test]
fn a_mode_message_is_the_control_change_of_120_to_127_but_122() {
    let numbers = Message::ALL.map(|m| m.controller().get());
    assert_eq!(numbers, [120, 121, 123, 124, 125, 126, 127]);
    for m in Message::ALL {
        assert_eq!(Message::from_controller(m.controller()), Some(m));
    }
    assert_eq!(
        Message::from_controller(ControllerNumber::LOCAL_CONTROL),
        None
    );
    assert_eq!(
        Message::from_controller(ControllerNumber::CHANNEL_VOLUME),
        None
    );
}

/// M2-121 §5.1.4.2, M2-125 §5.3.2: a reset happens on `0x00000000` only; Channel Pressure goes to
/// `0`, Pitch Bend to the centre, and Program Change, Bank Select (0/32), Volume (7), Pan (10) and
/// Expression (11) are not reset.
/// Spec: m2-121/5.1.4.2#1, m2-121/5.1.4.2#2, m2-125/5.3.2#1, m2-125/5.3.2#2
#[test]
fn reset_all_controllers_resets_all_but_program_bank_volume_pan_and_expression() {
    assert!(ResetAllControllers::applies(ControlValue::new(0)));
    assert!(!ResetAllControllers::applies(ControlValue::new(1)));
    // The MIDI 1.0 values RP-015 gives, scaled to MIDI 2.0 words.
    assert_eq!(
        ControlValue::from(reset_all_controllers::CHANNEL_PRESSURE).get(),
        0
    );
    assert_eq!(
        BendValue::from(reset_all_controllers::PITCH_BEND).get(),
        0x8000_0000
    );
    let kept: Vec<u8> = (0..=127)
        .filter(|&n| {
            let voice = midi2::ChannelVoice::control_change(
                ControllerNumber::new(n).unwrap(),
                ControlValue::MAX,
            );
            ResetAllControllers::keeps(voice)
        })
        .collect();
    assert_eq!(kept, [0, 7, 10, 11, 32]);
    let program = midi2::ChannelVoice::ProgramChange {
        program: tutti_midi1::U7::MIN,
        bank: None,
    };
    assert!(ResetAllControllers::keeps(program));
    assert!(!ResetAllControllers::keeps(
        midi2::ChannelVoice::ChannelPressure(ControlValue::MAX)
    ));
}
