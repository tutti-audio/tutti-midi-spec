//! [`SessionConfig`]: the timing and data-integrity choices of a Session.

use std::num::{NonZeroU8, NonZeroU16, NonZeroUsize};
use std::time::Duration;
use tutti_units::Unit;

/// The shortest a timer is set: no interval or timeout is zero, so no endpoint
/// asks its driver for the clock in a loop.
const TIMER_MIN: Duration = Duration::from_millis(1);
/// The longest a timer is set. An `Instant` plus a duration that overflows
/// panics; an hour is far past any session timer and far inside every
/// platform's range.
pub(crate) const TIMER_MAX: Duration = Duration::from_secs(60 * 60);
/// The longest the first Zero Length UMP Data Command may follow the last
/// UMP Data Command that carried data (M2-124 section 7.2.1).
const IDLE_INTERVAL_MAX: Duration = Duration::from_millis(300);

/// A session timer: a wait, an interval or a timeout, from 1 ms to 1 h.
///
/// The bounds are this crate's, not the specification's (M2-124 section 6.13 and the
/// other timers give no bound): no timer is zero, so no endpoint asks its driver
/// for the clock in a loop, and none is past an hour, so an `Instant` plus
/// a timer never overflows.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(
    what = "within 1 ms..=1 h",
    valid = |raw| raw.as_nanos() >= TIMER_MIN.as_nanos() && raw.as_nanos() <= TIMER_MAX.as_nanos()
))]
pub struct Timer(Duration);

/// The interval of the Zero Length UMP Data Commands that declare an idle
/// period, from 1 ms to the 300 ms M2-124 section 7.2.1 requires of the
/// first.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(
    what = "within 1 ms..=300 ms",
    valid = |raw| raw.as_nanos() >= TIMER_MIN.as_nanos() && raw.as_nanos() <= IDLE_INTERVAL_MAX.as_nanos()
))]
pub struct IdleInterval(Duration);

/// Defines the [`Timer`] roles of a [`SessionConfig`]: one type per timer, so that
/// two timers of different roles cannot be swapped at the call that builds it.
macro_rules! timer_roles {
    ($($(#[$meta:meta])* $name:ident,)*) => {$(
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $name(Timer);

        impl $name {
            /// The role's timer.
            #[must_use]
            pub const fn new(timer: Timer) -> Self {
                Self(timer)
            }

            /// The timer.
            #[must_use]
            pub const fn get(self) -> Timer {
                self.0
            }
        }
    )*};
}

timer_roles! {
    /// How long a missing sequence number is waited for before a Retransmit Request asks for
    /// it (M2-124 section 7.2.3 suggests about 10 ms).
    ReorderWait,
    /// How long a peer is silent before a Ping is sent.
    PingInterval,
    /// How long a peer is silent before the Session is ended with a Bye for timeout.
    LivenessTimeout,
    /// The delay between the repeats of an Invitation, Session Reset or Bye (M2-124 section
    /// 6.2 recommends 300 ms to 2 s).
    RepeatInterval,
    /// How long a repeated command is repeated before the endpoint gives up and ends the
    /// Session with a Bye.
    CommandTimeout,
    /// How long a Client waits for an Invitation Reply: Accepted after the Host said it was
    /// Pending, and how long a Host holds a challenge or a confirmation open.
    PendingTimeout,
    /// The interval past which the Zero Length UMP Data Commands of an idle period stop,
    /// each doubling from the [`IdleInterval`] (M2-124 section 7.2.1 leaves the stop to the
    /// Sender).
    IdleStop,
}

/// Forward error correction (M2-124 section 7.2.2), an optional mechanism.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fec {
    /// No earlier command is sent again.
    Off,
    /// Each new command follows this many earlier ones.
    Repeats(NonZeroU8),
}

impl Fec {
    pub(crate) const fn repeats(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Repeats(n) => n.get(),
        }
    }
}

/// Serving Retransmit Requests (M2-124 section 7.2.3), an optional mechanism.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Retransmit {
    /// Retransmit is not implemented: a request is answered with a NAK.
    Unsupported,
    /// The last this many sent UMP Data Commands are kept to be sent again.
    Buffer(NonZeroUsize),
}

