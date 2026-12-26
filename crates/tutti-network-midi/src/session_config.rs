//! [`SessionConfig`]: the waits and recovery choices of a connection.

use core::num::{NonZeroU16, NonZeroUsize};
use core::time::Duration;

use crate::config::{
    IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatDelay, RepeatTimeout,
    RetransmitRequestDelay,
};
use crate::ump_data::{Fec, IdleInterval, RetransmitBuffer, RetransmitRequestLimit};

/// The waits and limits of a connection, which M2-124 calls a *Session*.
///
/// M2-124 gives a number for only a few of them: the first empty packet within 300 ms, a repeat
/// delay of 300 ms to 2 s, two copies for error recovery, and about 10 ms before asking for a lost
/// packet. [`default`](Self::default) takes M2-124's figure where it has one and this crate's
/// choice where it has none, and a method of each setting's name changes it.
/// [`new`](Self::new) takes the settings with no number instead.
///
/// # Examples
///
/// ```
/// use std::num::{NonZeroU16, NonZeroUsize};
/// use std::time::Duration;
/// use tutti_network_midi::SessionConfig;
/// use tutti_network_midi::config::{
///     IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout,
/// };
/// use tutti_network_midi::ump_data::Fec;
///
/// let ms = Duration::from_millis;
/// let config = SessionConfig::new(
///     PingInterval::new(ms(2_000)).unwrap(),
///     PingTimeout::new(ms(6_000)).unwrap(),
///     RepeatTimeout::new(ms(5_000)).unwrap(),
///     PendingTimeout::new(ms(60_000)).unwrap(),
///     IdleIntervalLimit::new(ms(2_000)).unwrap(),
///     NonZeroU16::new(256).unwrap(),
///     NonZeroUsize::new(8).unwrap(),
/// )
/// .fec(Some(Fec::new(2).unwrap()));
/// ```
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

/// A configuration for a local network.
///
/// | Setting | Default | Where the figure is from |
/// |---|---|---|
/// | [`ping_interval`](SessionConfig::ping_interval) | 2 s | this crate's choice (section 6.13 gives none) |
/// | [`ping_timeout`](SessionConfig::ping_timeout) | 6 s | this crate's choice (section 6.13 gives none) |
/// | [`repeat_delay`](SessionConfig::repeat_delay) | 300 ms | the low end of the delays section 6.2 recommends |
/// | [`repeat_timeout`](SessionConfig::repeat_timeout) | 5 s | this crate's choice (section 6.2 gives none) |
/// | [`pending_timeout`](SessionConfig::pending_timeout) | 60 s | this crate's choice (section 6.4 gives none) |
/// | [`idle_interval`](SessionConfig::idle_interval) | 300 ms | the most section 7.2.1 allows |
/// | [`idle_interval_limit`](SessionConfig::idle_interval_limit) | 2 s | this crate's choice (section 7.2.1 leaves it to the Sender) |
/// | [`retransmit_request_delay`](SessionConfig::retransmit_request_delay) | 10 ms | the example of section 7.2.3 |
/// | [`out_of_order_window`](SessionConfig::out_of_order_window) | 256 | this crate's choice (section 7.2.3 gives none) |
/// | [`outstanding_pings`](SessionConfig::outstanding_pings) | 8 | this crate's choice (section 6.13 gives none) |
/// | [`fec`](SessionConfig::fec) | off | this crate's choice (section 7.2.2 recommends two copies when on) |
/// | [`retransmit_buffer`](SessionConfig::retransmit_buffer) | off | this crate's choice |
/// | [`retransmit_request_limit`](SessionConfig::retransmit_request_limit) | off | this crate's choice |
///
/// # Examples
///
/// ```
/// use tutti_network_midi::SessionConfig;
/// use tutti_network_midi::ump_data::Fec;
///
/// let config = SessionConfig::default().fec(Some(Fec::new(2).unwrap()));
/// assert_ne!(config, SessionConfig::default());
/// ```
impl Default for SessionConfig {
    fn default() -> Self {
        const SECOND: Duration = Duration::from_secs(1);
        Self::new(
            PingInterval::new(2 * SECOND).expect("within 1 ms..=1 h"),
            PingTimeout::new(6 * SECOND).expect("within 1 ms..=1 h"),
            RepeatTimeout::new(5 * SECOND).expect("within 1 ms..=1 h"),
            PendingTimeout::new(60 * SECOND).expect("within 1 ms..=1 h"),
            IdleIntervalLimit::new(2 * SECOND).expect("within 1 ms..=1 h"),
            const { NonZeroU16::new(256).unwrap() },
            const { NonZeroUsize::new(8).unwrap() },
        )
    }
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

