use tutti_midi1::U7;

use super::*;
use crate::common::Profile as _;
use crate::mpe;
use tutti_midi_ci::message;
use tutti_midi_ci::profile_configuration as ci_profile;
use tutti_midi_ci::profile_configuration::NumberOfChannels;
use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
use tutti_midi_ci::seven_bit::SevenBitData;
use tutti_midi_ci::testing::{channel, details_inquiry_to, sent};
use tutti_midi1::U14;

/// M2-120 Table 8: the four bytes are a bitmap, a Pitch Bend enumeration and
/// the two controller enumerations.
/// Spec: m2-120/table-8#1, m2-120/3.7#2
#[test]
fn the_features_read_as_table_8_lays_them_out() {
    assert_eq!(
        Features::from_data(&[0x01, 0x01, 0x02, 0x01]),
        Ok(Features {
            channel_response_type_notification: true,
            pitch_bend: PitchBendSupport::PitchBendSupported,
            channel_pressure: ControllerSupport::BipolarControllerSupported,
            third_dimension_of_control: ControllerSupport::CcOnlySupported,
        })
    );
    assert_eq!(
        Features::from_data(&[0x00, 0x00, 0x00, 0x00]),
        Ok(Features {
            channel_response_type_notification: false,
            pitch_bend: PitchBendSupport::NoSupport,
            channel_pressure: ControllerSupport::NoSupport,
            third_dimension_of_control: ControllerSupport::NoSupport,
        })
    );
    assert_eq!(Features::INQUIRY_TARGET.get(), U7::new(0x01).unwrap());
}

/// A reserved bit of the bitmap, an undefined enumerator and a wrong length
/// are refused rather than read as the nearest feature, and what is accepted
/// writes back as it was read.
/// Spec: m2-120/table-8#1
#[test]
fn the_features_refuse_what_table_8_does_not_define() {
    for (data, bit) in [([0x02, 0, 0, 0], 0x02), ([0x40, 0, 0, 0], 0x40)] {
        assert_eq!(
            Features::from_data(&data),
            Err(DataError::ReservedBits { bits: bit }),
            "reserved bit {bit:#x}"
        );
    }
    assert_eq!(
        Features::from_data(&[0x80, 0, 0, 0]),
        Err(DataError::NotSevenBit { index: 0 })
    );
    for (data, index, value) in [
        ([0, 0x02, 0, 0], 1, 0x02),
        ([0, 0, 0x03, 0], 2, 0x03),
        ([0, 0, 0, 0x03], 3, 0x03),
    ] {
        assert_eq!(
            Features::from_data(&data),
            Err(DataError::Undefined { index, value })
        );
    }
    for (data, got) in [(&[0, 0, 0][..], 3), (&[0, 0, 0, 0, 0][..], 5)] {
        assert_eq!(
            Features::from_data(data),
            Err(DataError::Length { expected: 4, got })
        );
    }
    for flags in 0..=1u8 {
        for bend in 0..=1u8 {
            for pressure in 0..=2u8 {
                for third in 0..=2u8 {
                    let data = [flags, bend, pressure, third];
                    let features = Features::from_data(&data).expect("defined");
                    assert_eq!(features.to_data(), data);
                }
            }
        }
    }
}

/// M2-120 §4.9: a Sender learns from the Profile Details Reply whether the default or the
/// bipolar controllers apply.
///
/// Spec: m2-120/4.9#1
#[test]
fn profile_details_tell_whether_bipolar_controllers_apply() {
    let features = Features {
        third_dimension_of_control: ControllerSupport::BipolarControllerSupported,
        ..Features::default()
    };
    let data = SevenBitData::<U14>::try_from(features.to_data().to_vec()).unwrap();
    let offer = SupportedProfiles::try_from(vec![(
        channel(0),
        mpe::Zone::PROFILE_ID,
        SupportedProfile::new(NumberOfChannels::new(8).unwrap()),
    )])
    .unwrap()
    .with_details(
        channel(0),
        mpe::Zone::PROFILE_ID,
        Features::INQUIRY_TARGET,
        data,
    )
    .unwrap();
    let actions = details_inquiry_to(
        &offer,
        channel(0),
        mpe::Zone::PROFILE_ID,
        Features::INQUIRY_TARGET,
    );
    let [message::Message::ProfileConfiguration(ci_profile::Message::DetailsReply(reply))] =
        sent(&actions)[..]
    else {
        panic!("one Details Reply, got {actions:?}");
    };
    let read = Features::from_data(reply.data.as_bytes()).unwrap();
    assert_eq!(
        read.third_dimension_of_control,
        ControllerSupport::BipolarControllerSupported
    );
    assert_eq!(read.channel_pressure, ControllerSupport::CcOnlySupported);
}
