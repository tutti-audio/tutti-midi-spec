//! [`SessionConfig`]: the timing and data-integrity choices of a Session.

use std::num::{NonZeroU8, NonZeroU16, NonZeroUsize};
use std::time::Duration;
use tutti_units::Unit;

/// The shortest a timer is set: no interval or timeout is zero, so a caller
/// that waits until [`deadline`](crate::Client::deadline) never spins.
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
/// timers give no bound): no timer is zero, so a caller waiting until the deadline never spins, and none is past an hour, so an `Instant` plus a timer never overflows.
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
/// it. M2-124 section 7.2.3 (Retransmit Request Command) suggests about 10 ms, which lets an
/// out-of-order command arrive first.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct RetransmitRequestDelay(Duration);

/// How long a peer is silent before a Ping is sent.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct PingInterval(Duration);

/// How long a peer is silent, its Pings unanswered, before the Session is considered
/// terminated and ended with a Bye whose reason is Timeout (0x04).
///
/// M2-124 section 6.13 (Ping) says that when multiple Pings are not replied to "for an extended
/// amount of time" the Session should be considered terminated, and gives no figure.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct PingTimeout(Duration);

/// The delay between the repeats of an Invitation, Session Reset or Bye (M2-124 section
/// 6.2 recommends 300 ms to 2 s).
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct RepeatInterval(Duration);

/// How long an Invitation, Session Reset or Bye is repeated before the endpoint gives up and
/// ends the Session with a Bye (a repeated Bye is simply no longer repeated).
///
/// M2-124 section 6.2 (Repeated Commands) calls this the Device's "preferred timeout" and gives
/// no figure.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct RepeatTimeout(Duration);

/// How long a Client waits for an Invitation Reply: Accepted after the Host said it was
/// Pending, and how long a Host holds a challenge or a confirmation open.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct PendingTimeout(Duration);

/// The interval past which the Zero Length UMP Data Commands of an idle period stop, each
/// doubling from the [`IdleInterval`].
///
/// M2-124 section 7.2.1 (Declaring Idle Period) leaves how long the Sender keeps declaring the
/// idle period to the Sender, and gives no figure.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct IdleIntervalLimit(Duration);

/// How long a Host waits before answering the first failed authentication; each later failure
/// waits twice as long as the one before.
///
/// M2-124 section 6.7 (Invitation Reply: Authentication Required) suggests starting at 100 ms.
///
/// The length of time is at least 1 millisecond and at most 1 hour; `new` returns `None` for
/// anything else.
#[derive(Clone, Copy, Debug, PartialEq, Unit)]
#[unit(range(what = "within 1 ms..=1 h", valid = |raw| timer_in_range(raw)))]
pub struct AuthFailureDelay(Duration);

/// The number of earlier UMP Data Commands that each new one repeats, for forward error
/// correction (M2-124 section 7.2.2). A lost datagram can then be rebuilt from the next one.
///
/// Pass `None` for [`SessionConfig::fec`] to turn this off.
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

/// How many sent UMP Data Commands are kept so they can be sent again when the peer asks for
/// them (M2-124 section 7.2.3).
///
/// Pass `None` for [`SessionConfig::retransmit`] to turn this off; a request from the peer is
/// then answered with a NAK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RetransmitBuffer(NonZeroUsize);

