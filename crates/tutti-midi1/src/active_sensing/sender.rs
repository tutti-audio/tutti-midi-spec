//! The sending side of Active Sensing: a sign of life when nothing else goes out.

use core::time::Duration;

use crate::Instant;
use crate::system::{Message, RealTime};

/// The longest a sender stays quiet: 270 ms, inside the 300 ms a receiver waits for
/// (MIDI 1.0 p. 32).
pub const INTERVAL: Duration = Duration::from_millis(270);

/// Sends Active Sensing on an output that has nothing else to say.
///
/// Call [`sent`](Self::sent) for everything else that goes out, and
/// [`on_timeout`](Self::on_timeout) when [`deadline`](Self::deadline) is reached.
///
/// # Examples
///
/// ```
/// use tutti_midi1::Instant;
/// use tutti_midi1::active_sensing::Sender;
///
/// let start = Instant::from_micros(0);
/// let mut sensing = Sender::new(start);
/// // The first goes at once.
/// assert!(sensing.on_timeout(start).is_some());
/// sensing.sent(Instant::from_micros(100_000));
/// assert_eq!(sensing.deadline(), Instant::from_micros(370_000));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sender {
    deadline: Instant,
}

impl Sender {
    /// Creates the sender of an output that becomes active at `now`.
    ///
    /// See [`Sender`] for an example.
    #[must_use]
    pub const fn new(now: Instant) -> Self {
        Self { deadline: now }
    }

    /// Says that something else was sent at `now`, which counts as a sign of life.
    ///
    /// See [`Sender`] for an example.
    pub fn sent(&mut self, now: Instant) {
        self.deadline = after(now);
    }

    /// Returns when to send Active Sensing if nothing else has been sent by then.
    ///
    /// See [`Sender`] for an example.
    #[must_use]
    pub const fn deadline(&self) -> Instant {
        self.deadline
    }

    /// Returns the Active Sensing message if `now` has reached the deadline.
    ///
    /// See [`Sender`] for an example.
    #[must_use = "the message is to be sent"]
    pub fn on_timeout(&mut self, now: Instant) -> Option<Message> {
        (now >= self.deadline).then(|| {
            self.deadline = after(now);
            Message::RealTime(RealTime::ActiveSensing)
        })
    }
}

fn after(now: Instant) -> Instant {
    now.checked_add(INTERVAL)
        .unwrap_or(Instant::from_micros(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MIDI 1.0 p. 32: FE goes out when nothing else does, at most 300 ms apart and preferably
    /// within 270 ms.
    ///
    /// Spec: m1/tx/active-sensing
    #[test]
    fn a_quiet_sender_speaks_within_270_ms_and_a_busy_one_not_at_all() {
        let at = |ms: u64| Instant::from_micros(ms * 1_000);
        let fe = Some(Message::RealTime(RealTime::ActiveSensing));
        let mut sensing = Sender::new(at(10));
        assert_eq!(sensing.on_timeout(at(10)), fe);
        assert_eq!(sensing.deadline(), at(280));
        assert_eq!(sensing.on_timeout(at(279)), None);
        assert_eq!(sensing.on_timeout(at(280)), fe);
        sensing.sent(at(400));
        assert_eq!(sensing.on_timeout(at(550)), None);
        assert_eq!(sensing.deadline(), at(670));
    }
}
