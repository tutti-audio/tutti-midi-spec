//! [`Initiator`]: asks one peer for its Process Inquiry capabilities and for MIDI
//! Message Reports (M2-101 §9).
//!
//! It works like [`profile_configuration::initiator::Initiator`](crate::profile_configuration::initiator::Initiator): each
//! call puts the [`Action`]s to carry out in the collection you pass, and the current time is
//! an [`Instant`] argument. Make one for each peer that declared Process Inquiry in Discovery
//! (Table 7, bit D4), pass it every decoded message of that Group, send each
//! [`Action::Send`] on that Group, and drop it when the peer is lost.
//!
//! # Behavior
//!
//! - Capabilities (§9.2, §9.3): [`new`](Initiator::new) sends an Inquiry:
//!   Process Inquiry Capabilities, to the Function Block, the only address it may
//!   use. The reply's features ([`Event::Capabilities`]) say whether the
//!   peer supports MIDI Message Report; [`report`](Initiator::report)
//!   refuses a request once the peer has said it does not.
//! - A MIDI Message Report (§9.4 to §9.8): [`report`](Initiator::report)
//!   sends the Inquiry; the peer answers with a Reply (the Begin), the MIDI
//!   messages themselves, and an End. The Reply must be on the Device ID the
//!   Inquiry used (§9.6) and is handed out as [`ReportEvent::Begin`],
//!   holding the kinds the peer will send cut to the kinds asked, since it may
//!   not set another bit. The End, on that Device ID too, ends the transaction
//!   ([`ReportEvent::End`]). The messages between them are
//!   not CI and do not pass through here: they arrive on the connection as MIDI,
//!   and are the report. One report is in flight at a time, since the MIDI
//!   messages carry nothing to tell two apart.
//! - A NAK of either inquiry, from the peer to this device, ends it, even with no
//!   End received (§9.8.1: a Responder that aborts or errs sends a NAK with
//!   Status `0x20` or `0x40`, and the Initiator assumes the transaction ended).
//!   [`Event::Report`] and [`Event::Capabilities`]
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

use super::{MessageDataControl, ReportScope, SupportedFeatures};
use crate::handshake::Handshake;
use crate::header::{DeviceId, Header, Muid};
use crate::link::Link;
use crate::management::{self, InquiryError, StatusMessage};
use crate::message::{self, Decoded};
use crate::timeout::{self, earlier, has_passed};
use crate::{Action, ack, nak, process_inquiry};
use core::iter;
use core::time::Duration;
use tutti_midi1::U7;
use tutti_ump::Instant;

/// What a MIDI Message Report asks for (M2-101 §9.5): how much to report, and of what.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReportRequest {
    /// How much the peer reports.
    pub control: MessageDataControl,
    /// The address to report on, and which kinds of message to report.
    pub scope: ReportScope,
}

impl ReportRequest {
    /// Creates a request for the messages in `scope`, as much as `control` says.
    #[must_use]
    pub const fn new(control: MessageDataControl, scope: ReportScope) -> Self {
        Self { control, scope }
    }
}

/// Something that happened to a [`Initiator`]: the capabilities inquiry ended, or a
/// MIDI Message Report began or ended.
///
/// See M2-101 §9.3 (Reply to Process Inquiry Capabilities).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// The capabilities inquiry ended: the peer's Reply to Process Inquiry Capabilities
    /// arrived; the peer NAKed it, having no Process Inquiry to ask about; or
    /// the reply timeout passed with no reply.
    Capabilities(Result<SupportedFeatures, InquiryError>),
    /// The report moved on: it began, or it ended with an [`InquiryError`]: the peer NAKed it,
    /// which ends it with whatever it had sent, or the reply timeout passed with no Reply,
    /// or after the Reply with no End, and the report is over, complete or not.
    Report(Result<ReportEvent, InquiryError>),
}

/// How a MIDI Message Report moves on.
///
/// See M2-101 §9.6 and §9.8 (Reply to MIDI Message Report, End of MIDI Message Report).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReportEvent {
    /// The peer's Reply to MIDI Message Report arrived: it is about to send the
    /// kinds of message in `declared`, which are the kinds it was asked for that
    /// it supports.
    Begin {
        /// What the peer will report.
        declared: ReportScope,
    },
    /// The End of MIDI Message Report arrived: the report is complete.
    End,
}

