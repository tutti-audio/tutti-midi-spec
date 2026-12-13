//! The initiating side of a UMP link (M2-100 Table 4, steps 2 to 4: "UMP Endpoint
//! Discovery", "Select Protocol", "Function Blocks Discovery"; M2-104 §7.1.6.1): the
//! [`Initiator`] asks a peer Endpoint what it is, selects the Protocol and JR Timestamps,
//! and reads its Function Blocks. [`Endpoint::respond`] is the other side.
//!
//! An [`Initiator`] is a state machine over received messages and time. It reads no clock
//! and sends nothing itself: every step extends the caller's `out` with the [`Action`]s it
//! takes (a packet to send, or the end), and time comes in as the `now` the caller reads
//! (a [`Duration`] since an origin it chooses).
//!
//! 1. **UMP Endpoint Discovery** (Table 4 step 2): ask for everything, and read Endpoint
//!    Info, Device Identity, Endpoint Name, Product Instance Id and the Stream
//!    Configuration Notification with a [`Reader`].
//! 2. **Select Protocol** (step 3): if the Notification does not match what is
//!    wanted, narrowed to what the Endpoint supports, send a Stream
//!    Configuration Request and wait for the Notification, which is then the
//!    truth (§7.1.6.1 step 3: the Receiver may refuse any part).
//! 3. **Function Blocks Discovery** (step 4): ask for every block's Info and Name. The
//!    [`Endpoint`] is built when the steps end, since its Function Block count is fixed
//!    when it is built (§7.1.2).
//!
//! The spec gives no timeout, number of sends or wait for names, so [`Timing`] takes them. A
//! step that gets no answer within [`Timing::step`] is sent again, up to
//! [`Timing::attempts`] times in all. Then Endpoint Discovery and Select Protocol give up
//! and the peer is a MIDI 1.0 device ([`Ending::Midi1Fallback`]); Function Blocks
//! Discovery is complete with the blocks that arrived. Once every block's Info is in,
//! the Names have [`Timing::name_grace`] to follow, since a block with no name sends
//! none (a conforming peer answers one Name per block, an empty one included, §7.1.9).

use core::num::NonZeroU8;
use core::time::Duration;

use tutti_units::Losses;

use crate::reserved::Field;
use crate::retry::Schedule;
use crate::stream::{self, BlockFilter, BlockSelect, DiscoveryFilter, Stream, UmpVersion};
use crate::{Message, Ump, function_block};

use super::{Endpoint, Reader};

mod peer;

use peer::{declared_capabilities, midi1_fallback, peer_endpoint, settle_protocol};

/// The figures M2-104 does not give for the initiator's waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Timing {
    step: Duration,
    attempts: NonZeroU8,
    name_grace: Duration,
}

impl Timing {
    /// A step waits `step` for its answer before it is sent again, and is sent `attempts`
    /// times in all, the first included. Once every Function Block's Info is in, the Names
    /// have `name_grace` to follow.
    #[must_use]
    pub const fn new(step: Duration, attempts: NonZeroU8, name_grace: Duration) -> Self {
        Self {
            step,
            attempts,
            name_grace,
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
    pub const fn name_grace(self) -> Duration {
        self.name_grace
    }
}

/// How an Endpoint Discovery ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ending {
    /// The steps ran: the Endpoint's active configuration is what its last
    /// Stream Configuration Notification reported, whether or not that is what
    /// was wanted. The Function Blocks are those that were reported, and a block
    /// that was not or could not be read is an inactive placeholder.
    Negotiated,
    /// A step went unanswered: the peer is treated as a MIDI 1.0 device,
    /// whatever it had said (MIDI 1.0 Protocol, no JR Timestamps, and the one
    /// inferred Function Block).
    Midi1Fallback,
}

/// What the driver does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Send this packet to the peer.
    Send(Ump),
    /// The discovery is over; read [`Initiator::endpoint`].
    Ended(Ending),
    /// After a [`Negotiated`](Ending::Negotiated) ending, the peer told
    /// something that changes what [`Initiator::endpoint`] holds: a Stream
    /// Configuration Notification that moves the Protocol or JR Timestamps in
    /// use, or (when the Endpoint did not declare its Function Blocks static)
    /// a Function Block Info or Name that differs from what is held.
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
    /// Every Info is in, since `since`, which starts the [`Timing::name_grace`] for the Names.
    Names {
        since: Duration,
    },
    Done(Ending),
}

