//! A fixed-seed generator, the MIDI-CI payload strategy and the fixed-seed configuration of the robustness tests.

use proptest::prelude::*;
use proptest::test_runner::{Config as ProptestConfig, RngSeed};

/// A generator of fixed seed: the splitmix64 sequence.
#[derive(Debug)]
pub struct Rng(u64);

impl Rng {
    /// The generator that starts at `seed`.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next 64 bits.
    pub fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n`.
    pub fn below(&mut self, n: u64) -> u64 {
        self.draw() % n
    }

    /// `len` bytes, each below 128 when `seven_bit`.
    pub fn bytes(&mut self, len: usize, seven_bit: bool) -> Vec<u8> {
        (0..len)
            .map(|_| {
                let b = self.draw().to_le_bytes()[0];
                if seven_bit { b & 0x7F } else { b }
            })
            .collect()
    }
}

/// A seven-bit payload: arbitrary bytes, or a CI preamble from `peer` to `own` (or to the
/// Broadcast MUID) on a drawn Device ID and Sub-ID#2, and seven-bit bytes behind it. Most
/// carry the preamble, so the bytes reach the body decoders and the transitions behind them.
pub fn ci_payload(peer: [u8; 4], own: [u8; 4]) -> impl Strategy<Value = Vec<u8>> {
    const SUB_IDS: [u8; 24] = [
        0x70, 0x71, 0x72, 0x73, 0x7D, 0x7E, 0x7F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27,
        0x28, 0x29, 0x2F, 0x30, 0x31, 0x34, 0x35, 0x38, 0x3F,
    ];
    const DEVICE_IDS: [u8; 6] = [0, 5, 15, 0x7E, 0x7F, 0x20];
    let seven_bit = |len: usize| prop::collection::vec(0u8..0x80, 0..len);
    let addressed = (
        prop::sample::select(SUB_IDS.to_vec()),
        prop::sample::select(DEVICE_IDS.to_vec()),
        1u8..=2,
        0u8..6,
        seven_bit(64),
    )
        .prop_map(move |(sub_id2, device_id, version, broadcast, body)| {
            let mut bytes = vec![0x7E, device_id, 0x0D, sub_id2, version];
            bytes.extend(peer);
            bytes.extend(if broadcast == 0 { [0x7F; 4] } else { own });
            bytes.extend(body);
            bytes
        });
    prop_oneof![1 => seven_bit(48), 7 => addressed]
}

/// The configuration of a robustness test: `cases` draws from the fixed `seed`.
#[must_use]
pub fn fixed_seed(seed: u64, cases: u32) -> ProptestConfig {
    ProptestConfig {
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(seed),
        ..ProptestConfig::with_cases(cases)
    }
}
