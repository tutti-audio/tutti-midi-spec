use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::profile_configuration::initiator as ci_profile_initiator;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7};

use super::*;
use Function as F;
use tutti_midi_ci::testing::channel;
use tutti_midi_ci::testing::profile_table;

fn destination_of(n: u8) -> Destination {
    Destination::from(ControllerNumber::new(n).unwrap())
}

/// Spec: m2-113/2.2#1
#[test]
fn the_profile_id_is_7e_21_00_01_and_the_level() {
    // M2-113 §2.2.
    assert_eq!(
        Level::MeetsMinimumRequirements.profile_id().to_bytes(),
        [0x7E, 0x21, 0x00, 0x01, 0x01]
    );
    assert_eq!(
        Level::Partial.profile_id().to_bytes(),
        [0x7E, 0x21, 0x00, 0x01, 0x00]
    );
}

fn table_with(address: DeviceId, level: Level, enabled: bool) -> ci_profile_initiator::Table {
    profile_table(address, level.profile_id(), enabled)
}

/// Spec: m2-113/2.2.1#1
#[test]
fn the_profile_is_per_channel_and_only_an_enabled_one_counts() {
    // M2-113 §2.2.1: the Destination is a channel; §2.3: enabled by Set Profile On.
    let ch = MidiChannel::new(3).unwrap();
    for level in [Level::Partial, Level::MeetsMinimumRequirements] {
        assert_eq!(
            Level::enabled_level_on(&table_with(channel(3), level, true), ch),
            Some(level)
        );
        assert_eq!(
            Level::enabled_level_on(
                &table_with(channel(3), level, true),
                MidiChannel::new(4).unwrap()
            ),
            None
        );
        assert_eq!(
            Level::enabled_level_on(&table_with(channel(3), level, false), ch),
            None
        );
    }
}

/// Spec: m2-113/2.2.1#1
#[test]
fn a_group_wide_enable_is_not_a_channel_enable() {
    let table = table_with(DeviceId::Group, Level::MeetsMinimumRequirements, true);
    assert_eq!(
        Level::enabled_level_on(&table, MidiChannel::new(0).unwrap()),
        None
    );
}

#[test]
fn a_number_32_above_a_fine_control_is_its_lsb_with_the_same_function_and_reset() {
    // Appendix A rows 32 to 63: the LSB for Control 0 to 31.
    for n in 0..32 {
        let (msb, lsb) = (destination_of(n), destination_of(n + 32));
        assert_eq!(msb.used_as(), UsedAs::Msb, "CC {n}");
        assert_eq!(lsb.used_as(), UsedAs::Lsb, "CC {}", n + 32);
        assert_eq!(
            (msb.function(), msb.initial_value(), msb.value()),
            (lsb.function(), lsb.initial_value(), lsb.value()),
            "CC {n} and CC {}",
            n + 32
        );
    }
}

#[test]
fn the_table_has_one_row_per_number_in_order() {
    let rows: Vec<u8> = Destination::all().map(|r| r.controller().get()).collect();
    assert_eq!(rows, (0..=127).collect::<Vec<u8>>());
}

