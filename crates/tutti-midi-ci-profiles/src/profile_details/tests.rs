use crate::note_on_orchestral_articulation::DetailsError;
use crate::profile_details::Error;
use tutti_midi_ci::profile_configuration as ci_profile;
use tutti_midi1::U7;
use tutti_midi1::U14;

use super::*;
use tutti_midi_ci::profile_configuration::details::InquiryTarget;
use tutti_midi_ci::profile_configuration::details::NumberOfMidiChannels;
use tutti_midi_ci::profile_configuration::id as ci_id;
use tutti_midi_ci::seven_bit::SevenBitData;

/// The method form of [`Reply::decode`].
trait Decode {
    fn decode(&self, profile: ci_id::Id, target: InquiryTarget) -> Result<Reply, Error>;
}

impl Decode for SevenBitData<U14> {
    fn decode(&self, profile: ci_id::Id, target: InquiryTarget) -> Result<Reply, Error> {
        Reply::decode(self, profile, target)
    }
}

fn data(bytes: &[u8]) -> SevenBitData<U14> {
    SevenBitData::<U14>::try_from(bytes.to_vec()).unwrap()
}

/// M2-121 Table 4 / M2-125 Table 4 / M2-123 Table 4 / M2-120 Table 4, typed out.
fn id(bank: u8, number: u8, version: u8, level: u8) -> ci_id::Id {
    ci_id::Id::Standard(ci_id::StandardDefined::new(
        U7::new(bank).unwrap(),
        U7::new(number).unwrap(),
        U7::new(version).unwrap(),
        U7::new(level).unwrap(),
    ))
}

const ORGAN: ci_id::Id = ci_id::Id::Standard(ci_id::StandardDefined::new(
    U7::new(0x20).unwrap(),
    U7::new(0x01).unwrap(),
    U7::new(0x01).unwrap(),
    U7::new(0x01).unwrap(),
));

const FEATURES: InquiryTarget = InquiryTarget::new(U7::new(0x01).unwrap());

/// Spec: m2-102/2.5.1#1
#[test]
fn number_of_channels_is_read_for_any_profile_by_the_registered_target() {
    // M2-102 §2.5.1 Table 8: in use then maximum, each 14 bits LSB first.
    let reply = data(&[0x01, 0x00, 0x04, 0x00]);
    let want = Ok(Reply::NumberOfMidiChannels(NumberOfMidiChannels {
        in_use: ci_profile::NumberOfChannels::new(1).unwrap(),
        maximum: ci_profile::NumberOfChannels::new(4).unwrap(),
    }));
    assert_eq!(
        reply.decode(
            id(0x31, 0x00, 0x01, 0x01),
            InquiryTarget::NUMBER_OF_CHANNELS
        ),
        want
    );
    assert_eq!(reply.decode(ORGAN, InquiryTarget::NUMBER_OF_CHANNELS), want);
}

/// Spec: m2-121/table-5#1
#[test]
fn an_organ_reply_is_the_one_byte_bitmap_of_m2_121_table_5() {
    // D0 soft pedal, D2 percussion, D4 crosstalk.
    let reply = data(&[0b1_0101]);
    let want = Reply::DrawbarOrgan(drawbar_organ::Features {
        soft_pedal: true,
        percussion: true,
        amount_of_crosstalk_leakage: true,
        ..Default::default()
    });
    for level in [0x00, 0x01, 0x02] {
        assert_eq!(
            reply.decode(id(0x20, 0x01, 0x01, level), FEATURES),
            Ok(want.clone())
        );
    }
}

/// Spec: m2-125/table-11#1
#[test]
fn a_drum_reply_is_the_ten_bytes_of_m2_125_table_11() {
    // Byte 1 D0 and D1 set; byte 2 D0 is Note 27 (High Q, Table 5).
    let mut bytes = [0u8; 10];
    bytes[0] = 0b11;
    bytes[1] = 0b1;
    let got = data(&bytes).decode(id(0x20, 0x03, 0x01, 0x01), FEATURES);
    let Ok(Reply::DefaultDrumNoteMap(features)) = got else {
        panic!("not a drum reply: {got:?}");
    };
    assert!(features.per_note_controllers && features.key_based_controllers);
    let notes: Vec<u8> = features
        .sounds
        .iter()
        .map(|i| i.note_number().get())
        .collect();
    assert_eq!(notes, [27]);
}

/// Spec: m2-123/9.1.2#1
#[test]
fn an_articulation_reply_is_130_bytes_and_its_custom_reply_96() {
    // M2-123 §9.1.2: bitmap D0 mute type and D2 playing position, then the
    // Core Classification's Subclass 0 has 3 Variations.
    let mut bytes = vec![0u8; 130];
    bytes[0] = 0b101;
    bytes[2] = 3;
    let got = data(&bytes).decode(NoteArticulation::PROFILE_ID, FEATURES);
    let Ok(Reply::NoteOnOrchestralArticulation(details)) = got else {
        panic!("not an articulation reply: {got:?}");
    };
    assert!(details.features.mute_type && details.features.playing_position);
    assert!(!details.features.mute_amount && !details.features.note_off_velocity);
    let core = details
        .counts(crate::note_on_orchestral_articulation::Classification::Core)
        .unwrap();
    assert_eq!(
        core.get(tutti_midi1::data_types::U4::new(0).unwrap()).get(),
        3
    );
    assert_eq!(
        core.get(tutti_midi1::data_types::U4::new(1).unwrap()).get(),
        0
    );

    // §9.2.2: the first custom Classification's Subclass 0 has 2.
    let mut bytes = vec![0u8; 96];
    bytes[0] = 2;
    let got = data(&bytes).decode(
        NoteArticulation::PROFILE_ID,
        InquiryTarget::new(U7::new(0x40).unwrap()),
    );
    assert!(
        matches!(got, Ok(Reply::ManufacturerSpecificSounds(_))),
        "{got:?}"
    );
}

