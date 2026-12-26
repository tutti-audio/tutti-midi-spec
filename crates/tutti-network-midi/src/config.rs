//! The waits and limits that the specification leaves for you to choose.
//!
//! Network MIDI 2.0 (M2-124) names many waits and limits but gives no number for most of them. Each
//! one is its own type here, so two cannot be swapped by mistake. A
//! [`SessionConfig`](crate::SessionConfig) gathers most of them.
//!
//! They say how often to send a *Ping*, a "still there?" message (section 6.13), and how often to
//! repeat an unanswered command (section 6.2). They say how long an *Invitation*, a request to
//! connect, may stay pending (section 6.6), and how long to announce silence (section 7.2.1).
//!
//! The rest say when to ask for a lost packet again (section 7.2.3), how long to delay after a
//! failed login (section 6.7, the [`AuthThrottle`]) and how many events to keep for you
//! ([`EventCapacity`]).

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
/// The bounds are this crate's, not the specification's (M2-124 section 6.13 and the other timers
/// give no bound): no timer is zero, so a caller waiting until the deadline never spins, and none
/// is past an hour, so an `Instant` plus a timer never overflows.
const fn is_timer_in_range(raw: Duration) -> bool {
    raw.as_nanos() >= TIMER_MIN.as_nanos() && raw.as_nanos() <= TIMER_MAX.as_nanos()
}

/// How long to wait for a missing packet before asking for it again.
///
/// This lets a packet that merely arrived out of order turn up first. M2-124 section 7.2.3
/// suggests about 10 ms. Every timer here is from 1 millisecond to 1 hour, and `new` returns `None`
/// for anything else.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_network_midi::config::RetransmitRequestDelay;
///
/// let delay = RetransmitRequestDelay::new(Duration::from_millis(10)).unwrap();
/// assert_eq!(delay, RetransmitRequestDelay::EXAMPLE);
/// assert_eq!(RetransmitRequestDelay::new(Duration::ZERO), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct RetransmitRequestDelay(Duration);

/// How long the other side may be silent before a Ping is sent to check on it.
///
/// M2-124 section 6.13 says the two sides exchange Pings regularly and gives no figure. It is from
/// 1 millisecond to 1 hour.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_network_midi::config::PingInterval;
///
/// let interval = PingInterval::new(Duration::from_secs(2)).unwrap();
/// assert_eq!(interval.get(), Duration::from_secs(2));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct PingInterval(Duration);

/// How long the other side may leave Pings unanswered before the connection ends.
///
/// The connection then ends with a goodbye message, a *Bye*, whose reason is Timeout (0x04).
/// M2-124 section 6.13 says to consider the connection ended after "an extended amount of time"
/// and gives no figure. It is from 1 millisecond to 1 hour.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_network_midi::config::PingTimeout;
///
/// assert!(PingTimeout::new(Duration::from_secs(6)).is_some());
/// assert!(PingTimeout::new(Duration::from_secs(3601)).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct PingTimeout(Duration);

/// The wait between repeats of a command that has not been answered.
///
/// It applies to an Invitation, a Session Reset and a Bye. M2-124 section 6.2 recommends 300 ms to
/// 2 s. It is from 1 millisecond to 1 hour.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_network_midi::config::RepeatDelay;
///
/// assert_eq!(RepeatDelay::MIN_RECOMMENDED.get(), Duration::from_millis(300));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct RepeatDelay(Duration);

/// How long an unanswered command is repeated before giving up.
///
/// The endpoint then ends the connection with a Bye. A Bye that goes unanswered just stops being
/// repeated. M2-124 section 6.2 calls this the device's "preferred timeout" and gives no figure. It
/// is from 1 millisecond to 1 hour.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_network_midi::config::RepeatTimeout;
///
/// assert!(RepeatTimeout::new(Duration::from_secs(5)).is_some());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct RepeatTimeout(Duration);

/// How long an invitation may stay waiting for an answer.
///
/// A Client waits this long after the Host answered "pending" (M2-124 section 6.6), perhaps because
/// a person is deciding. A Host keeps a pending or login request open this long. It is from 1
/// millisecond to 1 hour.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_network_midi::config::PendingTimeout;
///
/// assert!(PendingTimeout::new(Duration::from_secs(60)).is_some());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct PendingTimeout(Duration);

