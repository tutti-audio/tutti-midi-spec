use crate::drum_note_map::Controller;
use crate::drum_note_map::Features;
use crate::drum_note_map::Level;
use tutti_general_midi::percussion::Sound;

use crate::drum_note_map::recommended_pan_position;
use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::profile_configuration;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_midi1::{channel_voice::NoteNumber, control_change::ControllerNumber};
use tutti_test_support::range_contract::{RangeContract, check_range_contract};
use tutti_ump::midi2::ControlValue;
use tutti_ump::midi2::RegisteredPerNoteController;
use tutti_units::Pan;

use super::*;
use tutti_midi_ci::Muid;
use tutti_midi_ci::profile_configuration::id as ci_id;
use tutti_midi_ci::seven_bit::SevenBitData;
use tutti_midi_ci::testing::channel;
use tutti_midi_ci::testing::profile_table;

/// M2-125 Table 5, one row per Note Number: the note, the name, the Mutually
/// Exclusive Set (0 for none), the recommended pan in percent (negative is
/// left) and the Details bitmap byte and bit.
const TABLE_5: [(u8, &str, u8, i8, u8, u8); 62] = [
    (27, "High Q", 0, -23, 2, 0),
    (28, "Slap", 0, -23, 2, 1),
    (29, "Scratch Push", 7, -16, 2, 2),
    (30, "Scratch Pull", 7, -16, 2, 3),
    (31, "Sticks", 0, 0, 2, 4),
    (32, "Square Click", 0, -16, 2, 5),
    (33, "Metronome Click", 0, 0, 2, 6),
    (34, "Metronome Bell", 0, 0, 3, 0),
    (35, "Acoustic Bass Drum", 0, 0, 3, 1),
    (36, "Bass Drum 1", 0, 0, 3, 2),
    (37, "Side Stick", 0, 0, 3, 3),
    (38, "Acoustic Snare", 0, 0, 3, 4),
    (39, "Hand Clap", 0, -16, 3, 5),
    (40, "Electric Snare", 0, 0, 3, 6),
    (41, "Low Floor Tom", 0, -47, 4, 0),
    (42, "Closed Hi-hat", 1, 32, 4, 1),
    (43, "High Floor Tom", 0, -28, 4, 2),
    (44, "Pedal Hi-hat", 1, 32, 4, 3),
    (45, "Low Tom", 0, -9, 4, 4),
    (46, "Open Hi-hat", 1, 32, 4, 5),
    (47, "Low-Mid Tom", 0, 10, 4, 6),
    (48, "High Mid Tom", 0, 29, 5, 0),
    (49, "Crash Cymbal 1", 0, 32, 5, 1),
    (50, "High Tom", 0, 48, 5, 2),
    (51, "Ride Cymbal 1", 0, -31, 5, 3),
    (52, "Chinese Cymbal", 0, -31, 5, 4),
    (53, "Ride Bell", 0, -31, 5, 5),
    (54, "Tambourine", 0, 16, 5, 6),
    (55, "Splash Cymbal", 0, -16, 6, 0),
    (56, "Cowbell", 0, 32, 6, 1),
    (57, "Crash Cymbal 2", 0, -31, 6, 2),
    (58, "Vibra-slap", 0, -55, 6, 3),
    (59, "Ride Cymbal 2", 0, -31, 6, 4),
    (60, "High Bongo", 0, 56, 6, 5),
    (61, "Low Bongo", 0, 56, 6, 6),
    (62, "Mute High Conga", 0, -39, 7, 0),
    (63, "Open High Conga", 0, -39, 7, 1),
    (64, "Low Conga", 0, -39, 7, 2),
    (65, "High Timbale", 0, 32, 7, 3),
    (66, "Low Timbale", 0, 32, 7, 4),
    (67, "High Agogo", 0, -55, 7, 5),
    (68, "Low Agogo", 0, -55, 7, 6),
    (69, "Cabasa", 0, -55, 8, 0),
    (70, "Maracas", 0, -63, 8, 1),
    (71, "Short Whistle", 2, 56, 8, 2),
    (72, "Long Whistle", 2, 56, 8, 3),
    (73, "Short Guiro", 3, 48, 8, 4),
    (74, "Long Guiro", 3, 48, 8, 5),
    (75, "Claves", 0, 32, 8, 6),
    (76, "High Wood Block", 0, 56, 9, 0),
    (77, "Low Wood Block", 0, 56, 9, 1),
    (78, "Mute Cuica", 4, -31, 9, 2),
    (79, "Open Cuica", 4, -31, 9, 3),
    (80, "Mute Triangle", 5, -63, 9, 4),
    (81, "Open Triangle", 5, -63, 9, 5),
    (82, "Shaker", 0, 48, 9, 6),
    (83, "Jingle Bell", 0, 56, 10, 0),
    (84, "Bell Tree", 0, 60, 10, 1),
    (85, "Castanets", 0, -47, 10, 2),
    (86, "Mute Surdo", 6, -31, 10, 3),
    (87, "Open Surdo", 6, -31, 10, 4),
    (88, "Applause", 0, 0, 10, 5),
];