fn articulation(error: DataError) -> Error {
    Error::NoteOnOrchestralArticulation(DetailsError::Data(error))
}

fn articulation_length(expected: usize, got: usize) -> Error {
    articulation(DataError::Length { expected, got })
}

const CUSTOM: InquiryTarget = InquiryTarget::new(U7::new(0x40).unwrap());

fn untyped(profile: ci_id::Id, target: InquiryTarget) -> Result<Reply, Error> {
    Err(Error::Unsupported { profile, target })
}

#[test]
fn the_profile_id_and_target_decide_never_the_length() {
    let organ = data(&[0b1]);
    // The same one byte under the drum Profile, the MPE Profile, an unknown
    // Version of the organ Profile, an unknown target or the articulation
    // Profile is not an organ reply.
    let drum = id(0x20, 0x03, 0x01, 0x01);
    let mpe = id(0x31, 0x00, 0x01, 0x01);
    let version_2 = id(0x20, 0x01, 0x02, 0x01);
    assert_eq!(
        organ.decode(drum, FEATURES),
        Err(DataError::Length {
            expected: 10,
            got: 1
        }
        .into())
    );
    assert_eq!(
        organ.decode(mpe, FEATURES),
        Err(DataError::Length {
            expected: 4,
            got: 1
        }
        .into())
    );
    assert_eq!(
        organ.decode(version_2, FEATURES),
        untyped(version_2, FEATURES)
    );
    assert_eq!(organ.decode(ORGAN, CUSTOM), untyped(ORGAN, CUSTOM));
    assert_eq!(
        organ.decode(NoteArticulation::PROFILE_ID, FEATURES),
        Err(articulation_length(130, 1))
    );

    // Ten bytes that are a valid drum reply are not an organ's or an
    // articulation's.
    let mut drum_bytes = [0u8; 10];
    drum_bytes[0] = 1;
    let drum_reply = data(&drum_bytes);
    assert_eq!(
        drum_reply.decode(ORGAN, FEATURES),
        Err(DataError::Length {
            expected: 1,
            got: 10
        }
        .into())
    );
    assert_eq!(
        drum_reply.decode(NoteArticulation::PROFILE_ID, FEATURES),
        Err(articulation_length(130, 10))
    );
    assert!(
        drum_reply
            .decode(id(0x20, 0x03, 0x01, 0x00), FEATURES)
            .is_ok()
    );

    // A reserved bit is not read as a reply.
    assert_eq!(
        data(&[0b10_0000]).decode(ORGAN, FEATURES),
        Err(DataError::ReservedBits { bits: 0b10_0000 }.into())
    );
}

/// Spec: m2-123/9.1#1
#[test]
fn a_reply_of_the_wrong_length_is_refused_whatever_the_profile() {
    // Table 8 is four bytes; M2-123 §9.1 is 130 and §9.2 is 96.
    for (reply, profile, target, expected) in [
        (
            data(&[0x01, 0x00, 0x04]),
            ORGAN,
            InquiryTarget::NUMBER_OF_CHANNELS,
            4,
        ),
        (
            data(&[0u8; 129]),
            NoteArticulation::PROFILE_ID,
            FEATURES,
            130,
        ),
        (data(&[0u8; 95]), NoteArticulation::PROFILE_ID, CUSTOM, 96),
    ] {
        assert_eq!(
            reply.decode(profile, target),
            Err(DataError::Length {
                expected,
                got: reply.as_bytes().len()
            })
            .map_err(|error| match profile == NoteArticulation::PROFILE_ID {
                true => articulation(error),
                false => error.into(),
            })
        );
    }
}

#[test]
fn a_drum_reply_under_an_unknown_target_is_untyped() {
    let mut drum = [0u8; 10];
    drum[0] = 1;
    let profile = id(0x20, 0x03, 0x01, 0x01);
    assert_eq!(
        data(&drum).decode(profile, CUSTOM),
        untyped(profile, CUSTOM)
    );
}

/// Spec: m2-120/3.7#1
#[test]
fn the_mpe_features_are_read_for_the_mpe_profile_by_the_features_target() {
    // M2-120 Table 8: the bitmap's bit 0 is the Channel Response Type Notification.
    let reply = data(&[0x01, 0x01, 0x00, 0x00]);
    let Ok(Reply::Mpe(features)) = reply.decode(mpe::Zone::PROFILE_ID, FEATURES) else {
        panic!("the features of the MPE Profile are typed")
    };
    assert!(features.channel_response_type_notification);
    // Another Profile on the same target is not the MPE Profile's reply.
    let other = id(0x31, 0x01, 0x01, 0x01);
    assert_eq!(reply.decode(other, FEATURES), untyped(other, FEATURES));
}
