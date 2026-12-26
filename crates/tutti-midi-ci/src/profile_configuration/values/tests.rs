use crate::header::DeviceId;
use crate::header::Header;
use crate::header::Muid;
use crate::management::StatusDetails;
use crate::management::StatusMessage;
use crate::message;
use crate::message::Decoded;
use crate::nak;
use crate::profile_configuration::List;
use crate::profile_configuration::ListError;
use crate::profile_configuration::Lists;
use crate::profile_configuration::SpecificData;
use crate::profile_configuration::clip_file::{self, SetProfileOn};
use crate::profile_configuration::details;
use crate::profile_configuration::details::InquiryTarget;
use crate::profile_configuration::id;
use crate::seven_bit;
use crate::seven_bit::SevenBitData;
use crate::{management, profile_configuration};
use proptest::prelude::*;
use tutti_midi_testing::payload;
use tutti_midi1::data_types::U28;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::function_block::MidiCiVersion;

use super::*;
use crate::testing::{
    DESTINATION_MUID, SOURCE_MUID, channel, decoded_message, destination_bytes, header_on,
    not_understood, preamble, standard_profile,
};

const BROADCAST: [u8; 4] = [0x7F; 4];

fn piano() -> id::Id {
    id::Id::standard(0x01, 0x02, 0x03, 0x04)
}

fn vendor() -> id::Id {
    id::Id::from_bytes([0x00, 0x21, 0x09, 0x05, 0x06]).unwrap()
}

fn one_byte_vendor() -> id::Id {
    id::Id::from_bytes([0x41, 0x00, 0x00, 0x07, 0x08]).unwrap()
}

impl id::Id {
    fn standard(bank: u8, number: u8, version: u8, level: u8) -> Self {
        Self::Standard(id::StandardDefined::new(
            U7::new(bank).unwrap(),
            U7::new(number).unwrap(),
            U7::new(version).unwrap(),
            U7::new(level).unwrap(),
        ))
    }
}

#[test]
fn a_standard_profile_id_is_7e_bank_number_version_level() {
    // §7.3.1, Table 19.
    assert_eq!(piano().to_bytes(), [0x7E, 0x01, 0x02, 0x03, 0x04]);
    let id::Id::Standard(p) = piano() else {
        unreachable!()
    };
    assert_eq!(
        (p.bank(), p.number(), p.version(), p.level()),
        (
            U7::new(1).unwrap(),
            U7::new(2).unwrap(),
            U7::new(3).unwrap(),
            U7::new(4).unwrap()
        )
    );
}

/// Spec: m2-101/7.3.1#1, m2-102/2.2#2
#[test]
fn a_manufacturer_profile_id_is_its_sysex_id_then_two_info_bytes() {
    // §7.3.1: a three-byte id fills bytes 1 to 3; a one-byte id is in the first byte
    // and the remaining two bytes are zeroes.
    let id::Id::Manufacturer(p) = vendor() else {
        panic!("a manufacturer's")
    };
    assert_eq!(
        p.manufacturer(),
        ManufacturerId::new([0, 0x21, 0x09]).unwrap()
    );
    assert_eq!(p.info(), [U7::new(5).unwrap(), U7::new(6).unwrap()]);
    assert_eq!(vendor().to_bytes(), [0x00, 0x21, 0x09, 0x05, 0x06]);
    let id::Id::Manufacturer(p) = one_byte_vendor() else {
        panic!("a manufacturer's")
    };
    assert_eq!(p.manufacturer(), ManufacturerId::new([0x41, 0, 0]).unwrap());
    assert_eq!(one_byte_vendor().to_bytes(), [0x41, 0, 0, 0x07, 0x08]);
}

#[test]
fn a_profile_id_that_is_not_one_is_refused() {
    // A one-byte id followed by a non-zero byte, and a byte with its top bit set,
    // in each position.
    assert_eq!(id::Id::from_bytes([0x41, 0x01, 0x00, 0, 0]), None);
    assert_eq!(id::Id::from_bytes([0x41, 0x00, 0x01, 0, 0]), None);
    for i in 0..5 {
        let mut bytes = [0x7E, 1, 2, 3, 4];
        bytes[i] = 0x80;
        assert_eq!(id::Id::from_bytes(bytes), None, "byte {i}");
    }
    // A manufacturer with the id `7E` would read back as a Standard Profile.
    assert_eq!(
        id::ManufacturerSpecific::new(
            ManufacturerId::UNIVERSAL_NON_REAL_TIME,
            [U7::new(0).unwrap(); 2]
        ),
        None
    );
}

#[test]
fn the_inquiry_is_table_17_byte_for_byte() {
    // Device ID is the address asked; no body.
    let message = message::Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
        profile_configuration::Inquiry {
            header: header_on(channel(3)),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
        },
    ));
    let want = preamble(0x03, 0x20, destination_bytes());
    assert_eq!(message.encode().as_bytes().to_vec(), want);
    assert_eq!(decoded_message(payload(&want)), message);
    assert_eq!(profile_configuration::Inquiry::SUB_ID_2.get(), 0x20);
    assert_eq!(
        message.destination(),
        header::Destination::Muid(Muid::new(DESTINATION_MUID).unwrap())
    );
}

