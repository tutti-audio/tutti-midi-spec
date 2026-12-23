use super::Instant;
use core::time::Duration;

const MAX: Instant = Instant::from_micros(u64::MAX);

#[test]
fn add_then_sub_of_a_span_returns_the_instant() {
    let t = Instant::from_micros(7_000);
    let span = Duration::from_micros(2_500);
    assert_eq!(t + span - span, t);
    assert_eq!((t + span) - t, span);
}

#[test]
fn add_is_associative_over_spans() {
    let t = Instant::from_micros(10);
    let (a, b) = (Duration::from_millis(3), Duration::from_micros(41));
    assert_eq!((t + a) + b, t + (a + b));
}

#[test]
fn assign_operators_agree_with_the_binary_ones() {
    let mut t = Instant::from_micros(100);
    t += Duration::from_micros(50);
    assert_eq!(t, Instant::from_micros(150));
    t -= Duration::from_micros(120);
    assert_eq!(t, Instant::from_micros(30));
}

#[test]
fn span_between_instants_is_their_difference_in_microseconds() {
    let (early, late) = (Instant::from_micros(1_000), Instant::from_micros(4_321));
    assert_eq!(late - early, Duration::from_micros(3_321));
    assert_eq!(late.duration_since(early), Duration::from_micros(3_321));
}

#[test]
fn span_to_a_later_instant_saturates_at_zero() {
    let (early, late) = (Instant::from_micros(1), Instant::from_micros(2));
    assert_eq!(early - late, Duration::ZERO);
    assert_eq!(early.duration_since(late), Duration::ZERO);
    assert_eq!(early.saturating_duration_since(late), Duration::ZERO);
    assert_eq!(early.checked_duration_since(late), None);
    assert_eq!(
        late.checked_duration_since(early),
        Some(Duration::from_micros(1))
    );
}

#[test]
fn checked_add_is_none_past_u64_max_microseconds() {
    assert_eq!(MAX.checked_add(Duration::ZERO), Some(MAX));
    assert_eq!(MAX.checked_add(Duration::from_micros(1)), None);
    let near = Instant::from_micros(u64::MAX - 5);
    assert_eq!(near.checked_add(Duration::from_micros(5)), Some(MAX));
    assert_eq!(near.checked_add(Duration::from_micros(6)), None);
}

#[test]
fn a_span_longer_than_u64_microseconds_is_none_not_wrapped() {
    assert_eq!(Instant::from_micros(0).checked_add(Duration::MAX), None);
    assert_eq!(MAX.checked_sub(Duration::MAX), None);
}

#[test]
fn checked_sub_is_none_past_the_origin() {
    let t = Instant::from_micros(5);
    assert_eq!(
        t.checked_sub(Duration::from_micros(5)),
        Some(Instant::from_micros(0))
    );
    assert_eq!(t.checked_sub(Duration::from_micros(6)), None);
}

/// A span with a fraction of a microsecond is rounded up, both ways, so an instant a span
/// away is never nearer than the span: a deadline set from a timeout is never early.
#[test]
fn a_span_is_rounded_up_so_a_deadline_is_never_early() {
    let t = Instant::from_micros(10);
    assert_eq!(t + Duration::from_nanos(1), Instant::from_micros(11));
    assert_eq!(t + Duration::from_nanos(1_000), Instant::from_micros(11));
    assert_eq!(t + Duration::from_nanos(1_001), Instant::from_micros(12));
    assert_eq!(t - Duration::from_nanos(1), Instant::from_micros(9));
    for nanos in [1, 999, 1_000, 1_001, 2_500, 1_000_000_007] {
        let span = Duration::from_nanos(nanos);
        let later = Instant::from_micros(5_000_000) + span;
        assert!(
            later - Instant::from_micros(5_000_000) >= span,
            "{nanos} ns"
        );
        let earlier = Instant::from_micros(5_000_000) - span;
        assert!(
            Instant::from_micros(5_000_000) - earlier >= span,
            "{nanos} ns"
        );
    }
}

#[test]
fn instants_order_by_microseconds() {
    let (a, b) = (Instant::from_micros(1), Instant::from_micros(2));
    assert!(a < b && b > a && a <= a);
    assert_eq!(a.max(b), b);
    assert_eq!(a.as_micros(), 1);
}

#[test]
#[should_panic(expected = "overflow when adding")]
fn add_panics_on_overflow() {
    let _ = MAX + Duration::from_micros(1);
}

#[test]
#[should_panic(expected = "overflow when subtracting")]
fn sub_panics_before_the_origin() {
    let _ = Instant::from_micros(0) - Duration::from_micros(1);
}

#[cfg(feature = "serde")]
#[test]
fn serde_is_the_microseconds() {
    let t = Instant::from_micros(42);
    assert_eq!(serde_json::to_string(&t).unwrap(), "42");
    assert_eq!(serde_json::from_str::<Instant>("42").unwrap(), t);
}
