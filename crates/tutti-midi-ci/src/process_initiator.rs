//! [`ProcessInitiator`]: the Initiator's side of Process Inquiry with one
//! discovered peer (M2-101 §9).
//!
//! A pure state machine in the shape of [`profile_initiator::Initiator`](crate::profile_initiator::Initiator):
//! every step returns the [`Action`]s to carry out, time is an [`Instant`]
//! argument, and nothing here reads a clock or sends a byte. The caller makes one
//! per peer that declared Process Inquiry in Discovery (Table 7, bit D4), routes
//! to it every decoded message of that Group, sends each [`Action::Send`]
//! on that Group, and drops it when the peer is lost.
//!
//! # The rules
//!
//! - Capabilities (§9.2, §9.3): [`new`](ProcessInitiator::new) sends an Inquiry:
//!   Process Inquiry Capabilities, to the Function Block, the only address it may
//!   use. The reply's features ([`ProcessEvent::Capabilities`]) say whether the
//!   peer supports MIDI Message Report; [`report`](ProcessInitiator::report)
//!   refuses a request once the peer has said it does not.
//! - A MIDI Message Report (§9.4 to §9.8): [`report`](ProcessInitiator::report)
//!   sends the Inquiry; the peer answers with a Reply (the Begin), the MIDI
//!   messages themselves, and an End. The Reply must be on the Device ID the
//!   Inquiry used (§9.6) and is handed out as [`ReportEvent::Began`],
//!   holding the kinds the peer will send cut to the kinds asked, since it may
//!   not set another bit. The End, on that Device ID too, ends the transaction
//!   ([`ReportEvent::Ended`]). The messages between them are
//!   not CI and do not pass through here: they arrive on the connection as MIDI,
//!   and are the report. One report is in flight at a time, since the MIDI
//!   messages carry nothing to tell two apart.
//! - A NAK of either inquiry, from the peer to this device, ends it, even with no
//!   End received (§9.8.1: a Responder that aborts or errs sends a NAK with
//!   Status `0x20` or `0x40`, and the Initiator assumes the transaction ended).
//!   [`ProcessEvent::Report`] and [`ProcessEvent::Capabilities`]
//!   hand it out.
//! - Timeout Wait (§5.10, Table 14): an ACK with Status Code `0x10` from the
//!   peer, to this device, names the transaction by its Original Transaction
//!   Sub-ID#2 and the Device ID it is on, and adds the wait to its deadline.
//!
//! A message from another source, or one not addressed to this device, is not
//! this peer's and changes nothing.
//!
//! # The timeout
//!
//! The capabilities inquiry waits the reply timeout for its reply. A report waits that long for the Reply, and the Reply
//! starts the wait again, for the End; so the time a report takes is bounded by
//! the peer's silence, not by how much it has to say.

use crate::wait::{passed as deadline_passed, sooner};
use crate::{AckStatus, NakStatus};
use crate::{Action, InquiryError};
use crate::{management, process_inquiry};
use std::iter;
use std::time::Duration;
use tutti_ump::Instant;

use super::TimeoutWait;
use super::handshake::Handshake;
use super::link::Link;
use tutti_midi1::U7;

use {
    super::{
        DataControl, Decoded, Muid, ProcessFeatures, ReportScope, SUB_ID2_MESSAGE_REPORT_INQUIRY,
        SUB_ID2_PROCESS_CAPABILITIES_INQUIRY, StatusMessage,
    },
    crate::{
        header::{DeviceId, Header},
        message,
    },
};

/// What a MIDI Message Report asks (§9.5): how much, and of what.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReportRequest {
    /// How much the peer reports.
    pub control: DataControl,
    /// Where, and which kinds of message.
    pub scope: ReportScope,
}

impl ReportRequest {
    /// A request of `scope` at `control`.
    #[must_use]
    pub const fn new(control: DataControl, scope: ReportScope) -> Self {
        Self { control, scope }
    }
}

/// What the driver does next.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ProcessEvent {
    /// The capabilities inquiry ended: the peer's Reply to Process Inquiry Capabilities
    /// arrived; the peer NAKed it, having no Process Inquiry to ask about; or
    /// the reply timeout passed with no reply.
    Capabilities(Result<ProcessFeatures, InquiryError>),
    /// The report moved on: it began, or it ended with an [`InquiryError`]: the peer NAKed it,
    /// which ends it with whatever it had sent, or the reply timeout passed with no Reply,
    /// or after the Reply with no End, and the report is over, complete or not.
    Report(Result<ReportEvent, InquiryError>),
}

