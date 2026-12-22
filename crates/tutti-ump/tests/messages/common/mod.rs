//! Shared by the property tests: shaping random words into the
//! valid range of one message family, so a random search reaches the deep
//! messages (a chord name needs six valid nibbles). The shaping only biases the
//! search; no expected value comes from it.
#![allow(dead_code)]

use proptest::test_runner::{Config as ProptestConfig, RngSeed};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::{Address, Group, Message, Ump};

/// Group 0, channel 0.
pub(crate) const ADDRESS: Address = Address {
    group: Group::MIN,
    channel: MidiChannel::MIN,
};

/// The MIDI 1.0 Control Change of `controller` at `value` on `address`, as a packet.
pub(crate) fn cc_on(address: Address, controller: ControllerNumber, value: u8) -> Ump {
    Message::midi1(
        address,
        tutti_midi1::channel_voice::Message::control_change(controller, U7::new(value).unwrap()),
    )
    .into()
}

/// [`cc_on`] at [`ADDRESS`].
pub(crate) fn control_change(controller: ControllerNumber, value: u8) -> Ump {
    cc_on(ADDRESS, controller, value)
}

/// `w` pushed into the valid range of the family `sel` selects.
pub(crate) fn shape(mut w: [u32; 4], sel: u8) -> [u32; 4] {
    let g = (w[0] >> 24) & 0xf;
    let ch = (w[0] >> 16) & 0xf;
    match sel % 12 {
        0 => w[0] = ((w[0] >> 20) % 5) << 20 | (w[0] & 0xffff), // utility
        1 => {
            const STATUSES: [u32; 10] =
                [0xF1, 0xF2, 0xF3, 0xF6, 0xF8, 0xFA, 0xFB, 0xFC, 0xFE, 0xFF];
            w[0] = 0x1000_0000
                | g << 24
                | STATUSES[(w[0] >> 20) as usize % 10] << 16
                | (w[0] & 0xffff);
        }
        2 => {
            w[0] = 0x2000_0000 | g << 24 | (8 + (w[0] >> 20) % 7) << 20 | ch << 16 | (w[0] & 0xffff)
        }
        3 => {
            w[0] = 0x3000_0000
                | g << 24
                | ((w[0] >> 20) % 4) << 20
                | ((w[0] >> 16) % 7) << 16
                | (w[0] & 0xffff)
        }
        4 | 5 => {
            let op =
                [0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15][(w[0] >> 20) as usize % 15];
            w[0] = 0x4000_0000 | g << 24 | op << 20 | ch << 16 | (w[0] & 0xffff);
            if op == 8 || op == 9 {
                w[0] = (w[0] & !0xff) | (w[0] & 3);
            }
        }
        6 => {
            let low = if (w[0] >> 20) % 4 == 3 && w[0] & 1 == 1 {
                0xF
            } else {
                1 + (w[0] >> 16) % 14
            };
            w[0] = 0x5000_0000 | g << 24 | ((w[0] >> 20) % 4) << 20 | low << 16 | (w[0] & 0xffff);
        }
        7 => w[0] = 0x5000_0000 | g << 24 | (8 + (w[0] >> 20) % 2) << 20 | (w[0] & 0xf_ffff),
        8 => {
            // Flex setup and text.
            let (bank, status) = match (w[0] >> 20) % 4 {
                0 => (0, 0),
                1 => (0, 1),
                2 => (0, 2),
                // Every defined text status: bank 1 has 13, bank 2 has 5.
                _ => match 1 + (w[0] >> 8) % 2 {
                    1 => (1, (w[0] >> 4) % 13),
                    bank => (bank, (w[0] >> 4) % 5),
                },
            };
            w[0] = 0xD000_0000
                | g << 24
                | (w[0] & (0xC0_0000 * u32::from(bank != 0)))
                | 1 << 20
                | bank << 8
                | status;
        }
        9 => {
            // Key signature and chord name with valid nibbles.
            const ACCIDENTALS: [u32; 5] = [0, 1, 2, 0xF, 0xE];
            let accidental = |x: u32| ACCIDENTALS[(x >> 3) as usize % 5];
            let alteration = |x: u32| ((x >> 8) % 5) << 4 | (x & 0xf);
            if sel & 0x10 == 0 {
                w[0] = 0xD010_0005 | g << 24;
                w[1] = (w[1] & 0xFF00_0000 & 0xF7FF_FFFF) | (w[1] & 7) << 24;
            } else {
                w[0] = 0xD010_0006 | g << 24;
                w[1] = accidental(w[1]) << 28
                    | (w[2] % 8) << 24
                    | (w[3] % 0x1C) << 16
                    | alteration(w[1]) << 8
                    | alteration(w[1] >> 12);
                w[2] = alteration(w[2]) << 24 | alteration(w[2] >> 12) << 16;
                w[3] = if w[3] & 0x100 == 0 {
                    0x8000_0000 | (w[3] % 0x1C) << 16
                } else {
                    accidental(w[3] >> 20) << 28 | (1 + w[3] % 7) << 24 | (w[3] % 0x1C) << 16
                } | alteration(w[3] >> 4) << 8
                    | alteration(w[3] >> 16);
            }
        }
        10 => {
            const STATUSES: [u32; 10] =
                [0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x10, 0x20, 0x21];
            let status = STATUSES[(w[0] >> 20) as usize % 10];
            w[0] = 0xF000_0000
                | (u32::from(matches!(status, 3 | 4)) * (w[0] & 0x0C00_0000))
                | status << 16
                | (w[0] & 0xffff);
            match status {
                1 => w[1] = (w[1] & 0x80FF_FFFF) | ((w[1] >> 24) % 33) << 24,
                5 | 6 => w[0] = (w[0] & !0xff00) | (1 + (w[0] >> 8) % 2) << 8,
                0x10 => {
                    w[0] = (w[0] & !0xff00)
                        | if w[0] & 0x100 == 0 {
                            0xFF
                        } else {
                            (w[0] >> 9) % 32
                        } << 8
                }
                0x11 => {
                    w[0] = (w[0] & !0x7F3F)
                        | ((w[0] >> 8) % 32) << 8
                        | (1 + w[0] % 3)
                        | ((w[0] >> 2) % 3) << 2;
                    w[1] =
                        ((w[1] >> 24) % 16) << 24 | (1 + (w[1] >> 16) % 16) << 16 | (w[1] & 0xffff);
                }
                0x12 => w[0] = (w[0] & !0xff00) | ((w[0] >> 8) % 32) << 8,
                _ => {}
            }
        }
        _ => {}
    }
    w
}

