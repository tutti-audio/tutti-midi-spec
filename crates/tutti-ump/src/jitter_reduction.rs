//! Jitter Reduction (JR) Timestamps: sending each message with the time it is meant for, and
//! playing received ones at that time.
//!
//! A connection delivers some messages later than others. A sender that stamps each message
//! with its own clock, and a receiver that reads the stamps, take that unevenness out at the
//! price of a little delay (M2-104 section 7.2.2). The clock is in ticks of 32 microseconds.
//!
//! - [`Sender`] puts a JR Timestamp before messages and sends the JR Clock.
//! - [`Receiver`] gives each received message the instant to play it at.
//! - [`TimestampStripper`] is for a receiver that does not use them.
//!
//! Some systems do this themselves: Windows MIDI Services removes JR messages, so none of
//! these is for use on it. ALSA on Linux passes them through.
//!
//! # Examples
//!
//! A sender and a receiver, over a connection that delivers one message 3 ms late:
//!
//! ```
//! use core::time::Duration;
//! use tutti_midi1::{Instant, U7, channel_voice};
//! use tutti_ump::jitter_reduction::{ClockInterval, Receiver, Sender};
//! use tutti_ump::{Message, Ump, stream};
//!
//! let at = |ms: u64| Instant::from_micros(ms * 1_000);
//! let mut sender = Sender::new(at(0), ClockInterval::MAX);
//! let mut config = stream::Configuration::MIDI1;
//! config.tx_jr = true;
//! sender.set_configuration(config);
//! let mut receiver = Receiver::new(Duration::from_millis(10));
//!
//! receiver.push(sender.on_timeout(at(0)).unwrap(), at(1));
//! receiver.push(sender.on_timeout(at(250)).unwrap(), at(254));
//!
//! let key = channel_voice::NoteNumber::new(60).unwrap();
//! let note = channel_voice::Message::note_off(key, U7::MIN);
//! let note = Ump::from(Message::midi1(tutti_ump::Address::from(tutti_midi1::MidiChannel::MIN), note));
//! let mut wire = Vec::new();
//! sender.write(at(300), note, |packet| { wire.push(packet); true }).unwrap();
//! let played: Vec<_> = wire.iter().filter_map(|&p| receiver.push(p, at(301))).collect();
//! // Its time, plus the least trip (1 ms) and the unevenness (3.016 ms: the clock sent at
//! // 250 ms stated the tick 16 us before).
//! assert_eq!(played, [(Instant::from_micros(304_016), note)]);
//! ```

mod receiver;

pub use receiver::Receiver;

use core::time::Duration;

use tutti_midi1::Instant;
use tutti_units::Unit;

use crate::stream::{self, Protocol, Stream};
use crate::utility::{Jr, Timestamp, Utility};
use crate::{Message, Ump};

/// The length of one tick of the JR clock, 1/31250 of a second.
const TICK_MICROS: u64 = 32;

/// How often a JR Clock is sent, in microseconds: at most 250 000 (M2-104 section 7.2.2.1).
///
/// A shorter interval, as for the first seconds of a connection, lets the receiver measure the
/// jitter sooner.
///
/// # Examples
///
/// ```
/// use tutti_ump::jitter_reduction::ClockInterval;
///
/// assert!(ClockInterval::new(100_000).is_some());
/// assert!(ClockInterval::new(250_001).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 1, max = 250_000))]
pub struct ClockInterval(u32);

impl ClockInterval {
    fn duration(self) -> Duration {
        Duration::from_micros(u64::from(self.get()))
    }
}

/// Why [`Sender::write`] did not send a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum WriteError {
    /// It is for an earlier instant than a message already sent; messages are sent in the
    /// order they are to be played.
    #[error("the message is earlier than one already sent")]
    Earlier,
    /// The output took no more; write it again.
    #[error("the output refused the message")]
    Refused,
}

/// The sending side: JR Clocks and, before each message, its JR Timestamp.
///
/// It sends neither until [`set_configuration`](Self::set_configuration) or
/// [`set_peer_configuration`](Self::set_peer_configuration) turns them on, as a Stream
/// Configuration Request and its Notification arrange (M2-104 section 7.1.6.2). It takes your
/// instants as its clock.
///
/// # Examples
///
/// See the [module](self) docs.
#[derive(Clone, Copy, Debug)]
pub struct Sender {
    interval: ClockInterval,
    enabled: bool,
    clock_due: Instant,
    /// The tick the last JR Timestamp said.
    stamped: Option<u64>,
    latest: Instant,
}

impl Sender {
    /// Creates a sender, off, whose first JR Clock is due at `now` once on.
    ///
    /// See the [module](self) docs for an example.
    #[must_use]
    pub const fn new(now: Instant, interval: ClockInterval) -> Self {
        Self {
            interval,
            enabled: false,
            clock_due: now,
            stamped: None,
            latest: now,
        }
    }

    /// Turns JR Timestamps and Clocks on or off, as this end's own configuration in force
    /// says it transmits them (`tx_jr`). For what the other end reported, see
    /// [`set_peer_configuration`](Self::set_peer_configuration).
    ///
    /// See the [module](self) docs for an example.
    pub fn set_configuration(&mut self, configuration: stream::Configuration) {
        self.set_enabled(configuration.tx_jr);
    }