/// How a MIDI Message Report moves on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReportEvent {
    /// The peer's Reply to MIDI Message Report arrived: it is about to send the
    /// kinds of message in `declared`, which are the kinds it was asked for that
    /// it supports.
    Began {
        /// What the peer will report.
        declared: ReportScope,
    },
    /// The End of MIDI Message Report arrived: the report is complete.
    Ended,
}

/// A report that cannot be asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ProcessError {
    /// A report is still waiting for its Reply or its End.
    #[error("a MIDI Message Report is already in flight")]
    AlreadyInquiring,
    /// The peer's capabilities say it does not support MIDI Message Report.
    #[error("the peer does not support MIDI Message Report")]
    NotSupported,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    /// The Inquiry is out; the Reply is not in.
    AwaitingReply,
    /// The Reply came; the End is not in.
    Reporting,
}

#[derive(Clone, Copy, Debug)]
struct Report {
    request: ReportRequest,
    stage: Stage,
    wait: Option<Instant>,
}

/// The Initiator of Process Inquiry with one peer.
#[derive(Clone, Debug)]
pub struct ProcessInitiator {
    link: Link,
    reply_timeout: Duration,
    capabilities: Handshake<ProcessFeatures>,
    report: Option<Report>,
}

impl ProcessInitiator {
    /// An Initiator for `peer`, from this device's MUID `own`, and, in `out`, the actions that
    /// start it at `now`: an Inquiry: Process Inquiry Capabilities.
    ///
    /// `reply_timeout` is how long it waits on the peer's answer: M2-101 gives none for Process
    /// Inquiry, so the caller chooses it.
    pub fn new(
        own: Muid,
        peer: Muid,
        reply_timeout: Duration,
        now: Instant,
        out: &mut impl Extend<Action<ProcessEvent>>,
    ) -> Self {
        let mut initiator = Self {
            link: Link { own, peer },
            reply_timeout,
            capabilities: Handshake::Idle,
            report: None,
        };
        initiator.inquire_capabilities(now, out);
        initiator
    }

    /// The peer's MUID.
    #[must_use]
    pub fn peer(&self) -> Muid {
        self.link.peer
    }

    /// The features the peer's reply declared, `None` before one arrived; a new
    /// inquiry keeps them until its reply, and a timeout or refusal drops them.
    #[must_use]
    pub fn features(&self) -> Option<ProcessFeatures> {
        self.capabilities.reply().copied()
    }

    /// Asks for the capabilities again: a wait already running starts over.
    pub fn inquire_capabilities(
        &mut self,
        now: Instant,
        out: &mut impl Extend<Action<ProcessEvent>>,
    ) {
        self.capabilities.inquire(now, self.reply_timeout, ());
        out.extend([self.send(DeviceId::FunctionBlock, |header, destination| {
            message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry {
                    header,
                    destination,
                },
            ))
        })]);
    }

    /// Asks the peer for a MIDI Message Report; its Reply, End or refusal is a
    /// [`Action`] of a later step.
    ///
    /// # Errors
    ///
    /// [`ProcessError::AlreadyInquiring`] while a report is waiting, and
    /// [`ProcessError::NotSupported`] once the peer's capabilities lack MIDI
    /// Message Report. A request made before the capabilities are known is sent:
    /// the spec does not require the inquiry first.
    pub fn report(
        &mut self,
        request: ReportRequest,
        now: Instant,
        out: &mut impl Extend<Action<ProcessEvent>>,
    ) -> Result<(), ProcessError> {
        if self.report.is_some() {
            return Err(ProcessError::AlreadyInquiring);
        }
        if self
            .features()
            .is_some_and(|features| !features.contains(ProcessFeatures::MIDI_MESSAGE_REPORT))
        {
            return Err(ProcessError::NotSupported);
        }
        self.report = Some(Report {
            request,
            stage: Stage::AwaitingReply,
            wait: now.checked_add(self.reply_timeout),
        });
        let ReportRequest { control, scope } = request;
        out.extend([self.send(scope.address(), |header, destination| {
            message::Message::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(
                process_inquiry::MessageReportInquiry {
                    ci_version: header.ci_version,
                    source: header.source,
                    destination,
                    control,
                    scope,
                },
            ))
        })]);
        Ok(())
    }

    /// Whether a report is waiting for its Reply or its End.
    #[must_use]
    pub fn is_reporting(&self) -> bool {
        self.report.is_some()
    }

    /// A Timeout Wait: the time asked is added to the deadline of the transaction
    /// it names.
    fn on_wait(&mut self, address: DeviceId, original: U7, wait: TimeoutWait) {
        match original {
            SUB_ID2_PROCESS_CAPABILITIES_INQUIRY if address == DeviceId::FunctionBlock => {
                self.capabilities.extend_wait(wait);
            }
            SUB_ID2_MESSAGE_REPORT_INQUIRY => {
                if let Some(report) = self
                    .report
                    .as_mut()
                    .filter(|report| report.request.scope.address() == address)
                {
                    report.wait = wait.extended(report.wait);
                }
            }
            _ => {}
        }
    }

    fn on_nak(
        &mut self,
        address: DeviceId,
        nak: &StatusMessage<NakStatus>,
        out: &mut impl Extend<Action<ProcessEvent>>,
    ) {
        match nak.original_sub_id2 {
            SUB_ID2_PROCESS_CAPABILITIES_INQUIRY
                if address == DeviceId::FunctionBlock && self.capabilities.refuse() =>
            {
                out.extend([Action::Event(ProcessEvent::Capabilities(Err(
                    InquiryError::Refused(nak.clone()),
                )))]);
            }
            SUB_ID2_MESSAGE_REPORT_INQUIRY
                if self
                    .report
                    .is_some_and(|report| report.request.scope.address() == address) =>
            {
                self.report = None;
                out.extend([Action::Event(ProcessEvent::Report(Err(
                    InquiryError::Refused(nak.clone()),
                )))]);
            }
            _ => {}
        }
    }

    fn send(
        &self,
        address: DeviceId,
        message: impl FnOnce(Header, Muid) -> message::Message,
    ) -> Action<ProcessEvent> {
        Action::Send(self.link.message(address, message))
    }
}

