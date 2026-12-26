use super::*;

fn instant_at_millis(millis: u64) -> Instant {
    Instant::from_micros(millis * 1000)
}

/// M1 p.32: nothing is expected until an `FEH`; then any message within 330 ms keeps the
/// input, a silence over 330 ms turns the voices off once, and the input is then as before
/// its first `FEH`.
///
/// Spec: m1/rx/active-sensing, m1/rx/active-sensing-absent, m1/rx/active-sensing-any-message,
/// m1/rx/active-sensing-330, m1/rx/active-sensing-normal
#[test]
fn a_silence_over_330_ms_after_active_sensing_times_out_once() {
    let mut monitor = Monitor::new();
    assert!(!monitor.receive_other(instant_at_millis(0)));
    assert!(!monitor.on_timeout(instant_at_millis(10_000)));
    assert_eq!(monitor.deadline(), None);

    assert!(!monitor.receive_active_sensing(instant_at_millis(0)));
    assert!(
        !monitor.on_timeout(instant_at_millis(330)),
        "330 ms is not over 330 ms"
    );
    assert!(!monitor.receive_other(instant_at_millis(330)));
    assert!(!monitor.receive_active_sensing(instant_at_millis(600)));
    assert_eq!(monitor.deadline(), Some(Instant::from_micros(930_001)));
    assert!(monitor.on_timeout(instant_at_millis(931)));
    assert!(!monitor.on_timeout(instant_at_millis(2000)));
    assert_eq!(monitor.deadline(), None);
}

/// A message that arrives late, before the caller called back, says so itself.
///
/// Spec: m1/rx/active-sensing
#[test]
fn a_late_message_reports_the_timeout() {
    let mut monitor = Monitor::new();
    assert!(!monitor.receive_active_sensing(instant_at_millis(0)));
    assert!(monitor.receive_other(instant_at_millis(331)));
    assert_eq!(monitor.deadline(), None);
    assert!(!monitor.receive_active_sensing(instant_at_millis(400)));
    assert!(monitor.receive_active_sensing(instant_at_millis(800)));
    assert!(monitor.deadline().is_some(), "that FEH starts anew");
}