impl Retransmit {
    pub(crate) const fn capacity(self) -> usize {
        match self {
            Self::Unsupported => 0,
            Self::Buffer(n) => n.get(),
        }
    }
}

/// Asking for missing commands with Retransmit Requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Requests {
    /// A gap is given up as lost without asking.
    Never,
    /// A gap is asked for up to this many times.
    UpTo(NonZeroU8),
}

impl Requests {
    pub(crate) const fn limit(self) -> u8 {
        match self {
            Self::Never => 0,
            Self::UpTo(n) => n.get(),
        }
    }
}

/// How a Session sends, repeats, probes and recovers.
///
/// Every figure is the application's to choose: M2-124 states bounds for a few
/// (the first Zero Length UMP Data Command within 300 ms, a repeat delay of 300
/// ms to 2 s, two forward error correction repeats, a Retransmit Request after a
/// delay of about 10 ms) and none for the rest, so this crate has no default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionConfig {
    pub(crate) fec: Fec,
    pub(crate) retransmit: Retransmit,
    pub(crate) idle_interval: IdleInterval,
    pub(crate) reorder_wait: Timer,
    pub(crate) requests: Requests,
    pub(crate) ping_interval: Timer,
    pub(crate) liveness_timeout: Timer,
    pub(crate) repeat_interval: Timer,
    pub(crate) command_timeout: Timer,
    pub(crate) pending_timeout: Timer,
    pub(crate) idle_stop: Timer,
    pub(crate) reorder_window: NonZeroU16,
    pub(crate) outstanding_pings: NonZeroUsize,
}

/// What a Host does with a Client that keeps answering its challenge wrongly:
/// each failure delays the next challenge, and the last one ends the Invitation.
///
/// M2-124 section 6.7 suggests a delay that starts short (for example 100 ms)
/// and doubles for every failure; the first delay and the count that ends the
/// Invitation are the application's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuthThrottle {
    pub(crate) max_failures: NonZeroU8,
    pub(crate) first_delay: Timer,
}

impl AuthThrottle {
    /// Ends the Invitation at the `max_failures`th failed authentication, and
    /// answers the first failure after `first_delay`, the next after twice that
    /// and on.
    #[must_use]
    pub const fn new(max_failures: NonZeroU8, first_delay: Timer) -> Self {
        Self {
            max_failures,
            first_delay,
        }
    }

    /// The delay before the challenge that follows the `failures`th failure.
    pub(crate) fn delay(self, failures: u8) -> Duration {
        let doublings = u32::from(failures.saturating_sub(1));
        self.first_delay
            .get()
            .saturating_mul(2u32.saturating_pow(doublings))
            .min(TIMER_MAX)
    }
}

impl SessionConfig {
    /// A Session that sends, repeats, probes and recovers as these choices say.
    ///
    /// `repeat_interval` is the delay between the repeats of an Invitation,
    /// Session Reset or Bye (M2-124 section 6.2 recommends 300 ms to 2 s),
    /// `command_timeout` how long a repeated command is repeated before the
    /// endpoint gives up and ends the Session with a Bye, and `pending_timeout`
    /// how long a Client waits for an Invitation Reply: Accepted after the Host
    /// said it was Pending and how long a Host holds a challenge or a
    /// confirmation open. `idle_stop` is the interval past which the Zero
    /// Length UMP Data Commands of an idle period stop, which each doubles
    /// from `idle_interval` (M2-124 section 7.2.1 leaves the intervals and
    /// the stop to the Sender). `reorder_window` is how many sequence numbers
    /// ahead of the expected one a command may be and still wait for the
    /// commands between; past it the gap is given up at once. `outstanding_pings`
    /// is how many Pings may be unanswered before the oldest is forgotten, so a
    /// late Ping Reply to a forgotten one is not matched. Each timer is its own
    /// type ([`ReorderWait`], [`PingInterval`] and the rest), so two cannot be
    /// swapped; each value is also a setter, which replaces it.
    #[must_use]
    pub const fn new(
        fec: Fec,
        retransmit: Retransmit,
        requests: Requests,
        idle_interval: IdleInterval,
        reorder_wait: ReorderWait,
        ping_interval: PingInterval,
        liveness_timeout: LivenessTimeout,
        repeat_interval: RepeatInterval,
        command_timeout: CommandTimeout,
        pending_timeout: PendingTimeout,
        idle_stop: IdleStop,
        reorder_window: NonZeroU16,
        outstanding_pings: NonZeroUsize,
    ) -> Self {
        Self {
            fec,
            retransmit,
            idle_interval,
            reorder_wait: reorder_wait.get(),
            requests,
            ping_interval: ping_interval.get(),
            liveness_timeout: liveness_timeout.get(),
            repeat_interval: repeat_interval.get(),
            command_timeout: command_timeout.get(),
            pending_timeout: pending_timeout.get(),
            idle_stop: idle_stop.get(),
            reorder_window,
            outstanding_pings,
        }
    }

