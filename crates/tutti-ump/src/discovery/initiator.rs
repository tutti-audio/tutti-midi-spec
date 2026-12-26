//! Asking another device what it is: the [`Initiator`].
//!
//! It follows M2-100 Table 4, steps 2 to 4 (see also M2-104 section 7.1.6.1).
//! [`Endpoint::respond`](super::Endpoint::respond) is the side that answers.

use core::num::NonZeroU8;
use core::time::Duration;

use tutti_units::Losses;

use crate::Instant;
use crate::reserved::MaybeReserved;
use crate::retry::Schedule;
use crate::stream::{self, BlockFilter, BlockSelect, DiscoveryFilter, Stream, UmpVersion};
use crate::{Message, Ump, function_block};

use super::{Capabilities, Reader};

/// How long an [`Initiator`] waits for an answer, and how many times it asks.
///
/// The specification gives no timeout, so you choose.
///
/// # Examples
///
/// Wait 200 ms, ask up to three times, and give the block names 50 ms to arrive:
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
    /// Creates a timing.
    ///
    /// Each question waits `step` for its answer before it is sent again, and is sent `attempts`
    /// times in all, the first included. The last question is about the peer's ports. Once each
    /// port's description is in, their names have `name_timeout` to follow.
    ///
    /// See the example on [`Timing`].
    #[must_use]
    pub const fn new(step: Duration, attempts: NonZeroU8, name_timeout: Duration) -> Self {
        Self {
            step,
            attempts,
            name_timeout,
        }
    }

    /// Returns how long a question waits for its answer.
    ///
    /// See the example on [`Timing`].
    #[must_use]
    pub const fn step(self) -> Duration {
        self.step
    }

    /// Returns how many times a question is sent in all, the first included.
    ///
    /// See the example on [`Timing`].
    #[must_use]
    pub const fn attempts(self) -> NonZeroU8 {
        self.attempts
    }

    /// Returns how long to wait for Function Block names once every description is in.
    ///
    /// See the example on [`Timing`].
    #[must_use]
    pub const fn name_timeout(self) -> Duration {
        self.name_timeout
    }
}

/// How an [`Initiator`]'s discovery ended (M2-104 section 7.1.6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExitStatus {
    /// The peer answered, and [`Initiator::reader`] has what it said.
    ///
    /// That may differ from what you asked for: it is the peer's last Stream Configuration
    /// Notification. A Function Block whose description or name never arrived is missing from it.
    Finished,
    /// A question got no answer after every attempt. Only what [`Initiator::reader`] has is known.
    Unanswered,
    /// The peer's Endpoint Info reports neither MIDI 1.0 nor MIDI 2.0, so there is no Protocol to
    /// ask for (M2-104 section 7.1.2). The Endpoint Info is in [`Initiator::reader`].
    NoProtocol,
}

/// What you should do next, as an [`Initiator`] reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// Send this packet to the peer.
    Send(Ump),
    /// The discovery is over. Read [`Initiator::reader`].
    Ended(ExitStatus),
    /// After a [`Finished`](ExitStatus::Finished) discovery, the peer reported something new.
    ///
    /// [`Initiator::reader`] has changed: a different Stream Configuration Notification, or a
    /// different Function Block description or name. Blocks are followed only if the peer did not
    /// mark them static.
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

/// Asks another device what it is: what it speaks, what it is called and what ports it has.
///
/// It picks the Protocol (MIDI 1.0 or 2.0) and reads the peer's Function Blocks. You supply the
/// time and the connection:
///
/// 1. Create one with [`Initiator::new`] and send the packet it puts in `out`.
/// 2. Pass each message you receive to [`on_message`](Self::on_message).
/// 3. Call [`on_timeout`](Self::on_timeout) when [`deadline`](Self::deadline) passes.
///
/// Each call adds [`Event`]s to `out`, and [`reader`](Self::reader) has what the peer said.
/// [`Endpoint::respond`](super::Endpoint::respond) is the side that answers (M2-104
/// section 7.1.1).
///
/// # Examples
///
/// A peer that never answers:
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
/// // The first event is the question to send.
/// assert!(matches!(out[..], [Event::Send(_)]));
///
/// // No reply: after the timeout the question is sent again.
/// out.clear();
/// initiator.on_timeout(Instant::from_micros(100_000), &mut out);
/// assert!(matches!(out[..], [Event::Send(_)]));
///
/// // The second and last attempt times out too.
/// out.clear();
/// initiator.on_timeout(Instant::from_micros(200_000), &mut out);
/// assert_eq!(out, [Event::Ended(ExitStatus::Unanswered)]);
/// ```
///
/// A peer that answers. Here an [`Endpoint`](super::Endpoint) stands in for it:
///
/// ```
/// use core::num::NonZeroU8;
/// use core::time::Duration;
/// use tutti_ump::discovery::*;
/// use tutti_ump::reserved::MaybeReserved;
/// use tutti_ump::stream::{Configuration, Protocol};
/// use tutti_ump::Instant;
///
/// let mut peer = Endpoint::builder(Capabilities::new(Protocols::Midi2), Protocol::Midi2)
///     .build()
///     .unwrap();
/// let wanted = Configuration { protocol: MaybeReserved::Value(Protocol::Midi2), rx_jr: false, tx_jr: false };
/// let timing = Timing::new(Duration::from_millis(100), NonZeroU8::new(2).unwrap(), Duration::ZERO);
/// let now = Instant::from_micros(0);
/// let mut out: Vec<Event> = Vec::new();
/// let mut initiator = Initiator::new(wanted, timing, now, &mut out);
///
/// let Some(Event::Send(question)) = out.pop() else { unreachable!() };
/// for reply in peer.respond(question).into_iter().flatten() {
///     initiator.on_message(reply.decode().unwrap(), now, &mut out);
/// }
/// assert_eq!(out, [Event::Ended(ExitStatus::Finished)]);
/// ```
// The three steps of M2-100 Table 4:
//
// 1. UMP Endpoint Discovery (step 2): ask for everything, and read Endpoint Info, Device
//    Identity, Endpoint Name, Product Instance Id and the Stream Configuration Notification.
// 2. Select Protocol (step 3): if the Notification does not match what is wanted, narrowed to
//    what the Endpoint supports, send a Stream Configuration Request and wait for the
//    Notification, which is then the truth (M2-104 section 7.1.6.1 step 3: the Receiver may
//    refuse any part).
// 3. Function Blocks Discovery (step 4): ask for every block's Info and Name.
//
// The spec gives no timeout, number of sends or wait for names, so `Timing` takes them. A step
// with no answer within `Timing::step` is sent again, up to `Timing::attempts` times. Then
// Endpoint Discovery and Select Protocol end unanswered, and Function Blocks Discovery is
// complete with the blocks that arrived. Once every block's Info is in, the Names have
// `Timing::name_timeout`, since a block with no name may send none (a conforming peer answers
// one Name per block, an empty one included, section 7.1.9). Nothing is inferred: the `Reader`
// keeps the replies as received (a reserved Protocol stays reserved, a block that never came
// stays absent).
#[derive(Clone, Debug)]
pub struct Initiator {
    wanted: stream::Configuration,
    phase: Phase,
    retry: Schedule,
    timing: Timing,
    reader: Reader,
}