#[test]
fn the_reply_is_table_18_enabled_list_then_disabled_list() {
    let message = message::Message::ProfileConfiguration(profile_configuration::Message::Reply(
        profile_configuration::Reply {
            header: header_on(DeviceId::Group),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            profiles: Lists::new(
                List::try_from(vec![piano(), vendor()]).unwrap(),
                List::try_from(vec![one_byte_vendor()]).unwrap(),
            ),
        },
    ));
    let mut want = preamble(0x7E, 0x21, destination_bytes());
    want.extend([2, 0]); // cep, LSB first
    want.extend([0x7E, 1, 2, 3, 4]);
    want.extend([0x00, 0x21, 0x09, 5, 6]);
    want.extend([1, 0]); // cdp
    want.extend([0x41, 0, 0, 7, 8]);
    assert_eq!(message.encode().as_bytes().to_vec(), want);
    let message::Message::ProfileConfiguration(profile_configuration::Message::Reply(
        profile_configuration::Reply { profiles, .. },
    )) = decoded_message(payload(&want))
    else {
        panic!("a reply")
    };
    assert_eq!(profiles.enabled(), [piano(), vendor()]);
    assert_eq!(profiles.disabled(), [one_byte_vendor()]);
}

#[test]
fn a_reply_declaring_no_profiles_is_two_zero_counts() {
    // §7.13.
    let message = message::Message::ProfileConfiguration(profile_configuration::Message::Reply(
        profile_configuration::Reply {
            header: header_on(DeviceId::FunctionBlock),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            profiles: Lists::none(),
        },
    ));
    let mut want = preamble(0x7F, 0x21, destination_bytes());
    want.extend([0, 0, 0, 0]);
    assert_eq!(message.encode().as_bytes().to_vec(), want);
    assert_eq!(decoded_message(payload(&want)), message);
}

#[test]
fn a_reply_whose_count_runs_past_the_message_is_malformed() {
    let mut bytes = preamble(0x7F, 0x21, destination_bytes());
    bytes.extend([2, 0, 0x7E, 1, 2, 3, 4]); // two enabled declared, one there
    assert_eq!(
        not_understood(payload(&bytes)).reason,
        message::Reason::Malformed
    );
    let mut bytes = preamble(0x7F, 0x21, destination_bytes());
    bytes.extend([0, 0]); // no second count
    assert_eq!(
        not_understood(payload(&bytes)).reason,
        message::Reason::Malformed
    );
}

#[test]
fn a_list_of_more_than_14_bits_is_refused_and_the_most_is_written() {
    let id = piano();
    assert_eq!(
        List::try_from(vec![id; 0x4000]),
        Err(ListError { len: 0x4000 })
    );
    assert_eq!(List::new(vec![id; 0x4000]), None);
    let full = Lists::new(List::try_from(vec![id; 0x3FFF]).unwrap(), List::default());
    let message = message::Message::ProfileConfiguration(profile_configuration::Message::Reply(
        profile_configuration::Reply {
            header: header_on(DeviceId::FunctionBlock),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            profiles: full.clone(),
        },
    ));
    let bytes = message.encode();
    assert_eq!(&bytes.as_bytes()[13..15], [0x7F, 0x7F]);
    let message::Message::ProfileConfiguration(profile_configuration::Message::Reply(
        profile_configuration::Reply { profiles, .. },
    )) = decoded_message(payload(bytes.as_bytes()))
    else {
        panic!("a reply")
    };
    assert_eq!(profiles, full);
}

#[test]
fn set_on_is_table_24_with_the_channels_requested_lsb_first() {
    let message = message::Message::ProfileConfiguration(
        profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
            header: header_on(DeviceId::Channel(MidiChannel::new(0).unwrap())),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            profile: piano(),
            channels: Some(profile_configuration::NumberOfChannels::new(130).unwrap()),
        }),
    );
    let mut want = preamble(0x00, 0x22, destination_bytes());
    want.extend([0x7E, 1, 2, 3, 4]);
    want.extend([0x02, 0x01]); // 130 = 1 << 7 | 2
    assert_eq!(message.encode().as_bytes().to_vec(), want);
    assert_eq!(decoded_message(payload(&want)), message);
}

/// Spec: m2-101/7.8#1
#[test]
fn a_set_on_to_the_group_or_function_block_is_table_24_with_zero_channels() {
    for (device, target) in [
        (0x7Eu8, profile_configuration::Destination::Group),
        (0x7F, profile_configuration::Destination::FunctionBlock),
    ] {
        let message = message::Message::ProfileConfiguration(
            profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
                header: header_on(target.address()),
                destination: Muid::new(DESTINATION_MUID).unwrap(),
                profile: piano(),
                channels: Some(target.channels()),
            }),
        );
        let mut want = preamble(device, 0x22, destination_bytes());
        want.extend([0x7E, 1, 2, 3, 4, 0, 0]);
        assert_eq!(message.encode().as_bytes().to_vec(), want, "{device:#x}");
        assert_eq!(decoded_message(payload(&want)), message);
    }
}

/// Tables 26 and 27: a report at the Group or Function Block has `00 00` for
/// its count and the Broadcast MUID as its destination.
#[test]
fn enabled_and_disabled_reports_at_the_group_or_function_block_are_zero_count_bytes() {
    for (sub, enabled) in [(0x24u8, true), (0x25, false)] {
        for (device, target) in [
            (0x7Eu8, profile_configuration::Destination::Group),
            (0x7F, profile_configuration::Destination::FunctionBlock),
        ] {
            let (header, channels, profile) = (
                header_on(target.address()),
                Some(target.channels()),
                piano(),
            );
            let message = if enabled {
                message::Message::ProfileConfiguration(
                    profile_configuration::Message::EnabledReport(
                        profile_configuration::EnabledReport {
                            header,
                            profile,
                            channels,
                        },
                    ),
                )
            } else {
                message::Message::ProfileConfiguration(
                    profile_configuration::Message::DisabledReport(
                        profile_configuration::DisabledReport {
                            header,
                            profile,
                            channels,
                        },
                    ),
                )
            };
            let mut want = vec![0x7E, device, 0x0D, sub, 0x02];
            want.extend(Muid::new(SOURCE_MUID).unwrap().to_le_bytes());
            want.extend([0x7F, 0x7F, 0x7F, 0x7F]);
            want.extend([0x7E, 1, 2, 3, 4, 0, 0]);
            assert_eq!(
                message.encode().as_bytes().to_vec(),
                want,
                "{sub:#x} at {device:#x}"
            );
            assert_eq!(decoded_message(payload(&want)), message);
        }
    }
}