/// When to stop announcing that nothing is being sent.
///
/// After data, the sender sends empty packets to say it is idle. Each gap doubles, from the
/// [`IdleInterval`](crate::ump_data::IdleInterval), until it passes this limit. M2-124 section
/// 7.2.1 leaves this to the sender. It is from 1 millisecond to 1 hour.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_network_midi::config::IdleIntervalLimit;
///
/// assert!(IdleIntervalLimit::new(Duration::from_secs(2)).is_some());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct IdleIntervalLimit(Duration);

/// How long a Host waits to answer the first failed login.
///
/// Each later failure doubles the wait. M2-124 section 6.7 suggests starting at 100 ms. It is from
/// 1 millisecond to 1 hour.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_network_midi::config::AuthFailureDelay;
///
/// assert_eq!(AuthFailureDelay::EXAMPLE.get(), Duration::from_millis(100));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| is_timer_in_range(raw)))]
pub struct AuthFailureDelay(Duration);

/// What a Host does with a Client that keeps giving a wrong password.
///
/// Each failure delays the next answer, and the last allowed failure refuses the Client. M2-124
/// section 6.7 suggests a short first delay, such as 100 ms, that doubles. The first delay and the
/// number of tries are yours.
///
/// # Examples
///
/// ```
/// use std::num::NonZeroU8;
/// use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle};
///
/// let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AuthThrottle {
    pub(crate) max_failures: NonZeroU8,
    pub(crate) first_delay: AuthFailureDelay,
}

impl AuthThrottle {
    /// Creates a throttle that allows `max_failures` wrong answers.
    ///
    /// It waits `first_delay` before answering the first one, twice that for the second, and so on
    /// (M2-124 section 6.7). After the last allowed failure it refuses the Client.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::num::NonZeroU8;
    /// use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle};
    ///
    /// let throttle = AuthThrottle::new(NonZeroU8::new(3).unwrap(), AuthFailureDelay::EXAMPLE);
    /// assert_ne!(throttle, AuthThrottle::new(NonZeroU8::MIN, AuthFailureDelay::EXAMPLE));
    /// ```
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

/// The most events that a [`Client`](crate::Client) or [`Host`](crate::Host) keeps for you.
///
/// You read events with `next_event`. M2-124 section 6 names the changes that an
/// [`Event`](crate::Event) reports and sets no limit, so this limit is this crate's.
///
/// # When the queue is full
///
/// A new event takes the place of the oldest queued event of the lowest rank, if that rank is no
/// higher than its own. The ranks, lowest first:
///
/// 1. `Ump` and `Nak`.
/// 2. Changes to a connection: `Established`, `Invitation`, `Closed`, `AuthenticationFailed` and
///    `CryptoNonceError`.
/// 3. Events for which
///    [`Event::may_leave_hanging_notes`](crate::Event::may_leave_hanging_notes) is `true`.
///
/// An `Ump` or `Nak` that finds the queue full is dropped. So is any event when every queued one
/// ranks above it. [`losses`](crate::Host::losses) counts a dropped event as `lost` and a replaced
/// one as `evicted`.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::config::EventCapacity;
///
/// assert_eq!(EventCapacity::new(4096).unwrap().get(), 4096);
/// assert_eq!(EventCapacity::new(0), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "an event count (at least 1)", valid = |raw| raw >= 1))]
pub struct EventCapacity(usize);

impl RetransmitRequestDelay {
    /// 10 ms, the example of section 7.2.3: "The Device should delay sending the Retransmit Request
    /// Command for a short duration, for example 10 milliseconds."
    pub const EXAMPLE: Self = Self(Duration::from_millis(10));
}

impl RepeatDelay {
    /// 300 ms, the low end of section 6.2's range: "A delay between 300ms and 2 seconds is
    /// recommended."
    pub const MIN_RECOMMENDED: Self = Self(Duration::from_millis(300));
}

impl AuthFailureDelay {
    /// 100 ms, the example of section 6.7.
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
