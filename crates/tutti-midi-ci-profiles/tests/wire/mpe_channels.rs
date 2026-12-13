//! M2-120 §2.1: the channel count of a Profile zone keeps the range contract.

use tutti_midi_ci_profiles::MpeChannels;
use tutti_test_support::range_contract::{RangeContract, check_range_contract, check_range_serde};

/// An MPE Profile zone has a Manager Channel and one to fifteen Member Channels: 2 to 16
/// channels (M2-120 §2.1).
/// Spec: m2-120/2.1#1
#[test]
fn an_mpe_channel_count_keeps_the_range_contract() {
    let counts = RangeContract {
        new: MpeChannels::new,
        get: MpeChannels::get,
        valid: &[2, 3, 15, 16],
        invalid: &[0, 1, 17, 255],
    };
    check_range_contract(&counts);
    check_range_serde(&counts);
}