/// §7.8, §7.10 and §7.11 notes: the count is 0x0000 at address 0x7E or 0x7F.
#[test]
fn a_group_or_function_block_address_with_channels_is_not_read() {
    for sub in [0x22u8, 0x24, 0x25] {
        for device in [0x7Eu8, 0x7F] {
            let destination = if sub == 0x22 {
                destination_bytes()
            } else {
                BROADCAST
            };
            let mut bytes = preamble(device, sub, destination);
            bytes.extend([0x7E, 1, 2, 3, 4, 3, 0]);
            assert_eq!(
                not_understood(payload(&bytes)).reason,
                message::Reason::Malformed,
                "{sub:#x} at {device:#x}"
            );
            // The same count at a Channel is read.
            bytes[1] = 0x05;
            assert!(matches!(
                decoded_message(payload(&bytes)),
                message::Message::ProfileConfiguration(
                    profile_configuration::Message::SetProfileOn(
                        profile_configuration::SetProfileOn { .. }
                    )
                ) | message::Message::ProfileConfiguration(
                    profile_configuration::Message::EnabledReport(
                        profile_configuration::EnabledReport { .. }
                    )
                ) | message::Message::ProfileConfiguration(
                    profile_configuration::Message::DisabledReport(
                        profile_configuration::DisabledReport { .. }
                    )
                )
            ));
        }
    }
}

#[test]
fn one_byte_of_the_two_count_bytes_is_malformed_at_either_version() {
    for version in [0x01, 0x02] {
        let mut bytes = preamble(0x7F, 0x22, destination_bytes());
        bytes[4] = version;
        bytes.extend([0x7E, 1, 2, 3, 4, 0x00]);
        assert_eq!(
            not_understood(payload(&bytes)).reason,
            message::Reason::Malformed
        );
    }
}

#[test]
fn set_off_is_table_25_with_two_reserved_bytes_that_are_ignored() {
    let message = message::Message::ProfileConfiguration(
        profile_configuration::Message::SetProfileOff(profile_configuration::SetProfileOff {
            header: header_on(DeviceId::Group),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            profile: piano(),
        }),
    );
    let mut want = preamble(0x7E, 0x23, destination_bytes());
    want.extend([0x7E, 1, 2, 3, 4, 0, 0]);
    assert_eq!(message.encode().as_bytes().to_vec(), want);
    assert_eq!(decoded_message(payload(&want)), message);
    // Reserved bytes: whatever a sender puts there, the message is the same.
    let n = want.len();
    want[n - 2..].copy_from_slice(&[0x55, 0x66]);
    assert_eq!(decoded_message(payload(&want)), message);
}

/// Spec: m2-101/7.10#5, m2-101/7.11#5
#[test]
fn enabled_and_disabled_reports_are_tables_26_and_27_to_the_broadcast_muid() {
    for (sub, enabled) in [(0x24u8, true), (0x25, false)] {
        let profile = piano();
        let target = profile_configuration::Destination::Channel {
            channel: MidiChannel::new(9).unwrap(),
            channels: profile_configuration::NumberOfChannels::new(3).unwrap(),
        };
        let message = if enabled {
            message::Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
                profile_configuration::EnabledReport {
                    header: header_on(target.address()),
                    profile,
                    channels: Some(target.channels()),
                },
            ))
        } else {
            message::Message::ProfileConfiguration(profile_configuration::Message::DisabledReport(
                profile_configuration::DisabledReport {
                    header: header_on(target.address()),
                    profile,
                    channels: Some(target.channels()),
                },
            ))
        };
        let mut want = preamble(0x09, sub, BROADCAST);
        want.extend([0x7E, 1, 2, 3, 4, 3, 0]);
        assert_eq!(message.encode().as_bytes().to_vec(), want, "{sub:#x}");
        assert_eq!(decoded_message(payload(&want)), message);
        assert_eq!(message.destination(), header::Destination::Broadcast);
        // A report always carries the Broadcast MUID as its Destination MUID.
        let mut unicast = want.clone();
        unicast[9..13].copy_from_slice(&destination_bytes());
        assert_eq!(
            not_understood(payload(&unicast)).reason,
            message::Reason::WrongDestination
        );
    }
}

/// Spec: m2-101/7.4#2, m2-101/7.5#2, m2-102/2.4#15, m2-102/2.4#18
#[test]
fn added_and_removed_reports_are_tables_20_and_21_to_the_broadcast_muid() {
    let added = message::Message::ProfileConfiguration(
        profile_configuration::Message::AddedReport(profile_configuration::AddedReport {
            header: header_on(DeviceId::FunctionBlock),
            profile: vendor(),
        }),
    );
    let removed = message::Message::ProfileConfiguration(
        profile_configuration::Message::RemovedReport(profile_configuration::RemovedReport {
            header: header_on(DeviceId::FunctionBlock),
            profile: vendor(),
        }),
    );
    for (message, sub) in [(&added, 0x26u8), (&removed, 0x27)] {
        let mut want = preamble(0x7F, sub, BROADCAST);
        want.extend([0x00, 0x21, 0x09, 5, 6]);
        assert_eq!(message.encode().as_bytes().to_vec(), want);
        assert_eq!(&decoded_message(payload(&want)), message);
        let mut unicast = want.clone();
        unicast[9..13].copy_from_slice(&destination_bytes());
        assert_eq!(
            not_understood(payload(&unicast)).reason,
            message::Reason::WrongDestination
        );
    }
}

