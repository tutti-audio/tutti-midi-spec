use crate::drawbar_organ::Features;
use crate::drawbar_organ::Level;
use crate::drawbar_organ::OptionalParameter;
use crate::drawbar_organ::Setting;
use crate::drawbar_organ::ValueRange;
use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::profile_configuration;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_test_support::range_contract::{RangeContract, check_range_contract};
use tutti_ump::midi2::ControlValue;

use super::*;
use tutti_midi_ci::Muid;
use tutti_midi_ci::profile_configuration::id as ci_id;
use tutti_midi_ci::seven_bit::SevenBitData;
use tutti_midi_ci::testing::channel;
use tutti_midi_ci::testing::profile_table;

fn registered_controller(index: u8) -> Rpn {
    Rpn::new(U7::new(0x40).unwrap(), U7::new(index).unwrap())
}

#[test]
fn the_profile_id_is_7e_20_01_01_and_the_level() {
    // M2-121 Table 4.
    for (level, byte) in [
        (Level::Partial, 0x00),
        (Level::MeetsMinimumRequirements, 0x01),
        (Level::ExtendedFeatureSet, 0x02),
    ] {
        assert_eq!(
            level.profile_id().to_bytes(),
            [0x7E, 0x20, 0x01, 0x01, byte]
        );
    }
}

/// Spec: m2-121/table-7#1, m2-121/5.1.2#1, m2-121/5.1.2#2
#[test]
fn the_nine_drawbars_are_the_registered_controllers_of_table_7() {
    // M2-121 Table 7, in order of footage.
    let rows = [
        (Drawbar::Feet16, 0x30),
        (Drawbar::Feet5And1Third, 0x31),
        (Drawbar::Feet8, 0x32),
        (Drawbar::Feet4, 0x33),
        (Drawbar::Feet2And2Thirds, 0x34),
        (Drawbar::Feet2, 0x35),
        (Drawbar::Feet1And3Fifths, 0x36),
        (Drawbar::Feet1And1Third, 0x37),
        (Drawbar::Feet1, 0x38),
    ];
    assert_eq!(rows.map(|r| r.0), Drawbar::ALL);
    for (drawbar, index) in rows {
        assert_eq!(
            drawbar.controller(),
            registered_controller(index),
            "{drawbar:?}"
        );
        assert_eq!(
            Drawbar::from_controller(registered_controller(index)),
            Some(drawbar)
        );
    }
    assert_eq!(Drawbar::from_controller(registered_controller(0x2F)), None);
    assert_eq!(Drawbar::from_controller(registered_controller(0x39)), None);
    assert_eq!(
        Drawbar::from_controller(Rpn::new(U7::new(0x41).unwrap(), U7::new(0x30).unwrap())),
        None
    );
}

/// M2-121 Table 6: the setting, the first and last value of its range, and
/// its discrete value.
const TABLE_6: [(u8, u32, u32, u32); 9] = [
    (0, 0x0000_0000, 0x1C71_C71B, 0x0E38_E38E),
    (1, 0x1C71_C71C, 0x38E3_8E37, 0x2AAA_AAAB),
    (2, 0x38E3_8E38, 0x5555_5554, 0x471C_71C7),
    (3, 0x5555_5555, 0x71C7_1C70, 0x638E_38E4),
    (4, 0x71C7_1C71, 0x8E38_E38C, 0x8000_0000),
    (5, 0x8E38_E38D, 0xAAAA_AAA9, 0x9C71_C71D),
    (6, 0xAAAA_AAAA, 0xC71C_71C5, 0xB8E3_8E39),
    (7, 0xC71C_71C6, 0xE38E_38E1, 0xD555_5556),
    (8, 0xE38E_38E2, 0xFFFF_FFFF, 0xF1C7_1C72),
];

/// Spec: m2-121/table-6#1, m2-121/5.1.2#3
#[test]
fn each_setting_matches_its_row_of_table_6() {
    for (setting, first, last, discrete) in TABLE_6 {
        let s = Setting::new(setting).unwrap();
        assert_eq!(
            s.range(),
            ControlValue::new(first)..=ControlValue::new(last),
            "setting {setting}"
        );
        assert_eq!(s.discrete_value().get(), discrete, "setting {setting}");
    }
    assert_eq!((Setting::OFF.get(), Setting::FULL.get()), (0, 8));
}