/// A report that cannot be asked for.
///
/// See M2-101 §9.2 and §9.5 (the inquiries refused).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A report is still waiting for its Reply or its End.
    #[error("a MIDI Message Report is already pending")]
    AlreadyPending,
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

/// Asks one peer for its Process Inquiry capabilities and starts MIDI Message Reports. Create
/// one for each peer that declared Process Inquiry.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_midi_ci::Action;
/// use tutti_midi_ci::header::{DeviceId, Muid};
/// use tutti_midi_ci::process_inquiry::{
///     ChannelControllerMessages, Event, Initiator, MessageDataControl, NoteDataMessages,
///     ReportRequest, ReportScope, SystemMessages,
/// };
/// use tutti_ump::Instant;
///
/// let own = Muid::new(0x0123_4567).unwrap();
/// let peer = Muid::new(0x0765_4321).unwrap();
/// let now = Instant::from_micros(0);
/// let mut out: Vec<Action<Event>> = Vec::new();
/// let mut initiator = Initiator::new(own, peer, Duration::from_secs(1), now, &mut out);
/// // The Inquiry: Process Inquiry Capabilities to send.
/// assert_eq!(out.len(), 1);
///
/// // Ask for the Channel controllers of the whole Function Block.
/// let scope = ReportScope::FunctionBlock {
///     system: SystemMessages::empty(),
///     controllers: ChannelControllerMessages::CONTROL_CHANGE,
///     notes: NoteDataMessages::empty(),
/// };
/// out.clear();
/// initiator
///     .midi_message_report(ReportRequest::new(MessageDataControl::Full, scope), now, &mut out)
///     .unwrap();
/// assert_eq!(out.len(), 1);
/// // Only one report may be pending at a time.
/// assert!(initiator.is_pending());
/// ```
///
/// See M2-101 §9.2 to §9.8.
#[derive(Clone, Debug)]
pub struct Initiator {
    link: Link,
    reply_timeout: Duration,
    capabilities: Handshake<SupportedFeatures>,
    report: Option<Report>,
}