#[test]
fn the_details_inquiry_is_table_22_and_the_reply_table_23() {
    let inquiry = message::Message::ProfileConfiguration(
        profile_configuration::Message::DetailsInquiry(profile_configuration::DetailsInquiry {
            header: header_on(channel(2)),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            profile: piano(),
            target: InquiryTarget::NUMBER_OF_CHANNELS,
        }),
    );
    let mut want = preamble(0x02, 0x28, destination_bytes());
    want.extend([0x7E, 1, 2, 3, 4, 0x00]);
    assert_eq!(inquiry.encode().as_bytes().to_vec(), want);
    assert_eq!(decoded_message(payload(&want)), inquiry);

    let data = details::NumberOfMidiChannels {
        in_use: profile_configuration::NumberOfChannels::new(0).unwrap(),
        maximum: profile_configuration::NumberOfChannels::new(200).unwrap(),
    }
    .to_data();
    let reply = message::Message::ProfileConfiguration(
        profile_configuration::Message::DetailsReply(profile_configuration::DetailsReply {
            header: header_on(channel(2)),
            destination: Muid::new(DESTINATION_MUID).unwrap(),
            profile: piano(),
            target: InquiryTarget::NUMBER_OF_CHANNELS,
            data: data.clone(),
        }),
    );
    let mut want = preamble(0x02, 0x29, destination_bytes());
    want.extend([0x7E, 1, 2, 3, 4, 0x00]);
    // M2-102 Table 8: length 4, in use 0, maximum 200 = 1 << 7 | 72.
    want.extend([0x04, 0x00, 0x00, 0x00, 72, 1]);
    assert_eq!(reply.encode().as_bytes().to_vec(), want);
    let message::Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
        profile_configuration::DetailsReply { data: got, .. },
    )) = decoded_message(payload(&want))
    else {
        panic!("a reply")
    };
    assert_eq!(
        got.as_number_of_midi_channels().unwrap().maximum,
        profile_configuration::NumberOfChannels::new(200).unwrap()
    );
    assert_eq!(
        got.as_number_of_midi_channels().unwrap().in_use,
        profile_configuration::NumberOfChannels::new(0).unwrap()
    );
    assert_eq!(got, data);
}

/// Spec: m2-101/7.12#1
#[test]
fn profile_specific_data_is_table_28_with_a_four_byte_length() {
    let data = SevenBitData::<U28>::try_from(vec![1, 2, 3]).unwrap();
    for (destination, wire) in [
        (
            header::Destination::Muid(Muid::new(DESTINATION_MUID).unwrap()),
            destination_bytes(),
        ),
        (header::Destination::Broadcast, BROADCAST),
    ] {
        let message =
            message::Message::ProfileConfiguration(profile_configuration::Message::SpecificData(
                SpecificData::new(header_on(channel(15)), destination, vendor(), data.clone())
                    .unwrap(),
            ));
        let mut want = preamble(0x0F, 0x2F, wire);
        want.extend([0x00, 0x21, 0x09, 5, 6]);
        want.extend([3, 0, 0, 0]);
        want.extend([1, 2, 3]);
        assert_eq!(message.encode().as_bytes().to_vec(), want);
        assert_eq!(decoded_message(payload(&want)), message);
        assert_eq!(message.destination(), destination);
    }
    // A length of 128 is `00 01 00 00`.
    let long =
        message::Message::ProfileConfiguration(profile_configuration::Message::SpecificData(
            SpecificData::new(
                header_on(channel(0)),
                header::Destination::Muid(Muid::new(DESTINATION_MUID).unwrap()),
                piano(),
                SevenBitData::<U28>::try_from(vec![9; 128]).unwrap(),
            )
            .unwrap(),
        ));
    assert_eq!(&long.encode().as_bytes()[18..22], [0x00, 0x01, 0x00, 0x00]);
    assert_eq!(decoded_message(payload(long.encode().as_bytes())), long);
}

/// Spec: m2-101/7.12#2, m2-101/3.3.3#1
#[test]
fn profile_specific_data_to_the_broadcast_muid_is_at_most_512_bytes_with_its_delimiters() {
    let specific = |destination, len| {
        SpecificData::new(
            header_on(channel(0)),
            destination,
            vendor(),
            SevenBitData::<U28>::try_from(vec![5; len]).unwrap(),
        )
    };
    let most = SpecificData::BROADCAST_MAX_DATA;
    let at_limit =
        message::Message::ProfileConfiguration(profile_configuration::Message::SpecificData(
            specific(header::Destination::Broadcast, most).unwrap(),
        ));
    // F0 and F7 around the payload `encode` gives.
    assert_eq!(at_limit.encode().as_bytes().len() + 2, 512);
    assert_eq!(specific(header::Destination::Broadcast, most + 1), None);
    // One device's buffer is the receiver's to have declared (§5.5.3): no cap here.
    let to_one = specific(
        header::Destination::Muid(Muid::new(DESTINATION_MUID).unwrap()),
        most + 1,
    )
    .unwrap();
    assert_eq!(to_one.data().as_bytes().len(), most + 1);
    // A message that arrives is read whatever its size.
    let mut oversized = preamble(0x00, 0x2F, BROADCAST);
    oversized.extend([0x00, 0x21, 0x09, 5, 6]);
    oversized.extend(U28::new((most + 1) as u32).unwrap().to_le_bytes());
    oversized.extend(vec![5; most + 1]);
    let Decoded::Message(message::Message::ProfileConfiguration(
        profile_configuration::Message::SpecificData(read),
    )) = message::Message::decode(payload(&oversized))
    else {
        panic!("a Profile Specific Data message");
    };
    assert_eq!(read.data().as_bytes().len(), most + 1);
}