    /// Whether, and how far, each new UMP Data Command carries earlier ones
    /// again (forward error correction, M2-124 section 7.2.2). Two repeats
    /// is the recommended figure.
    #[must_use]
    pub const fn fec(mut self, fec: Fec) -> Self {
        self.fec = fec;
        self
    }

    /// Whether this end answers Retransmit Requests, and how many sent UMP
    /// Data Commands it keeps to do so.
    #[must_use]
    pub const fn retransmit(mut self, retransmit: Retransmit) -> Self {
        self.retransmit = retransmit;
        self
    }

    /// How long after sending data the first Zero Length UMP Data Command
    /// follows, and the interval of the next few.
    #[must_use]
    pub const fn idle_interval(mut self, interval: IdleInterval) -> Self {
        self.idle_interval = interval;
        self
    }

    /// How long a missing sequence number is waited for before a Retransmit
    /// Request asks for it (the specification suggests 10 ms), which lets
    /// an out-of-order command arrive first.
    #[must_use]
    pub const fn reorder_wait(mut self, wait: Timer) -> Self {
        self.reorder_wait = wait;
        self
    }

    /// Whether this end asks for missing commands, and how many Retransmit
    /// Requests it sends for one gap before giving it up as lost. The wait
    /// between requests doubles.
    #[must_use]
    pub const fn requests(mut self, requests: Requests) -> Self {
        self.requests = requests;
        self
    }

    /// How long a peer is silent before a Ping is sent.
    #[must_use]
    pub const fn ping_interval(mut self, interval: Timer) -> Self {
        self.ping_interval = interval;
        self
    }

    /// How long a peer is silent before the Session is ended with a Bye for
    /// timeout.
    #[must_use]
    pub const fn liveness_timeout(mut self, timeout: Timer) -> Self {
        self.liveness_timeout = timeout;
        self
    }

    /// The delay between the repeats of an Invitation, Session Reset or Bye.
    /// M2-124 section 6.2 says "A delay between 300ms and 2 seconds is
    /// recommended".
    #[must_use]
    pub const fn repeat_interval(mut self, interval: Timer) -> Self {
        self.repeat_interval = interval;
        self
    }

    /// How long a repeated command is repeated before the endpoint gives up
    /// and ends the Session with a Bye.
    #[must_use]
    pub const fn command_timeout(mut self, timeout: Timer) -> Self {
        self.command_timeout = timeout;
        self
    }

    /// How long a Client waits for an Invitation Reply: Accepted after the
    /// Host said it was Pending (a user may be deciding), and how long a Host
    /// holds a challenge or a confirmation open.
    #[must_use]
    pub const fn pending_timeout(mut self, timeout: Timer) -> Self {
        self.pending_timeout = timeout;
        self
    }

    /// The interval past which the Zero Length UMP Data Commands of an idle
    /// period stop ([`IdleStop`]).
    #[must_use]
    pub const fn idle_stop(mut self, interval: Timer) -> Self {
        self.idle_stop = interval;
        self
    }

    /// How many sequence numbers ahead of the expected one a command may be and
    /// still wait for the commands between; past it the gap is given up at once.
    #[must_use]
    pub const fn reorder_window(mut self, window: NonZeroU16) -> Self {
        self.reorder_window = window;
        self
    }