impl Initiator {
    /// Starts a discovery at `now` and puts the first packet to send in `out`.
    ///
    /// `wanted` is the configuration you would like, as a Stream Configuration Request carries it:
    /// `rx_jr` is the peer receiving JR Timestamps and `tx_jr` the peer sending them. Parts the
    /// peer does not support are dropped from the request, and a reserved Protocol asks for MIDI
    /// 2.0. It waits for answers as `timing` says.
    ///
    /// See the [type's examples](Self#examples).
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

    /// Returns what the peer has reported so far, exactly as received.
    ///
    /// That is the Endpoint Info, Device Identity, names, last Stream Configuration Notification
    /// and Function Blocks that arrived. Nothing is filled in or repaired. [`Reader::endpoint`]
    /// turns it into an [`Endpoint`](super::Endpoint).
    #[must_use]
    pub const fn reader(&self) -> &Reader {
        &self.reader
    }

    /// Returns how many messages from the peer were refused or lost.
    ///
    /// These are a name that lost a packet, an Endpoint Info with a reserved number of Function
    /// Blocks, and a block description or name numbered outside the count the Endpoint Info
    /// reported.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.reader.losses()
    }

    /// Returns how the discovery ended, or `None` while it is still waiting.
    #[must_use]
    pub const fn exit_status(&self) -> Option<ExitStatus> {
        match self.phase {
            Phase::Done(ending) => Some(ending),
            _ => None,
        }
    }

    /// Returns when [`on_timeout`](Self::on_timeout) next has something to do.
    ///
    /// It is `None` once the discovery has ended, and also if the time does not fit in an
    /// [`Instant`].
    ///
    /// # Panics
    ///
    /// Panics if the discovery is waiting for block names and that time plus
    /// [`Timing::name_timeout`] does not fit in an [`Instant`].
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        match self.phase {
            Phase::Done(_) => None,
            Phase::Names { since } => Some(since + self.timing.name_timeout),
            _ => self.retry.deadline(),
        }
    }

    /// Handles one message from the peer, and adds any [`Event`] to `out`.
    ///
    /// Messages that are not UMP Stream messages (the messages about the connection itself), or
    /// that the current step is not waiting for, are ignored.
    ///
    /// # After the discovery
    ///
    /// After [`Finished`](ExitStatus::Finished), the initiator still follows the peer and reports
    /// [`Event::Changed`]:
    ///
    /// - A Stream Configuration Notification is what is in use whenever it comes (M2-104
    ///   section 7.1.6.1 step 3).
    /// - A Function Block description or name is read only if the peer did not mark its blocks
    ///   static. A static Endpoint's blocks never change (sections 6.1.1, 7.1.8 and 7.1.9).
    ///
    /// A block outside the count the Endpoint Info reported is never read (section 7.1.2). After
    /// any other ending, everything is ignored.
    ///
    /// # Examples
    ///
    /// The [type's second example](Self#examples) passes a peer's answers to it.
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

    /// Handles the passing of time, and adds any [`Event`] to `out`.
    ///
    /// A question that has waited [`Timing::step`] is sent again. After [`Timing::attempts`] sends
    /// the discovery gives up (see [`ExitStatus`]). Calling it before [`deadline`](Self::deadline)
    /// does nothing.
    ///
    /// See the [type's examples](Self#examples).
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
        let Some(capabilities) = Capabilities::from_endpoint_info(info) else {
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
        if self.declared_blocks().next().is_none() {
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
            .declared_blocks()
            .all(|id| self.reader.block_info(id).is_some())
        {
            return None;
        }
        if self.phase == Phase::Infos {
            self.phase = Phase::Names { since: now };
        }
        if self
            .declared_blocks()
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
                let changed = self.declared_blocks().any(|id| {
                    self.reader.block_info(id) != before.block_info(id)
                        || self.reader.block_name(id) != before.block_name(id)
                });
                changed.then_some(Event::Changed)
            }
            _ => None,
        }
    }

    /// The numbers of the Function Blocks the Endpoint Info declared.
    fn declared_blocks(&self) -> impl Iterator<Item = function_block::Number> {
        self.reader
            .info()
            .and_then(|info| info.number_of_function_blocks.value())
            .into_iter()
            .flat_map(function_block::Count::ids)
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
