//! The timers and limits of a Session: settings M2-124 mentions but gives no figure for.
//!
//! Each is its own type, so two cannot be swapped: the intervals and timeouts of Ping (section
//! 6.13), of repeated commands (section 6.2), of a pending Invitation (section 6.6), of idle
//! periods (section 7.2.1), of Retransmit Requests (section 7.2.3) and of authentication
//! failures (section 6.7), the [`AuthThrottle`] built on the last, and the [`EventCapacity`] of
//! an endpoint's event queue. A [`SessionConfig`](crate::SessionConfig) gathers them.

use core::num::NonZeroU8;
use core::time::Duration;
use tutti_units::Unit;

/// The shortest a timer is set: no interval or timeout is zero, so a caller
/// that waits until [`deadline`](crate::Client::deadline) never spins.
pub(crate) const TIMER_MIN: Duration = Duration::from_millis(1);
/// The longest a timer is set. An `Instant` plus a duration that overflows
/// panics; an hour is far past any session timer and far inside every
/// platform's range.
pub(crate) const TIMER_MAX: Duration = Duration::from_secs(60 * 60);

/// Whether `raw` is a session timer's length: from 1 ms to 1 h.
///
/// The bounds are this crate's, not the specification's (M2-124 section 6.13 and the other
/// timers give no bound): no timer is zero, so a caller waiting until the deadline never spins, and none is past an hour, so an `Instant` plus a timer never overflows.
const fn is_timer_in_range(raw: Duration) -> bool {
    raw.as_nanos() >= TIMER_MIN.as_nanos() && raw.as_nanos() <= TIMER_MAX.as_nanos()
}

/// How long a missing sequence number is waited for before a Retransmit Request asks for
/// it. M2-124 section 7.2.3 (Retransmit Request Command) suggests about 10 ms, which lets an
/// out-of-order command arrive first.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct RetransmitRequestDelay(Duration);

/// How long a peer is silent before a Ping is sent (M2-124 section 6.13, "Ping": the peers
/// exchange Pings regularly, and the specification gives no figure).
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct PingInterval(Duration);

/// How long a peer is silent, its Pings unanswered, before the Session is considered
/// terminated and ended with a Bye whose reason is Timeout (0x04).
///
/// M2-124 section 6.13 (Ping) says that when multiple Pings are not replied to "for an extended
/// amount of time" the Session should be considered terminated, and gives no figure.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct PingTimeout(Duration);

/// The delay between the repeats of an Invitation, Session Reset or Bye (M2-124 section
/// 6.2 recommends 300 ms to 2 s).
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct RepeatDelay(Duration);

/// How long an Invitation, Session Reset or Bye is repeated before the endpoint gives up and
/// ends the Session with a Bye (a repeated Bye is simply no longer repeated).
///
/// M2-124 section 6.2 (Repeated Commands) calls this the Device's "preferred timeout" and gives
/// no figure.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct RepeatTimeout(Duration);

/// How long a Client waits for an Invitation Reply: Accepted after the Host said it was
/// Pending (M2-124 section 6.6, "Invitation Reply: Pending"), and how long a Host holds an Invitation Reply: Authentication Required or an Invitation Reply: Pending open.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct PendingTimeout(Duration);

/// The interval past which the Zero Length UMP Data Commands of an idle period stop, each
/// doubling from the [`IdleInterval`](crate::ump_data::IdleInterval).
///
/// M2-124 section 7.2.1 (Declaring Idle Period) leaves how long the Sender keeps declaring the
/// idle period to the Sender, and gives no figure.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct IdleIntervalLimit(Duration);

/// How long a Host waits before answering the first failed authentication; each later failure
/// waits twice as long as the one before.
///
/// M2-124 section 6.7 (Invitation Reply: Authentication Required) suggests starting at 100 ms.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct AuthFailureDelay(Duration);

/// What a Host does with a Client that keeps answering an Invitation Reply: Authentication
/// Required wrongly: each failure delays the next reply, and the last one ends the Invitation.
///
/// M2-124 section 6.7 suggests a delay that starts short (for example 100 ms)
/// and doubles for every failure; the first delay and the count that ends the
/// Invitation are the application's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AuthThrottle {
    pub(crate) max_failures: NonZeroU8,
    pub(crate) first_delay: AuthFailureDelay,
}

impl AuthThrottle {
    /// Creates a throttle (M2-124 section 6.7: the Host starts with a short delay and doubles it)
    /// that waits `first_delay` before answering the first failed attempt,
    /// twice that for the second, and so on, and refuses the Invitation after `max_failures`
    /// failed attempts.
    #[must_use]
    pub const fn new(max_failures: NonZeroU8, first_delay: AuthFailureDelay) -> Self {
        Self {
            max_failures,
            first_delay,
        }
    }

    /// The delay before the Invitation Reply that follows the `failures`th failure.
    pub(crate) fn delay(self, failures: u8) -> Duration {
        let doublings = u32::from(failures.saturating_sub(1));
        self.first_delay
            .get()
            .saturating_mul(2u32.saturating_pow(doublings))
            .min(TIMER_MAX)
    }
}

