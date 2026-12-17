//! The initiating side of a UMP link (M2-100 Table 4, steps 2 to 4: "UMP Endpoint
//! Discovery", "Select Protocol", "Function Blocks Discovery"; M2-104 section 7.1.6.1): the
//! [`Initiator`] asks a peer Endpoint what it is, selects the Protocol and JR Timestamps,
//! and reads its Function Blocks. [`Endpoint::respond`](super::Endpoint::respond) is the other side.
//!
//! An [`Initiator`] tracks a conversation with a peer from the messages received and the
//! time. It sends nothing itself and takes the current time as an argument (an
//! [`Instant`]): every step extends the `out` you pass with the [`Event`]s to take (a
//! packet to send, or the end).
//!
//! 1. **UMP Endpoint Discovery** (Table 4 step 2): ask for everything, and read Endpoint
//!    Info, Device Identity, Endpoint Name, Product Instance Id and the Stream
//!    Configuration Notification with a [`Reader`].
//! 2. **Select Protocol** (step 3): if the Notification does not match what is
//!    wanted, narrowed to what the Endpoint supports, send a Stream
//!    Configuration Request and wait for the Notification, which is then the
//!    truth (section 7.1.6.1 step 3: the Receiver may refuse any part).
//! 3. **Function Blocks Discovery** (step 4): ask for every block's Info and Name.
//!
//! The initiator reports what the peer declared and nothing it infers: [`Initiator::reader`]
//! is the [`Reader`] of the replies, exactly as received (a reserved Protocol stays
//! reserved, a block that never came stays absent), and [`Reader::endpoint`] builds an
//! [`Endpoint`](super::Endpoint) from it when the declaration holds together.
//!
//! The spec gives no timeout, number of sends or wait for names, so [`Timing`] takes them. A
//! step that gets no answer within [`Timing::step`] is sent again, up to
//! [`Timing::attempts`] times in all. Then Endpoint Discovery and Select Protocol give up
//! and the peer has not answered ([`ExitStatus::Unanswered`]); Function Blocks
//! Discovery is complete with the blocks that arrived. Once every block's Info is in,
//! the Names have [`Timing::name_timeout`] to follow, since a block with no name sends
//! none (a conforming peer answers one Name per block, an empty one included, section 7.1.9).

use core::num::NonZeroU8;
use core::time::Duration;

use tutti_units::Losses;

use crate::Instant;
use crate::reserved::MaybeReserved;
use crate::retry::Schedule;
use crate::stream::{self, BlockFilter, BlockSelect, DiscoveryFilter, Stream, UmpVersion};
use crate::{Message, Ump, function_block};

use super::{Capabilities, Reader};

/// How long an [`Initiator`] waits for a reply and how many times it asks, which the
/// specification does not define.
///
/// # Examples
///
/// ```
/// use core::num::NonZeroU8;
/// use core::time::Duration;
/// use tutti_ump::discovery::Timing;
///
/// let timing = Timing::new(Duration::from_millis(200), NonZeroU8::new(3).unwrap(), Duration::from_millis(50));
/// assert_eq!(timing.step(), Duration::from_millis(200));
/// assert_eq!(timing.attempts().get(), 3);
/// assert_eq!(timing.name_timeout(), Duration::from_millis(50));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Timing {
    step: Duration,
    attempts: NonZeroU8,
    name_timeout: Duration,
}

impl Timing {
    /// A step waits `step` for its answer before it is sent again, and is sent `attempts`
    /// times in all, the first included. Once every Function Block's Info is in, the Names
    /// have `name_timeout` to follow.
    #[must_use]
    pub const fn new(step: Duration, attempts: NonZeroU8, name_timeout: Duration) -> Self {
        Self {
            step,
            attempts,
            name_timeout,
        }
    }

    /// How long a step waits for its answer before it is sent again.
    #[must_use]
    pub const fn step(self) -> Duration {
        self.step
    }

    /// How many times a step is sent in all, the first included.
    #[must_use]
    pub const fn attempts(self) -> NonZeroU8 {
        self.attempts
    }

    /// How long Function Blocks Discovery waits for Names once every Info is in.
    #[must_use]
    pub const fn name_timeout(self) -> Duration {
        self.name_timeout
    }
}

