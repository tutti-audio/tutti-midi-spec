//! [`SessionConfig`]: the timing and data-integrity choices of a Session.

use core::num::{NonZeroU16, NonZeroUsize};

use crate::config::{
    IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatDelay, RepeatTimeout,
    RetransmitRequestDelay,
};
use crate::ump_data::{Fec, IdleInterval, RetransmitBuffer, RetransmitRequestLimit};

/// The timers and limits of a Session.
///
/// M2-124 gives a value for only a few of them (the first Zero Length UMP Data Command within
/// 300 ms, a repeat delay of 300 ms to 2 s, two forward error correction repeats, a Retransmit
/// Request after a delay of about 10 ms), so there is no `Default`: [`new`](Self::new) takes
/// the settings with no such figure, and a method of each other setting's name changes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SessionConfig {
    pub(crate) fec: Option<Fec>,
    pub(crate) retransmit_buffer: Option<RetransmitBuffer>,
    pub(crate) idle_interval: IdleInterval,
    pub(crate) retransmit_request_delay: RetransmitRequestDelay,
    pub(crate) retransmit_request_limit: Option<RetransmitRequestLimit>,
    pub(crate) ping_interval: PingInterval,
    pub(crate) ping_timeout: PingTimeout,
    pub(crate) repeat_delay: RepeatDelay,
    pub(crate) repeat_timeout: RepeatTimeout,
    pub(crate) pending_timeout: PendingTimeout,
    pub(crate) idle_interval_limit: IdleIntervalLimit,
    pub(crate) out_of_order_window: NonZeroU16,
    pub(crate) outstanding_pings: NonZeroUsize,
}

impl SessionConfig {
    /// How many earlier commands follow each new one: 0 without [`Fec`].
    pub(crate) fn fec_repeats(&self) -> u8 {
        self.fec.map_or(0, |fec| fec.get())
    }

    /// How many sent commands are kept for Retransmit Requests: 0 without
    /// [`RetransmitBuffer`].
    pub(crate) fn retransmit_capacity(&self) -> usize {
        self.retransmit_buffer.map_or(0, |buffer| buffer.get())
    }

    /// How many times a gap is asked for: 0 without [`RetransmitRequestLimit`].
    pub(crate) fn request_limit(&self) -> u8 {
        self.retransmit_request_limit.map_or(0, |limit| limit.get())
    }