/// Spec: m2-121/5.1.2#5, m2-121/5.1.2#4, m2-121/5.1.2#6
#[test]
fn a_value_falls_in_the_range_whose_ends_it_borders() {
    // Both ends of every range of Table 6, and each discrete value, read back.
    for (setting, first, last, discrete) in TABLE_6 {
        for value in [first, last, discrete] {
            assert_eq!(
                Setting::from(ControlValue::new(value)).get(),
                setting,
                "{value:#x}"
            );
        }
    }
}

#[test]
fn a_drawbar_setting_is_0_to_8() {
    check_range_contract(&RangeContract {
        valid: &[0, 1, 8],
        invalid: &[9, 255],
        new: Setting::new,
        get: Setting::get,
    });
}

/// Spec: m2-121/6.1.2.1#1
#[test]
fn the_vibrato_chorus_ranges_are_those_of_section_6_1_2_1() {
    // M2-121 §6.1.2.1: type, first and last value.
    let rows = [
        (VibratoChorusType::V1, 0x0000_0000, 0x2AAA_AAA9),
        (VibratoChorusType::C1, 0x2AAA_AAAA, 0x5555_5554),
        (VibratoChorusType::V2, 0x5555_5555, 0x7FFF_FFFF),
        (VibratoChorusType::C2, 0x8000_0000, 0xAAAA_AAA9),
        (VibratoChorusType::V3, 0xAAAA_AAAA, 0xD555_5554),
        (VibratoChorusType::C3, 0xD555_5555, 0xFFFF_FFFF),
    ];
    for (kind, first, last) in rows {
        assert_eq!(
            kind.range(),
            ControlValue::new(first)..=ControlValue::new(last),
            "{kind:?}"
        );
        for value in [first, last] {
            assert_eq!(VibratoChorusType::from(ControlValue::new(value)), kind);
        }
    }
}

/// Spec: m2-121/table-10#1, m2-121/6#1
#[test]
fn the_optional_controllers_are_table_10_and_3f_is_reserved() {
    // M2-121 Table 10.
    let rows = [
        (
            OptionalParameter::VibratoChorusType,
            0x39,
            ValueRange::VibratoChorusType,
        ),
        (
            OptionalParameter::VibratoChorusOffOn,
            0x3A,
            ValueRange::Switch(SwitchMeaning::OffOn),
        ),
        (
            OptionalParameter::PercussionOffOn,
            0x3B,
            ValueRange::Switch(SwitchMeaning::OffOn),
        ),
        (
            OptionalParameter::PercussionNormalSoft,
            0x3C,
            ValueRange::Switch(SwitchMeaning::NormalSoft),
        ),
        (
            OptionalParameter::PercussionSlowFast,
            0x3D,
            ValueRange::Switch(SwitchMeaning::SlowFast),
        ),
        (
            OptionalParameter::PercussionType,
            0x3E,
            ValueRange::Switch(SwitchMeaning::SecondThirdHarmonic),
        ),
        (
            OptionalParameter::AmountOfKeyClick,
            0x40,
            ValueRange::Amount,
        ),
        (
            OptionalParameter::AmountOfCrosstalkLeakage,
            0x41,
            ValueRange::Amount,
        ),
    ];
    assert_eq!(rows.map(|r| r.0), OptionalParameter::ALL);
    for (option, index, kind) in rows {
        assert_eq!(
            option.controller(),
            registered_controller(index),
            "{option:?}"
        );
        assert_eq!(
            OptionalParameter::from_controller(registered_controller(index)),
            Some(option)
        );
        assert_eq!(option.value_kind(), kind, "{option:?}");
    }
    assert_eq!(
        OptionalParameter::from_controller(registered_controller(0x3F)),
        None
    );
}

