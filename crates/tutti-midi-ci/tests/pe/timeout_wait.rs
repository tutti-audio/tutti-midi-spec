//! The Timeout Wait of a transaction (M2-103 §12.2.1).

use std::time::Duration;

use tutti_midi_ci::TimeoutWait;
use tutti_ump::Instant;

// M2-103 §12.2.1, Example 1: a wait of 0x3C (6 s) is added to the 3 s in hand,
// 9 s in all; a second wait adds again, and a wait of 0 adds nothing.
/// Spec: m2-103/12.2.1#2
#[test]
fn a_wait_is_added_to_the_time_left() {
    let now = Instant::from_micros(0);
    let wait = now.checked_add(Duration::from_secs(3));
    let wait = TimeoutWait::new(0x3C).unwrap().extended(wait);
    assert_eq!(wait, Some(now + Duration::from_secs(9)));
    let wait = TimeoutWait::new(0x1E).unwrap().extended(wait);
    assert_eq!(wait, Some(now + Duration::from_secs(12)));
    let wait = TimeoutWait::new(0).unwrap().extended(wait);
    assert_eq!(wait, Some(now + Duration::from_secs(12)));
}

// A deadline that never passes stays so, and so does one the clock cannot hold.
#[test]
fn a_deadline_that_never_passes_stays_so() {
    let wait = TimeoutWait::new(0x3C).unwrap();
    assert_eq!(wait.extended(None), None);
    let far = Instant::from_micros(0).checked_add(Duration::from_secs(1));
    assert!(wait.extended(far).is_some());
}