#[test]
fn the_profile_id_is_7e_20_03_01_and_the_level() {
    // M2-125 Table 4.
    assert_eq!(
        Level::MeetsMinimumRequirements.profile_id().to_bytes(),
        [0x7E, 0x20, 0x03, 0x01, 0x01]
    );
    assert_eq!(
        Level::Partial.profile_id().to_bytes(),
        [0x7E, 0x20, 0x03, 0x01, 0x00]
    );
}

/// Spec: m2-125/4#1, m2-125/4.1#1, m2-125/4.1#8
#[test]
fn each_instrument_matches_its_row_of_table_5() {
    let rows: Vec<_> = Sound::all().collect();
    assert_eq!(rows.len(), TABLE_5.len());
    for (instrument, (note, name, mes, pan, byte, bit)) in rows.into_iter().zip(TABLE_5) {
        assert_eq!(instrument.note_number().get(), note, "{name}");
        assert_eq!(instrument.name(), name, "note {note}");
        assert_eq!(
            MutuallyExclusiveSet::from_sound(instrument).map_or(0, |s| s.get()),
            mes,
            "{name}"
        );
        assert_eq!(
            recommended_pan_position(instrument),
            Pan::new(f64::from(pan) / 100.0).expect("a table pan is within -1..=1"),
            "{name}"
        );
        // The instrument alone sets the bit Table 5 gives it, counted from data byte 1.
        let alone = Features {
            sounds: [instrument].into(),
            ..Default::default()
        };
        let mut expected = [0; Features::DATA_LEN];
        expected[usize::from(byte) - 1] = 1 << bit;
        assert_eq!(alone.to_data(), expected, "{name}");
    }
}

/// Spec: m2-125/4.1#3
#[test]
fn a_note_number_names_its_instrument_only_from_27_to_88() {
    // M2-125 §4.1: a device may add sounds on 0 to 26 and 89 to 127.
    for n in 0..=127u8 {
        let found = Sound::from_note_number(NoteNumber::new(n).unwrap());
        assert_eq!(found.is_some(), (27..=88).contains(&n), "note {n}");
        if let Some(i) = found {
            assert_eq!(i.note_number().get(), n);
        }
    }
}

/// Spec: m2-125/4.1#1
#[test]
fn the_mutually_exclusive_sets_are_the_seven_of_section_4_1() {
    // M2-125 §4.1: MES 1 to MES 7, by Note Number.
    let sets: [(u8, &[u8]); 7] = [
        (1, &[42, 44, 46]),
        (2, &[71, 72]),
        (3, &[73, 74]),
        (4, &[78, 79]),
        (5, &[80, 81]),
        (6, &[86, 87]),
        (7, &[29, 30]),
    ];
    for (number, notes) in sets {
        let set = MutuallyExclusiveSet::new(number).unwrap();
        let members: Vec<u8> = set.members().map(|i| i.note_number().get()).collect();
        assert_eq!(members, notes, "MES {number}");
    }
}

#[test]
fn a_mutually_exclusive_set_is_numbered_1_to_7() {
    // M2-125 Table 5: MES 1 to MES 7.
    check_range_contract(&RangeContract {
        valid: &[1, 2, 7],
        invalid: &[0, 8, 255],
        new: MutuallyExclusiveSet::new,
        get: MutuallyExclusiveSet::get,
    });
}