    /// Creates a configuration from the settings M2-124 gives no figure for, which each
    /// application chooses for its network. Each timer is its own type ([`PingInterval`],
    /// [`PingTimeout`] and the rest), so two cannot be swapped.
    ///
    /// `ping_interval` is how long a peer is silent before a Ping is sent and `ping_timeout`
    /// how long before the Session ends with a Bye. `repeat_timeout` is how long a repeated
    /// command is repeated before the endpoint gives up and ends the Session with a Bye, and
    /// `pending_timeout` how long a Client waits for an Invitation Reply: Accepted after the Host
    /// said it was Pending and how long a Host holds an Invitation Reply: Authentication Required or an Invitation Reply: Pending open.
    /// `idle_interval_limit` is the interval past which the Zero Length UMP Data Commands of an idle
    /// period stop, which each doubles from the idle interval (M2-124 section 7.2.1 leaves the
    /// stop to the Sender). `out_of_order_window` is how many sequence numbers ahead of the expected
    /// one a command may be and still wait for the commands between; past it the gap is given
    /// up at once. `outstanding_pings` is how many Pings may be unanswered before the oldest is
    /// forgotten, so a late Ping Reply to a forgotten one is not matched.
    ///
    /// The other settings start as M2-124 gives them, and each has a method of its name: no
    /// forward error correction ([`fec`](Self::fec)), no retransmit buffer
    /// ([`retransmit_buffer`](Self::retransmit_buffer)) and no Retransmit Requests
    /// ([`retransmit_request_limit`](Self::retransmit_request_limit)); the first Zero Length UMP Data Command 300 ms after data,
    /// the most the specification allows ([`idle_interval`](Self::idle_interval)); a missing
    /// sequence number waited for 10 ms ([`retransmit_request_delay`](Self::retransmit_request_delay)); and 300 ms
    /// between the repeats of an Invitation, Session Reset or Bye
    /// ([`repeat_delay`](Self::repeat_delay)).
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
            retransmit_buffer: None,
            idle_interval: IdleInterval::MAX,
            retransmit_request_delay: RetransmitRequestDelay::EXAMPLE,
            retransmit_request_limit: None,
            ping_interval,
            ping_timeout,
            repeat_delay: RepeatDelay::MIN_RECOMMENDED,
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
    pub const fn retransmit_buffer(mut self, buffer: Option<RetransmitBuffer>) -> Self {
        self.retransmit_buffer = buffer;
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
    pub const fn retransmit_request_limit(mut self, limit: Option<RetransmitRequestLimit>) -> Self {
        self.retransmit_request_limit = limit;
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
    pub const fn repeat_delay(mut self, interval: RepeatDelay) -> Self {
        self.repeat_delay = interval;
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
    /// holds an Invitation Reply: Authentication Required or an Invitation Reply: Pending open.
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
    use core::time::Duration;

    use super::*;
    use crate::config::TIMER_MAX;

    const MILLIS: fn(u64) -> Duration = Duration::from_millis;

    fn config() -> SessionConfig {
        let millis = |n| MILLIS(n);
        SessionConfig::new(
            PingInterval::new(millis(2000)).unwrap(),
            PingTimeout::new(millis(6000)).unwrap(),
            RepeatTimeout::new(millis(5000)).unwrap(),
            PendingTimeout::new(millis(60_000)).unwrap(),
            IdleIntervalLimit::new(millis(2000)).unwrap(),
            NonZeroU16::new(256).unwrap(),
            NonZeroUsize::new(8).unwrap(),
        )
        .idle_interval(IdleInterval::new(MILLIS(10)).unwrap())
        .repeat_delay(RepeatDelay::new(millis(500)).unwrap())
    }

    /// M2-124 section 7.2.1: the first Zero Length UMP Data Command follows within 300 ms; section
    /// 7.2.3 suggests about 10 ms before a Retransmit Request; section 6.2 recommends 300 ms to
    /// 2 s between the repeats of an Invitation, Session Reset or Bye. A configuration made by
    /// `new` starts at those figures, with every optional repair off.
    /// Spec: m2-124/7.2.1#1
    #[test]
    fn a_new_configuration_starts_at_the_specification_s_figures() {
        let config = SessionConfig::new(
            PingInterval::new(MILLIS(2000)).unwrap(),
            PingTimeout::new(MILLIS(6000)).unwrap(),
            RepeatTimeout::new(MILLIS(5000)).unwrap(),
            PendingTimeout::new(MILLIS(60_000)).unwrap(),
            IdleIntervalLimit::new(MILLIS(2000)).unwrap(),
            NonZeroU16::new(256).unwrap(),
            NonZeroUsize::new(8).unwrap(),
        );
        assert_eq!(config.idle_interval.get(), MILLIS(300));
        assert_eq!(config.retransmit_request_delay.get(), MILLIS(10));
        assert_eq!(config.repeat_delay.get(), MILLIS(300));
        assert_eq!(
            (
                config.fec_repeats(),
                config.retransmit_capacity(),
                config.request_limit()
            ),
            (0, 0, 0)
        );
    }

    #[test]
    fn a_repeat_interval_outside_the_recommended_300_ms_to_2_s_is_accepted_and_kept() {
        for value in [MILLIS(100), Duration::from_secs(5)] {
            let config = config().repeat_delay(RepeatDelay::new(value).unwrap());
            assert_eq!(config.repeat_delay.get(), value);
        }
    }

    /// Each setter replaces its own field and no other.
    #[test]
    fn each_setter_replaces_its_own_field_alone() {
        let before = config();
        let millis = |n| MILLIS(n);
        let cases: [(SessionConfig, fn(&SessionConfig) -> Duration, Duration); 7] = [
            (
                before.retransmit_request_delay(RetransmitRequestDelay::new(millis(1)).unwrap()),
                |c| c.retransmit_request_delay.get(),
                MILLIS(1),
            ),
            (
                before.ping_interval(PingInterval::new(millis(250)).unwrap()),
                |c| c.ping_interval.get(),
                MILLIS(250),
            ),
            (
                before.ping_timeout(PingTimeout::new(TIMER_MAX).unwrap()),
                |c| c.ping_timeout.get(),
                TIMER_MAX,
            ),
            (
                before.repeat_delay(RepeatDelay::new(millis(300)).unwrap()),
                |c| c.repeat_delay.get(),
                MILLIS(300),
            ),
            (
                before.repeat_timeout(RepeatTimeout::new(millis(7)).unwrap()),
                |c| c.repeat_timeout.get(),
                MILLIS(7),
            ),
            (
                before.pending_timeout(PendingTimeout::new(millis(9)).unwrap()),
                |c| c.pending_timeout.get(),
                MILLIS(9),
            ),
            (
                before.idle_interval_limit(IdleIntervalLimit::new(millis(11)).unwrap()),
                |c| c.idle_interval_limit.get(),
                MILLIS(11),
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
            .idle_interval(IdleInterval::new(MILLIS(300)).unwrap())
            .out_of_order_window(NonZeroU16::new(3).unwrap())
            .outstanding_pings(NonZeroUsize::new(2).unwrap());
        assert_eq!(config.idle_interval.get(), MILLIS(300));
        assert_eq!(config.out_of_order_window.get(), 3);
        assert_eq!(config.outstanding_pings.get(), 2);
    }
}