#[test]
fn a_length_that_runs_past_the_message_or_holds_a_non_data_byte_is_malformed() {
    // (case, sub-ID#2, the body after the preamble)
    let cases: [(&str, u8, u8, Vec<u8>); 3] = [
        (
            "details: 3 declared, 2 there",
            0x02,
            0x29,
            vec![0x7E, 1, 2, 3, 4, 0x40, 0x03, 0x00, 1, 2],
        ),
        (
            "specific data: 5 declared, 2 there",
            0x0F,
            0x2F,
            vec![0x7E, 1, 2, 3, 4, 5, 0, 0, 0, 1, 2],
        ),
        (
            "specific data: 2^28 - 1 declared",
            0x0F,
            0x2F,
            vec![0x7E, 1, 2, 3, 4, 0x7F, 0x7F, 0x7F, 0x7F],
        ),
    ];
    for (name, channel, sub, body) in cases {
        let mut bytes = preamble(channel, sub, destination_bytes());
        bytes.extend(body);
        assert_eq!(
            not_understood(payload(&bytes)).reason,
            message::Reason::Malformed,
            "{name}"
        );
    }
}

#[test]
fn data_that_cannot_be_carried_is_refused_at_construction() {
    assert_eq!(
        SevenBitData::<U28>::try_from(vec![0x80]),
        Err(seven_bit::DataError::NotSevenBit)
    );
    assert_eq!(
        SevenBitData::<U14>::try_from(vec![0; 0x4000]),
        Err(seven_bit::DataError::TooLong)
    );
    assert!(SevenBitData::<U14>::try_from(vec![0x7F; 0x3FFF]).is_ok());
    assert_eq!(SevenBitData::<U14>::MAX_LEN, 0x3FFF);
    assert_eq!(SevenBitData::<U28>::MAX_LEN, 0x0FFF_FFFF);
}

#[test]
fn an_inquiry_or_a_set_to_the_broadcast_muid_is_for_nobody() {
    // Tables 17, 18, 22 to 25: one device. The broadcast is for the reports.
    for (sub, body) in [
        (0x20u8, vec![]),
        (0x21, vec![0, 0, 0, 0]),
        (0x22, vec![0x7E, 1, 2, 3, 4, 0, 0]),
        (0x23, vec![0x7E, 1, 2, 3, 4, 0, 0]),
        (0x28, vec![0x7E, 1, 2, 3, 4, 0]),
        (0x29, vec![0x7E, 1, 2, 3, 4, 0, 0, 0]),
    ] {
        let mut bytes = preamble(0x7F, sub, BROADCAST);
        bytes.extend(body);
        assert_eq!(
            not_understood(payload(&bytes)).reason,
            message::Reason::WrongDestination,
            "{sub:#x}"
        );
    }
}

#[test]
fn bytes_after_the_last_field_are_ignored() {
    // §5.3, as for every body.
    let mut bytes = preamble(0x7F, 0x26, BROADCAST);
    bytes.extend([0x7E, 1, 2, 3, 4, 0x55, 0x66]);
    let message::Message::ProfileConfiguration(profile_configuration::Message::AddedReport(
        profile_configuration::AddedReport { profile, .. },
    )) = decoded_message(payload(&bytes))
    else {
        panic!("an Added Report")
    };
    assert_eq!(profile, piano());
}

#[test]
fn a_malformed_profile_message_is_unread_and_nakked_0x41_on_its_address() {
    // A Set On with a Profile Id cut short.
    let mut bytes = preamble(0x05, 0x22, destination_bytes());
    bytes.extend([0x7E, 1, 2]);
    let unread = not_understood(payload(&bytes));
    assert_eq!(unread.reason, message::Reason::Malformed);
    let message::Message::Management(management::Message::Nak(management::Nak {
        header, nak, ..
    })) = unread.nak(Muid::new(DESTINATION_MUID).unwrap()).unwrap()
    else {
        panic!("a NAK")
    };
    assert_eq!(header.device_id, channel(5));
    assert_eq!(nak.original_transaction_sub_id2, U7::new(0x22).unwrap());
    assert_eq!(nak.status, nak::Status::Malformed);
}

#[test]
fn a_nak_for_an_unsupported_profile_carries_status_04_and_the_profile_id() {
    // §5.11.3: for Profile Configuration the 5 detail bytes are the Profile Id.
    let nak = StatusMessage::new(U7::new(0x22).unwrap(), nak::Status::ProfileNotSupported)
        .details(StatusDetails::profile(piano()));
    let message = message::Message::Management(management::Message::Nak(management::Nak {
        header: header_on(channel(1)),
        destination: Muid::new(DESTINATION_MUID).unwrap(),
        nak,
    }));
    let bytes = message.encode();
    assert_eq!(
        &bytes.as_bytes()[13..21],
        [0x22, 0x04, 0x00, 0x7E, 1, 2, 3, 4]
    );
    assert_eq!(decoded_message(payload(bytes.as_bytes())), message);
}

#[test]
fn profile_channels_hold_14_bits_and_zero_is_by_address() {
    assert_eq!(
        profile_configuration::NumberOfChannels::new(0x3FFF),
        Some(profile_configuration::NumberOfChannels::new(0x3FFF).unwrap())
    );
    assert_eq!(profile_configuration::NumberOfChannels::new(0x4000), None);
    assert!(profile_configuration::NumberOfChannels::BY_ADDRESS.is_by_address());
    assert!(
        !profile_configuration::NumberOfChannels::new(1)
            .unwrap()
            .is_by_address()
    );
}

/// Spec: m2-102/2.5#1
#[test]
fn registered_targets_are_below_0x40() {
    assert!(InquiryTarget::new(U7::new(0x3F).unwrap()).is_registered());
    assert!(!InquiryTarget::new(U7::new(0x40).unwrap()).is_registered());
}