impl RetransmitBuffer {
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

/// The most times a Retransmit Request is sent for one missing UMP Data Command before it is
/// given up as lost.
///
/// Pass `None` for [`SessionConfig::requests`] to never ask; a gap is then given up at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RetransmitRequestLimit(NonZeroU8);

impl RetransmitRequestLimit {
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

/// The timers and limits of a Session.
///
/// M2-124 gives a value for only a few of them (the first Zero Length UMP Data Command within
/// 300 ms, a repeat delay of 300 ms to 2 s, two forward error correction repeats, a Retransmit
/// Request after a delay of about 10 ms), so there is no `Default`: [`new`](Self::new) takes
/// the settings with no such figure, and a method of each other setting's name changes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionConfig {
    pub(crate) fec: Option<Fec>,
    pub(crate) retransmit: Option<RetransmitBuffer>,
    pub(crate) idle_interval: IdleInterval,
    pub(crate) retransmit_request_delay: RetransmitRequestDelay,
    pub(crate) requests: Option<RetransmitRequestLimit>,
    pub(crate) ping_interval: PingInterval,
    pub(crate) ping_timeout: PingTimeout,
    pub(crate) repeat_interval: RepeatInterval,
    pub(crate) repeat_timeout: RepeatTimeout,
    pub(crate) pending_timeout: PendingTimeout,
    pub(crate) idle_interval_limit: IdleIntervalLimit,
    pub(crate) out_of_order_window: NonZeroU16,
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
    pub(crate) first_delay: AuthFailureDelay,
}

impl AuthThrottle {
    /// Creates a throttle that waits `first_delay` before answering the first failed attempt,
    /// twice that for the second, and so on, and refuses the Invitation after `max_failures`
    /// failed attempts.
    #[must_use]
    pub const fn new(max_failures: NonZeroU8, first_delay: AuthFailureDelay) -> Self {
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
    /// [`RetransmitBuffer`].
    pub(crate) fn retransmit_capacity(&self) -> usize {
        self.retransmit.map_or(0, |buffer| buffer.get().get())
    }

    /// How many times a gap is asked for: 0 without [`RetransmitRequestLimit`].
    pub(crate) fn request_limit(&self) -> u8 {
        self.requests.map_or(0, |requests| requests.get().get())
    }

    /// Creates a configuration from the settings M2-124 gives no figure for, which each
    /// application chooses for its network. Each timer is its own type ([`PingInterval`],
    /// [`PingTimeout`] and the rest), so two cannot be swapped.
    ///
    /// `ping_interval` is how long a peer is silent before a Ping is sent and `ping_timeout`
    /// how long before the Session ends with a Bye. `repeat_timeout` is how long a repeated
    /// command is repeated before the endpoint gives up and ends the Session with a Bye, and
    /// `pending_timeout` how long a Client waits for an Invitation Reply: Accepted after the Host
    /// said it was Pending and how long a Host holds a challenge or a confirmation open.
    /// `idle_interval_limit` is the interval past which the Zero Length UMP Data Commands of an idle
    /// period stop, which each doubles from the idle interval (M2-124 section 7.2.1 leaves the
    /// stop to the Sender). `out_of_order_window` is how many sequence numbers ahead of the expected
    /// one a command may be and still wait for the commands between; past it the gap is given
    /// up at once. `outstanding_pings` is how many Pings may be unanswered before the oldest is
    /// forgotten, so a late Ping Reply to a forgotten one is not matched.
    ///
    /// The other settings start as M2-124 gives them, and each has a method of its name: no
    /// forward error correction ([`fec`](Self::fec)), no retransmit buffer
    /// ([`retransmit`](Self::retransmit)) and no Retransmit Requests
    /// ([`requests`](Self::requests)); the first Zero Length UMP Data Command 300 ms after data,
    /// the most the specification allows ([`idle_interval`](Self::idle_interval)); a missing
    /// sequence number waited for 10 ms ([`retransmit_request_delay`](Self::retransmit_request_delay)); and 300 ms
    /// between the repeats of an Invitation, Session Reset or Bye
    /// ([`repeat_interval`](Self::repeat_interval)).
    #[must_use]
    pub const fn new(
        ping_interval: PingInterval,
        ping_timeout: PingTimeout,
        repeat_timeout: RepeatTimeout,
        pending_timeout: PendingTimeout,
        idle_interval_limit: IdleIntervalLimit,
        out_of_order_window: NonZeroU16,
        outstanding_pings: NonZeroUsize,
    ) -> Self {
        Self {
            fec: None,
            retransmit: None,
            idle_interval: IdleInterval(IDLE_INTERVAL_MAX),
            retransmit_request_delay: RetransmitRequestDelay(Duration::from_millis(10)),
            requests: None,
            ping_interval,
            ping_timeout,
            repeat_interval: RepeatInterval(Duration::from_millis(300)),
            repeat_timeout,
            pending_timeout,
            idle_interval_limit,
            out_of_order_window,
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
    pub const fn retransmit(mut self, retransmit: Option<RetransmitBuffer>) -> Self {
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
    pub const fn retransmit_request_delay(mut self, wait: RetransmitRequestDelay) -> Self {
        self.retransmit_request_delay = wait;
        self
    }

    /// Whether this end asks for missing commands, and how many Retransmit
    /// Requests it sends for one gap before giving it up as lost. The wait
    /// between requests doubles.
    #[must_use]
    pub const fn requests(mut self, requests: Option<RetransmitRequestLimit>) -> Self {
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
    pub const fn ping_timeout(mut self, timeout: PingTimeout) -> Self {
        self.ping_timeout = timeout;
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
    pub const fn repeat_timeout(mut self, timeout: RepeatTimeout) -> Self {
        self.repeat_timeout = timeout;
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
    /// period stop ([`IdleIntervalLimit`]).
    #[must_use]
    pub const fn idle_interval_limit(mut self, interval: IdleIntervalLimit) -> Self {
        self.idle_interval_limit = interval;
        self
    }

    /// How many sequence numbers ahead of the expected one a command may be and
    /// still wait for the commands between; past it the gap is given up at once.
    #[must_use]
    pub const fn out_of_order_window(mut self, window: NonZeroU16) -> Self {
        self.out_of_order_window = window;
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
            PingInterval::new(ms(2000)).unwrap(),
            PingTimeout::new(ms(6000)).unwrap(),
            RepeatTimeout::new(ms(5000)).unwrap(),
            PendingTimeout::new(ms(60_000)).unwrap(),
            IdleIntervalLimit::new(ms(2000)).unwrap(),
            NonZeroU16::new(256).unwrap(),
            NonZeroUsize::new(8).unwrap(),
        )
        .idle_interval(IdleInterval::new(MS(10)).unwrap())
        .repeat_interval(RepeatInterval::new(ms(500)).unwrap())
    }

    /// M2-124 section 7.2.1: the first Zero Length UMP Data Command follows within 300 ms; section
    /// 7.2.3 suggests about 10 ms before a Retransmit Request; section 6.2 recommends 300 ms to
    /// 2 s between the repeats of an Invitation, Session Reset or Bye. A configuration made by
    /// `new` starts at those figures, with every optional repair off.
    /// Spec: m2-124/7.2.1#1
    #[test]
    fn a_new_configuration_starts_at_the_specification_s_figures() {
        let config = SessionConfig::new(
            PingInterval::new(MS(2000)).unwrap(),
            PingTimeout::new(MS(6000)).unwrap(),
            RepeatTimeout::new(MS(5000)).unwrap(),
            PendingTimeout::new(MS(60_000)).unwrap(),
            IdleIntervalLimit::new(MS(2000)).unwrap(),
            NonZeroU16::new(256).unwrap(),
            NonZeroUsize::new(8).unwrap(),
        );
        assert_eq!(config.idle_interval.get(), MS(300));
        assert_eq!(config.retransmit_request_delay.get(), MS(10));
        assert_eq!(config.repeat_interval.get(), MS(300));
        assert_eq!(
            (
                config.fec_repeats(),
                config.retransmit_capacity(),
                config.request_limit()
            ),
            (0, 0, 0)
        );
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
        timer_contract(RetransmitRequestDelay::new, RetransmitRequestDelay::get);
        timer_contract(PingInterval::new, PingInterval::get);
        timer_contract(PingTimeout::new, PingTimeout::get);
        timer_contract(RepeatInterval::new, RepeatInterval::get);
        timer_contract(RepeatTimeout::new, RepeatTimeout::get);
        timer_contract(PendingTimeout::new, PendingTimeout::get);
        timer_contract(IdleIntervalLimit::new, IdleIntervalLimit::get);
        timer_contract(AuthFailureDelay::new, AuthFailureDelay::get);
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
                before.retransmit_request_delay(RetransmitRequestDelay::new(ms(1)).unwrap()),
                |c| c.retransmit_request_delay.get(),
                MS(1),
            ),
            (
                before.ping_interval(PingInterval::new(ms(250)).unwrap()),
                |c| c.ping_interval.get(),
                MS(250),
            ),
            (
                before.ping_timeout(PingTimeout::new(TIMER_MAX).unwrap()),
                |c| c.ping_timeout.get(),
                TIMER_MAX,
            ),
            (
                before.repeat_interval(RepeatInterval::new(ms(300)).unwrap()),
                |c| c.repeat_interval.get(),
                MS(300),
            ),
            (
                before.repeat_timeout(RepeatTimeout::new(ms(7)).unwrap()),
                |c| c.repeat_timeout.get(),
                MS(7),
            ),
            (
                before.pending_timeout(PendingTimeout::new(ms(9)).unwrap()),
                |c| c.pending_timeout.get(),
                MS(9),
            ),
            (
                before.idle_interval_limit(IdleIntervalLimit::new(ms(11)).unwrap()),
                |c| c.idle_interval_limit.get(),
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
            .out_of_order_window(NonZeroU16::new(3).unwrap())
            .outstanding_pings(NonZeroUsize::new(2).unwrap());
        assert_eq!(config.idle_interval.get(), MS(300));
        assert_eq!(config.out_of_order_window.get(), 3);
        assert_eq!(config.outstanding_pings.get(), 2);
    }

    /// Spec: m2-124/6.7#13
    #[test]
    fn an_auth_throttle_doubles_its_first_delay_for_every_failure_and_never_overflows() {
        let throttle = AuthThrottle::new(NonZeroU8::MAX, AuthFailureDelay::new(MS(100)).unwrap());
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