#[test]
fn the_defaults_are_those_of_section_6_1_2() {
    // §6.1.2.2: Off; §6.1.2.7 and §6.1.2.8: 0x80000000; the rest state none.
    let default = |o: OptionalParameter| o.default_value().map(ControlValue::get);
    assert_eq!(default(OptionalParameter::VibratoChorusOffOn), Some(0));
    assert_eq!(
        default(OptionalParameter::AmountOfKeyClick),
        Some(0x8000_0000)
    );
    assert_eq!(
        default(OptionalParameter::AmountOfCrosstalkLeakage),
        Some(0x8000_0000)
    );
    assert_eq!(default(OptionalParameter::VibratoChorusType), None);
    assert_eq!(default(OptionalParameter::PercussionOffOn), None);
}

#[test]
fn the_key_range_is_36_to_96_with_69_sounding_a440() {
    // M2-121 §5.1.1.
    assert_eq!(
        (
            LOWEST_NOTE_NUMBER.get(),
            HIGHEST_NOTE_NUMBER.get(),
            A440_NOTE_NUMBER.get()
        ),
        (36, 96, 69)
    );
}

/// Spec: m2-121/table-5#1
#[test]
fn the_features_data_is_the_byte_of_table_5() {
    // M2-121 Table 5: D0 soft pedal, D1 vibrato/chorus, D2 percussion, D3 key
    // click, D4 amount_of_crosstalk_leakage.
    assert_eq!(Features::INQUIRY_TARGET.get(), U7::new(0x01).unwrap());
    assert_eq!(Features::default().to_data(), [0x00]);
    let each = [
        (
            Features {
                soft_pedal: true,
                ..Default::default()
            },
            0x01,
        ),
        (
            Features {
                vibrato_chorus: true,
                ..Default::default()
            },
            0x02,
        ),
        (
            Features {
                percussion: true,
                ..Default::default()
            },
            0x04,
        ),
        (
            Features {
                amount_of_key_click: true,
                ..Default::default()
            },
            0x08,
        ),
        (
            Features {
                amount_of_crosstalk_leakage: true,
                ..Default::default()
            },
            0x10,
        ),
    ];
    for (features, byte) in each {
        assert_eq!(features.to_data(), [byte]);
        assert_eq!(Features::from_data(&[byte]), Ok(features));
    }
}

#[test]
fn features_data_refuses_the_reserved_bits_and_a_wrong_length() {
    // Table 5: D5 and D6 reserved, D7 a status bit that is 0.
    for byte in [0x20, 0x40] {
        assert_eq!(
            Features::from_data(&[byte]),
            Err(DataError::ReservedBits {
                bits: u64::from(byte)
            }),
            "{byte:#x}"
        );
    }
    assert_eq!(
        Features::from_data(&[0x80]),
        Err(DataError::NotSevenBit { index: 0 })
    );
    for (data, got) in [(&[][..], 0), (&[0, 0][..], 2)] {
        assert_eq!(
            Features::from_data(data),
            Err(DataError::Length { expected: 1, got })
        );
    }
}

/// Spec: m2-121/4#1
#[test]
fn the_profile_is_per_channel_and_only_an_enabled_one_counts() {
    // M2-121 §4: the Profile works on a Channel.
    let ch = MidiChannel::new(0).unwrap();
    for level in [
        Level::Partial,
        Level::MeetsMinimumRequirements,
        Level::ExtendedFeatureSet,
    ] {
        let on = profile_table(channel(0), level.profile_id(), true);
        assert_eq!(Level::enabled_level_on(&on, ch), Some(level));
        assert_eq!(
            Level::enabled_level_on(&on, MidiChannel::new(1).unwrap()),
            None
        );
        let off = profile_table(channel(0), level.profile_id(), false);
        assert_eq!(Level::enabled_level_on(&off, ch), None);
    }
    let group = profile_table(
        DeviceId::Group,
        Level::ExtendedFeatureSet.profile_id(),
        true,
    );
    assert_eq!(Level::enabled_level_on(&group, ch), None);
}

#[test]
fn the_details_reply_carries_the_one_byte_bitmap_of_table_5() {
    use tutti_midi_ci::testing::{DESTINATION_MUID, destination_bytes, header_on, preamble};
    // M2-121 §4.2.2: target 0x01, a one-byte Inquiry Target Data.
    let features = Features {
        soft_pedal: true,
        percussion: true,
        amount_of_crosstalk_leakage: true,
        ..Default::default()
    };
    let reply = ci_message::Message::ProfileConfiguration(
        profile_configuration::Message::DetailsReply(profile_configuration::DetailsReply {
            header: header_on(channel(0)),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            profile: Level::ExtendedFeatureSet.profile_id(),
            target: Features::INQUIRY_TARGET,
            data: SevenBitData::<U14>::try_from(features.to_data().to_vec()).unwrap(),
        }),
    );
    let mut want = preamble(0x00, 0x29, destination_bytes());
    want.extend([0x7E, 0x20, 0x01, 0x01, 0x02, 0x01, 0x01, 0x00, 0b1_0101]);
    assert_eq!(reply.encode().as_bytes().to_vec(), want);
}