#[test]
fn the_reserved_profile_sub_ids_are_not_read() {
    // Appendix D: 0x2A to 0x2E are reserved.
    for sub in 0x2A..=0x2E {
        let bytes = preamble(0x7F, sub, destination_bytes());
        assert_eq!(
            not_understood(payload(&bytes)).reason,
            message::Reason::MessageNotSupported
        );
    }
}

fn any_profile() -> impl Strategy<Value = id::Id> {
    prop_oneof![
        (0u8..0x80, 0u8..0x80, 0u8..0x80, 0u8..0x80)
            .prop_map(|(a, b, c, d)| id::Id::standard(a, b, c, d)),
        (0u8..0x80, 0u8..0x80, 0u8..0x80, 0u8..0x80, 0u8..0x80).prop_filter_map(
            "a manufacturer id",
            |(a, b, c, d, e)| {
                let bytes = if a == 0 {
                    [0, b, c, d, e]
                } else {
                    [a, 0, 0, d, e]
                };
                id::Id::from_bytes(bytes).filter(|id| matches!(id, id::Id::Manufacturer(_)))
            }
        ),
    ]
}

fn any_address() -> impl Strategy<Value = DeviceId> {
    prop_oneof![
        (0u8..16).prop_map(|c| DeviceId::Channel(MidiChannel::new(c).unwrap())),
        Just(DeviceId::Group),
        Just(DeviceId::FunctionBlock),
    ]
}

fn any_target() -> impl Strategy<Value = profile_configuration::Destination> {
    prop_oneof![
        ((0u8..16), (0u16..0x4000)).prop_map(|(c, n)| {
            profile_configuration::Destination::Channel {
                channel: MidiChannel::new(c).unwrap(),
                channels: profile_configuration::NumberOfChannels::new(n).unwrap(),
            }
        }),
        Just(profile_configuration::Destination::Group),
        Just(profile_configuration::Destination::FunctionBlock),
    ]
}

/// A header at `address` of the version the count asks for, and the count.
fn any_counted() -> impl Strategy<Value = (Header, Option<profile_configuration::NumberOfChannels>)>
{
    prop_oneof![
        any_address().prop_map(|address| {
            let header = Header {
                message_format_version: MidiCiVersion::new(1).unwrap(),
                ..header_on(address)
            };
            (header, None)
        }),
        ((2u8..0x20), any_target()).prop_map(|(version, target)| {
            let header = Header {
                message_format_version: MidiCiVersion::new(version).unwrap(),
                ..header_on(target.address())
            };
            (header, Some(target.channels()))
        }),
    ]
}

fn any_data() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(0u8..0x80, 0..40)
}

fn any_header() -> impl Strategy<Value = Header> {
    any_address().prop_map(header_on)
}

fn destination() -> impl Strategy<Value = Muid> {
    Just(Muid::new(DESTINATION_MUID).unwrap())
}

fn any_message() -> impl Strategy<Value = message::Message> {
    let lists = (
        proptest::collection::vec(any_profile(), 0..4),
        proptest::collection::vec(any_profile(), 0..4),
    )
        .prop_map(|(e, d)| Lists::new(List::try_from(e).unwrap(), List::try_from(d).unwrap()));
    prop_oneof![
        (any_header(), destination()).prop_map(|(header, destination)| {
            message::Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry {
                    header,
                    destination,
                },
            ))
        }),
        (any_header(), destination(), lists).prop_map(|(header, destination, profiles)| {
            message::Message::ProfileConfiguration(profile_configuration::Message::Reply(
                profile_configuration::Reply {
                    header,
                    destination,
                    profiles,
                },
            ))
        }),
        (any_counted(), destination(), any_profile()).prop_map(
            |((header, channels), destination, profile)| {
                message::Message::ProfileConfiguration(
                    profile_configuration::Message::SetProfileOn(
                        profile_configuration::SetProfileOn {
                            header,
                            destination,
                            profile,
                            channels,
                        },
                    ),
                )
            }
        ),
        (any_header(), destination(), any_profile()).prop_map(|(header, destination, profile)| {
            message::Message::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                profile_configuration::SetProfileOff {
                    header,
                    destination,
                    profile,
                },
            ))
        }),
        (any_counted(), any_profile()).prop_map(|((header, channels), profile)| {
            message::Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
                profile_configuration::EnabledReport {
                    header,
                    profile,
                    channels,
                },
            ))
        }),
        (any_counted(), any_profile()).prop_map(|((header, channels), profile)| {
            message::Message::ProfileConfiguration(profile_configuration::Message::DisabledReport(
                profile_configuration::DisabledReport {
                    header,
                    profile,
                    channels,
                },
            ))
        }),
        (any_header(), any_profile()).prop_map(|(header, profile)| {
            message::Message::ProfileConfiguration(profile_configuration::Message::AddedReport(
                profile_configuration::AddedReport { header, profile },
            ))
        }),
        (any_header(), any_profile()).prop_map(|(header, profile)| {
            message::Message::ProfileConfiguration(profile_configuration::Message::RemovedReport(
                profile_configuration::RemovedReport { header, profile },
            ))
        }),
        (any_header(), destination(), any_profile(), 0u8..0x80).prop_map(
            |(header, destination, profile, target)| {
                message::Message::ProfileConfiguration(
                    profile_configuration::Message::DetailsInquiry(
                        profile_configuration::DetailsInquiry {
                            header,
                            destination,
                            profile,
                            target: InquiryTarget::new(U7::new(target).unwrap()),
                        },
                    ),
                )
            }
        ),
        (
            any_header(),
            destination(),
            any_profile(),
            0u8..0x80,
            any_data()
        )
            .prop_map(|(header, destination, profile, target, data)| {
                message::Message::ProfileConfiguration(
                    profile_configuration::Message::DetailsReply(
                        profile_configuration::DetailsReply {
                            header,
                            destination,
                            profile,
                            target: InquiryTarget::new(U7::new(target).unwrap()),
                            data: SevenBitData::<U14>::try_from(data).unwrap(),
                        },
                    ),
                )
            }),
        (any_header(), any::<bool>(), any_profile(), any_data()).prop_map(
            |(header, broadcast, profile, data)| {
                message::Message::ProfileConfiguration(
                    profile_configuration::Message::SpecificData(
                        SpecificData::new(
                            header,
                            if broadcast {
                                header::Destination::Broadcast
                            } else {
                                header::Destination::Muid(Muid::new(DESTINATION_MUID).unwrap())
                            },
                            profile,
                            SevenBitData::<U28>::try_from(data).unwrap(),
                        )
                        .unwrap(),
                    ),
                )
            }
        ),
    ]
}