    /// How many Pings may be unanswered before the oldest is forgotten.
    #[must_use]
    pub const fn outstanding_pings(mut self, count: NonZeroUsize) -> Self {
        self.outstanding_pings = count;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn config() -> SessionConfig {
        let timer = |ms| Timer::new(MS(ms)).unwrap();
        SessionConfig::new(
            Fec::Off,
            Retransmit::Unsupported,
            Requests::Never,
            IdleInterval::new(MS(10)).unwrap(),
            ReorderWait::new(timer(10)),
            PingInterval::new(timer(2000)),
            LivenessTimeout::new(timer(6000)),
            RepeatInterval::new(timer(500)),
            CommandTimeout::new(timer(5000)),
            PendingTimeout::new(timer(60_000)),
            IdleStop::new(timer(2000)),
            NonZeroU16::new(256).unwrap(),
            NonZeroUsize::new(8).unwrap(),
        )
    }

    #[test]
    fn a_timer_takes_one_millisecond_to_one_hour_and_refuses_the_rest() {
        check_range_contract(&RangeContract {
            new: Timer::new,
            get: Timer::get,
            valid: &[MS(1), MS(250), TIMER_MAX],
            invalid: &[
                Duration::ZERO,
                MS(1) - Duration::from_nanos(1),
                TIMER_MAX + Duration::from_nanos(1),
                Duration::MAX,
            ],
        });
    }

    /// Spec: m2-124/7.2.1#2
    #[test]
    fn an_idle_interval_takes_up_to_the_300_ms_the_first_zero_length_command_must_meet() {
        check_range_contract(&RangeContract {
            new: IdleInterval::new,
            get: IdleInterval::get,
            valid: &[MS(1), MS(10), MS(300)],
            invalid: &[Duration::ZERO, MS(301), Duration::from_secs(5)],
        });
    }

    #[test]
    fn a_repeat_interval_outside_the_recommended_300_ms_to_2_s_is_accepted_and_kept() {
        for value in [MS(100), Duration::from_secs(5)] {
            let config = config().repeat_interval(Timer::new(value).unwrap());
            assert_eq!(config.repeat_interval.get(), value);
        }
    }

    #[test]
    fn an_option_keeps_the_value_it_is_given() {
        let config = config()
            .idle_interval(IdleInterval::new(MS(300)).unwrap())
            .reorder_wait(Timer::new(MS(1)).unwrap())
            .ping_interval(Timer::new(MS(250)).unwrap())
            .liveness_timeout(Timer::new(TIMER_MAX).unwrap())
            .repeat_interval(Timer::new(MS(300)).unwrap())
            .command_timeout(Timer::new(MS(7)).unwrap())
            .pending_timeout(Timer::new(MS(9)).unwrap())
            .idle_stop(Timer::new(MS(11)).unwrap())
            .reorder_window(NonZeroU16::new(3).unwrap())
            .outstanding_pings(NonZeroUsize::new(2).unwrap());
        assert_eq!(config.idle_interval.get(), MS(300));
        assert_eq!(config.reorder_wait.get(), MS(1));
        assert_eq!(config.ping_interval.get(), MS(250));
        assert_eq!(config.liveness_timeout.get(), TIMER_MAX);
        assert_eq!(config.repeat_interval.get(), MS(300));
        assert_eq!(config.command_timeout.get(), MS(7));
        assert_eq!(config.pending_timeout.get(), MS(9));
        assert_eq!(config.idle_stop.get(), MS(11));
        assert_eq!(config.reorder_window.get(), 3);
        assert_eq!(config.outstanding_pings.get(), 2);
    }

    /// Spec: m2-124/6.7#13
    #[test]
    fn an_auth_throttle_doubles_its_first_delay_for_every_failure_and_never_overflows() {
        let throttle = AuthThrottle::new(NonZeroU8::MAX, Timer::new(MS(100)).unwrap());
        assert_eq!(throttle.delay(1), MS(100));
        assert_eq!(throttle.delay(2), MS(200));
        assert_eq!(throttle.delay(5), MS(1600));
        assert_eq!(throttle.delay(u8::MAX), TIMER_MAX);
    }

    #[test]
    fn no_timer_is_past_an_hour_so_no_instant_overflows() {
        let now = web_time::Instant::now();
        assert!(now.checked_add(TIMER_MAX).is_some());
        assert!(Timer::new(TIMER_MAX + Duration::from_nanos(1)).is_none());
    }
}
