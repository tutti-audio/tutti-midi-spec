//! The data path of an Established Session: sequence numbers, forward error
//! correction, the retransmit buffer, reordering and the idle declaration.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::num::NonZeroU16;
use core::time::Duration;
use tutti_ump::Instant;

use tutti_ump::Ump;
use tutti_units::Losses;

use crate::config::TIMER_MAX;
use crate::udp_payload::SequenceNumber;
use crate::ump_data::{RetransmitErrorReason, UmpData};
use crate::{Command, RetransmitError, RetransmitRequest, SessionConfig};

/// A sequence of UMP Data Commands that never arrived and will not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Loss {
    pub(crate) first: SequenceNumber,
    /// The commands in the sequence, [lost](Losses::lost).
    pub(crate) count: Losses,
}

/// What the link hands up from a received command or a timeout: the UMPs it
/// delivers in order and the sequences of commands it gives up.
#[derive(Debug, Default)]
pub(crate) struct Received {
    pub(crate) delivered: Vec<Ump>,
    pub(crate) lost: Vec<Loss>,
}

impl Received {
    /// The commands the sequences give up.
    pub(crate) fn dropped(&self) -> Losses {
        self.lost.iter().map(|gap| gap.count).sum()
    }
}

#[derive(Clone, Copy, Debug)]
enum Idle {
    /// Data was not sent lately, or the idle period is over.
    Silent,
    /// Zero Length commands go out at `next`; `fec_left` more at the same
    /// interval cover the last data through forward error correction, then the
    /// interval doubles.
    Quiet {
        next: Instant,
        interval: Duration,
        fec_left: u8,
    },
}

#[derive(Clone, Copy, Debug)]
struct Gap {
    requests: u8,
    next_request: Instant,
}

/// Whether the peer supports the Retransmit Request: supported until it answers one with a
/// NAK, Command Not Supported (M2-124 Table 25).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PeerRetransmit {
    Supported,
    NotSupported,
}

#[derive(Debug)]
pub(crate) struct Link {
    next_sequence: SequenceNumber,
    /// Sent commands, oldest first.
    history: VecDeque<UmpData>,
    idle: Idle,
    expected: SequenceNumber,
    /// Commands received ahead of `expected`, in no order.
    kept: Vec<UmpData>,
    gap: Option<Gap>,
    peer_retransmit: PeerRetransmit,
}

impl Link {
    pub(crate) fn new() -> Self {
        Self {
            next_sequence: SequenceNumber::ZERO,
            history: VecDeque::new(),
            idle: Idle::Silent,
            expected: SequenceNumber::ZERO,
            kept: Vec::new(),
            gap: None,
            peer_retransmit: PeerRetransmit::Supported,
        }
    }

    /// The state of a Session just established: numbers at zero, buffers empty
    /// (M2-124 section 6.11).
    pub(crate) fn reset(&mut self) {
        let peer_retransmit = self.peer_retransmit;
        *self = Self::new();
        self.peer_retransmit = peer_retransmit;
    }

    fn remember(&mut self, config: &SessionConfig, command: UmpData) {
        self.history.push_back(command);
        let capacity = config
            .retransmit_capacity()
            .max(usize::from(config.fec_repeats()));
        while self.history.len() > capacity {
            self.history.pop_front();
        }
    }

    /// The commands a new one is sent behind: the last FEC repeat count sent, in
    /// the order sent.
    fn fec_prefix(&self, config: &SessionConfig, out: &mut impl Extend<Command>) {
        let skip = self
            .history
            .len()
            .saturating_sub(usize::from(config.fec_repeats()));
        out.extend(
            self.history
                .iter()
                .skip(skip)
                .cloned()
                .map(Command::UmpData),
        );
    }

    /// Queues `packets` as UMP Data Commands, behind the forward error
    /// correction repeats.
    pub(crate) fn send(
        &mut self,
        now: Instant,
        config: &SessionConfig,
        packets: &[Ump],
        out: &mut impl Extend<Command>,
    ) {
        let commands = UmpData::chunks(self.next_sequence, packets.iter().copied());
        if commands.is_empty() {
            return;
        }
        self.fec_prefix(config, out);
        for command in commands {
            self.next_sequence = command.sequence().next();
            out.extend([Command::UmpData(command.clone())]);
            self.remember(config, command);
        }
        self.idle = Idle::Quiet {
            next: now + config.idle_interval.get(),
            interval: config.idle_interval.get(),
            fec_left: config.fec_repeats(),
        };
    }

    pub(crate) fn idle_deadline(&self) -> Option<Instant> {
        match self.idle {
            Idle::Quiet { next, .. } => Some(next),
            Idle::Silent => None,
        }
    }

    /// Sends the Zero Length command that is due.
    pub(crate) fn on_idle(
        &mut self,
        now: Instant,
        config: &SessionConfig,
        out: &mut impl Extend<Command>,
    ) {
        let Idle::Quiet {
            next,
            interval,
            fec_left,
        } = self.idle
        else {
            return;
        };
        if now < next {
            return;
        }
        self.fec_prefix(config, out);
        let command = UmpData::idle(self.next_sequence);
        self.next_sequence = self.next_sequence.next();
        out.extend([Command::UmpData(command.clone())]);
        self.remember(config, command);
        self.idle = if fec_left > 0 {
            Idle::Quiet {
                next: now + interval,
                interval,
                fec_left: fec_left - 1,
            }
        } else if interval * 2 > config.idle_interval_limit.get() {
            Idle::Silent
        } else {
            Idle::Quiet {
                next: now + interval * 2,
                interval: interval * 2,
                fec_left: 0,
            }
        };
    }