impl ProcessInitiator {
    /// When [`on_timeout`](Self::on_timeout) is next needed: `None` while nothing waits.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        iter::once(self.capabilities.deadline())
            .chain(self.report.map(|report| report.wait))
            .fold(None, sooner)
    }

    /// A CI message of the connection's Group arrived: kept, or ignored when it is not this
    /// peer's.
    pub fn on_message(
        &mut self,
        decoded: &Decoded,
        now: Instant,
        out: &mut impl Extend<Action<ProcessEvent>>,
    ) {
        let Decoded::Message(message) = decoded else {
            return;
        };
        if !self.link.is_from_peer(message) || !self.link.is_to_us(message) {
            return;
        }
        let address = message.header().device_id;
        match message {
            message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply { features, .. },
            )) if self.capabilities.is_asking() => {
                self.capabilities = Handshake::Reply(*features);
                out.extend([Action::Event(ProcessEvent::Capabilities(Ok(*features)))]);
            }
            message::Message::ProcessInquiry(process_inquiry::Message::MessageReportReply(
                process_inquiry::MessageReportReply { scope, .. },
            )) => {
                if let Some(report) = self.report.as_mut()
                    && matches!(report.stage, Stage::AwaitingReply)
                    && scope.address() == report.request.scope.address()
                {
                    report.stage = Stage::Reporting;
                    report.wait = now.checked_add(self.reply_timeout);
                    out.extend([Action::Event(ProcessEvent::Report(Ok(
                        ReportEvent::Began {
                            declared: scope.within(&report.request.scope),
                        },
                    )))]);
                }
            }
            message::Message::ProcessInquiry(process_inquiry::Message::MessageReportEnd(
                process_inquiry::MessageReportEnd { .. },
            )) => {
                if self.report.is_some_and(|report| {
                    matches!(report.stage, Stage::Reporting)
                        && report.request.scope.address() == address
                }) {
                    self.report = None;
                    out.extend([Action::Event(ProcessEvent::Report(Ok(ReportEvent::Ended)))]);
                }
            }
            message::Message::Management(management::Message::Ack(management::Ack {
                ack, ..
            })) => {
                if let AckStatus::TimeoutWait(wait) = ack.status {
                    self.on_wait(address, ack.original_sub_id2, wait);
                }
            }
            message::Message::Management(management::Message::Nak(management::Nak {
                nak, ..
            })) => self.on_nak(address, nak, out),
            _ => {}
        }
    }

    /// Time has passed: every wait that has run out ends as an action of its own. Calling it
    /// early is harmless: a wait that has not run out is kept.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action<ProcessEvent>>) {
        if self.capabilities.expire(now) {
            out.extend([Action::Event(ProcessEvent::Capabilities(Err(
                InquiryError::TimedOut,
            )))]);
        }
        if self
            .report
            .is_some_and(|report| deadline_passed(report.wait, now))
        {
            self.report = None;
            out.extend([Action::Event(ProcessEvent::Report(Err(
                InquiryError::TimedOut,
            )))]);
        }
    }
}

#[cfg(test)]
mod tests;