    /// Creates a configuration from the settings M2-124 gives no number for.
    ///
    /// Pick them for your network:
    ///
    /// - `ping_interval`: how long the other side may be silent before a Ping is sent.
    /// - `ping_timeout`: how long before the connection ends with a Bye.
    /// - `repeat_timeout`: how long an unanswered command is repeated before giving up.
    /// - `pending_timeout`: how long a pending invitation or login stays open.
    /// - `idle_interval_limit`: when to stop announcing silence (M2-124 section 7.2.1).
    /// - `out_of_order_window`: how many sequence numbers ahead of the expected one a packet may be
    ///   and still wait for those between. Past it the gap is given up at once.
    /// - `outstanding_pings`: how many Pings may be unanswered before the oldest is forgotten, so a
    ///   late reply to it is not matched.
    ///
    /// The other settings start as M2-124 gives them, and each has a method of its name. There are
    /// no error-recovery copies ([`fec`](Self::fec)), no stored packets
    /// ([`retransmit_buffer`](Self::retransmit_buffer)) and no requests for lost packets
    /// ([`retransmit_request_limit`](Self::retransmit_request_limit)).
    ///
    /// The first empty packet follows 300 ms after data ([`idle_interval`](Self::idle_interval)). A
    /// missing packet is waited for 10 ms
    /// ([`retransmit_request_delay`](Self::retransmit_request_delay)), and repeats are 300 ms apart
    /// ([`repeat_delay`](Self::repeat_delay)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// ```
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

    /// Sets how many earlier packets each new one carries again, for error recovery.
    ///
    /// This is *forward error correction* (M2-124 section 7.2.2): a lost UDP packet can be rebuilt
    /// from the next. Two copies is the recommended number. `None` turns it off.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// use tutti_network_midi::ump_data::Fec;
    ///
    /// assert_ne!(config.fec(Some(Fec::new(2).unwrap())), config);
    /// ```
    #[must_use]
    pub const fn fec(mut self, fec: Option<Fec>) -> Self {
        self.fec = fec;
        self
    }

    /// Sets how many sent packets are kept, to send again when asked. `None` keeps none, so a
    /// request is refused.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// use tutti_network_midi::ump_data::RetransmitBuffer;
    ///
    /// assert_ne!(config.retransmit_buffer(Some(RetransmitBuffer::new(64).unwrap())), config);
    /// ```
    #[must_use]
    pub const fn retransmit_buffer(mut self, buffer: Option<RetransmitBuffer>) -> Self {
        self.retransmit_buffer = buffer;
        self
    }

    /// Sets how long after data the first empty packet follows, and the gap of the next few.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// use tutti_network_midi::ump_data::IdleInterval;
    ///
    /// assert_eq!(config.idle_interval(IdleInterval::MAX), config);
    /// ```
    #[must_use]
    pub const fn idle_interval(mut self, interval: IdleInterval) -> Self {
        self.idle_interval = interval;
        self
    }

    /// Sets how long a missing packet is waited for before asking for it again.
    ///
    /// The wait lets a packet that only came late arrive. The specification suggests 10 ms.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// use tutti_network_midi::config::RetransmitRequestDelay;
    ///
    /// assert_eq!(config.retransmit_request_delay(RetransmitRequestDelay::EXAMPLE), config);
    /// ```
    #[must_use]
    pub const fn retransmit_request_delay(mut self, wait: RetransmitRequestDelay) -> Self {
        self.retransmit_request_delay = wait;
        self
    }

    /// Sets how many times this end asks for a lost packet before giving it up. `None` never asks.
    ///
    /// The wait between requests doubles each time.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// use tutti_network_midi::ump_data::RetransmitRequestLimit;
    ///
    /// assert_ne!(config.retransmit_request_limit(RetransmitRequestLimit::new(5)), config);
    /// ```
    #[must_use]
    pub const fn retransmit_request_limit(mut self, limit: Option<RetransmitRequestLimit>) -> Self {
        self.retransmit_request_limit = limit;
        self
    }

    /// Sets how long the other side may be silent before a Ping is sent.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// use tutti_network_midi::config::PingInterval;
    ///
    /// assert_ne!(config.ping_interval(PingInterval::new(ms(1000)).unwrap()), config);
    /// ```
    #[must_use]
    pub const fn ping_interval(mut self, interval: PingInterval) -> Self {
        self.ping_interval = interval;
        self
    }

