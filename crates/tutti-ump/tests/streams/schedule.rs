use core::num::NonZeroU8;
use core::time::Duration;

use tutti_ump::Instant;
use tutti_ump::retry::Schedule;

const SECOND: Duration = Duration::from_secs(1);

fn attempts(n: u8) -> NonZeroU8 {
    NonZeroU8::new(n).unwrap()
}

#[test]
fn a_retry_is_due_one_timeout_after_the_last_send() {
    let t0 = Instant::from_micros(0);
    let mut retry = Schedule::new(t0, SECOND, attempts(2));
    assert!(!retry.is_due(t0 + SECOND - Duration::from_micros(1)));
    assert!(retry.is_due(t0 + SECOND));
    retry.resend(t0 + SECOND);
    assert!(!retry.is_due(t0 + SECOND * 2 - Duration::from_micros(1)));
    assert!(retry.is_due(t0 + SECOND * 2));
    assert_eq!(retry.deadline(), Some(t0 + SECOND * 2));
}

#[test]
fn a_retry_is_exhausted_after_max_sends_the_first_included() {
    let t0 = Instant::from_micros(0);
    let mut two = Schedule::new(t0, SECOND, attempts(2));
    assert!(!two.is_exhausted());
    two.resend(t0);
    assert!(two.is_exhausted());
    let mut three = Schedule::new(t0, SECOND, attempts(3));
    three.resend(t0);
    assert!(!three.is_exhausted());
    three.resend(t0);
    assert!(three.is_exhausted());
}

#[test]
fn a_retry_is_not_due_at_an_earlier_now_than_its_send() {
    let t0 = Instant::from_micros(1_000_000);
    let retry = Schedule::new(t0, SECOND, attempts(2));
    assert!(!retry.is_due(t0 - SECOND));
}