/// How an Endpoint Discovery ended.
///
/// M2-104 section 7.1.6.1 (Steps to Select Protocol and Jitter Reduction Timestamps).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExitStatus {
    /// Discovery finished and the peer answered. [`Initiator::reader`] holds what it said,
    /// which may differ from what you asked for: its last Stream Configuration Notification,
    /// whether or not that is what was wanted. A Function Block whose Info or Name never
    /// arrived is absent from it.
    Finished,
    /// A step went unanswered after every send: nothing more than what [`Initiator::reader`]
    /// holds is known of the peer.
    Unanswered,
    /// The peer's Endpoint Info declares neither the MIDI 1.0 nor the MIDI 2.0 Protocol
    /// (M2-104 section 7.1.2 gives such an Endpoint none to be in), so there is no Protocol to
    /// request. The Endpoint Info is in [`Initiator::reader`].
    NoProtocol,
}

/// What the caller of an [`Initiator`] does next.
///
/// M2-104 section 7.1.6.1 (Steps to Select Protocol and Jitter Reduction Timestamps).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// Send this packet to the peer.
    Send(Ump),
    /// The discovery is over; read [`Initiator::reader`].
    Ended(ExitStatus),
    /// Returned after discovery finished ([`Finished`](ExitStatus::Finished)): the peer sent
    /// new information that changes what [`Initiator::reader`] holds. That is a Stream
    /// Configuration Notification that differs from the last, or (when the Endpoint did not
    /// declare its Function Blocks static) a Function Block Info or Name that differs from
    /// what is kept.
    Changed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Waiting for Endpoint Info and the Stream Configuration Notification.
    Discover,
    /// Waiting for the Notification that answers a Stream Configuration Request.
    Request(stream::Configuration),
    /// Waiting for the Info of every Function Block.
    Infos,
    /// Every Info is in, since `since`, which starts the [`Timing::name_timeout`] for the Names.
    Names {
        since: Instant,
    },
    Done(ExitStatus),
}

/// Discovers a remote UMP Endpoint: asks what it supports, selects a Protocol, and reads its
/// Function Blocks.
///
/// Create one with [`Initiator::new`] and send the packet it appends to `out`. Then pass
/// each message you receive to [`on_message`](Self::on_message), and call
/// [`on_timeout`](Self::on_timeout) when [`deadline`](Self::deadline) passes. Each call
/// appends [`Event`]s to the collection you provide: send a packet, or the discovery has
/// ended. The initiator does not read a clock or send anything itself: you supply the time
/// and the transport. What the peer said is in [`reader`](Self::reader). It is the side of
/// Endpoint Discovery (M2-104 section 7.1.1) that asks;
/// [`Endpoint::respond`](super::Endpoint::respond) is the side that answers.
///
/// # Examples
///
/// ```
/// use core::num::NonZeroU8;
/// use core::time::Duration;
/// use tutti_ump::discovery::{Event, ExitStatus, Initiator, Timing};
/// use tutti_ump::reserved::MaybeReserved;
/// use tutti_ump::stream::{Configuration, Protocol};
/// use tutti_ump::Instant;
///
/// let wanted = Configuration { protocol: MaybeReserved::Value(Protocol::Midi2), rx_jr: false, tx_jr: false };
/// let timing = Timing::new(Duration::from_millis(100), NonZeroU8::new(2).unwrap(), Duration::ZERO);
/// let mut out: Vec<Event> = Vec::new();
/// let mut initiator = Initiator::new(wanted, timing, Instant::from_micros(0), &mut out);
/// // The first action is the Endpoint Discovery request to send.
/// assert!(matches!(out[..], [Event::Send(_)]));
///
/// // No reply: after the timeout the request is sent again, and after the last
/// // attempt times out the discovery ends unanswered.
/// out.clear();
/// initiator.on_timeout(Instant::from_micros(100_000), &mut out);
/// assert!(matches!(out[..], [Event::Send(_)]));
/// out.clear();
/// initiator.on_timeout(Instant::from_micros(200_000), &mut out);
/// assert_eq!(out, [Event::Ended(ExitStatus::Unanswered)]);
/// ```
#[derive(Clone, Debug)]
pub struct Initiator {
    wanted: stream::Configuration,
    phase: Phase,
    retry: Schedule,
    timing: Timing,
    reader: Reader,
}

