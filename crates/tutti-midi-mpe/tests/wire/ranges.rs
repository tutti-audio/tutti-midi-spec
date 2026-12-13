//! The range-checked values this crate owns keep the range contract.

use tutti_midi_mpe::{BendCents, MemberCount};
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

/// **The cents of a bend range are `0..=99`** (M2-104 section 7.4.7.1): the type holds exactly
/// that range, and a persisted range with more cents is refused.
#[test]
fn bend_cents_keep_the_range_contract() {
    let cents = RangeContract {
        new: BendCents::new,
        get: BendCents::get,
        valid: &[0, 50, 99],
        invalid: &[100, 127, 255],
    };
    check_range_contract(&cents);
    check_range_serde(&cents);
}
