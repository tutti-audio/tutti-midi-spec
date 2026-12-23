//! The MTC User Bits message (MIDI Time Code specification, "User Bits"):
//! `F0 7F <device ID> 01 02 u1 u2 u3 u4 u5 u6 u7 u8 u9 F7`, 15 bytes.

use tutti_ump::sysex7;
use tutti_universal_sysex::mtc;
use tutti_universal_sysex::mtc::user_bits;
use tutti_universal_sysex::universal;
use tutti_universal_sysex::universal::{MalformedError, RealTime};
use tutti_universal_sysex::{Addressed, Recipient, Universal, read};

use tutti_midi1::U7;
use tutti_midi1::data_types::U4;

fn parse(bytes: &[u8]) -> universal::Read {
    read(sysex7::Message::try_from(bytes).expect("a framed message"))
}

fn framed(device_id: Recipient, bits: user_bits::UserBits) -> Vec<u8> {
    let payload = Addressed {
        device_id,
        message: Universal::RealTime(RealTime::MidiTimeCode(mtc::Message::UserBits(bits))),
    }
    .payload();
    let mut bytes = vec![0xF0];
    bytes.extend(payload.as_slice().iter().map(|b| b.get()));
    bytes.push(0xF7);
    bytes
}

fn nibbles(raw: [u8; 8]) -> [U4; 8] {
    raw.map(|n| U4::new(n).unwrap())
}

/// The message is 15 bytes: `u1` to `u8` are Binary Groups 1 to 8 as `0000aaaa` to `0000hhhh`, and
/// `u9` is `000000ji`, `j` the flag of SMPTE bit 59 and `i` that of bit 43.
///
/// Spec: rp-004/user-bits#1
#[test]
fn the_message_is_eight_groups_and_two_flag_bits() {
    let bytes = [
        0xF0, 0x7F, 0x7F, 0x01, 0x02, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x02, 0xF7,
    ];
    assert_eq!(bytes.len(), 15);
    let expected = user_bits::UserBits {
        groups: nibbles([1, 2, 3, 4, 5, 6, 7, 8]),
        binary_group_flag_j: true,
        binary_group_flag_i: false,
    };
    assert_eq!(
        parse(&bytes),
        universal::Read::Universal(Addressed {
            device_id: Recipient::AllCall,
            message: Universal::RealTime(RealTime::MidiTimeCode(mtc::Message::UserBits(expected))),
        })
    );
    assert_eq!(framed(Recipient::AllCall, expected), bytes);
    // The four flag combinations are `u9` 0 to 3, `j` the higher bit.
    for (flags, (binary_group_flag_j, binary_group_flag_i)) in
        [(0, (false, false)), (1, (false, true)), (3, (true, true))]
    {
        let mut bytes = bytes;
        bytes[13] = flags;
        let bits = user_bits::UserBits {
            groups: nibbles([1, 2, 3, 4, 5, 6, 7, 8]),
            binary_group_flag_j,
            binary_group_flag_i,
        };
        assert_eq!(framed(Recipient::AllCall, bits), bytes, "{flags}");
        assert_eq!(
            parse(&bytes),
            universal::Read::Universal(Addressed {
                device_id: Recipient::AllCall,
                message: Universal::RealTime(RealTime::MidiTimeCode(mtc::Message::UserBits(bits))),
            })
        );
    }
}

/// "they should be reassembled as four 8-bit characters in the order: hhhhgggg ffffeeee ddddcccc
/// bbbbaaaa": groups 1 to 8 holding `1..8` are the characters `87 65 43 21`, and `TAKE` is
/// groups `5 4 B 4 1 4 4 5`.
///
/// Spec: rp-004/user-bits#2, m1/mtc/user-bits#1
#[test]
fn the_groups_reassemble_as_four_characters() {
    let bits = user_bits::UserBits {
        groups: nibbles([1, 2, 3, 4, 5, 6, 7, 8]),
        binary_group_flag_j: false,
        binary_group_flag_i: false,
    };
    assert_eq!(bits.characters(), [0x87, 0x65, 0x43, 0x21]);
    let take = user_bits::UserBits::from_characters(*b"TAKE");
    assert_eq!(take.groups, nibbles([5, 4, 0xB, 4, 1, 4, 4, 5]));
    assert_eq!(take.characters(), *b"TAKE");
    assert!(!take.binary_group_flag_j && !take.binary_group_flag_i);
}