/// The configuration of a property test: `default_cases` (or `PROPTEST_CASES`, see
/// [`cases`]) cases from a fixed seed, so a sequence is the same on every machine and a
/// failure reproduces without a saved seed.
pub(crate) fn config(default_cases: u32) -> ProptestConfig {
    ProptestConfig {
        rng_seed: RngSeed::Fixed(0x7575_7469_5F75_6D70),
        ..ProptestConfig::with_cases(cases(default_cases))
    }
}

/// `default`, or `PROPTEST_CASES` when it is set and larger; panics on a value
/// that is not a `u32`.
pub(crate) fn cases(default: u32) -> u32 {
    match std::env::var("PROPTEST_CASES") {
        Ok(v) => v
            .trim()
            .parse::<u32>()
            .unwrap_or_else(|e| panic!("PROPTEST_CASES={v:?} is not a u32: {e}"))
            .max(default),
        Err(std::env::VarError::NotPresent) => default,
        Err(e) => panic!("PROPTEST_CASES is unreadable: {e}"),
    }
}

/// The one MIDI 1.0 message at the start of `bytes`, on `group`.
pub(crate) fn parse_exact(group: Group, bytes: &[u8]) -> Option<Message> {
    tutti_ump::byte_stream::parse_exact(group, bytes)
}