/// Appendix A, one row per number: function, value, part, Reset All Controllers.
const APPENDIX_A: [(F, Value, UsedAs, InitialValue); 128] = [
    // 0
    (
        F::BankSelect,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DoNotSet,
    ),
    // 1
    (
        F::ModulationWheel,
        Value::Range,
        UsedAs::Msb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 2
    (
        F::BreathController,
        Value::Range,
        UsedAs::Msb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 3
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 4
    (
        F::FootController,
        Value::Range,
        UsedAs::Msb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 5
    (
        F::PortamentoTime,
        Value::Range,
        UsedAs::Msb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 6
    (
        F::DataEntry,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DoNotSet,
    ),
    // 7
    (
        F::ChannelVolume,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DoNotSet,
    ),
    // 8
    (
        F::Balance,
        Value::Range,
        UsedAs::Msb,
        InitialValue::To(U7::new(64).unwrap()),
    ),
    // 9
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 10
    (F::Pan, Value::Range, UsedAs::Msb, InitialValue::DoNotSet),
    // 11
    (
        F::Expression,
        Value::Range,
        UsedAs::Msb,
        InitialValue::To(U7::new(127).unwrap()),
    ),
    // 12
    (
        F::EffectControl1,
        Value::Range,
        UsedAs::Msb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 13
    (
        F::EffectControl2,
        Value::Range,
        UsedAs::Msb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 14
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 15
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 16
    (
        F::GeneralPurposeController1,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 17
    (
        F::GeneralPurposeController2,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 18
    (
        F::GeneralPurposeController3,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 19
    (
        F::GeneralPurposeController4,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 20
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 21
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 22
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 23
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 24
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 25
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 26
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 27
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 28
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 29
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 30
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 31
    (
        F::Undefined,
        Value::Range,
        UsedAs::Msb,
        InitialValue::DeviceSpecific,
    ),
    // 32
    (
        F::BankSelect,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 33
    (
        F::ModulationWheel,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 34
    (
        F::BreathController,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 35
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 36
    (
        F::FootController,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 37
    (
        F::PortamentoTime,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 38
    (
        F::DataEntry,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 39
    (
        F::ChannelVolume,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 40
    (
        F::Balance,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::To(U7::new(64).unwrap()),
    ),
    // 41
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 42
    (F::Pan, Value::Range, UsedAs::Lsb, InitialValue::DoNotSet),
    // 43
    (
        F::Expression,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::To(U7::new(127).unwrap()),
    ),
    // 44
    (
        F::EffectControl1,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 45
    (
        F::EffectControl2,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 46
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 47
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 48
    (
        F::GeneralPurposeController1,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 49
    (
        F::GeneralPurposeController2,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 50
    (
        F::GeneralPurposeController3,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 51
    (
        F::GeneralPurposeController4,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 52
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 53
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 54
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 55
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 56
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 57
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 58
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 59
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 60
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 61
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 62
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 63
    (
        F::Undefined,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 64
    (
        F::DamperPedal,
        Value::Switch,
        UsedAs::Neither,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 65
    (
        F::PortamentoOnOff,
        Value::Switch,
        UsedAs::Neither,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 66
    (
        F::Sostenuto,
        Value::Switch,
        UsedAs::Neither,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 67
    (
        F::SoftPedal,
        Value::Switch,
        UsedAs::Neither,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 68
    (
        F::LegatoFootswitch,
        Value::LegatoSwitch,
        UsedAs::Neither,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 69
    (
        F::Hold2,
        Value::Switch,
        UsedAs::Neither,
        InitialValue::To(U7::new(0).unwrap()),
    ),
    // 70
    (
        F::SoundVariation,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 71
    (
        F::Resonance,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 72
    (
        F::ReleaseTime,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 73
    (
        F::AttackTime,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 74
    (
        F::Brightness,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 75
    (
        F::DecayTime,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 76
    (
        F::VibratoRate,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 77
    (
        F::VibratoDepth,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 78
    (
        F::VibratoDelay,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 79
    (
        F::SoundController10,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 80
    (
        F::GeneralPurposeController5,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 81
    (
        F::GeneralPurposeController6,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 82
    (
        F::GeneralPurposeController7,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 83
    (
        F::GeneralPurposeController8,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DeviceSpecific,
    ),
    // 84
    (
        F::PortamentoControl,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 85
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 86
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 87
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 88
    (
        F::HighResolutionVelocityPrefix,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::DoNotSet,
    ),
    // 89
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 90
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 91
    (
        F::Effects1Depth,
        Value::Range,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 92
    (
        F::Effects2Depth,
        Value::Range,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 93
    (
        F::Effects3Depth,
        Value::Range,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 94
    (
        F::Effects4Depth,
        Value::Range,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 95
    (
        F::Effects5Depth,
        Value::Range,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 96
    (
        F::DataIncrement,
        Value::NotApplicable,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 97
    (
        F::DataDecrement,
        Value::NotApplicable,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 98
    (
        F::NonRegisteredParameterNumber,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::To(U7::new(127).unwrap()),
    ),
    // 99
    (
        F::NonRegisteredParameterNumber,
        Value::Range,
        UsedAs::Msb,
        InitialValue::To(U7::new(127).unwrap()),
    ),
    // 100
    (
        F::RegisteredParameterNumber,
        Value::Range,
        UsedAs::Lsb,
        InitialValue::To(U7::new(127).unwrap()),
    ),
    // 101
    (
        F::RegisteredParameterNumber,
        Value::Range,
        UsedAs::Msb,
        InitialValue::To(U7::new(127).unwrap()),
    ),
    // 102
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 103
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 104
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 105
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 106
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 107
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 108
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 109
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 110
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 111
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 112
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 113
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 114
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 115
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 116
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 117
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 118
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 119
    (
        F::Undefined,
        Value::Undefined,
        UsedAs::Neither,
        InitialValue::DeviceSpecific,
    ),
    // 120
    (
        F::AllSoundOff,
        Value::Zero,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 121
    (
        F::ResetAllControllers,
        Value::Zero,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 122
    (
        F::LocalControl,
        Value::OnOff127,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 123
    (
        F::AllNotesOff,
        Value::Zero,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 124
    (
        F::OmniModeOff,
        Value::Zero,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 125
    (
        F::OmniModeOn,
        Value::Zero,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 126
    (
        F::MonoModeOn,
        Value::ChannelCount,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
    // 127
    (
        F::PolyModeOn,
        Value::Zero,
        UsedAs::Neither,
        InitialValue::DoNotSet,
    ),
];

/// Spec: m2-113/2.3#1, m2-113/2.3#3
#[test]
fn every_row_is_the_one_appendix_a_gives() {
    // Swapping any two rows of the table fails here.
    for (n, (function, value, part, reset)) in APPENDIX_A.into_iter().enumerate() {
        let row = destination_of(u8::try_from(n).unwrap());
        assert_eq!(row.controller().get() as usize, n);
        assert_eq!(
            (
                row.function(),
                row.value(),
                row.used_as(),
                row.initial_value()
            ),
            (function, value, part, reset),
            "CC {n}"
        );
    }
}

#[test]
fn a_function_has_the_name_cc_number_gives_its_number() {
    // One name per concept: a number `ControllerNumber` names has the function of the same name.
    for (number, function) in [
        (ControllerNumber::BANK_SELECT, F::BankSelect),
        (ControllerNumber::MODULATION_WHEEL, F::ModulationWheel),
        (ControllerNumber::BREATH_CONTROLLER, F::BreathController),
        (ControllerNumber::FOOT_CONTROLLER, F::FootController),
        (ControllerNumber::PORTAMENTO_TIME, F::PortamentoTime),
        (ControllerNumber::DATA_ENTRY_MSB, F::DataEntry),
        (ControllerNumber::CHANNEL_VOLUME, F::ChannelVolume),
        (ControllerNumber::BALANCE, F::Balance),
        (ControllerNumber::PAN, F::Pan),
        (ControllerNumber::EXPRESSION, F::Expression),
        (ControllerNumber::BANK_SELECT_LSB, F::BankSelect),
        (ControllerNumber::DATA_ENTRY_LSB, F::DataEntry),
        (ControllerNumber::SOUND_CONTROLLER_2, F::Resonance),
        (ControllerNumber::SOUND_CONTROLLER_3, F::ReleaseTime),
        (ControllerNumber::SOUND_CONTROLLER_4, F::AttackTime),
        (ControllerNumber::SOUND_CONTROLLER_5, F::Brightness),
        (ControllerNumber::DAMPER_PEDAL, F::DamperPedal),
        (ControllerNumber::PORTAMENTO_ON_OFF, F::PortamentoOnOff),
        (ControllerNumber::SOSTENUTO, F::Sostenuto),
        (ControllerNumber::SOFT_PEDAL, F::SoftPedal),
        (ControllerNumber::LEGATO_FOOTSWITCH, F::LegatoFootswitch),
        (ControllerNumber::PORTAMENTO_CONTROL, F::PortamentoControl),
        (
            ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX,
            F::HighResolutionVelocityPrefix,
        ),
        (ControllerNumber::ALL_SOUND_OFF, F::AllSoundOff),
        (
            ControllerNumber::RESET_ALL_CONTROLLERS,
            F::ResetAllControllers,
        ),
        (ControllerNumber::ALL_NOTES_OFF, F::AllNotesOff),
        (ControllerNumber::EFFECTS_1_DEPTH, F::Effects1Depth),
        (ControllerNumber::EFFECTS_3_DEPTH, F::Effects3Depth),
        (ControllerNumber::NRPN_LSB, F::NonRegisteredParameterNumber),
        (ControllerNumber::NRPN_MSB, F::NonRegisteredParameterNumber),
        (ControllerNumber::RPN_LSB, F::RegisteredParameterNumber),
        (ControllerNumber::RPN_MSB, F::RegisteredParameterNumber),
    ] {
        assert_eq!(Destination::from(number).function(), function, "{number:?}");
    }
}

#[test]
fn the_part_of_a_fine_control_follows_cc_number_lsb() {
    for n in 0..32 {
        let msb = ControllerNumber::new(n).unwrap();
        let lsb = msb.lsb().unwrap();
        assert_eq!(Destination::from(msb).used_as(), UsedAs::Msb);
        assert_eq!(Destination::from(lsb).used_as(), UsedAs::Lsb);
    }
}