/// "u1 0000aaaa ... u9 000000ji": a byte with a bit set above those is malformed, as is a message
/// cut short or with a byte over.
///
/// Spec: rp-004/user-bits#3
#[test]
fn a_reserved_bit_or_a_wrong_length_is_malformed() {
    let good = [
        0xF0, 0x7F, 0x7F, 0x01, 0x02, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x02, 0xF7,
    ];
    for at in 5..13 {
        let mut bytes = good;
        bytes[at] |= 0x10;
        assert_eq!(
            parse(&bytes),
            universal::Read::Malformed {
                device_id: Recipient::AllCall,
                error: MalformedError::Field,
            },
            "u{}",
            at - 4
        );
    }
    let mut flags = good;
    flags[13] = 0x04;
    assert_eq!(
        parse(&flags),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Field,
        }
    );
    assert_eq!(
        parse(&good[..13].iter().copied().chain([0xF7]).collect::<Vec<_>>()),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Truncated,
        }
    );
    let mut long = good.to_vec();
    long.insert(14, 0x00);
    assert_eq!(
        parse(&long),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::TrailingBytes,
        }
    );
    assert_eq!(
        parse(&[0xF0, 0x7F, 0x7F, 0x01, 0xF7]),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Truncated,
        }
    );
}

/// The User Bits (`01 02`) and the Full Message (`01 01`) share a sub-ID#1 and are read apart; a
/// sub-ID#2 past them is not read.
///
/// Spec: rp-004/mtc#5
#[test]
fn the_full_message_is_not_the_user_bits() {
    let full = [0xF0, 0x7F, 0x7F, 0x01, 0x01, 0x61, 0x02, 0x03, 0x04, 0xF7];
    assert_eq!(
        parse(&full),
        universal::Read::Universal(Addressed {
            device_id: Recipient::AllCall,
            message: Universal::RealTime(RealTime::MidiTimeCode(mtc::Message::FullMessage(
                mtc::TimeCode::new(
                    mtc::Rate::Fps30,
                    mtc::Labels {
                        hours: 1,
                        minutes: 2,
                        seconds: 3,
                        frames: 4
                    }
                )
                .unwrap()
            ))),
        })
    );
    assert_eq!(
        parse(&[0xF0, 0x7F, 0x7F, 0x01, 0x03, 0xF7]),
        universal::Read::Unrecognized
    );
}

mod properties {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    proptest! {
        #![proptest_config(Config {
            cases: 512,
            failure_persistence: None,
            rng_seed: RngSeed::Fixed(0x5542_0000_0001),
            ..Config::default()
        })]

        /// What is written reads back as the same value, to every kind of recipient; and the
        /// characters of a value are the ones it was made from.
        ///
        /// Spec: m1/p.34#3
        #[test]
        fn a_written_message_reads_back(
            groups in prop::array::uniform8(0u8..16),
            binary_group_flag_j in any::<bool>(),
            binary_group_flag_i in any::<bool>(),
            device in 0u8..128,
        ) {
            let device_id = Recipient::from(U7::new(device).unwrap());
            let bits = user_bits::UserBits { groups: nibbles(groups), binary_group_flag_j, binary_group_flag_i };
            let bytes = framed(device_id, bits);
            prop_assert_eq!(bytes.len(), 15);
            prop_assert_eq!(&bytes[..5], [0xF0, 0x7F, device, 0x01, 0x02]);
            prop_assert_eq!(parse(&bytes), universal::Read::Universal(Addressed {
                device_id,
                message: Universal::RealTime(RealTime::MidiTimeCode(mtc::Message::UserBits(bits))),
            }));
            prop_assert_eq!(user_bits::UserBits::from_characters(bits.characters()).groups, bits.groups);
        }
    }
}
