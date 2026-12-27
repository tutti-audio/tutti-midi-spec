//! The tables of the SP-MIDI Device 5-24 Note Profile for 3GPP (RP-035).

use tutti_general_midi::profile_3gpp::{
    is_listed, is_listed_universal, minimum_set_key, minimum_set_program,
};
use tutti_general_midi::slot_path;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::midi2::{ChannelVoice, ControlValue, Velocity};
use tutti_universal_sysex::controller_destination_setting as setting;
use tutti_universal_sysex::device_control::Message as DeviceControl;
use tutti_universal_sysex::device_control::global_parameter_control as global;
use tutti_universal_sysex::tuning::{self, Offsets, ScaleOctave};
use tutti_universal_sysex::{Universal, dls, gm, universal};

/// The melody programs of the minimum set (Figure 4), from 1 as the profile prints them.
const PROGRAMS: [u8; 13] = [1, 12, 17, 28, 34, 41, 49, 57, 67, 74, 82, 90, 115];
/// The percussion keys of the minimum set (Figure 5).
const KEYS: [u8; 13] = [36, 40, 42, 45, 46, 49, 50, 51, 54, 62, 64, 70, 75];

fn u7(value: u8) -> U7 {
    U7::new(value).unwrap()
}

/// The stand-in of program `number`, both from 1.
fn program(number: u8) -> Option<u8> {
    minimum_set_program(u7(number - 1)).map(|program| program.get() + 1)
}

/// Section 2.2.2 and Figure 6. A General MIDI 2 sound of another Bank Select LSB has the
/// program number of its General MIDI 1 sound, so it comes here by that number (section 2.2.3).
///
/// Spec: rp-035/2.2.2#1, rp-035/2.2.3#1
#[test]
fn a_program_is_stood_in_for_by_one_of_the_minimum_set() {
    let pinned = [
        (8, 1),
        (9, 12),
        (47, 12),
        (110, 17),
        (105, 28),
        (33, 34),
        (111, 41),
        (45, 49),
        (64, 57),
        (112, 67),
        (73, 74),
        (88, 82),
        (53, 90),
        (99, 12),
        (104, 90),
        (48, 115),
        (119, 115),
    ];
    for (number, stand_in) in pinned {
        assert_eq!(program(number), Some(stand_in), "{number}");
    }
    for number in 1..=119 {
        let stand_in = program(number).unwrap();
        assert!(PROGRAMS.contains(&stand_in), "{number}: {stand_in}");
    }
    for number in PROGRAMS {
        assert_eq!(program(number), Some(number));
    }
    for sound_effect in 120..=128 {
        assert_eq!(program(sound_effect), None, "{sound_effect}");
    }
}

/// Section 2.2.2 and Figure 7.
///
/// Spec: rp-035/2.2.2#2
#[test]
fn a_percussion_key_is_stood_in_for_by_one_of_the_minimum_set() {
    let stand_in =
        |key: u8| minimum_set_key(NoteNumber::new(key).unwrap()).map(|stand_in| stand_in.get());
    let pinned = [
        (35, 36),
        (38, 40),
        (80, 42),
        (47, 45),
        (72, 46),
        (48, 50),
        (57, 49),
        (59, 51),
        (39, 54),
        (78, 62),
        (79, 64),
        (73, 70),
        (37, 75),
        (77, 75),
    ];
    for (key, expected) in pinned {
        assert_eq!(stand_in(key), Some(expected), "{key}");
    }
    for key in 0..128 {
        match stand_in(key) {
            Some(found) => {
                assert!((35..=81).contains(&key) && KEYS.contains(&found), "{key}");
            }
            None => assert!(!(35..=81).contains(&key), "{key}"),
        }
    }
    for key in KEYS {
        assert_eq!(stand_in(key), Some(key));
    }
}

fn controller(number: u8) -> ChannelVoice {
    let number = ControllerNumber::new(number).unwrap();
    ChannelVoice::control_change(number, ControlValue::MIN)
}

fn registered(controller: Rpn) -> ChannelVoice {
    ChannelVoice::RegisteredController {
        controller,
        value: ControlValue::MIN,
    }
}

