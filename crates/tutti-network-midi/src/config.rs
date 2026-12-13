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

/// Whether `raw` is a session timer's length: from 1 ms to 1 h.
///
/// The bounds are this crate's, not the specification's (M2-124 section 6.13 and the other
/// timers give no bound): no timer is zero, so no endpoint asks its driver for the clock in a
/// loop, and none is past an hour, so an `Instant` plus a timer never overflows.
const fn timer_in_range(raw: Duration) -> bool {
    raw.as_nanos() >= TIMER_MIN.as_nanos() && raw.as_nanos() <= TIMER_MAX.as_nanos()
}

/// The interval of the Zero Length UMP Data Commands that declare an idle
/// period, from 1 ms to the 300 ms M2-124 section 7.2.1 requires of the
/// first.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(
    what = "within 1 ms..=300 ms",
    valid = |raw| raw.as_nanos() >= TIMER_MIN.as_nanos() && raw.as_nanos() <= IDLE_INTERVAL_MAX.as_nanos()
))]
pub struct IdleInterval(Duration);

/// How long a missing sequence number is waited for before a Retransmit Request asks for
/// it (M2-124 section 7.2.3 suggests about 10 ms).
///
/// A timer of 1 ms to 1 h, a type of its own so that two timers of different roles cannot be
/// swapped.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct ReorderWait(Duration);

/// How long a peer is silent before a Ping is sent.
///
/// A timer of 1 ms to 1 h, a type of its own so that two timers of different roles cannot be
/// swapped.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct PingInterval(Duration);

/// How long a peer is silent before the Session is ended with a Bye for timeout.
///
/// A timer of 1 ms to 1 h, a type of its own so that two timers of different roles cannot be
/// swapped.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct LivenessTimeout(Duration);

/// The delay between the repeats of an Invitation, Session Reset or Bye (M2-124 section
/// 6.2 recommends 300 ms to 2 s).
///
/// A timer of 1 ms to 1 h, a type of its own so that two timers of different roles cannot be
/// swapped.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct RepeatInterval(Duration);

/// How long a repeated command is repeated before the endpoint gives up and ends the
/// Session with a Bye.
///
/// A timer of 1 ms to 1 h, a type of its own so that two timers of different roles cannot be
/// swapped.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct CommandTimeout(Duration);

/// How long a Client waits for an Invitation Reply: Accepted after the Host said it was
/// Pending, and how long a Host holds a challenge or a confirmation open.
///
/// A timer of 1 ms to 1 h, a type of its own so that two timers of different roles cannot be
/// swapped.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct PendingTimeout(Duration);

/// The interval past which the Zero Length UMP Data Commands of an idle period stop,
/// each doubling from the [`IdleInterval`] (M2-124 section 7.2.1 leaves the stop to the
/// Sender).
///
/// A timer of 1 ms to 1 h, a type of its own so that two timers of different roles cannot be
/// swapped.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct IdleStop(Duration);

/// How long a Host waits to answer the first failed authentication; the next waits twice
/// as long, and on (M2-124 section 6.7 suggests starting at 100 ms).
///
/// A timer of 1 ms to 1 h, a type of its own so that two timers of different roles cannot be
/// swapped.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct AuthDelay(Duration);

/// Forward error correction (M2-124 section 7.2.2), an optional mechanism: each
/// new command follows this many earlier ones. A Session without it holds
/// `None` where a `Fec` goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fec(NonZeroU8);

impl Fec {
    /// Each new command follows `repeats` earlier ones.
    #[must_use]
    pub const fn new(repeats: NonZeroU8) -> Self {
        Self(repeats)
    }

    /// How many earlier commands follow each new one.
    #[must_use]
    pub const fn get(self) -> NonZeroU8 {
        self.0
    }
}

/// Serving Retransmit Requests (M2-124 section 7.2.3), an optional mechanism:
/// the last this many sent UMP Data Commands are kept to be sent again. A
/// Session that does not implement it holds `None` where a `Retransmit` goes,
/// and answers a request with a NAK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Retransmit(NonZeroUsize);

impl Retransmit {
    /// Keeps the last `buffer` sent UMP Data Commands.
    #[must_use]
    pub const fn new(buffer: NonZeroUsize) -> Self {
        Self(buffer)
    }

    /// How many sent commands are kept.
    #[must_use]
    pub const fn get(self) -> NonZeroUsize {
        self.0
    }
}

/// Asking for missing commands with Retransmit Requests: a gap is asked for up
/// to this many times. A Session that never asks holds `None` where a
/// `Requests` goes, and gives a gap up as lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Requests(NonZeroU8);

impl Requests {
    /// A gap is asked for up to `limit` times.
    #[must_use]
    pub const fn new(limit: NonZeroU8) -> Self {
        Self(limit)
    }