    /// Sets how long the other side may be silent before the connection ends with a Timeout Bye.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// use tutti_network_midi::config::PingTimeout;
    ///
    /// assert_ne!(config.ping_timeout(PingTimeout::new(ms(9000)).unwrap()), config);
    /// ```
    #[must_use]
    pub const fn ping_timeout(mut self, timeout: PingTimeout) -> Self {
        self.ping_timeout = timeout;
        self
    }

    /// Sets the gap between repeats of an Invitation, Session Reset or Bye.
    ///
    /// M2-124 section 6.2 says "A delay between 300ms and 2 seconds is recommended".
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// use tutti_network_midi::config::RepeatDelay;
    ///
    /// assert_eq!(config.repeat_delay(RepeatDelay::MIN_RECOMMENDED), config);
    /// ```
    #[must_use]
    pub const fn repeat_delay(mut self, interval: RepeatDelay) -> Self {
        self.repeat_delay = interval;
        self
    }

    /// Sets how long an unanswered command is repeated before the connection ends.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// use tutti_network_midi::config::RepeatTimeout;
    ///
    /// assert_ne!(config.repeat_timeout(RepeatTimeout::new(ms(1000)).unwrap()), config);
    /// ```
    #[must_use]
    pub const fn repeat_timeout(mut self, timeout: RepeatTimeout) -> Self {
        self.repeat_timeout = timeout;
        self
    }

    /// Sets how long a pending invitation or login stays open.
    ///
    /// A Client waits this long after the Host answered "pending", as a person may be deciding.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// use tutti_network_midi::config::PendingTimeout;
    ///
    /// assert_ne!(config.pending_timeout(PendingTimeout::new(ms(1000)).unwrap()), config);
    /// ```
    #[must_use]
    pub const fn pending_timeout(mut self, timeout: PendingTimeout) -> Self {
        self.pending_timeout = timeout;
        self
    }

    /// Sets when to stop announcing silence ([`IdleIntervalLimit`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// use tutti_network_midi::config::IdleIntervalLimit;
    ///
    /// assert_ne!(config.idle_interval_limit(IdleIntervalLimit::new(ms(4000)).unwrap()), config);
    /// ```
    #[must_use]
    pub const fn idle_interval_limit(mut self, interval: IdleIntervalLimit) -> Self {
        self.idle_interval_limit = interval;
        self
    }

    /// Sets how many sequence numbers ahead of the expected one a packet may be and still wait.
    ///
    /// Past it the gap is given up at once.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// assert_ne!(config.out_of_order_window(NonZeroU16::new(8).unwrap()), config);
    /// ```
    #[must_use]
    pub const fn out_of_order_window(mut self, window: NonZeroU16) -> Self {
        self.out_of_order_window = window;
        self
    }

    /// Sets how many Pings may be unanswered before the oldest is forgotten.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::num::{NonZeroU16, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_network_midi::SessionConfig;
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(tutti_network_midi::config::PingInterval::new(ms(2000)).unwrap(), tutti_network_midi::config::PingTimeout::new(ms(6000)).unwrap(), tutti_network_midi::config::RepeatTimeout::new(ms(5000)).unwrap(), tutti_network_midi::config::PendingTimeout::new(ms(60_000)).unwrap(), tutti_network_midi::config::IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// assert_ne!(config.outstanding_pings(NonZeroUsize::new(2).unwrap()), config);
    /// ```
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

    /// M2-124 gives the idle interval (section 7.2.1), the repeat delay (section 6.2) and the
    /// Retransmit Request delay (section 7.2.3); the rest are this crate's choices.
    /// Spec: m2-124/7.2.1#1
    #[test]
    fn the_default_configuration_has_the_documented_figures() {
        let config = SessionConfig::default();
        assert_eq!(
            [
                config.ping_interval.get(),
                config.ping_timeout.get(),
                config.repeat_delay.get(),
                config.repeat_timeout.get(),
                config.pending_timeout.get(),
                config.idle_interval.get(),
                config.idle_interval_limit.get(),
                config.retransmit_request_delay.get(),
            ],
            [2_000, 6_000, 300, 5_000, 60_000, 300, 2_000, 10].map(MILLIS)
        );
        assert_eq!(config.out_of_order_window.get(), 256);
        assert_eq!(config.outstanding_pings.get(), 8);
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