/// Spec: m2-125/table-8#1, m2-125/4.1#9, m2-125/5#1, m2-125/6.1#1
#[test]
fn the_controls_are_table_8_and_the_per_note_controllers_of_section_6_1() {
    // M2-125 Table 8 (controller numbers) and §5.1, §5.2 (the channel CCs).
    let rows = [
        (Controller::Volume, 7, Some(7)),
        (Controller::Pan, 10, None),
        (Controller::TimbreHarmonicIntensity, 71, None),
        (Controller::ReleaseTime, 72, None),
        (Controller::AttackTime, 73, None),
        (Controller::Brightness, 74, None),
        (Controller::DecayTime, 75, None),
        (Controller::ReverbSendLevel, 91, Some(91)),
    ];
    assert_eq!(rows.map(|r| r.0), Controller::ALL);
    for (control, number, cc) in rows {
        assert_eq!(control.number().get(), number, "{control:?}");
        assert_eq!(
            control.control_change(),
            cc.map(|raw| ControllerNumber::new(raw).unwrap()),
            "{control:?}"
        );
    }
    assert_eq!(
        Controller::Volume.per_note(),
        RegisteredPerNoteController::Volume
    );
}

/// Spec: m2-125/6.1#4, m2-125/6.1.3#1
#[test]
fn the_defaults_are_the_figures_of_section_5_and_6() {
    // §5.1 and §6.1.1: Volume 0xC8000000; §6.1.3 to §6.1.7: 0x80000000.
    let default = |c: Controller| c.default_value().map(|v| v.get());
    assert_eq!(default(Controller::Volume), Some(0xC800_0000));
    for c in [
        Controller::TimbreHarmonicIntensity,
        Controller::ReleaseTime,
        Controller::AttackTime,
        Controller::Brightness,
        Controller::DecayTime,
    ] {
        assert_eq!(default(c), Some(0x8000_0000), "{c:?}");
    }
    assert_eq!(default(Controller::Pan), None);
    assert_eq!(default(Controller::ReverbSendLevel), None);
}

#[test]
fn the_optional_features_target_is_01() {
    // M2-125 §7.1.1, Table 9.
    assert_eq!(Features::INQUIRY_TARGET.get(), U7::new(0x01).unwrap());
}

/// Spec: m2-125/table-11#1, m2-125/4.1#2
#[test]
fn the_features_data_is_the_bytes_of_table_11() {
    // Byte 1: D0 per-note, D1 key-based; byte 2 D0 is note 27, byte 3 D1 is
    // note 35, byte 10 D5 is note 88 (Table 11).
    let all = Features {
        per_note_controllers: true,
        key_based_controllers: true,
        sounds: Sound::all().collect(),
    };
    assert_eq!(
        all.to_data(),
        [0x03, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x3F]
    );
    let some = Features {
        per_note_controllers: false,
        key_based_controllers: true,
        sounds: [27, 35, 88]
            .map(|n| Sound::from_note_number(NoteNumber::new(n).unwrap()).unwrap())
            .into_iter()
            .collect(),
    };
    assert_eq!(
        some.to_data(),
        [0x02, 0x01, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20]
    );
    assert_eq!(Features::default().to_data(), [0; 10]);
}

/// Spec: m2-125/table-11#1
#[test]
fn features_data_reads_back_and_refuses_what_table_11_reserves() {
    let some = Features {
        per_note_controllers: true,
        key_based_controllers: false,
        sounds: [36, 38, 42]
            .map(|n| Sound::from_note_number(NoteNumber::new(n).unwrap()).unwrap())
            .into_iter()
            .collect(),
    };
    assert_eq!(Features::from_data(&some.to_data()), Ok(some));
    let base = some.to_data();
    // Byte 1 D2 to D6, byte 10 D6: reserved. The bits are numbered in the features byte, then
    // in the nine sound bytes.
    for (at, bit, bits) in [(0, 2, 1 << 2), (0, 6, 1 << 6), (9, 6, 1 << 62)] {
        let mut data = base;
        data[at] |= 1 << bit;
        assert_eq!(
            Features::from_data(&data),
            Err(DataError::ReservedBits { bits }),
            "byte {} D{bit}",
            at + 1
        );
    }
    let mut high = base;
    high[3] |= 0x80;
    assert_eq!(
        Features::from_data(&high),
        Err(DataError::NotSevenBit { index: 3 })
    );
    for (data, got) in [
        (base[..9].to_vec(), 9),
        ([base.as_slice(), &[0]].concat(), 11),
    ] {
        assert_eq!(
            Features::from_data(&data),
            Err(DataError::Length {
                expected: Features::DATA_LEN,
                got
            })
        );
    }
}