proptest! {
    #[test]
    fn every_profile_message_decodes_to_what_was_encoded(message in any_message()) {
        let bytes = message.encode();
        prop_assert_eq!(message::Message::decode(payload(bytes.as_bytes())), Decoded::Message(message.clone()));
        // The destination the message reports is the one on the wire.
        let wire = &bytes.as_bytes()[9..13];
        match message.destination() {
            header::Destination::Broadcast => prop_assert_eq!(wire, &BROADCAST),
            header::Destination::Muid(m) => prop_assert_eq!(wire, &m.to_le_bytes()),
        }
        prop_assert_eq!(bytes.as_bytes()[3], message.sub_id2().get());
    }

    #[test]
    fn a_profile_id_round_trips_its_bytes(id in any_profile()) {
        prop_assert_eq!(id::Id::from_bytes(id.to_bytes()), Some(id));
    }
}

fn set_profile_on_payload(device: u8, version: u8, source: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x7E, device, 0x0D, 0x22, version];
    bytes.extend(source);
    bytes.extend(BROADCAST);
    bytes.extend(body);
    bytes
}

/// M2-116 section 6.2 sets both MUIDs to Broadcast, and M2-101 section 7.8
/// (Table 24) gives the rest: `7E <device> 0D 22 <version>`, the two MUIDs, the
/// Profile Id and the two Number of Channels bytes, least significant first.
/// Spec: m2-116/6.2#3
#[test]
fn a_profile_on_request_is_table_24_with_broadcast_muids() {
    let on = SetProfileOn {
        destination: profile_configuration::Destination::Channel {
            channel: MidiChannel::new(2).unwrap(),
            channels: profile_configuration::NumberOfChannels::new(0x81).unwrap(),
        },
        profile: standard_profile(),
    };
    assert_eq!(
        *on.encode().as_bytes(),
        [
            0x7E, 0x02, 0x0D, 0x22, 0x02, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7E,
            0x31, 0x00, 0x01, 0x01, 0x01, 0x01,
        ]
    );
    let group = SetProfileOn {
        destination: profile_configuration::Destination::Group,
        profile: standard_profile(),
    };
    assert_eq!(group.encode().as_bytes()[1], 0x7E);
    assert_eq!(group.encode().as_bytes()[18..], [0, 0]);
    assert_eq!(
        SetProfileOn {
            destination: profile_configuration::Destination::FunctionBlock,
            profile: piano()
        }
        .encode()
        .as_bytes()[1],
        0x7F
    );
}

/// The request is the body `message::Message::SetProfileOn` has, so the two are
/// one layout: the same message with real MUIDs differs only in them.
#[test]
fn a_profile_on_request_has_the_body_of_the_message_on_a_link() {
    let on = SetProfileOn {
        destination: profile_configuration::Destination::Channel {
            channel: MidiChannel::new(2).unwrap(),
            channels: profile_configuration::NumberOfChannels::new(3).unwrap(),
        },
        profile: piano(),
    };
    let message = message::Message::ProfileConfiguration(
        profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
            header: Header {
                source: Muid::new(0x0102_0304).unwrap(),
                ..header_on(on.destination.address())
            },
            destination: Muid::new(0x0506_0708).unwrap(),
            profile: on.profile,
            channels: Some(on.destination.channels()),
        }),
    );
    assert_eq!(
        on.encode().as_bytes()[13..],
        message.encode().as_bytes()[13..]
    );
    assert_eq!(
        on.encode().as_bytes()[..5],
        message.encode().as_bytes()[..5]
    );
}

/// The packets are the SysEx7 cut of the payload (M2-104 section 7.7): 20 bytes
/// are a Start, two Continues and an End on the group asked for.
#[test]
fn a_profile_on_request_is_cut_into_sysex7_packets() {
    let on = SetProfileOn {
        destination: profile_configuration::Destination::Group,
        profile: standard_profile(),
    };
    let payload = on.encode();
    let packets: Vec<_> = payload.packets(tutti_ump::Group::new(3).unwrap()).collect();
    assert_eq!(packets.len(), 4);
    assert!(
        packets
            .iter()
            .all(|p| p.words()[0] >> 24 == 0x33 && p.words().len() == 2)
    );
}

/// Whatever the MUIDs, the message is a request for the Profile; a Version 1
/// message has no Number of Channels and asks for 0.
/// Spec: m2-116/6.2#2
#[test]
fn a_profile_on_request_is_read_with_any_muids_and_either_version() {
    let id = standard_profile().to_bytes();
    let v2 = [id.as_slice(), &[5, 0]].concat();
    let real = SetProfileOn::try_from(payload(&set_profile_on_payload(0x01, 2, [1, 2, 3, 4], &v2)));
    assert_eq!(
        real,
        Ok(SetProfileOn {
            destination: profile_configuration::Destination::Channel {
                channel: MidiChannel::new(1).unwrap(),
                channels: profile_configuration::NumberOfChannels::new(5).unwrap()
            },
            profile: standard_profile()
        })
    );
    // A Source of Broadcast too: a link would refuse it.
    let v1 = SetProfileOn::try_from(payload(&set_profile_on_payload(0x7F, 1, BROADCAST, &id)));
    assert_eq!(
        v1,
        Ok(SetProfileOn {
            destination: profile_configuration::Destination::FunctionBlock,
            profile: standard_profile()
        })
    );
}

