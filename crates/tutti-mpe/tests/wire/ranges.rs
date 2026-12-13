//! The range-checked values this crate owns keep the range contract.

use tutti_mpe::zone::MemberCount;
use tutti_test_support::range_contract::{RangeContract, check_range_contract, check_range_serde};

/// **A zone has 1 to 15 member channels** (RP-053): the count type holds exactly
/// that range, and a persisted zone with another count is refused.
#[test]
fn a_member_count_keeps_the_range_contract() {
    let counts = RangeContract {
        new: MemberCount::new,
        get: MemberCount::get,
        valid: &[1, 7, 15],
        invalid: &[0, 16, 255],
    };
    check_range_contract(&counts);
    check_range_serde(&counts);
}