/// Spec: m2-125/3#1
#[test]
fn the_profile_is_per_channel_and_only_an_enabled_one_counts() {
    // M2-125 §3: the Profile works on a Channel.
    let ch = MidiChannel::new(9).unwrap();
    for level in [Level::Partial, Level::MeetsMinimumRequirements] {
        let on = profile_table(channel(9), level.profile_id(), true);
        assert_eq!(Level::enabled_level_on(&on, ch), Some(level));
        assert_eq!(
            Level::enabled_level_on(&on, MidiChannel::new(8).unwrap()),
            None
        );
        let off = profile_table(channel(9), level.profile_id(), false);
        assert_eq!(Level::enabled_level_on(&off, ch), None);
    }
    let group = profile_table(
        DeviceId::Group,
        Level::MeetsMinimumRequirements.profile_id(),
        true,
    );
    assert_eq!(Level::enabled_level_on(&group, ch), None);
}

/// Spec: m2-125/table-9#1
#[test]
fn the_details_messages_are_tables_9_and_10_with_the_drum_profile_id() {
    use tutti_midi_ci::testing::{DESTINATION_MUID, destination_bytes, header_on, preamble};
    // M2-125 Table 9: the inquiry names the Profile and target 0x01.
    let inquiry = ci_message::Message::ProfileConfiguration(
        profile_configuration::Message::DetailsInquiry(profile_configuration::DetailsInquiry {
            header: header_on(channel(1)),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            profile: Level::MeetsMinimumRequirements.profile_id(),
            target: Features::INQUIRY_TARGET,
        }),
    );
    let mut want = preamble(0x01, 0x28, destination_bytes());
    want.extend([0x7E, 0x20, 0x03, 0x01, 0x01, 0x01]);
    assert_eq!(inquiry.encode().as_bytes().to_vec(), want);

    // Table 10, with the data length of ten bytes that Table 11 defines: all
    // 62 sounds, both controller kinds.
    let features = Features {
        per_note_controllers: true,
        key_based_controllers: true,
        sounds: Sound::all().collect(),
    };
    let data = SevenBitData::<U14>::try_from(features.to_data().to_vec()).unwrap();
    let reply = ci_message::Message::ProfileConfiguration(
        profile_configuration::Message::DetailsReply(profile_configuration::DetailsReply {
            header: header_on(channel(1)),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            profile: Level::MeetsMinimumRequirements.profile_id(),
            target: Features::INQUIRY_TARGET,
            data,
        }),
    );
    let mut want = preamble(0x01, 0x29, destination_bytes());
    want.extend([0x7E, 0x20, 0x03, 0x01, 0x01, 0x01, 0x0A, 0x00]);
    want.extend([0x03, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x3F]);
    assert_eq!(reply.encode().as_bytes().to_vec(), want);
}

/// M2-125 §6.2, Table 8: the Key-Based Instrument Controller numbers are the controller numbers
/// of the eight controls, and the 7-bit value is the 32-bit value scaled up.
/// Spec: m2-125/6.2#1
#[test]
fn a_key_based_controller_number_names_one_of_the_eight_controls() {
    for control in Controller::ALL {
        assert_eq!(
            Controller::from_controller_number(control.number()),
            Some(control)
        );
    }
    let named: Vec<u8> = (0..=127)
        .filter(|&nn| Controller::from_controller_number(U7::new(nn).unwrap()).is_some())
        .collect();
    assert_eq!(named, [7, 10, 71, 72, 73, 74, 75, 91]);
    assert_eq!(Controller::key_based_value(U7::new(0).unwrap()).get(), 0);
    assert_eq!(
        Controller::key_based_value(U7::new(127).unwrap()),
        ControlValue::MAX
    );
    assert_eq!(
        Controller::key_based_value(U7::new(64).unwrap()),
        ControlValue::CENTER
    );
}

/// M2-125 §5.3: the first three Mode messages are answered as the Drawbar Organ answers them, and
/// the other four are optional and the device's own.
/// Spec: m2-125/5.3.1#1, m2-125/5.3.2#1, m2-125/5.3.3#1
#[test]
fn the_drum_map_answers_all_sound_off_reset_and_all_notes_off_and_leaves_the_rest_to_the_device() {
    use crate::channel_mode;
    let respond = Level::mode_response;
    assert_eq!(
        respond(channel_mode::Message::AllSoundOff),
        channel_mode::Response::Effect(channel_mode::Effect::AllSoundOff)
    );
    assert_eq!(
        respond(channel_mode::Message::ResetAllControllers),
        channel_mode::Response::Effect(channel_mode::Effect::ResetAllControllers)
    );
    assert_eq!(
        respond(channel_mode::Message::AllNotesOff),
        channel_mode::Response::Effect(channel_mode::Effect::TurnOffNotes)
    );
    for optional in [
        channel_mode::Message::OmniModeOff,
        channel_mode::Message::OmniModeOn,
        channel_mode::Message::MonoModeOn,
        channel_mode::Message::PolyModeOn,
    ] {
        assert_eq!(
            respond(optional),
            channel_mode::Response::DeviceSpecific,
            "{optional:?}"
        );
    }
}