impl Initiator {
    /// Creates an Initiator for `peer`, from this device's MUID `own`, and puts in `out` the
    /// Inquiry: Process Inquiry Capabilities that starts it at `now`.
    ///
    /// `reply_timeout` is how long to wait for each reply. M2-101 gives no value for Process
    /// Inquiry, so you choose one.
    pub fn new(
        own: Muid,
        peer: Muid,
        reply_timeout: Duration,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) -> Self {
        let mut initiator = Self {
            link: Link { own, peer },
            reply_timeout,
            capabilities: Handshake::Idle,
            report: None,
        };
        initiator.process_inquiry_capabilities(now, out);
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
    pub fn supported_features(&self) -> Option<SupportedFeatures> {
        self.capabilities.reply().copied()
    }

    /// Asks for the capabilities again, putting the Inquiry to send in `out`. A wait already
    /// running starts over.
    pub fn process_inquiry_capabilities(
        &mut self,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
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

    /// Asks the peer for a MIDI Message Report, putting the Inquiry to send in `out`. The
    /// peer's Reply, End or refusal arrives later as a [`Event`].
    ///
    /// # Errors
    ///
    /// [`Error::AlreadyPending`] while a report is waiting, and
    /// [`Error::NotSupported`] once the peer's capabilities lack MIDI
    /// Message Report. A request made before the capabilities are known is sent:
    /// the spec does not require the inquiry first.
    pub fn midi_message_report(
        &mut self,
        request: ReportRequest,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) -> Result<(), Error> {
        if self.report.is_some() {
            return Err(Error::AlreadyPending);
        }
        if self
            .supported_features()
            .is_some_and(|features| !features.contains(SupportedFeatures::MIDI_MESSAGE_REPORT))
        {
            return Err(Error::NotSupported);
        }
        self.report = Some(Report {
            request,
            stage: Stage::AwaitingReply,
            wait: now.checked_add(self.reply_timeout),
        });
        let ReportRequest { control, scope } = request;
        out.extend([self.send(scope.device_id(), |header, destination| {
            message::Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportInquiry(
                process_inquiry::MidiMessageReportInquiry {
                    message_format_version: header.message_format_version,
                    source: header.source,
                    destination,
                    message_data_control: control,
                    scope,
                },
            ))
        })]);
        Ok(())
    }

    /// Whether a report is waiting for its Reply or its End.
    #[must_use]
    pub fn is_pending(&self) -> bool {
        self.report.is_some()
    }

    /// A Timeout Wait: the time asked is added to the deadline of the transaction
    /// it names.
    fn on_wait(&mut self, address: DeviceId, original: U7, wait: timeout::Wait) {
        match original {
            process_inquiry::CapabilitiesInquiry::SUB_ID_2
                if address == DeviceId::FunctionBlock =>
            {
                self.capabilities.extend(wait);
            }
            process_inquiry::MidiMessageReportInquiry::SUB_ID_2 => {
                if let Some(report) = self
                    .report
                    .as_mut()
                    .filter(|report| report.request.scope.device_id() == address)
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
        nak: &StatusMessage<nak::Status>,
        out: &mut impl Extend<Action<Event>>,
    ) {
        match nak.original_transaction_sub_id2 {
            process_inquiry::CapabilitiesInquiry::SUB_ID_2
                if address == DeviceId::FunctionBlock && self.capabilities.nak() =>
            {
                out.extend([Action::Event(Event::Capabilities(Err(InquiryError::Nak(
                    nak.clone(),
                ))))]);
            }
            process_inquiry::MidiMessageReportInquiry::SUB_ID_2
                if self
                    .report
                    .is_some_and(|report| report.request.scope.device_id() == address) =>
            {
                self.report = None;
                out.extend([Action::Event(Event::Report(Err(InquiryError::Nak(
                    nak.clone(),
                ))))]);
            }
            _ => {}
        }
    }

    fn send(
        &self,
        address: DeviceId,
        message: impl FnOnce(Header, Muid) -> message::Message,
    ) -> Action<Event> {
        Action::Send(self.link.message(address, message))
    }
}

impl Initiator {
    /// When [`on_timeout`](Self::on_timeout) is next needed: `None` while nothing waits.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        iter::once(self.capabilities.deadline())
            .chain(self.report.map(|report| report.wait))
            .fold(None, earlier)
    }

    /// A CI message of the connection's Group arrived: kept, or ignored when it is not this
    /// peer's.
    pub fn on_message(
        &mut self,
        decoded: &Decoded,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let Decoded::Message(message) = decoded else {
            return;
        };
        if !self.link.is_from_peer(message) || !self.link.is_addressed_to_this_device(message) {
            return;
        }
        let address = message.header().device_id;
        match message {
            message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply {
                    supported_features: features,
                    ..
                },
            )) if self.capabilities.is_pending() => {
                self.capabilities = Handshake::Reply(*features);
                out.extend([Action::Event(Event::Capabilities(Ok(*features)))]);
            }
            message::Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportReply(
                process_inquiry::MidiMessageReportReply { scope, .. },
            )) => {
                if let Some(report) = self.report.as_mut()
                    && matches!(report.stage, Stage::AwaitingReply)
                    && scope.device_id() == report.request.scope.device_id()
                {
                    report.stage = Stage::Reporting;
                    report.wait = now.checked_add(self.reply_timeout);
                    out.extend([Action::Event(Event::Report(Ok(ReportEvent::Begin {
                        declared: scope.intersection(&report.request.scope),
                    })))]);
                }
            }
            message::Message::ProcessInquiry(process_inquiry::Message::EndOfMidiMessageReport(
                process_inquiry::EndOfMidiMessageReport { .. },
            )) => {
                if self.report.is_some_and(|report| {
                    matches!(report.stage, Stage::Reporting)
                        && report.request.scope.device_id() == address
                }) {
                    self.report = None;
                    out.extend([Action::Event(Event::Report(Ok(ReportEvent::End)))]);
                }
            }
            message::Message::Management(management::Message::Ack(management::Ack {
                ack, ..
            })) => {
                if let ack::Status::TimeoutWait(wait) = ack.status {
                    self.on_wait(address, ack.original_transaction_sub_id2, wait);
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
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        if self.capabilities.time_out(now) {
            out.extend([Action::Event(Event::Capabilities(Err(
                InquiryError::Timeout,
            )))]);
        }
        if self
            .report
            .is_some_and(|report| has_passed(report.wait, now))
        {
            self.report = None;
            out.extend([Action::Event(Event::Report(Err(InquiryError::Timeout)))]);
        }
    }
}

#[cfg(test)]
mod tests;