impl Initiator {
    /// Starts a discovery that asks for `wanted`, as the Stream Configuration Request would
    /// carry it: `rx_jr` is the peer receiving JR Timestamps, `tx_jr` the peer sending them.
    /// Each part the peer does not support is dropped from the request, and a reserved
    /// Protocol asks for MIDI 2.0. It starts at `now` and waits as `timing` says; the
    /// Endpoint Discovery request to send is appended to `out`.
    #[must_use]
    pub fn new(
        wanted: stream::Configuration,
        timing: Timing,
        now: Instant,
        out: &mut impl Extend<Event>,
    ) -> Self {
        let connection = Self {
            wanted,
            phase: Phase::Discover,
            retry: Schedule::new(now, timing.step, timing.attempts),
            timing,
            reader: Reader::new(),
        };
        out.extend([Event::Send(connection.packet_for_step())]);
        connection
    }

    /// Returns what the peer has reported so far, exactly as received: the Endpoint Info,
    /// Device Identity, names, the last Stream Configuration Notification and the Function
    /// Block Infos and Names that arrived. Nothing is inferred or repaired.
    #[must_use]
    pub const fn reader(&self) -> &Reader {
        &self.reader
    }

    /// Returns the number of messages from the peer that the discovery refused or lost: a
    /// name that lost a packet, an Endpoint Info with a reserved Function Block count, and a
    /// Function Block Info or Name numbered outside the count the Endpoint Info declared.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.reader.dropped()
    }

    /// Returns how the discovery ended, or `None` while a step is waiting.
    #[must_use]
    pub const fn ending(&self) -> Option<ExitStatus> {
        match self.phase {
            Phase::Done(ending) => Some(ending),
            _ => None,
        }
    }

    /// Returns the time at which [`on_timeout`](Self::on_timeout) next has something to do,
    /// or `None` once the discovery has ended.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        match self.phase {
            Phase::Done(_) => None,
            Phase::Names { since } => Some(since + self.timing.name_timeout),
            _ => self.retry.deadline(),
        }
    }

    /// Handles one message received from the peer, appending any [`Event`]s to `out`.
    /// A message that is not a UMP Stream message, and one the current step does not wait
    /// for, are ignored.
    ///
    /// After a [`Finished`](ExitStatus::Finished) ending the peer may still change what it
    /// said, and the initiator follows it, answering [`Event::Changed`]: a Stream
    /// Configuration Notification is the Protocol and JR Timestamps in use whenever it comes
    /// (section 7.1.6.1 step 3), but a Function Block Info or Name is read only when the Endpoint
    /// did not declare its Function Blocks static (section 6.1.1: a static Endpoint's blocks never
    /// change after discovery, and section 7.1.8 and section 7.1.9 send change Notifications only from an
    /// Endpoint that has not declared that). A Function Block outside the count Endpoint Info
    /// declared is never read (section 7.1.2). After any other ending everything is ignored.
    pub fn on_message(&mut self, message: Message, now: Instant, out: &mut impl Extend<Event>) {
        out.extend(self.hear(message, now));
    }

    fn hear(&mut self, message: Message, now: Instant) -> Option<Event> {
        let Message::Stream(stream) = message else {
            return None;
        };
        match self.phase {
            Phase::Done(ExitStatus::Finished) => self.follow(stream),
            Phase::Done(ExitStatus::Unanswered | ExitStatus::NoProtocol) => None,
            Phase::Discover => self.discover(stream, now),
            Phase::Request(_) => match stream {
                Stream::ConfigurationNotification(config) => {
                    self.reader.push(Stream::ConfigurationNotification(config));
                    self.start_blocks(now)
                }
                _ => None,
            },
            Phase::Infos | Phase::Names { .. } => self.blocks(stream, now),
        }
    }

    /// Handles time having passed, appending any [`Event`] to `out`.
    ///
    /// When the current step has waited [`Timing::step`] since it was sent, it is sent
    /// again; after [`Timing::attempts`] sends, the discovery gives up as the step says
    /// (see [`ExitStatus`]). Calling it before [`deadline`](Self::deadline) is harmless.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Event>) {
        out.extend(self.elapse(now));
    }

    fn elapse(&mut self, now: Instant) -> Option<Event> {
        if let Phase::Names { since } = self.phase {
            return if now.duration_since(since) >= self.timing.name_timeout {
                Some(self.end(ExitStatus::Finished))
            } else {
                None
            };
        }
        if matches!(self.phase, Phase::Done(_)) || !self.retry.is_due(now) {
            return None;
        }
        if !self.retry.is_exhausted() {
            self.retry.resend(now);
            return Some(Event::Send(self.packet_for_step()));
        }
        Some(match self.phase {
            Phase::Infos => self.end(ExitStatus::Finished),
            _ => self.end(ExitStatus::Unanswered),
        })
    }

    fn discover(&mut self, stream: Stream, now: Instant) -> Option<Event> {
        match stream {
            Stream::EndpointInfo(_)
            | Stream::DeviceIdentity(_)
            | Stream::EndpointName(_)
            | Stream::ProductInstanceId(_)
            | Stream::ConfigurationNotification(_) => {
                self.reader.push(stream);
            }
            _ => {}
        }
        // An Endpoint Info with a reserved count is refused by the reader, so it is never
        // heard and the step ends as a silent peer's does.
        let (Some(info), Some(active)) = (self.reader.info(), self.reader.configuration()) else {
            return None;
        };
        let Some(capabilities) = Capabilities::declared(info) else {
            return Some(self.end(ExitStatus::NoProtocol));
        };
        let wanted = self.wanted.within(capabilities);
        if wanted == active {
            return self.start_blocks(now);
        }
        self.phase = Phase::Request(wanted);
        Some(self.send_step(now))
    }

    fn start_blocks(&mut self, now: Instant) -> Option<Event> {
        if self.declared().next().is_none() {
            return Some(self.end(ExitStatus::Finished));
        }
        self.phase = Phase::Infos;
        Some(self.send_step(now))
    }

    fn blocks(&mut self, stream: Stream, now: Instant) -> Option<Event> {
        match stream {
            Stream::FunctionBlockInfo(_)
            | Stream::FunctionBlockName(_)
            | Stream::ConfigurationNotification(_) => {
                self.reader.push(stream);
            }
            _ => {}
        }
        if !self
            .declared()
            .all(|id| self.reader.block_info(id).is_some())
        {
            return None;
        }
        if self.phase == Phase::Infos {
            self.phase = Phase::Names { since: now };
        }
        if self
            .declared()
            .all(|id| self.reader.block_name(id).is_some())
        {
            Some(self.end(ExitStatus::Finished))
        } else {
            None
        }
    }

    /// A message after a negotiated ending (see [`on_message`](Self::on_message)).
    fn follow(&mut self, stream: Stream) -> Option<Event> {
        let before = self.reader.clone();
        match stream {
            Stream::ConfigurationNotification(_) => {
                self.reader.push(stream);
                (self.reader.configuration() != before.configuration()).then_some(Event::Changed)
            }
            Stream::FunctionBlockInfo(_) | Stream::FunctionBlockName(_)
                if !self
                    .reader
                    .info()
                    .is_some_and(|info| info.static_function_blocks) =>
            {
                self.reader.push(stream);
                let changed = self.declared().any(|id| {
                    self.reader.block_info(id) != before.block_info(id)
                        || self.reader.block_name(id) != before.block_name(id)
                });
                changed.then_some(Event::Changed)
            }
            _ => None,
        }
    }

    /// The numbers of the Function Blocks the Endpoint Info declared.
    fn declared(&self) -> impl Iterator<Item = function_block::Number> {
        let count = self
            .reader
            .info()
            .and_then(|info| info.number_of_function_blocks.value())
            .map_or(0, |count| count.get());
        (0..count).filter_map(function_block::Number::new)
    }

    fn end(&mut self, ending: ExitStatus) -> Event {
        self.phase = Phase::Done(ending);
        Event::Ended(ending)
    }

    fn send_step(&mut self, now: Instant) -> Event {
        self.retry = Schedule::new(now, self.timing.step, self.timing.attempts);
        Event::Send(self.packet_for_step())
    }

    fn packet_for_step(&self) -> Ump {
        let stream = match self.phase {
            Phase::Request(wanted) => Stream::ConfigurationRequest(wanted),
            Phase::Infos | Phase::Names { .. } => {
                Stream::FunctionBlockDiscovery(stream::FunctionBlockDiscovery {
                    block: MaybeReserved::Value(BlockSelect::All),
                    filter: BlockFilter::ALL,
                })
            }
            Phase::Discover | Phase::Done(_) => {
                Stream::EndpointDiscovery(stream::EndpointDiscovery {
                    version: UmpVersion::V1_1,
                    filter: DiscoveryFilter::ALL,
                })
            }
        };
        Ump::from(Message::Stream(stream))
    }
}