    /// How many times a gap is asked for.
    #[must_use]
    pub const fn get(self) -> NonZeroU8 {
        self.0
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
    pub(crate) fec: Option<Fec>,
    pub(crate) retransmit: Option<Retransmit>,
    pub(crate) idle_interval: IdleInterval,
    pub(crate) reorder_wait: ReorderWait,
    pub(crate) requests: Option<Requests>,
    pub(crate) ping_interval: PingInterval,
    pub(crate) liveness_timeout: LivenessTimeout,
    pub(crate) repeat_interval: RepeatInterval,
    pub(crate) command_timeout: CommandTimeout,
    pub(crate) pending_timeout: PendingTimeout,
    pub(crate) idle_stop: IdleStop,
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
    pub(crate) first_delay: AuthDelay,
}

impl AuthThrottle {
    /// Ends the Invitation at the `max_failures`th failed authentication, and
    /// answers the first failure after `first_delay`, the next after twice that
    /// and on.
    #[must_use]
    pub const fn new(max_failures: NonZeroU8, first_delay: AuthDelay) -> Self {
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
    /// How many earlier commands follow each new one: 0 without [`Fec`].
    pub(crate) fn fec_repeats(&self) -> u8 {
        self.fec.map_or(0, |fec| fec.get().get())
    }

    /// How many sent commands are kept for Retransmit Requests: 0 without
    /// [`Retransmit`].
    pub(crate) fn retransmit_capacity(&self) -> usize {
        self.retransmit.map_or(0, |buffer| buffer.get().get())
    }

    /// How many times a gap is asked for: 0 without [`Requests`].
    pub(crate) fn request_limit(&self) -> u8 {
        self.requests.map_or(0, |requests| requests.get().get())
    }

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
    /// swapped; each value is also a setter of the same type, which replaces it.
    #[must_use]
    pub const fn new(
        fec: Option<Fec>,
        retransmit: Option<Retransmit>,
        requests: Option<Requests>,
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
            reorder_wait,
            requests,
            ping_interval,
            liveness_timeout,
            repeat_interval,
            command_timeout,
            pending_timeout,
            idle_stop,
            reorder_window,
            outstanding_pings,
        }
    }

    /// Whether, and how far, each new UMP Data Command carries earlier ones
    /// again (forward error correction, M2-124 section 7.2.2). Two repeats
    /// is the recommended figure.
    #[must_use]
    pub const fn fec(mut self, fec: Option<Fec>) -> Self {
        self.fec = fec;
        self
    }

