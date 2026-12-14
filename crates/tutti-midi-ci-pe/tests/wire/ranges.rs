//! The ranged values of the standard Resources keep the range-checked contract at each edge of
//! their spec range.

use tutti_midi_ci_pe::resource::channels;
use tutti_midi_ci_pe::resource::controllers::NumSigBits;
use tutti_midi_ci_pe::resource::controllers::Priority;
use tutti_midi_ci_pe::resource::controllers::StepCount;
use tutti_midi_ci_pe::resource::state::StateSize;
use tutti_midi_ci_pe::resource::state::UnixSeconds;
use tutti_test_support::range_contract::{RangeContract, check_range_contract};

#[test]
fn the_resource_ranged_values_keep_the_range_contract() {
    check_range_contract(&RangeContract {
        new: channels::Channel::new,
        get: channels::Channel::get,
        valid: &[1, 256],
        invalid: &[0, 257, u16::MAX],
    });
    check_range_contract(&RangeContract {
        new: Priority::new,
        get: Priority::get,
        valid: &[1, 5],
        invalid: &[0, 6],
    });
    check_range_contract(&RangeContract {
        new: NumSigBits::new,
        get: NumSigBits::get,
        valid: &[1, 32],
        invalid: &[0, 33],
    });
    check_range_contract(&RangeContract {
        new: StepCount::new,
        get: StepCount::get,
        valid: &[1, u32::MAX],
        invalid: &[0],
    });
    check_range_contract(&RangeContract {
        new: UnixSeconds::new,
        get: UnixSeconds::get,
        valid: &[0, 0x7FFF_FFFF_FFFF_FFFF],
        invalid: &[0x8000_0000_0000_0000, u64::MAX],
    });
    check_range_contract(&RangeContract {
        new: StateSize::new,
        get: StateSize::get,
        valid: &[0, 0x7FFF_FFFF_FFFF_FFFF],
        invalid: &[0x8000_0000_0000_0000, u64::MAX],
    });
}