/// Each fault the bytes can have is its own error.
#[test]
fn a_profile_on_request_names_what_is_wrong_with_the_bytes() {
    let id = standard_profile().to_bytes();
    let body = [id.as_slice(), &[0, 0]].concat();
    let decode = |device, version, body: &[u8]| {
        SetProfileOn::try_from(payload(&set_profile_on_payload(
            device, version, BROADCAST, body,
        )))
    };
    assert_eq!(
        decode(0x7E, 2, &body),
        Ok(SetProfileOn {
            destination: profile_configuration::Destination::Group,
            profile: standard_profile()
        })
    );
    assert_eq!(decode(0x7E, 0, &body), Err(clip_file::Error::Version(0)));
    assert_eq!(
        decode(0x7E, 0x22, &body),
        Err(clip_file::Error::Version(0x22))
    );
    assert_eq!(
        decode(0x20, 2, &body),
        Err(clip_file::Error::DeviceId(0x20))
    );
    assert_eq!(decode(0x7E, 2, &body[..4]), Err(clip_file::Error::Body));
    // §7.8's note: a Group or Function Block address asks for 0 Channels.
    let some = [id.as_slice(), &[3, 0]].concat();
    assert_eq!(
        decode(0x7E, 2, &some),
        Err(clip_file::Error::ChannelsForBlock(3))
    );
    assert_eq!(
        decode(0x7F, 2, &some),
        Err(clip_file::Error::ChannelsForBlock(3))
    );
    assert!(decode(0x05, 2, &some).is_ok());
    // Not a Set Profile On: another sub-ID#2, or no preamble.
    let mut other = set_profile_on_payload(0x7E, 2, BROADCAST, &body);
    other[3] = 0x23;
    assert_eq!(
        SetProfileOn::try_from(payload(&other)),
        Err(clip_file::Error::NotSetProfileOn)
    );
    assert_eq!(
        SetProfileOn::try_from(payload(&[0x7E, 0x7E])),
        Err(clip_file::Error::NotSetProfileOn)
    );
}

/// A link refuses what a request carries: a Source of Broadcast is not a
/// device that can own a MUID (M2-101 section 3.3.3).
#[test]
fn a_link_still_refuses_a_set_profile_on_from_the_broadcast_muid() {
    let bytes = SetProfileOn {
        destination: profile_configuration::Destination::Group,
        profile: standard_profile(),
    }
    .encode();
    let Decoded::NotUnderstood(unread) = message::Message::decode(payload(bytes.as_bytes())) else {
        panic!("a Source of Broadcast is not a message on a link");
    };
    assert_eq!(unread.reason, message::Reason::InvalidSourceMuid);
}

/// Spec: m2-101/5.4#11
#[test]
fn a_version_1_report_or_set_on_is_written_without_the_channel_count() {
    let (destination, profile) = (Muid::new(DESTINATION_MUID).unwrap(), piano());
    let header = Header {
        message_format_version: MidiCiVersion::new(1).unwrap(),
        ..header_on(DeviceId::Channel(MidiChannel::new(0).unwrap()))
    };
    let channels = None;
    for message in [
        message::Message::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
            profile_configuration::SetProfileOn {
                header,
                destination,
                profile,
                channels,
            },
        )),
        message::Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
            profile_configuration::EnabledReport {
                header,
                profile,
                channels,
            },
        )),
        message::Message::ProfileConfiguration(profile_configuration::Message::DisabledReport(
            profile_configuration::DisabledReport {
                header,
                profile,
                channels,
            },
        )),
    ] {
        let bytes = message.encode();
        assert_eq!(bytes.as_bytes()[4], 0x01);
        assert_eq!(bytes.as_bytes()[13..], [0x7E, 1, 2, 3, 4], "{message:?}");
        assert_eq!(decoded_message(payload(bytes.as_bytes())), message);
    }
}

/// Spec: m2-101/5.3#6, m2-101/5.4#7
#[test]
fn a_version_1_header_over_a_body_with_a_count_reads_without_the_count() {
    let mut bytes = preamble(0x00, 0x24, BROADCAST);
    bytes[4] = 0x01;
    bytes.extend([0x7E, 1, 2, 3, 4, 5, 0]);
    let message::Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
        profile_configuration::EnabledReport {
            header, channels, ..
        },
    )) = decoded_message(payload(&bytes))
    else {
        panic!("a report")
    };
    assert_eq!(
        (header.device_id, header.message_format_version, channels),
        (
            DeviceId::Channel(MidiChannel::new(0).unwrap()),
            tutti_ump::function_block::MidiCiVersion::new(1).unwrap(),
            None
        )
    );
}

/// Spec: m2-101/5.3#4
#[test]
fn a_later_version_report_keeps_the_version_it_carries_with_its_count() {
    let mut bytes = preamble(0x00, 0x24, BROADCAST);
    bytes[4] = 0x03;
    bytes.extend([0x7E, 1, 2, 3, 4, 5, 0]);
    let message::Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
        profile_configuration::EnabledReport {
            header, channels, ..
        },
    )) = decoded_message(payload(&bytes))
    else {
        panic!("a report")
    };
    assert_eq!(
        header.message_format_version,
        tutti_ump::function_block::MidiCiVersion::new(3).unwrap()
    );
    assert_eq!(
        channels,
        Some(profile_configuration::NumberOfChannels::new(5).unwrap())
    );
}