/// The most events a [`Client`](crate::Client) or a [`Host`](crate::Host) keeps for you to poll.
/// M2-124 section 6 ("Session Commands") names the changes an [`Event`](crate::Event) reports
/// and gives no queue, so this limit is this crate's.
///
/// When the queue is full, a new event takes the place of the oldest queued event of the lowest rank
/// there, if that rank is no higher than its own. From lowest rank: `Ump` and `Nak`; the events of a
/// Session (`Established`, `Invitation`, `Closed`, `AuthenticationFailed`, `CryptoNonceError`); and
/// those for which [`Event::may_leave_hanging_notes`](crate::Event::may_leave_hanging_notes) is
/// `true`. An `Ump` or a `Nak` that finds the queue full is dropped, and so is an event when every
/// queued one ranks above it. [`losses`](crate::Host::losses) counts a dropped event as `lost` and a
/// replaced one as `evicted`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "an event count (at least 1)", valid = |raw| raw >= 1))]
pub struct EventCapacity(usize);

impl RetransmitRequestDelay {
    /// 10 ms, the example of section 7.2.3, "Retransmit Request Command": "The Device should
    /// delay sending the Retransmit Request Command for a short duration, for example 10
    /// milliseconds."
    pub const EXAMPLE: Self = Self(Duration::from_millis(10));
}

impl RepeatDelay {
    /// 300 ms, the low end of the range of section 6.2, "Repeated Commands": "A delay between
    /// 300ms and 2 seconds is recommended."
    pub const MIN_RECOMMENDED: Self = Self(Duration::from_millis(300));
}

impl AuthFailureDelay {
    /// 100 ms, the example of section 6.7, "Invitation Reply: Authentication Required".
    pub const EXAMPLE: Self = Self(Duration::from_millis(100));
}

#[cfg(test)]
mod tests {
    use super::*;
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};
    use tutti_ump::Instant;

    const MILLIS: fn(u64) -> Duration = Duration::from_millis;

    fn timer_contract<T>(new: fn(Duration) -> Option<T>, get: fn(T) -> Duration)
    where
        T: Copy + core::fmt::Debug + PartialEq + Into<Duration> + TryFrom<Duration>,
        <T as TryFrom<Duration>>::Error: core::fmt::Debug + core::fmt::Display,
    {
        check_range_contract(&RangeContract {
            new,
            get,
            valid: &[MILLIS(1), MILLIS(250), TIMER_MAX],
            invalid: &[
                Duration::ZERO,
                MILLIS(1) - Duration::from_nanos(1),
                TIMER_MAX + Duration::from_nanos(1),
                Duration::MAX,
            ],
        });
    }

    #[test]
    fn every_timer_role_takes_one_millisecond_to_one_hour_and_refuses_the_rest() {
        timer_contract(RetransmitRequestDelay::new, RetransmitRequestDelay::get);
        timer_contract(PingInterval::new, PingInterval::get);
        timer_contract(PingTimeout::new, PingTimeout::get);
        timer_contract(RepeatDelay::new, RepeatDelay::get);
        timer_contract(RepeatTimeout::new, RepeatTimeout::get);
        timer_contract(PendingTimeout::new, PendingTimeout::get);
        timer_contract(IdleIntervalLimit::new, IdleIntervalLimit::get);
        timer_contract(AuthFailureDelay::new, AuthFailureDelay::get);
    }

    #[test]
    fn the_retransmit_request_delay_example_is_the_ten_milliseconds_of_section_7_2_3() {
        // 7.2.3: "The Device should delay sending the Retransmit Request Command for a short
        // duration, for example 10 milliseconds."
        assert_eq!(RetransmitRequestDelay::EXAMPLE.get(), MILLIS(10));
    }

    #[test]
    fn the_repeat_delay_minimum_is_the_three_hundred_milliseconds_of_section_6_2() {
        // 6.2: "A delay between 300ms and 2 seconds is recommended."
        assert_eq!(RepeatDelay::MIN_RECOMMENDED.get(), MILLIS(300));
    }

    #[test]
    fn the_idle_interval_maximum_is_the_three_hundred_milliseconds_of_section_7_2_1() {
        // 7.2.1: "That first Zero Length UMP Data Command shall be sent within 300ms after the
        // most recent UMP Data Command which had a non-zero length."
        assert_eq!(crate::ump_data::IdleInterval::MAX.get(), MILLIS(300));
    }

    /// Spec: m2-124/6.7#13
    #[test]
    fn an_auth_throttle_doubles_its_first_delay_for_every_failure_and_never_overflows() {
        let throttle =
            AuthThrottle::new(NonZeroU8::MAX, AuthFailureDelay::new(MILLIS(100)).unwrap());
        assert_eq!(throttle.delay(1), MILLIS(100));
        assert_eq!(throttle.delay(2), MILLIS(200));
        assert_eq!(throttle.delay(5), MILLIS(1600));
        assert_eq!(throttle.delay(u8::MAX), TIMER_MAX);
    }

    #[test]
    fn an_event_capacity_takes_one_and_refuses_zero() {
        check_range_contract(&RangeContract {
            new: EventCapacity::new,
            get: EventCapacity::get,
            valid: &[1, 4096, usize::MAX],
            invalid: &[0],
        });
    }

    #[test]
    fn no_timer_is_past_an_hour_so_no_instant_overflows() {
        let century = Duration::from_secs(100 * 365 * 24 * 3600);
        let now = Instant::from_micros(0) + century;
        assert!(now.checked_add(TIMER_MAX).is_some());
        assert!(PingInterval::new(TIMER_MAX + Duration::from_nanos(1)).is_none());
    }
}
