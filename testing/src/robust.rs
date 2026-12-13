//! The MIDI-CI payload strategy and the fixed-seed configuration of the robustness tests.

use proptest::prelude::*;
use proptest::test_runner::{Config as ProptestConfig, RngSeed};

/// A proptest strategy that produces 7-bit byte vectors. Most start with a valid MIDI-CI header
/// from `peer` to `own` (or to the broadcast MUID), so the tests exercise the message decoders
/// and not only the header check.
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

/// Returns a proptest configuration that draws `cases` cases from a generator seeded with
/// `seed`, so a failure repeats.
#[must_use]
pub fn fixed_seed(seed: u64, cases: u32) -> ProptestConfig {
    ProptestConfig {
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(seed),
        ..ProptestConfig::with_cases(cases)
    }
}
