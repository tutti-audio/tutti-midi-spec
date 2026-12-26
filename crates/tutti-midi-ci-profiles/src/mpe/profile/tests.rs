use tutti_midi1::U7;

use super::*;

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