    /// Turns JR Timestamps and Clocks on or off, as the other end's Stream Configuration
    /// Notification says it receives them (`rx_jr`). Give it only a Notification that has
    /// arrived, not what was asked for: none are sent before the reply (M2-104 section
    /// 7.1.6.2).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::jitter_reduction::{ClockInterval, Sender};
    /// use tutti_ump::stream::Configuration;
    ///
    /// let mut sender = Sender::new(tutti_ump::Instant::from_micros(0), ClockInterval::MAX);
    /// let mut reply = Configuration::MIDI1;
    /// reply.rx_jr = true;
    /// sender.set_peer_configuration(reply);
    /// assert!(sender.deadline().is_some());
    /// ```
    pub fn set_peer_configuration(&mut self, peer: stream::Configuration) {
        self.set_enabled(peer.rx_jr);
    }

    fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.stamped = None;
        }
        self.enabled = enabled;
    }

    /// Returns when the next JR Clock is due, or `None` while off.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::jitter_reduction::{ClockInterval, Sender};
    ///
    /// let sender = Sender::new(tutti_ump::Instant::from_micros(0), ClockInterval::MAX);
    /// assert_eq!(sender.deadline(), None);
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.enabled.then_some(self.clock_due)
    }

    /// Returns a JR Clock stating `now`, if one is due. Send it at once. No JR Timestamp goes
    /// before it: it is independent of any other message (M2-104 section 7.2.2.1).
    ///
    /// # Examples
    ///
    /// See [the module](self#examples).
    #[must_use = "the clock is to be sent"]
    pub fn on_timeout(&mut self, now: Instant) -> Option<Ump> {
        if !self.enabled || now < self.clock_due {
            return None;
        }
        self.clock_due = now
            .checked_add(self.interval.duration())
            .unwrap_or(Instant::from_micros(u64::MAX));
        Some(packet(Jr::Clock(Timestamp::masked(
            now.as_micros() / TICK_MICROS,
        ))))
    }

    /// Gives `emit` `message`, to be played at `at`: a JR Timestamp first, unless the message
    /// before it was for the same tick. `emit` returns whether the output took the packet.
    ///
    /// A JR message, and anything while off, goes through as it is.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::Earlier`] for an instant before the last one written, and
    /// [`WriteError::Refused`] when `emit` refused a packet.
    ///
    /// # Examples
    ///
    /// See the [module](self) docs.
    pub fn write(
        &mut self,
        at: Instant,
        message: Ump,
        mut emit: impl FnMut(Ump) -> bool,
    ) -> Result<(), WriteError> {
        let is_jitter_reduction = matches!(message.decode(), Ok(Message::Utility(Utility::Jr(_))));
        if self.enabled && !is_jitter_reduction {
            if at < self.latest {
                return Err(WriteError::Earlier);
            }
            let tick = at.as_micros() / TICK_MICROS;
            if self.stamped != Some(tick) {
                if !emit(packet(Jr::Timestamp(Timestamp::masked(tick)))) {
                    return Err(WriteError::Refused);
                }
                self.stamped = Some(tick);
                self.latest = at;
            }
        }
        if emit(message) {
            Ok(())
        } else {
            Err(WriteError::Refused)
        }
    }
}

/// The receiving side of a device that does not use JR Timestamps: everything is played at
/// once, and the other end is asked to stop sending them (M2-104 section 7.2.2.3).
///
/// # Examples
///
/// ```
/// use tutti_ump::jitter_reduction::TimestampStripper;
/// use tutti_ump::utility::{Jr, Timestamp, Utility};
/// use tutti_ump::{Message, Ump, stream};
///
/// let mut input = TimestampStripper::new(stream::Protocol::Midi2);
/// let stamp = Ump::from(Message::Utility(Utility::Jr(Jr::Timestamp(Timestamp::new(7)))));
/// let (play, ask) = input.push(stamp);
/// assert_eq!(play, None);
/// assert!(matches!(ask, Some(stream::Stream::ConfigurationRequest(c)) if !c.tx_jr));
/// assert_eq!(input.push(stamp), (None, None));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct TimestampStripper {
    protocol: Protocol,
    asked: bool,
}

impl TimestampStripper {
    /// Creates one on a connection that uses `protocol`. See
    /// [`TimestampStripper`](TimestampStripper#examples).
    #[must_use]
    pub const fn new(protocol: Protocol) -> Self {
        Self {
            protocol,
            asked: false,
        }
    }

    /// Takes a received packet and returns what to play now, and a request to send, if this
    /// is the first JR Timestamp. See [`TimestampStripper`] for an example.
    ///
    /// A Stream Configuration Notification says which protocol the request is to keep.
    pub fn push(&mut self, message: Ump) -> (Option<Ump>, Option<Stream>) {
        match message.decode() {
            Ok(Message::Utility(Utility::Jr(Jr::Clock(_)))) => (None, None),
            Ok(Message::Utility(Utility::Jr(Jr::Timestamp(_)))) => {
                let first_stamp = !core::mem::replace(&mut self.asked, true);
                let request = Stream::ConfigurationRequest(stream::Configuration {
                    protocol: self.protocol.into(),
                    rx_jr: false,
                    tx_jr: false,
                });
                (None, first_stamp.then_some(request))
            }
            Ok(Message::Stream(Stream::ConfigurationNotification(configuration))) => {
                if let Some(protocol) = configuration.protocol.value() {
                    self.protocol = protocol;
                }
                // Turned on again, it is asked again.
                if !configuration.tx_jr {
                    self.asked = false;
                }
                (Some(message), None)
            }
            _ => (Some(message), None),
        }
    }
}

fn packet(message: Jr) -> Ump {
    Message::Utility(Utility::Jr(message)).into()
}

#[cfg(test)]
mod tests;