/// The initiating side of one UMP Endpoint.
///
/// Named for the side of Endpoint Discovery (M2-104 §7.1.1) that asks, as
/// [`Endpoint::respond`] is the side that answers. Its end result is a described
/// [`Endpoint`]: the Stream Configuration exchange of step 3 is part of that discovery,
/// not a process of its own that leaves anything else behind.
#[derive(Clone, Debug)]
pub struct Initiator {
    wanted: stream::Configuration,
    phase: Phase,
    retry: Schedule,
    timing: Timing,
    reader: Reader,
    /// The configuration in use as the peer last said, or as [`adopt`](Self::adopt) took it.
    active: stream::Configuration,
    endpoint: Option<Endpoint>,
}

impl Initiator {
    /// A discovery that asks for `wanted`, as the Stream Configuration Request
    /// would carry it: `rx_jr` is the peer receiving JR Timestamps, `tx_jr`
    /// the peer sending them. Each part the peer does not support is dropped
    /// from the request, and a reserved Protocol asks for MIDI 2.0. It starts at `now`
    /// and waits as `timing` says; the Endpoint Discovery to send is in `out`.
    #[must_use]
    pub fn new(
        wanted: stream::Configuration,
        timing: Timing,
        now: Duration,
        out: &mut impl Extend<Action>,
    ) -> Self {
        let connection = Self {
            wanted,
            phase: Phase::Discover,
            retry: Schedule::first(now, timing.step, timing.attempts),
            timing,
            reader: Reader::new(),
            active: stream::Configuration::MIDI1,
            endpoint: None,
        };
        out.extend([Action::Send(connection.packet_for_step())]);
        connection
    }

    /// The Endpoint the discovery learned: `None` until it [ends](Self::ending), since an
    /// Endpoint's Function Block count is fixed when it is built.
    #[must_use]
    pub const fn endpoint(&self) -> Option<&Endpoint> {
        self.endpoint.as_ref()
    }