/// Section 3.1 and Figure 9.
///
/// Spec: rp-035/1#3
#[test]
fn the_channel_voice_messages_of_the_profile_are_listed() {
    let listed: Vec<u8> = (0..128)
        .filter(|&number| is_listed(&controller(number)))
        .collect();
    let mut expected = vec![0, 1, 5, 6, 7, 10, 11, 32, 38];
    expected.extend([64, 65, 66, 67, 71, 72, 73, 74, 75, 76, 77, 78, 91, 93]);
    expected.extend([100, 101, 120, 121, 123, 124, 125, 126, 127]);
    assert_eq!(listed, expected);

    let key = NoteNumber::new(60).unwrap();
    for message in [
        ChannelVoice::note_on(key, Velocity::CENTER),
        ChannelVoice::note_off(key, Velocity::CENTER),
        ChannelVoice::ProgramChange {
            program: u7(1),
            bank: None,
        },
        ChannelVoice::ChannelPressure(ControlValue::MAX),
        ChannelVoice::PitchBend(tutti_ump::midi2::BendValue::MAX),
        registered(Rpn::PITCH_BEND_SENSITIVITY),
        registered(Rpn::CHANNEL_FINE_TUNING),
        registered(Rpn::CHANNEL_COARSE_TUNING),
        registered(Rpn::MODULATION_DEPTH_RANGE),
        registered(Rpn::NULL),
    ] {
        assert!(is_listed(&message), "{message:?}");
    }
    for message in [
        ChannelVoice::PolyPressure {
            note: key,
            value: ControlValue::MAX,
        },
        ChannelVoice::PerNotePitchBend {
            note: key,
            value: tutti_ump::midi2::BendValue::MAX,
        },
        registered(Rpn::TUNING_PROGRAM_SELECT),
        ChannelVoice::RelativeRegisteredController {
            controller: Rpn::PITCH_BEND_SENSITIVITY,
            data: 1,
        },
    ] {
        assert!(!is_listed(&message), "{message:?}");
    }
}

fn device_control(message: DeviceControl) -> Universal {
    Universal::RealTime(universal::RealTime::DeviceControl(message))
}

fn effect(slot_path: global::SlotPath) -> Universal {
    let one_byte = global::ParameterIdWidth::new(1).unwrap();
    let message = global::Message::new(slot_path, one_byte, global::ValueWidth::new(1).unwrap());
    device_control(DeviceControl::GlobalParameterControl(message))
}

fn destination(source: setting::ControlSource) -> Universal {
    let message = setting::Message::new(source, MidiChannel::MIN);
    Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message))
}

/// Figure 10.
///
/// Spec: rp-035/1#3
#[test]
fn the_universal_messages_of_the_profile_are_listed() {
    let one_byte = ScaleOctave {
        channels: core::iter::once(MidiChannel::MIN).collect(),
        offsets: Offsets::<U7>::ZERO,
    };
    let two_byte = ScaleOctave {
        channels: one_byte.channels,
        offsets: Offsets::<U14>::ZERO,
    };
    let tuned = |message| Universal::RealTime(universal::RealTime::MidiTuningStandard(message));
    let modulation = setting::ControllerNumber::new(1).unwrap();
    for message in [
        device_control(DeviceControl::MasterVolume(U14::MAX)),
        device_control(DeviceControl::MasterFineTuning(U14::MIN)),
        device_control(DeviceControl::MasterCoarseTuning(u7(64))),
        effect(slot_path::reverb()),
        effect(slot_path::chorus()),
        destination(setting::ControlSource::ChannelPressure),
        destination(setting::ControlSource::ControlChange(modulation)),
        tuned(tuning::RealTime::ScaleOctaveTuning1Byte(one_byte)),
        Universal::NonRealTime(universal::NonRealTime::GeneralMidi(gm::Mode::SystemOn)),
        Universal::NonRealTime(universal::NonRealTime::GeneralMidi(gm::Mode::SystemOff)),
    ] {
        assert!(is_listed_universal(&message), "{message:?}");
    }
    for message in [
        device_control(DeviceControl::MasterBalance(U14::MIN)),
        effect(global::SlotPath::top()),
        destination(setting::ControlSource::PolyKeyPressure),
        tuned(tuning::RealTime::ScaleOctaveTuning2Byte(two_byte)),
        Universal::NonRealTime(universal::NonRealTime::Dls(dls::Message::On)),
    ] {
        assert!(!is_listed_universal(&message), "{message:?}");
    }
}