    /// Whether this end answers Retransmit Requests, and how many sent UMP
    /// Data Commands it keeps to do so.
    #[must_use]
    pub const fn retransmit(mut self, retransmit: Option<Retransmit>) -> Self {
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
    pub const fn reorder_wait(mut self, wait: ReorderWait) -> Self {
        self.reorder_wait = wait;
        self
    }

    /// Whether this end asks for missing commands, and how many Retransmit
    /// Requests it sends for one gap before giving it up as lost. The wait
    /// between requests doubles.
    #[must_use]
    pub const fn requests(mut self, requests: Option<Requests>) -> Self {
        self.requests = requests;
        self
    }

    /// How long a peer is silent before a Ping is sent.
    #[must_use]
    pub const fn ping_interval(mut self, interval: PingInterval) -> Self {
        self.ping_interval = interval;
        self
    }

    /// How long a peer is silent before the Session is ended with a Bye for
    /// timeout.
    #[must_use]
    pub const fn liveness_timeout(mut self, timeout: LivenessTimeout) -> Self {
        self.liveness_timeout = timeout;
        self
    }

    /// The delay between the repeats of an Invitation, Session Reset or Bye.
    /// M2-124 section 6.2 says "A delay between 300ms and 2 seconds is
    /// recommended".
    #[must_use]
    pub const fn repeat_interval(mut self, interval: RepeatInterval) -> Self {
        self.repeat_interval = interval;
        self
    }

    /// How long a repeated command is repeated before the endpoint gives up
    /// and ends the Session with a Bye.
    #[must_use]
    pub const fn command_timeout(mut self, timeout: CommandTimeout) -> Self {
        self.command_timeout = timeout;
        self
    }

    /// How long a Client waits for an Invitation Reply: Accepted after the
    /// Host said it was Pending (a user may be deciding), and how long a Host
    /// holds a challenge or a confirmation open.
    #[must_use]
    pub const fn pending_timeout(mut self, timeout: PendingTimeout) -> Self {
        self.pending_timeout = timeout;
        self
    }

    /// The interval past which the Zero Length UMP Data Commands of an idle
    /// period stop ([`IdleStop`]).
    #[must_use]
    pub const fn idle_stop(mut self, interval: IdleStop) -> Self {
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
    use tutti_ump::Instant;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn config() -> SessionConfig {
        let ms = |n| MS(n);
        SessionConfig::new(
            None,
            None,
            None,
            IdleInterval::new(MS(10)).unwrap(),
            ReorderWait::new(ms(10)).unwrap(),
            PingInterval::new(ms(2000)).unwrap(),
            LivenessTimeout::new(ms(6000)).unwrap(),
            RepeatInterval::new(ms(500)).unwrap(),
            CommandTimeout::new(ms(5000)).unwrap(),
            PendingTimeout::new(ms(60_000)).unwrap(),
            IdleStop::new(ms(2000)).unwrap(),
            NonZeroU16::new(256).unwrap(),
            NonZeroUsize::new(8).unwrap(),
        )
    }

    fn timer_contract<T>(new: fn(Duration) -> Option<T>, get: fn(T) -> Duration)
    where
        T: Copy + core::fmt::Debug + PartialEq + Into<Duration> + TryFrom<Duration>,
        <T as TryFrom<Duration>>::Error: core::fmt::Debug + core::fmt::Display,
    {
        check_range_contract(&RangeContract {
            new,
            get,
            valid: &[MS(1), MS(250), TIMER_MAX],
            invalid: &[
                Duration::ZERO,
                MS(1) - Duration::from_nanos(1),
                TIMER_MAX + Duration::from_nanos(1),
                Duration::MAX,
            ],
        });
    }

    #[test]
    fn every_timer_role_takes_one_millisecond_to_one_hour_and_refuses_the_rest() {
        timer_contract(ReorderWait::new, ReorderWait::get);
        timer_contract(PingInterval::new, PingInterval::get);
        timer_contract(LivenessTimeout::new, LivenessTimeout::get);
        timer_contract(RepeatInterval::new, RepeatInterval::get);
        timer_contract(CommandTimeout::new, CommandTimeout::get);
        timer_contract(PendingTimeout::new, PendingTimeout::get);
        timer_contract(IdleStop::new, IdleStop::get);
        timer_contract(AuthDelay::new, AuthDelay::get);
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
            let config = config().repeat_interval(RepeatInterval::new(value).unwrap());
            assert_eq!(config.repeat_interval.get(), value);
        }
    }

    /// Each setter replaces its own field and no other.
    #[test]
    fn each_setter_replaces_its_own_field_alone() {
        let before = config();
        let ms = |n| MS(n);
        let cases: [(SessionConfig, fn(&SessionConfig) -> Duration, Duration); 7] = [
            (
                before.reorder_wait(ReorderWait::new(ms(1)).unwrap()),
                |c| c.reorder_wait.get(),
                MS(1),
            ),
            (
                before.ping_interval(PingInterval::new(ms(250)).unwrap()),
                |c| c.ping_interval.get(),
                MS(250),
            ),
            (
                before.liveness_timeout(LivenessTimeout::new(TIMER_MAX).unwrap()),
                |c| c.liveness_timeout.get(),
                TIMER_MAX,
            ),
            (
                before.repeat_interval(RepeatInterval::new(ms(300)).unwrap()),
                |c| c.repeat_interval.get(),
                MS(300),
            ),
            (
                before.command_timeout(CommandTimeout::new(ms(7)).unwrap()),
                |c| c.command_timeout.get(),
                MS(7),
            ),
            (
                before.pending_timeout(PendingTimeout::new(ms(9)).unwrap()),
                |c| c.pending_timeout.get(),
                MS(9),
            ),
            (
                before.idle_stop(IdleStop::new(ms(11)).unwrap()),
                |c| c.idle_stop.get(),
                MS(11),
            ),
        ];
        for (index, (after, read, want)) in cases.iter().enumerate() {
            assert_eq!(read(after), *want, "case {index}");
            // The six other timers are what they were.
            let others: Vec<Duration> = cases
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != index)
                .map(|(_, (_, read, _))| read(after))
                .collect();
            let originals: Vec<Duration> = cases
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != index)
                .map(|(_, (_, read, _))| read(&before))
                .collect();
            assert_eq!(others, originals, "case {index}");
        }
        let config = before
            .idle_interval(IdleInterval::new(MS(300)).unwrap())
            .reorder_window(NonZeroU16::new(3).unwrap())
            .outstanding_pings(NonZeroUsize::new(2).unwrap());
        assert_eq!(config.idle_interval.get(), MS(300));
        assert_eq!(config.reorder_window.get(), 3);
        assert_eq!(config.outstanding_pings.get(), 2);
    }

    /// Spec: m2-124/6.7#13
    #[test]
    fn an_auth_throttle_doubles_its_first_delay_for_every_failure_and_never_overflows() {
        let throttle = AuthThrottle::new(NonZeroU8::MAX, AuthDelay::new(MS(100)).unwrap());
        assert_eq!(throttle.delay(1), MS(100));
        assert_eq!(throttle.delay(2), MS(200));
        assert_eq!(throttle.delay(5), MS(1600));
        assert_eq!(throttle.delay(u8::MAX), TIMER_MAX);
    }

    #[test]
    fn no_timer_is_past_an_hour_so_no_instant_overflows() {
        let century = Duration::from_secs(100 * 365 * 24 * 3600);
        let now = Instant::from_micros(0) + century;
        assert!(now.checked_add(TIMER_MAX).is_some());
        assert!(PingInterval::new(TIMER_MAX + Duration::from_nanos(1)).is_none());
    }
}
