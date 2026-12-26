use crate::mpe;
use crate::note_on_orchestral_articulation::DetailsError;
use crate::note_on_orchestral_articulation::Features;
use crate::note_on_orchestral_articulation::OptionalFeaturesSupported;
use crate::note_on_orchestral_articulation::{
    Articulation, Classification, CustomClassification, DeclaredEnding, NoteOn,
};
use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::profile_configuration;
use tutti_midi_ci::profile_configuration::initiator as ci_profile_initiator;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::data_types::U4;
use tutti_midi1::{MidiChannel, U14};
use tutti_ump::midi2;
use tutti_ump::midi2::Velocity;

use super::*;
use tutti_midi_ci::Muid;
use tutti_midi_ci::seven_bit::SevenBitData;
use tutti_midi_ci::testing;
use tutti_midi_ci::testing::channel;
use tutti_midi_ci::testing::header_on;

fn u4(raw: u8) -> U4 {
    U4::new(raw).unwrap()
}

fn counts(raw: [u8; 16]) -> Declaration {
    Declaration::new(raw.map(|raw| VariationCount::new(raw).unwrap()))
}

fn table(address: DeviceId, enabled: bool) -> ci_profile_initiator::Table {
    testing::profile_table(address, NoteOn::PROFILE_ID, enabled)
}

/// Spec: m2-123/3.2#1
#[test]
fn the_profile_id_is_7e_21_01_01_01() {
    // M2-123 §3.2, Table 4.
    assert_eq!(
        NoteOn::PROFILE_ID.to_bytes(),
        [0x7E, 0x21, 0x01, 0x01, 0x01]
    );
}

/// Spec: m2-123/3.1#1
#[test]
fn the_profile_is_per_channel_and_only_an_enabled_one_counts() {
    // M2-123 §3.1: a Single Channel Profile.
    let ch = MidiChannel::new(5).unwrap();
    assert!(NoteOn::is_enabled_on(&table(channel(5), true), ch));
    assert!(!NoteOn::is_enabled_on(&table(channel(5), false), ch));
    assert!(!NoteOn::is_enabled_on(
        &table(channel(5), true),
        MidiChannel::new(6).unwrap()
    ));
    assert!(!NoteOn::is_enabled_on(&table(DeviceId::Group, true), ch));
    // Another Profile enabled on the channel is not this one.
    let other = testing::profile_table(channel(5), mpe::Zone::PROFILE_ID, true);
    assert!(!NoteOn::is_enabled_on(&other, ch));
}

#[test]
fn an_attribute_is_read_as_an_articulation_only_while_the_profile_is_enabled() {
    // M2-123 §5.1: otherwise the receiver decides which articulation to use.
    let ch = MidiChannel::new(5).unwrap();
    let on = NoteOn::new(Articulation::Shorts(subclass::Shorts::Pizzicato))
        .note_on(NoteNumber::new(60).unwrap(), Velocity::new(0x8000));
    assert_eq!(NoteOn::read(&table(channel(5), false), ch, &on), None);
    assert_eq!(
        NoteOn::read(&table(channel(5), true), ch, &on),
        Some(Ok(NoteOn::new(Articulation::Shorts(
            subclass::Shorts::Pizzicato
        ))))
    );
    let plain = midi2::ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::new(0x8000));
    assert_eq!(
        NoteOn::read(&table(channel(5), true), ch, &plain),
        Some(Err(
            crate::note_on_orchestral_articulation::Error::NotAnArticulation(0x00)
        ))
    );
}

#[test]
fn the_inquiry_targets_are_01_and_40() {
    // M2-123 §9.1.1, §9.2.1.
    assert_eq!(OptionalFeaturesSupported::INQUIRY_TARGET.get().get(), 0x01);
    assert_eq!(ManufacturerSpecificSounds::INQUIRY_TARGET.get().get(), 0x40);
}