/// M2-121 §5.1.1: the key range is at least 36 to 96, and velocity is ignored by default.
/// Spec: m2-121/5.1.1#3, m2-121/5.1.1#4
#[test]
fn the_organ_sounds_36_to_96_and_ignores_velocity_by_default() {
    assert_eq!(
        (LOWEST_NOTE_NUMBER.get(), HIGHEST_NOTE_NUMBER.get()),
        (36, 96)
    );
    assert!(!Level::responds_to_velocity(None));
    assert!(Level::responds_to_velocity(Some(true)));
    assert!(!Level::responds_to_velocity(Some(false)));
}

/// M2-121 §5.1.3.1 and §5.1.3.2: Volume and Expression each follow the curve of Tables 8 and 9
/// and the resulting volume depends on both.
/// Spec: m2-121/5.1.3#1
#[test]
fn volume_and_expression_gains_add_in_db() {
    let full = ControlValue::MAX;
    let half = ControlValue::CENTER;
    let db = |volume, expression| Level::channel_gain(volume, expression).get();
    assert_eq!(db(full, full), 0.0);
    assert_eq!(db(half, full), volume_gain(half).get());
    assert_eq!(db(full, half), volume_gain(half).get());
    assert!((db(half, half) - 2.0 * volume_gain(half).get()).abs() < 1e-12);
    assert_eq!(db(ControlValue::MIN, full), f64::NEG_INFINITY);
    assert_eq!(db(full, ControlValue::MIN), f64::NEG_INFINITY);
}

/// M2-121 §5.1.4: Mode 3 (Omni Off, Poly), and each Mode message of §5.1.4.1 to §5.1.4.7.
/// Spec: m2-121/5.1.4#1, m2-121/5.1.4.1#1, m2-121/5.1.4.2#1, m2-121/5.1.4.3#1,
/// m2-121/5.1.4.4#1, m2-121/5.1.4.4#2, m2-121/5.1.4.5#1, m2-121/5.1.4.5#2,
/// m2-121/5.1.4.6#1, m2-121/5.1.4.6#2, m2-121/5.1.4.7#1
#[test]
fn the_organ_runs_in_mode_3_and_answers_each_mode_message_as_section_5_1_4_says() {
    use crate::channel_mode;
    assert_eq!(Level::MODE, tutti_midi1::channel_mode::Mode::OmniOffPoly);
    assert_eq!(Level::MODE.number(), 3);
    let expected = [
        (
            channel_mode::Message::AllSoundOff,
            channel_mode::Effect::AllSoundOff,
        ),
        (
            channel_mode::Message::ResetAllControllers,
            channel_mode::Effect::ResetAllControllers,
        ),
        (
            channel_mode::Message::AllNotesOff,
            channel_mode::Effect::TurnOffNotes,
        ),
        (
            channel_mode::Message::OmniModeOff,
            channel_mode::Effect::TurnOffNotes,
        ),
        (
            channel_mode::Message::OmniModeOn,
            channel_mode::Effect::TurnOffNotes,
        ),
        (
            channel_mode::Message::MonoModeOn,
            channel_mode::Effect::TurnOffNotes,
        ),
        (
            channel_mode::Message::PolyModeOn,
            channel_mode::Effect::TurnOffNotesAndSetMode(
                tutti_midi1::channel_mode::Mode::OmniOffPoly,
            ),
        ),
    ];
    assert_eq!(expected.map(|e| e.0), channel_mode::Message::ALL);
    for (message, effect) in expected {
        assert_eq!(
            Level::mode_response(message),
            channel_mode::Response::Effect(effect),
            "{message:?}"
        );
    }
}

