use super::{earlier, has_passed};
use std::time::Duration;
use tutti_ump::Instant;

#[test]
fn a_deadline_is_up_at_itself_and_a_never_deadline_is_not_up() {
    let now = Instant::from_micros(0);
    let at = now.checked_add(Duration::from_secs(3));
    assert!(!has_passed(at, now));
    assert!(has_passed(at, now + Duration::from_secs(3)));
    assert!(has_passed(at, now + Duration::from_secs(4)));
    assert!(!has_passed(None, now + Duration::from_secs(4)));
}

#[test]
fn the_sooner_deadline_wins_and_never_bounds_nothing() {
    let now = Instant::from_micros(0);
    let (early, late) = (
        now.checked_add(Duration::from_secs(1)),
        now.checked_add(Duration::from_secs(2)),
    );
    assert_eq!(earlier(early, late), early);
    assert_eq!(earlier(late, early), early);
    assert_eq!(earlier(None, late), late);
    assert_eq!(earlier(early, None), early);
    assert_eq!(earlier(None, None), None);
}