/// The 16 count bytes of the eight Classifications `0x10` to `0x17`, typed out.
const STANDARD: [[u8; 16]; 8] = [
    [16, 16, 4, 2, 1, 1, 3, 1, 2, 2, 1, 0, 0, 0, 0, 0],
    [3, 1, 1, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0],
    [2, 1, 0, 0, 4, 4, 4, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [5, 5, 5, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 16],
];

fn standard_bytes(bitmap: [u8; 2]) -> Vec<u8> {
    let mut bytes = bitmap.to_vec();
    for row in STANDARD {
        bytes.extend(row);
    }
    bytes
}

fn details(features: Features) -> OptionalFeaturesSupported {
    OptionalFeaturesSupported::new(features, STANDARD.map(counts))
}

/// Spec: m2-123/9.1.2#1
#[test]
fn the_details_reply_is_130_bytes_a_bitmap_then_16_counts_per_classification() {
    // M2-123 §9.1.2, Tables 21 and 22; Figure 7: D0 is the least significant bit
    // of byte 1 and D7 of byte 2 is bit 0 of byte 2.
    assert_eq!(OptionalFeaturesSupported::DATA_LEN, 130);
    let features = Features {
        mute_type: true,
        note_off_velocity: true,
        manufacturer_specific_sounds_discovery: true,
        ..Features::default()
    };
    // D0, D3 and D4: 0b001_1001.
    let data = details(features).to_data();
    assert_eq!(data.to_vec(), standard_bytes([0x19, 0x00]));
    assert_eq!(
        OptionalFeaturesSupported::from_data(&data),
        Ok(details(features))
    );
}

#[test]
fn each_feature_bit_is_its_own_bit_d0_to_d4() {
    // M2-123 Table 21.
    type Set = fn(&mut Features);
    let each: [(u8, Set); 5] = [
        (0x01, |f| f.mute_type = true),
        (0x02, |f| f.mute_amount = true),
        (0x04, |f| f.playing_position = true),
        (0x08, |f| f.note_off_velocity = true),
        (0x10, |f| f.manufacturer_specific_sounds_discovery = true),
    ];
    for (bit, set) in each {
        let mut features = Features::default();
        set(&mut features);
        assert_eq!(
            details(features).to_data()[..2],
            [bit, 0x00],
            "{features:?}"
        );
    }
}

#[test]
fn a_reserved_feature_bit_is_refused() {
    // M2-123 Table 21: D5 to D13 are reserved. D5 is bit 5 of byte 1; D7 and D13
    // are bits 0 and 6 of byte 2 (Figure 7).
    for (bytes, bits) in [
        ([0x20, 0], 0x20u16),
        ([0x00, 0x01], 0x80),
        ([0, 0x40], 0x2000),
    ] {
        let data = standard_bytes(bytes);
        assert_eq!(
            OptionalFeaturesSupported::from_data(&data),
            Err(DataError::ReservedBits {
                bits: u64::from(bits)
            }
            .into())
        );
    }
}

#[test]
fn the_counts_are_read_by_classification_and_subclass() {
    // M2-123 Tables 22 and 23.
    let data = standard_bytes([0, 0]);
    let read = OptionalFeaturesSupported::from_data(&data).unwrap();
    let count_at = |class, subclass| read.counts(class).unwrap().get(u4(subclass)).get();
    assert_eq!(count_at(Classification::Core, 0), 16);
    assert_eq!(count_at(Classification::Core, 2), 4);
    assert_eq!(count_at(Classification::Shorts, 1), 1);
    assert_eq!(count_at(Classification::Gestures, 3), 5);
    assert_eq!(count_at(Classification::Runs, 0), 7);
    assert_eq!(count_at(Classification::Effects, 15), 16);
    assert_eq!(
        read.counts(Classification::AdditionalColors)
            .unwrap()
            .get(u4(0))
            .get(),
        0
    );
    // Custom Classifications are not in this reply.
    assert_eq!(
        read.counts(Classification::Custom(CustomClassification::Number11)),
        None
    );
}

#[test]
fn a_details_reply_of_the_wrong_length_or_with_a_count_above_16_is_refused() {
    let short = vec![0; 129];
    assert_eq!(
        OptionalFeaturesSupported::from_data(&short),
        Err(DataError::Length {
            expected: 130,
            got: 129
        }
        .into())
    );
    // Byte 2 + 16 + 3 is Subclass 3 of Classification 0x11.
    let mut bytes = standard_bytes([0, 0]);
    bytes[2 + 16 + 3] = 17;
    assert_eq!(
        OptionalFeaturesSupported::from_data(&bytes),
        Err(DetailsError::Count {
            index: 21,
            value: 17
        })
    );
}

#[test]
fn the_custom_reply_is_96_bytes_one_declaration_per_custom_classification() {
    // M2-123 §9.2.2, Tables 24 and 25.
    assert_eq!(ManufacturerSpecificSounds::DATA_LEN, 96);
    let mut sounds = [Declaration::default(); 6];
    // Classification 0x1C (third) Subclass 5, and 0x1F (sixth) Subclass 0xF.
    sounds[2].set(u4(5), VariationCount::new(9).unwrap());
    sounds[5].set(u4(0xF), VariationCount::new(16).unwrap());
    let custom = ManufacturerSpecificSounds::new(sounds);
    let data = custom.to_data();
    let mut expected = vec![0u8; 96];
    expected[2 * 16 + 5] = 9;
    expected[5 * 16 + 15] = 16;
    assert_eq!(data.to_vec(), expected);
    assert_eq!(ManufacturerSpecificSounds::from_data(&data), Ok(custom));
    assert_eq!(
        custom
            .counts(CustomClassification::Number13)
            .get(u4(5))
            .get(),
        9
    );
    assert_eq!(
        custom
            .counts(CustomClassification::Number16)
            .get(u4(0xF))
            .get(),
        16
    );
    assert_eq!(
        custom
            .counts(CustomClassification::Number11)
            .get(u4(5))
            .get(),
        0
    );
}

#[test]
fn a_custom_reply_of_the_wrong_length_or_with_a_count_above_16_is_refused() {
    assert_eq!(
        ManufacturerSpecificSounds::from_data(&[0; 130]),
        Err(DataError::Length {
            expected: 96,
            got: 130
        }
        .into())
    );
    let mut bytes = vec![0u8; 96];
    bytes[40] = 100;
    assert_eq!(
        ManufacturerSpecificSounds::from_data(&bytes),
        Err(DetailsError::Count {
            index: 40,
            value: 100
        })
    );
}

/// Spec: m2-123/9.1.2#3
#[test]
fn a_variation_count_is_at_most_16() {
    assert_eq!(VariationCount::new(16).map(VariationCount::get), Some(16));
    assert_eq!(VariationCount::new(17), None);
}

/// Spec: m2-101/7.7#1
#[test]
fn the_details_reply_travels_in_the_profile_details_message() {
    // M2-101 §7.7: the reply carries the target and its data.
    let reply = ci_message::Message::ProfileConfiguration(
        profile_configuration::Message::DetailsReply(profile_configuration::DetailsReply {
            header: header_on(channel(2)),
            destination: Muid::new(testing::PEER).unwrap(),
            profile: NoteOn::PROFILE_ID,
            target: OptionalFeaturesSupported::INQUIRY_TARGET,
            data: SevenBitData::<U14>::try_from(details(Features::default()).to_data().to_vec())
                .unwrap(),
        }),
    );
    let bytes = reply.encode();
    assert_eq!(testing::decoded_message(bytes.payload()), reply);
    // The Inquiry Target and the length follow the Profile Id: 130 is 0x02 0x01
    // as two 7-bit bytes, least significant first.
    let at = bytes
        .as_bytes()
        .windows(5)
        .position(|w| w == [0x7E, 0x21, 0x01, 0x01, 0x01])
        .unwrap();
    assert_eq!(bytes.as_bytes()[at + 5..at + 8], [0x01, 0x02, 0x01]);
}

fn set(core: &[(u8, u8)], shorts: &[(u8, u8)], custom: &[(u8, u8)]) -> SoundSet {
    let mut standard = [Declaration::default(); 8];
    for &(subclass, n) in core {
        standard[0].set(u4(subclass), VariationCount::new(n).unwrap());
    }
    for &(subclass, n) in shorts {
        standard[1].set(u4(subclass), VariationCount::new(n).unwrap());
    }
    let mut sounds = [Declaration::default(); 6];
    for &(subclass, n) in custom {
        sounds[1].set(u4(subclass), VariationCount::new(n).unwrap());
    }
    SoundSet::new(
        OptionalFeaturesSupported::new(Features::default(), standard),
        ManufacturerSpecificSounds::new(sounds),
    )
}

fn sound(articulation: Articulation, variation: u8) -> Sound {
    Sound {
        articulation,
        variation: u4(variation),
    }
}

const PIZZICATO: Articulation = Articulation::Shorts(subclass::Shorts::Pizzicato);
const STACCATISSIMO: Articulation = Articulation::Shorts(subclass::Shorts::Staccatissimo);
const NORMAL_STACCATO: Articulation =
    Articulation::Shorts(subclass::Shorts::NormalStaccatoOffString);

/// Spec: m2-123/4.2#1
#[test]
fn a_sound_the_receiver_has_is_played_as_requested() {
    // M2-123 §6.1: the fallback applies only when there is no such sound.
    let have = set(&[(0, 1)], &[(0xA, 4)], &[]);
    assert_eq!(
        have.fallback(sound(PIZZICATO, 3)),
        Some(sound(PIZZICATO, 3))
    );
}

/// Spec: m2-123/6.1#2, m2-123/4.2#2
#[test]
fn a_missing_variation_falls_back_to_a_variation_of_the_same_subclass() {
    // M2-123 §6.1, first rule: 4 Variations of Pizzicato have indices 0 to 3.
    let have = set(&[(0, 1)], &[(0xA, 4), (0, 2)], &[]);
    assert_eq!(
        have.fallback(sound(PIZZICATO, 9)),
        Some(sound(PIZZICATO, 0))
    );
}

/// Spec: m2-123/6.1#3
#[test]
fn a_missing_subclass_falls_back_to_subclass_0_of_the_same_classification() {
    // M2-123 §6.1, second rule.
    let have = set(&[(0, 1)], &[(0, 2)], &[]);
    assert_eq!(
        have.fallback(sound(STACCATISSIMO, 1)),
        Some(sound(NORMAL_STACCATO, 1))
    );
    // The requested Variation does not exist there either.
    assert_eq!(
        have.fallback(sound(STACCATISSIMO, 5)),
        Some(sound(NORMAL_STACCATO, 0))
    );
}

/// Spec: m2-123/6.1#4
#[test]
fn a_missing_classification_falls_back_to_the_normal_sustain() {
    // M2-123 §6.1, third rule: Classification 1 (attribute type 0x10), Subclass 0.
    let have = set(&[(0, 3)], &[], &[]);
    assert_eq!(
        have.fallback(sound(PIZZICATO, 2)),
        Some(sound(Articulation::NORMAL, 2))
    );
    assert_eq!(
        have.fallback(sound(
            Articulation::Custom(CustomClassification::Number12, u4(7)),
            0
        )),
        Some(sound(Articulation::NORMAL, 0))
    );
}

/// Spec: m2-123/5.2.10#1, m2-123/5.2.10#2
#[test]
fn a_custom_sound_is_found_through_the_custom_declaration() {
    // M2-123 §5.2.10, §9.2.
    let have = set(&[(0, 1)], &[], &[(7, 2)]);
    let wanted = Articulation::Custom(CustomClassification::Number12, u4(7));
    assert_eq!(have.fallback(sound(wanted, 1)), Some(sound(wanted, 1)));
    assert_eq!(have.variations(wanted).get(), 2);
}

/// Spec: m2-123/5.2.1#1
#[test]
fn a_receiver_without_the_normal_sustain_has_nothing_to_fall_back_to() {
    // M2-123 §5.2.1 requires the sound; a receiver without it breaks the Profile.
    let have = set(&[(2, 1)], &[], &[]);
    assert_eq!(have.fallback(sound(PIZZICATO, 0)), None);
    assert_eq!(
        have.fallback(sound(Articulation::Core(subclass::Core::Legato), 0)),
        Some(sound(Articulation::Core(subclass::Core::Legato), 0))
    );
}

/// M2-123 §7.2: a Note On's articulation can declare how the note ends: a Staccato or Short ends
/// by itself, Legato joins the next note, and Pitch Fall End and Pitch Rise End end in a fall or a
/// rise. The others leave the ending to the Note Off.
/// Spec: m2-123/7.2#1, m2-123/7.2#2
#[test]
fn a_note_on_declares_how_the_note_ends_for_shorts_legato_and_pitch_end_gestures() {
    let ending = |a: Articulation| a.declared_ending();
    assert_eq!(
        ending(Articulation::Shorts(subclass::Shorts::Staccatissimo)),
        Some(DeclaredEnding::StopsBeforeNoteOff)
    );
    assert_eq!(
        ending(Articulation::Core(subclass::Core::Legato)),
        Some(DeclaredEnding::TransitionsToFollowingNote)
    );
    assert_eq!(
        ending(Articulation::Core(subclass::Core::MoltoLegato)),
        Some(DeclaredEnding::TransitionsToFollowingNote)
    );
    assert_eq!(
        ending(Articulation::Gestures(subclass::Gestures::PitchFallEnd)),
        Some(DeclaredEnding::PitchFall)
    );
    assert_eq!(
        ending(Articulation::Gestures(subclass::Gestures::PitchRiseEnd)),
        Some(DeclaredEnding::PitchRise)
    );
    assert_eq!(ending(Articulation::NORMAL), None);
    assert_eq!(
        ending(Articulation::Gestures(subclass::Gestures::PitchFallStart)),
        None
    );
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

/// M2-123 §9.1.2 p.33: a Responder which is a Receiver answers target 0x01 with 130 bytes: the
/// feature bitmap, then 16 variation counts for each of the Classifications 0x10 to 0x17, 0 for a
/// Subclass with no sounds.
///
/// Spec: m2-123/9.1.2#1, m2-123/9.1.2#2
#[test]
fn a_device_answers_the_optional_features_inquiry_with_130_bytes() {
    let mut standard = [Declaration::default(); 8];
    standard[0].set(u4(0), VariationCount::new(3).unwrap());
    let features = Features {
        mute_type: true,
        ..Features::default()
    };
    let replied = replied_details(
        NoteOn::PROFILE_ID,
        OptionalFeaturesSupported::INQUIRY_TARGET,
        &OptionalFeaturesSupported::new(features, standard).to_data(),
    );
    let mut want = vec![0u8; 130];
    want[0] = 0x01;
    want[2] = 3;
    assert_eq!(replied, want);
}

/// M2-123 §9.2.2 p.35: target 0x40 is answered with 96 bytes, 16 variation counts for each of
/// the Classifications 0x1A to 0x1F, 0 for a Subclass with no sounds.
///
/// Spec: m2-123/9.2.2#1, m2-123/9.2.2#2
#[test]
fn a_device_answers_the_manufacturer_sounds_inquiry_with_96_bytes() {
    let mut sounds = [Declaration::default(); 6];
    sounds[2].set(u4(5), VariationCount::new(9).unwrap());
    let replied = replied_details(
        NoteOn::PROFILE_ID,
        ManufacturerSpecificSounds::INQUIRY_TARGET,
        &ManufacturerSpecificSounds::new(sounds).to_data(),
    );
    let mut want = vec![0u8; 96];
    want[2 * 16 + 5] = 9;
    assert_eq!(replied, want);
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

/// M2-123 §9.1.1 p.33 and §9.2.1 p.35: an Initiator asks with target 0x01 for the features and
/// with 0x40 for the manufacturer's sounds.
///
/// Spec: m2-123/9.1.1#1, m2-123/6.1#5, m2-123/9#1, m2-123/9.2#1, m2-123/9.2.1#1
#[test]
fn an_initiator_asks_for_the_features_and_the_manufacturer_sounds() {
    for (target, raw) in [
        (OptionalFeaturesSupported::INQUIRY_TARGET, 0x01),
        (ManufacturerSpecificSounds::INQUIRY_TARGET, 0x40),
    ] {
        let inquiry = sent_inquiry(NoteOn::PROFILE_ID, target);
        assert_eq!(
            (inquiry.profile, inquiry.target.get().get()),
            (NoteOn::PROFILE_ID, raw)
        );
    }
}