    /// Answers a Retransmit Request from the commands kept: all of those asked
    /// for, or, when the first is not kept, one Retransmit Error that names the
    /// oldest kept (M2-124 Table 31) and no command (section 7.2.4).
    pub(crate) fn retransmit(&self, request: RetransmitRequest, out: &mut impl Extend<Command>) {
        let Some(oldest) = self.history.front().map(UmpData::sequence) else {
            out.extend([Command::RetransmitError(RetransmitError {
                reason: RetransmitErrorReason::TransmitBufferDoesNotContainCommand.into(),
                first: self.next_sequence,
            })]);
            return;
        };
        let offset = request.first.distance_from(oldest);
        let Some(skip) = usize::try_from(offset)
            .ok()
            .filter(|&n| n < self.history.len())
        else {
            out.extend([Command::RetransmitError(RetransmitError {
                reason: RetransmitErrorReason::TransmitBufferDoesNotContainCommand.into(),
                first: oldest,
            })]);
            return;
        };
        let take = match request.count {
            None => usize::MAX,
            Some(n) => usize::from(n.get()),
        };
        out.extend(
            self.history
                .iter()
                .skip(skip)
                .take(take)
                .cloned()
                .map(Command::UmpData),
        );
    }

    /// Takes a received UMP Data Command: delivers it and any it unblocks in
    /// order, holds it when numbers are missing before it, drops it when it
    /// repeats one delivered.
    pub(crate) fn receive(
        &mut self,
        now: Instant,
        config: &SessionConfig,
        data: UmpData,
    ) -> Received {
        let mut received = Received::default();
        let ahead = data.sequence().distance_from(self.expected);
        if ahead < 0 {
            return received;
        }
        if ahead > 0 {
            if self.kept.iter().any(|h| h.sequence() == data.sequence()) {
                return received;
            }
            if u16::try_from(ahead).is_ok_and(|ahead| ahead > config.out_of_order_window.get()) {
                self.skip_to(data.sequence(), &mut received);
            } else {
                self.kept.push(data);
                self.gap.get_or_insert(Gap {
                    requests: 0,
                    next_request: now + config.retransmit_request_delay.get(),
                });
                return received;
            }
        }
        self.accept(&data, &mut received);
        self.drain(&mut received);
        received
    }

    fn accept(&mut self, data: &UmpData, received: &mut Received) {
        self.expected = data.sequence().next();
        received.delivered.extend(data.packets().iter().copied());
    }

    /// Delivers the kept commands that follow `expected` without a gap.
    fn drain(&mut self, received: &mut Received) {
        while let Some(at) = self.kept.iter().position(|h| h.sequence() == self.expected) {
            let data = self.kept.swap_remove(at);
            self.accept(&data, received);
        }
        if self.kept.is_empty() {
            self.gap = None;
        }
    }

    /// The kept command nearest ahead of `expected`.
    fn nearest_kept(&self) -> Option<SequenceNumber> {
        self.kept
            .iter()
            .map(UmpData::sequence)
            .min_by_key(|s| s.distance_from(self.expected))
    }

    /// Gives up the numbers from `expected` up to `target`.
    fn skip_to(&mut self, target: SequenceNumber, received: &mut Received) {
        let count = target.distance_from(self.expected);
        if let Ok(count) = u16::try_from(count)
            && count > 0
        {
            received.lost.push(Loss {
                first: self.expected,
                count: Losses::lost(u64::from(count)),
            });
            self.expected = target;
        }
        let expected = self.expected;
        self.kept
            .retain(|h| h.sequence().distance_from(expected) >= 0);
        self.drain(received);
    }

    pub(crate) fn gap_deadline(&self) -> Option<Instant> {
        self.gap.map(|g| g.next_request)
    }

    /// Asks for the missing commands again, or gives them up when the peer
    /// cannot send them or the requests are spent.
    pub(crate) fn on_gap_timeout(
        &mut self,
        now: Instant,
        config: &SessionConfig,
        out: &mut impl Extend<Command>,
    ) -> Received {
        let mut received = Received::default();
        let Some(gap) = self.gap else {
            return received;
        };
        if now < gap.next_request {
            return received;
        }
        let Some(nearest) = self.nearest_kept() else {
            self.gap = None;
            return received;
        };
        if self.peer_retransmit == PeerRetransmit::Supported
            && gap.requests < config.request_limit()
        {
            let missing = u16::try_from(nearest.distance_from(self.expected)).unwrap_or(u16::MAX);
            out.extend([Command::RetransmitRequest(RetransmitRequest {
                first: self.expected,
                count: NonZeroU16::new(missing),
            })]);
            let requests = gap.requests + 1;
            let wait = config
                .retransmit_request_delay
                .get()
                .saturating_mul(2u32.saturating_pow(u32::from(requests)))
                .min(TIMER_MAX);
            self.gap = Some(Gap {
                requests,
                next_request: now + wait,
            });
        } else {
            self.skip_to(nearest, &mut received);
        }
        received
    }

    /// The peer cannot retransmit the numbers from `expected` to
    /// `error.first`: they are lost.
    pub(crate) fn on_retransmit_error(&mut self, error: RetransmitError) -> Received {
        let mut received = Received::default();
        let Some(nearest) = self.nearest_kept() else {
            return received;
        };
        let target = if error.first.distance_from(self.expected) > 0
            && error.first.distance_from(nearest) < 0
        {
            error.first
        } else {
            nearest
        };
        self.skip_to(target, &mut received);
        received
    }

    /// The peer answered a Retransmit Request with a NAK, Command Not Supported: no more are sent, and the gap in hand is given up at the next
    /// timeout.
    pub(crate) fn on_retransmit_not_supported(&mut self, now: Instant) {
        self.peer_retransmit = PeerRetransmit::NotSupported;
        if let Some(gap) = &mut self.gap {
            gap.next_request = now;
        }
    }
}
