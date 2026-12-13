use tutti_midi1::channel_voice::ControllerNumber;
use tutti_ump::channel_voice;
use tutti_ump::channel_voice::ControlValue;
use tutti_ump::midi2;

use super::*;

#[test]
fn a_mode_message_is_the_control_change_of_120_to_127_but_122() {
    let numbers = ModeMessage::ALL.map(|m| m.controller().get());
    assert_eq!(numbers, [120, 121, 123, 124, 125, 126, 127]);
    for m in ModeMessage::ALL {
        assert_eq!(ModeMessage::of_controller(m.controller()), Some(m));
    }
    assert_eq!(
        ModeMessage::of_controller(ControllerNumber::LOCAL_CONTROL),
        None
    );
    assert_eq!(ModeMessage::of_controller(ControllerNumber::VOLUME), None);
    let message =
        midi2::ChannelVoice::control_change(ControllerNumber::ALL_NOTES_OFF, ControlValue::MIN);
    assert_eq!(
        ModeMessage::of_voice(message),
        Some(ModeMessage::AllNotesOff)
    );
    assert_eq!(
        ModeMessage::of_voice(midi2::ChannelVoice::ChannelPressure(ControlValue::MIN)),
        None
    );
}

/// M2-121 §5.1.4.2, M2-125 §5.3.2: a reset happens on `0x00000000` only; Channel Pressure goes to
/// `0`, Pitch Bend to the centre, and Program Change, Bank Select (0/32), Volume (7), Pan (10) and
/// Expression (11) are not reset.
/// Spec: m2-121/5.1.4.2#1, m2-121/5.1.4.2#2, m2-125/5.3.2#1, m2-125/5.3.2#2
#[test]
fn reset_all_controllers_resets_all_but_program_bank_volume_pan_and_expression() {
    assert!(ProfileReset::applies(ControlValue::new(0)));
    assert!(!ProfileReset::applies(ControlValue::new(1)));
    assert_eq!(
        channel_voice::ResetAllControllers::CHANNEL_PRESSURE.get(),
        0
    );
    assert_eq!(
        channel_voice::ResetAllControllers::PITCH_BEND.get(),
        0x8000_0000
    );
    let kept: Vec<u8> = (0..=127)
        .filter(|&n| {
            let voice = midi2::ChannelVoice::control_change(
                ControllerNumber::new(n).unwrap(),
                ControlValue::MAX,
            );
            ProfileReset::keeps(voice)
        })
        .collect();
    assert_eq!(kept, [0, 7, 10, 11, 32]);
    let program = midi2::ChannelVoice::ProgramChange {
        program: tutti_midi1::U7::MIN,
        bank: None,
    };
    assert!(ProfileReset::keeps(program));
    assert!(!ProfileReset::keeps(midi2::ChannelVoice::ChannelPressure(
        ControlValue::MAX
    )));
}

#[test]
fn the_channel_modes_are_numbered_1_to_4() {
    assert_eq!(ChannelMode::OmniOffPoly.number(), 3);
    assert_eq!(ChannelMode::OmniOnPoly.number(), 1);
    assert_eq!(ChannelMode::OmniOnMono.number(), 2);
    assert_eq!(ChannelMode::OmniOffMono.number(), 4);
}