    /// What the peer sent that the discovery refused or lost: a name that lost a packet, an
    /// Endpoint Info with a reserved Function Block count, and a Function Block Info or Name
    /// numbered outside the count the Endpoint Info declared.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.reader.dropped()
    }

    /// How it ended, or `None` while a step is waiting.
    #[must_use]
    pub const fn ending(&self) -> Option<Ending> {
        match self.phase {
            Phase::Done(ending) => Some(ending),
            _ => None,
        }
    }

    /// When [`on_timeout`](Self::on_timeout) next has something to do, or
    /// `None` once ended.
    #[must_use]
    pub fn deadline(&self) -> Option<Duration> {
        match self.phase {
            Phase::Done(_) => None,
            Phase::Names { since } => Some(since + self.timing.name_grace),
            _ => self.retry.deadline(),
        }
    }

    /// Takes `active` as the Protocol and JR Timestamps in use, for a
    /// configuration changed by the peer's own Stream Configuration Request
    /// that the owner granted: the peer's Notification that follows reads as
    /// no change. After a [`Midi1Fallback`](Ending::Midi1Fallback)
    /// ending the peer is a MIDI 1.0 device and the Endpoint stays so.
    pub fn adopt(&mut self, active: stream::Configuration) {
        self.active = active;
        if self.ending() == Some(Ending::Negotiated) {
            self.endpoint = peer_endpoint(&self.reader, self.active);
        }
    }

    /// Folds one message from the peer into `out`. One that is not a UMP Stream message,
    /// and one the step does not wait for, are ignored.
    ///
    /// After a [`Negotiated`](Ending::Negotiated) ending the peer may still
    /// change what it said, and the connection follows it, answering
    /// [`Action::Changed`]: a Stream Configuration Notification is the
    /// Protocol and JR Timestamps in use whenever it comes (§7.1.6.1 step 3),
    /// but a Function Block Info or Name is read only when the Endpoint did
    /// not declare its Function Blocks static (§6.1.1: a static Endpoint's
    /// blocks never change after discovery, and §7.1.8 and §7.1.9 send
    /// change Notifications only from an Endpoint that has not declared that).
    /// A Function Block outside the count Endpoint Info declared is never read,
    /// and the count never changes (§7.1.2). After a
    /// [`Midi1Fallback`](Ending::Midi1Fallback) ending everything is
    /// ignored: the peer is a MIDI 1.0 device.
    pub fn on_message(&mut self, message: Message, now: Duration, out: &mut impl Extend<Action>) {
        out.extend(self.hear(message, now));
    }

    fn hear(&mut self, message: Message, now: Duration) -> Option<Action> {
        let Message::Stream(stream) = message else {
            return None;
        };
        match self.phase {
            Phase::Done(Ending::Negotiated) => self.follow(stream),
            Phase::Done(Ending::Midi1Fallback) => None,
            Phase::Discover => self.discover(stream, now),
            Phase::Request(_) => match stream {
                Stream::StreamConfigurationNotification(config) => {
                    self.hear_configuration(config);
                    self.start_blocks(now)
                }
                _ => None,
            },
            Phase::Infos | Phase::Names { .. } => self.blocks(stream, now),
        }
    }

    /// Handles time having passed: when the current step has waited
    /// [`Timing::step`] since it was sent, sends it again, or, after
    /// [`Timing::attempts`], gives up as the step says (see [`Ending`]); the action is
    /// in `out`. Calling it early is harmless.
    pub fn on_timeout(&mut self, now: Duration, out: &mut impl Extend<Action>) {
        out.extend(self.elapse(now));
    }

    fn elapse(&mut self, now: Duration) -> Option<Action> {
        if let Phase::Names { since } = self.phase {
            return if now.saturating_sub(since) >= self.timing.name_grace {
                Some(self.end(Ending::Negotiated))
            } else {
                None
            };
        }
        if matches!(self.phase, Phase::Done(_)) || !self.retry.due(now) {
            return None;
        }
        if !self.retry.spent() {
            self.retry.resend(now);
            return Some(Action::Send(self.packet_for_step()));
        }
        Some(match self.phase {
            Phase::Infos => self.end(Ending::Negotiated),
            _ => self.end(Ending::Midi1Fallback),
        })
    }

    /// Reads a Stream Configuration Notification: it is the configuration in use.
    fn hear_configuration(&mut self, config: stream::Configuration) {
        self.active = settle_protocol(config);
        self.reader
            .push(Stream::StreamConfigurationNotification(config));
    }

    fn discover(&mut self, stream: Stream, now: Duration) -> Option<Action> {
        match stream {
            Stream::EndpointInfo(_)
            | Stream::DeviceIdentity(_)
            | Stream::EndpointName(_)
            | Stream::ProductInstanceId(_) => {
                self.reader.push(stream);
            }
            Stream::StreamConfigurationNotification(config) => self.hear_configuration(config),
            _ => {}
        }
        // An Endpoint Info with a reserved count is refused by the reader, so it is never
        // heard and the step ends as a silent peer's does.
        let (Some(info), Some(_)) = (self.reader.info(), self.reader.configuration()) else {
            return None;
        };
        let wanted = self.wanted.within(declared_capabilities(info));
        if wanted == self.active {
            return self.start_blocks(now);
        }
        self.phase = Phase::Request(wanted);
        Some(self.send_step(now))
    }

    fn start_blocks(&mut self, now: Duration) -> Option<Action> {
        if self.declared().next().is_none() {
            return Some(self.end(Ending::Negotiated));
        }
        self.phase = Phase::Infos;
        Some(self.send_step(now))
    }

    fn blocks(&mut self, stream: Stream, now: Duration) -> Option<Action> {
        match stream {
            Stream::FunctionBlockInfo(_) | Stream::FunctionBlockName(_) => {
                self.reader.push(stream);
            }
            Stream::StreamConfigurationNotification(config) => self.hear_configuration(config),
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
            Some(self.end(Ending::Negotiated))
        } else {
            None
        }
    }

    /// A message after a negotiated ending (see [`on_message`](Self::on_message)).
    fn follow(&mut self, stream: Stream) -> Option<Action> {
        match stream {
            Stream::StreamConfigurationNotification(config) => {
                self.hear_configuration(config);
            }
            Stream::FunctionBlockInfo(_) | Stream::FunctionBlockName(_)
                if !self.endpoint.as_ref().is_some_and(Endpoint::static_blocks) =>
            {
                self.reader.push(stream);
            }
            _ => return None,
        }
        let next = peer_endpoint(&self.reader, self.active);
        if next == self.endpoint {
            return None;
        }
        self.endpoint = next;
        Some(Action::Changed)
    }

    /// The numbers of the Function Blocks the Endpoint Info declared.
    fn declared(&self) -> impl Iterator<Item = function_block::Id> {
        let count = self
            .reader
            .info()
            .and_then(|info| info.function_blocks.value())
            .map_or(0, |count| count.get());
        (0..count).filter_map(function_block::Id::new)
    }

    fn end(&mut self, ending: Ending) -> Action {
        self.endpoint = match ending {
            Ending::Negotiated => peer_endpoint(&self.reader, self.active),
            Ending::Midi1Fallback => Some(midi1_fallback(&self.reader)),
        };
        self.phase = Phase::Done(ending);
        Action::Ended(ending)
    }

    fn send_step(&mut self, now: Duration) -> Action {
        self.retry = Schedule::first(now, self.timing.step, self.timing.attempts);
        Action::Send(self.packet_for_step())
    }

    fn packet_for_step(&self) -> Ump {
        let stream = match self.phase {
            Phase::Request(wanted) => Stream::StreamConfigurationRequest(wanted),
            Phase::Infos | Phase::Names { .. } => {
                Stream::FunctionBlockDiscovery(stream::BlockDiscovery {
                    block: Field::Value(BlockSelect::All),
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
