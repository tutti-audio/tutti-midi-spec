use web_time::Instant;

use super::*;

#[test]
fn the_wait_is_a_range_checked_value() {
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};
    check_range_contract(&RangeContract {
        new: TimeoutWait::new,
        get: TimeoutWait::get,
        valid: &[0, 1, 127],
        invalid: &[128, 255],
    });
}

// A deadline that never passes (`None`) is never up and bounds nothing; one
// that does pass is up at the deadline itself and after (wait.rs).
#[test]
fn a_deadline_is_up_at_itself_and_a_never_deadline_is_not_up() {
    let now = Instant::now();
    let at = now.checked_add(Duration::from_secs(3));
    assert!(!deadline_passed(at, now));
    assert!(deadline_passed(at, now + Duration::from_secs(3)));
    assert!(deadline_passed(at, now + Duration::from_secs(4)));
    assert!(!deadline_passed(None, now + Duration::from_secs(4)));
}

#[test]
fn the_sooner_deadline_wins_and_never_bounds_nothing() {
    let now = Instant::now();
    let (early, late) = (
        now.checked_add(Duration::from_secs(1)),
        now.checked_add(Duration::from_secs(2)),
    );
    assert_eq!(sooner(early, late), early);
    assert_eq!(sooner(late, early), early);
    assert_eq!(sooner(None, late), late);
    assert_eq!(sooner(early, None), early);
    assert_eq!(sooner(None, None), None);
}