/// Spec: m2-125/3.1#1
#[test]
fn the_level_byte_7f_is_the_minimum_level() {
    // M2-125 §3.1: 0x7F, highest level of Profile support, is the same as 0x01 in this Profile.
    let ch = MidiChannel::new(9).unwrap();
    let highest = |level: Level| {
        let ci_id::Id::Standard(id) = level.profile_id() else {
            panic!("a Standard Defined Profile");
        };
        ci_id::Id::Standard(id.with_highest_possible_level())
    };
    let top = highest(Level::MeetsMinimumRequirements);
    assert_eq!(
        Level::from_profile_id(top),
        Some(Level::MeetsMinimumRequirements)
    );
    let on = profile_table(channel(9), top, true);
    assert_eq!(
        Level::enabled_level_on(&on, ch),
        Some(Level::MeetsMinimumRequirements)
    );
    let off = profile_table(channel(9), top, false);
    assert_eq!(Level::enabled_level_on(&off, ch), None);
}

/// Spec: m2-125/5.2#1, m2-125/6.1.8#1
#[test]
fn a_send_level_is_linear_in_amplitude_and_100_percent_at_full_scale() {
    // M2-125 §5.2: linear with respect to amplitude, 100% at 0xFFFFFFFF.
    let level = |raw| reverb_send_level(ControlValue::new(raw)).get();
    assert_eq!(level(0xFFFF_FFFF), 1.0);
    assert_eq!(level(0), 0.0);
    let full = f64::from(u32::MAX);
    assert_eq!(level(0x4000_0000), f64::from(0x4000_0000_u32) / full);
    assert_eq!(level(0x8000_0000), f64::from(0x8000_0000_u32) / full);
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

/// M2-125 §7.1.2 p.23: a Responder that receives the Profile Details Inquiry replies, with the
/// ten bytes of Table 11.
///
/// Spec: m2-125/7.1.2#1
#[test]
fn a_device_answers_the_drum_features_inquiry() {
    let mut data = [0u8; Features::DATA_LEN];
    data[0] = 0b11;
    data[1] = 0b1;
    let features = Features::from_data(&data).unwrap();
    let replied = replied_details(
        Level::MeetsMinimumRequirements.profile_id(),
        Features::INQUIRY_TARGET,
        &features.to_data(),
    );
    assert_eq!(replied, data);
}

/// The Profile Details Inquiry an Initiator sends for `target` of `profile`.
fn sent_inquiry(
    profile: tutti_midi_ci::profile_configuration::id::Id,
    target: tutti_midi_ci::profile_configuration::details::InquiryTarget,
) -> tutti_midi_ci::profile_configuration::DetailsInquiry {
    use tutti_midi_ci::message;
    use tutti_midi_ci::profile_configuration as ci;
    use tutti_midi_ci::testing::{OURS, PEER, channel, sent};
    let muid = |raw| tutti_midi_ci::Muid::new(raw).unwrap();
    let now = tutti_ump::Instant::from_micros(0);
    let mut actions = Vec::new();
    let mut initiator = ci::initiator::Initiator::new(
        muid(OURS),
        muid(PEER),
        core::time::Duration::from_secs(3),
        now,
        &mut actions,
    );
    actions.clear();
    initiator
        .inquire_profile_details(channel(0), profile, target, now, &mut actions)
        .unwrap();
    let [message::Message::ProfileConfiguration(ci::Message::DetailsInquiry(inquiry))] =
        sent(&actions)[..]
    else {
        panic!("one inquiry, got {actions:?}");
    };
    inquiry.clone()
}

/// M2-125 §7.1.1 p.23: an Initiator sends the Profile Details Inquiry with target 0x01.
///
/// Spec: m2-125/7.1.1#1, m2-125/7#1
#[test]
fn an_initiator_asks_for_the_drum_features() {
    let profile = Level::MeetsMinimumRequirements.profile_id();
    let inquiry = sent_inquiry(profile, Features::INQUIRY_TARGET);
    assert_eq!(
        (inquiry.profile, inquiry.target.get().get()),
        (profile, 0x01)
    );
}