/// M2-121 §6.1.1.1: Hold 1 is CC#64, `0x00000000` to `0x7FFFFFFF` off and `0x80000000` to
/// `0xFFFFFFFF` on, off by default.
/// Spec: m2-121/6.1.1#1
#[test]
fn hold_1_is_cc_64_and_on_from_the_centre() {
    assert_eq!(Level::HOLD_1.get(), 64);
    assert!(!Level::hold_1_is_on(Level::HOLD_1_DEFAULT));
    assert!(!Level::hold_1_is_on(ControlValue::new(0x7FFF_FFFF)));
    assert!(Level::hold_1_is_on(ControlValue::new(0x8000_0000)));
    assert!(Level::hold_1_is_on(ControlValue::MAX));
}

/// Spec: m2-121/4.1#1
#[test]
fn the_level_byte_7f_is_the_extended_level() {
    // M2-121 §4.1: 0x7F, highest level of Profile support, is the same as 0x02 in this Profile.
    let ch = MidiChannel::new(0).unwrap();
    let highest = |level: Level| {
        let ci_id::Id::Standard(id) = level.profile_id() else {
            panic!("a Standard Defined Profile");
        };
        ci_id::Id::Standard(id.with_highest_possible_level())
    };
    let top = highest(Level::ExtendedFeatureSet);
    assert_eq!(Level::from_profile_id(top), Some(Level::ExtendedFeatureSet));
    let on = profile_table(channel(0), top, true);
    assert_eq!(
        Level::enabled_level_on(&on, ch),
        Some(Level::ExtendedFeatureSet)
    );
    let off = profile_table(channel(0), top, false);
    assert_eq!(Level::enabled_level_on(&off, ch), None);
}

/// The Inquiry Target Data a Device offering `profile` with `data` for `target` replies with.
fn replied_details(
    profile: tutti_midi_ci::profile_configuration::id::Id,
    target: tutti_midi_ci::profile_configuration::details::InquiryTarget,
    data: &[u8],
) -> Vec<u8> {
    use tutti_midi_ci::message;
    use tutti_midi_ci::profile_configuration as ci;
    use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    let at = tutti_midi_ci::testing::channel(0);
    let one = ci::NumberOfChannels::new(1).unwrap();
    let offer = SupportedProfiles::try_from(vec![(at, profile, SupportedProfile::new(one))])
        .unwrap()
        .with_details(
            at,
            profile,
            target,
            tutti_midi_ci::seven_bit::SevenBitData::<tutti_midi1::U14>::try_from(data.to_vec())
                .unwrap(),
        )
        .unwrap();
    let actions = tutti_midi_ci::testing::details_inquiry_to(&offer, at, profile, target);
    let [message::Message::ProfileConfiguration(ci::Message::DetailsReply(reply))] =
        tutti_midi_ci::testing::sent(&actions)[..]
    else {
        panic!("one Reply, got {actions:?}");
    };
    assert_eq!((reply.profile, reply.target), (profile, target));
    reply.data.as_bytes().to_vec()
}

/// M2-121 §4.2.2 p.13: a Responder answers target 0x01 with the bitmap of Table 5: D0 Soft
/// Pedal, D2 Percussion, D4 Crosstalk.
///
/// Spec: m2-121/4.2.2#1, m2-121/4.2#1, m2-121/4.2.1#1
#[test]
fn a_device_answers_the_optional_features_inquiry_with_the_organ_bitmap() {
    let features = Features {
        soft_pedal: true,
        percussion: true,
        amount_of_crosstalk_leakage: true,
        ..Default::default()
    };
    let replied = replied_details(
        Level::ExtendedFeatureSet.profile_id(),
        Features::INQUIRY_TARGET,
        &features.to_data(),
    );
    assert_eq!(replied, [0b1_0101]);
}

/// M2-121 §6.1.3, §6.1.4: by default the organ ignores Poly Pressure and Channel Pressure.
///
/// Spec: m2-121/6.1.3#1, m2-121/6.1.4#1
#[test]
fn pressure_is_ignored_by_default() {
    assert_eq!(
        [
            Level::POLY_PRESSURE_BY_DEFAULT,
            Level::CHANNEL_PRESSURE_BY_DEFAULT
        ],
        [false, false]
    );
}
