//! The receiving side of JR Timestamps.

use core::time::Duration;

use tutti_midi1::Instant;

use super::TICK_MICROS;
use crate::utility::{Jr, Timestamp, Utility};
use crate::{Message, Ump};

/// How many JR Clocks the delay is measured over.
const WINDOW: usize = 16;

/// Gives each received message the instant to play it at, from the sender's JR Clocks and
/// Timestamps.
///
/// Each JR Clock says how long it was on the way, as far as two unrelated clocks can tell.
/// Over the last 16 of them, the shortest places the sender's clock and the difference to the
/// longest is the delay that hides the jitter, no more than the limit you give. The interval
/// between clocks is not used.
///
/// Before the first JR Clock, and before the first Timestamp, a message is played as it
/// arrives. Messages are never put out of the order they came in. It allocates nothing.
///
/// A translator to MIDI 1.0 sends each translated message at the instant given for the packet
/// it came from (M2-104 section 4.1.1).
///
/// # Examples
///
/// See the [`jitter_reduction`](crate::jitter_reduction#examples) module docs.
#[derive(Clone, Copy, Debug)]
pub struct Receiver {
    limit: Duration,
    /// Arrival less sender time, in microseconds.
    offsets: [i64; WINDOW],
    offset_count: usize,
    next_offset: usize,
    /// The sender's tick and arrival of the latest JR Clock.
    clock: Option<(u64, Instant)>,
    /// The sender's tick of the latest JR Timestamp.
    stamp: Option<u64>,
    last: Instant,
}

impl Receiver {
    /// Creates a receiver that delays by at most `limit`.
    ///
    /// See [`Receiver`] for an example.
    #[must_use]
    pub const fn new(limit: Duration) -> Self {
        Self {
            limit,
            offsets: [0; WINDOW],
            offset_count: 0,
            next_offset: 0,
            clock: None,
            stamp: None,
            last: Instant::from_micros(0),
        }
    }

    /// Returns the delay in use: the unevenness of the recent JR Clocks, within the limit.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::time::Duration;
    ///
    /// let receiver = tutti_ump::jitter_reduction::Receiver::new(Duration::from_millis(5));
    /// assert_eq!(receiver.delay(), Duration::ZERO);
    /// ```
    #[must_use]
    pub fn delay(&self) -> Duration {
        let offset_count = &self.offsets[..self.offset_count];
        let spread = match (offset_count.iter().min(), offset_count.iter().max()) {
            (Some(&least), Some(&most)) => most.abs_diff(least),
            _ => 0,
        };
        Duration::from_micros(spread).min(self.limit)
    }

    /// Takes a packet that arrived at `arrival`. A JR Clock or Timestamp is read and gives
    /// `None`; any other packet comes back with the instant to play it, never before
    /// `arrival`.
    ///
    /// # Examples
    ///
    /// See the [`jitter_reduction`](crate::jitter_reduction#examples) module docs.
    pub fn push(&mut self, message: Ump, arrival: Instant) -> Option<(Instant, Ump)> {
        match message.decode() {
            Ok(Message::Utility(Utility::Jr(Jr::Clock(time)))) => {
                self.receive_clock(time, arrival);
                None
            }
            Ok(Message::Utility(Utility::Jr(Jr::Timestamp(time)))) => {
                if let Some((tick, _)) = self.clock {
                    self.stamp = Some(nearest_tick(tick, time));
                }
                None
            }
            _ => {
                let at = self.render(arrival).max(arrival).max(self.last);
                self.last = at;
                Some((at, message))
            }
        }
    }

    fn render(&self, arrival: Instant) -> Instant {
        let (Some(stamp), Some(&least)) =
            (self.stamp, self.offsets[..self.offset_count].iter().min())
        else {
            return arrival;
        };
        let micros = (stamp.saturating_mul(TICK_MICROS))
            .saturating_add_signed(least)
            .saturating_add(self.delay().as_micros() as u64);
        Instant::from_micros(micros)
    }

    fn receive_clock(&mut self, time: Timestamp, arrival: Instant) {
        // The clock wraps every 2.1 s: after a long gap, the arrivals say how many times.
        let tick = match self.clock {
            Some((tick, last)) => {
                let passed = arrival.saturating_duration_since(last).as_micros() as u64;
                nearest_tick(tick.saturating_add(passed / TICK_MICROS), time)
            }
            None => u64::from(time.get()),
        };
        self.clock = Some((tick, arrival));
        let offset = arrival.as_micros() as i64 - tick.saturating_mul(TICK_MICROS) as i64;
        self.offsets[self.next_offset] = offset;
        self.next_offset = (self.next_offset + 1) % WINDOW;
        self.offset_count = (self.offset_count + 1).min(WINDOW);
    }
}

/// The tick nearest `running` whose low 16 bits are `time`.
fn nearest_tick(running: u64, time: Timestamp) -> u64 {
    let step = time.since(Timestamp::masked(running));
    match running.checked_add_signed(i64::from(step)) {
        Some(tick) => tick,
        None => running
            .saturating_add(0x1_0000)
            .saturating_add_signed(i64::from(step)),
    }
}
