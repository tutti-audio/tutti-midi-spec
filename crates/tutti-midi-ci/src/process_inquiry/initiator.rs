//! [`Initiator`]: asks one device for its current state (M2-101 §9).
//!
//! Make one for each device that says it supports Process Inquiry in Discovery (Table 7, bit D4).
//! Pass it every message that arrives, send every [`Action::Send`] it gives, and drop it when the
//! device is lost. It sends nothing and reads no clock.
//!
//! # A report
//!
//! [`request_midi_message_report`](Initiator::request_midi_message_report) asks. The device
//! answers with "here it comes" ([`ReportEvent::Begin`]), then sends ordinary MIDI messages, then
//! "done" ([`ReportEvent::End`]). The MIDI messages are not CI messages: read them from the
//! connection, and show each to [`on_report_data`](Initiator::on_report_data) while the report
//! is pending.
//!
//! Only one report can be in progress, since nothing tells two apart.
//!
//! # Waiting
//!
//! Each wait is as long as the `reply_timeout` you give. The reply starts the wait again for the
//! end, and so does each MIDI message of the report
//! ([`on_report_data`](Initiator::on_report_data)): a report has no limit on its length. A device
//! can ask for more time (Timeout Wait, §5.10).
//!
//! A refusal (NAK) ends either question at once, even with no end received: a device that
//! aborts sends one with status `0x20` or `0x40` (§9.8.1).
//!
//! The reply and the end must come on the Device ID the question used (§9.6). A device asking
//! for more time names the question by its sub-ID#2 and Device ID. Messages from another device,
//! or addressed to another, are ignored.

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
use tutti_midi1::system::{self, Common};
use tutti_ump::{Instant, Message, Ump};

/// What to ask for in a report: how much, and of what (M2-101 §9.5).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
/// use tutti_midi_ci::process_inquiry::{MessageDataControl, ReportRequest, ReportScope};
///
/// // Only values that differ from the defaults, for the whole Group.
/// let scope = ReportScope::empty(DeviceId::Group);
/// let request = ReportRequest::new(MessageDataControl::NonDefault, scope);
/// assert_eq!(request.control, MessageDataControl::NonDefault);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReportRequest {
    /// How much the device reports.
    pub control: MessageDataControl,
    /// Which Channels, and which kinds of message.
    pub scope: ReportScope,
}

impl ReportRequest {
    /// Creates a request for the kinds in `scope`, as much as `control` says.
    ///
    /// See the [`ReportRequest`] example.
    #[must_use]
    pub const fn new(control: MessageDataControl, scope: ReportScope) -> Self {
        Self { control, scope }
    }
}

/// Something that happened to a [`Initiator`].
///
/// See M2-101 §9.3 (Reply to Process Inquiry Capabilities).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// The question about support ended: an answer, a refusal (no Process Inquiry there) or no
    /// reply in time.
    Capabilities(Result<SupportedFeatures, InquiryError>),
    /// The report moved on. An error ends it, complete or not: the device refused, or no reply or
    /// end came in time.
    Report(Result<ReportEvent, InquiryError>),
}

/// How a report moves on.
///
/// See M2-101 §9.6 and §9.8 (Reply to MIDI Message Report, End of MIDI Message Report).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReportEvent {
    /// The device is about to send its state.
    Begin {
        /// The kinds it will send: the ones you asked for that it supports.
        scope: ReportScope,
    },
    /// The report is complete.
    End,
}

/// Why a report was not asked for.
///
/// See M2-101 §9.2 and §9.5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A report is already in progress.
    #[error("a MIDI Message Report is already pending")]
    AlreadyPending,
    /// The device said it does not support MIDI Message Report.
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

/// Asks one device which state it can report, and asks for the report.
///
/// Make one for each device that supports Process Inquiry.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_midi_ci::Action;
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::process_inquiry::{
///     ChannelControllerMessages, Event, Initiator, MessageDataControl, NoteDataMessages,
///     ReportRequest, ReportScope, SystemMessages,
/// };
/// use tutti_ump::Instant;
///
/// let own = Muid::new(0x42).unwrap();
/// let synth = Muid::new(0x43).unwrap();
/// let now = Instant::from_micros(0);
/// let mut out: Vec<Action<Event>> = Vec::new();
/// let mut initiator = Initiator::new(own, synth, Duration::from_secs(1), now, &mut out);
/// // It starts by asking what the synth supports.
/// assert_eq!(out.len(), 1);
///
/// // Ask for every Control Change on the whole Function Block.
/// let scope = ReportScope::FunctionBlock {
///     system: SystemMessages::empty(),
///     controllers: ChannelControllerMessages::CONTROL_CHANGE,
///     notes: NoteDataMessages::empty(),
/// };
/// out.clear();
/// let request = ReportRequest::new(MessageDataControl::Full, scope);
/// initiator.request_midi_message_report(request, now, &mut out).unwrap();
/// assert_eq!(out.len(), 1);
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
    /// Creates an Initiator for the device `peer`, and asks it what it supports.
    ///
    /// `own` is your MUID. The question is pushed into `out`. M2-101 gives no time limit for
    /// Process Inquiry, so you choose `reply_timeout`.
    ///
    /// The [type page](Initiator) has an example.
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
        initiator.inquire_capabilities(now, out);
        initiator
    }

    /// Returns the other device's MUID.
    #[must_use]
    pub fn peer(&self) -> Muid {
        self.link.peer
    }

    /// Returns what the device said it supports, or `None` if it has not answered.
    ///
    /// Asking again keeps the old answer until the new one arrives. A refusal or timeout drops it.
    #[must_use]
    pub fn supported_features(&self) -> Option<SupportedFeatures> {
        self.capabilities.reply().copied()
    }

    /// Asks again what the device supports. The question is pushed into `out`, and a running wait
    /// starts over.
    ///
    /// Asked while a report is streaming, the question's answer may be queued behind the report's
    /// messages and time out, since [`on_report_data`](Self::on_report_data) restarts only the
    /// report's wait.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::process_inquiry::{Event, Initiator};
    /// # use tutti_ump::Instant;
    /// #
    /// # let own = Muid::new(0x42).unwrap();
    /// # let synth = Muid::new(0x43).unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let mut out: Vec<Action<Event>> = Vec::new();
    /// # let mut initiator = Initiator::new(own, synth, Duration::from_secs(1), now, &mut out);
    /// out.clear();
    /// initiator.inquire_capabilities(now, &mut out);
    /// assert_eq!(out.len(), 1);
    /// assert_eq!(initiator.supported_features(), None);
    /// ```
    pub fn inquire_capabilities(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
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

    /// Asks the device for a report of its state. The question is pushed into `out`, and the
    /// answers arrive as [`Event`]s.
    ///
    /// A request made before the device has said what it supports is sent anyway, since the spec
    /// does not require asking first.
    ///
    /// # Errors
    ///
    /// Returns [`Error::AlreadyPending`] while a report is in progress, and [`Error::NotSupported`]
    /// once the device has said it cannot report.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::process_inquiry::{Event, Initiator};
    /// # use tutti_ump::Instant;
    /// #
    /// # let own = Muid::new(0x42).unwrap();
    /// # let synth = Muid::new(0x43).unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let mut out: Vec<Action<Event>> = Vec::new();
    /// # let mut initiator = Initiator::new(own, synth, Duration::from_secs(1), now, &mut out);
    /// use tutti_midi_ci::header::DeviceId;
    /// use tutti_midi_ci::process_inquiry::{Error, MessageDataControl, ReportRequest, ReportScope};
    ///
    /// let scope = ReportScope::empty(DeviceId::FunctionBlock);
    /// let request = ReportRequest::new(MessageDataControl::Full, scope);
    /// initiator.request_midi_message_report(request, now, &mut out).unwrap();
    /// let again = initiator.request_midi_message_report(request, now, &mut out);
    /// assert_eq!(again, Err(Error::AlreadyPending));
    /// ```
    pub fn request_midi_message_report(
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

    /// Returns `true` while a report is in progress.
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
    /// Returns when to call [`on_timeout`](Self::on_timeout), or `None` if nothing is waiting.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        iter::once(self.capabilities.deadline())
            .chain(self.report.map(|report| report.wait))
            .fold(None, earlier)
    }

    /// Handles a message that arrived on this connection, and pushes what follows into `out`.
    ///
    /// A message from another device is ignored.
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
                        scope: scope.intersection(&report.request.scope),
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

    /// Starts the wait for the End again, at `now`, if `ump` can be a message of the pending
    /// report.
    ///
    /// Call it for each message that arrives from the device while a report is pending. A
    /// Responder sends no CI message between its Reply and its End (§9.4), so without this a
    /// report that takes longer than the wait times out, however steadily it arrives.
    ///
    /// A report is made of channel voice messages, in either protocol, and, when the Function
    /// Block was asked, MTC Quarter Frame, Song Position and Song Select (§9.5, §9.7). A report
    /// of one Channel has messages of that Channel only. Anything else, such as a clock or
    /// Active Sensing, leaves the wait as it is, as does any message before the Reply. A message
    /// the device plays during the report looks the same as one of the report and counts too.
    ///
    /// The wait is never shortened: one the device asked to extend (§5.10) stays.
    pub fn on_report_data(&mut self, ump: Ump, now: Instant) {
        let Some(report) = self.report.as_mut() else {
            return;
        };
        let address = report.request.scope.device_id();
        let of_the_report = match ump.decode() {
            Ok(Message::Midi1ChannelVoice(from, _) | Message::Midi2ChannelVoice(from, _)) => {
                match address {
                    DeviceId::Channel(channel) => from.channel == channel,
                    DeviceId::Group | DeviceId::FunctionBlock => true,
                }
            }
            Ok(Message::System(_, system::Message::Common(common))) => {
                address == DeviceId::FunctionBlock
                    && matches!(
                        common,
                        Common::QuarterFrame(_)
                            | Common::SongPositionPointer(_)
                            | Common::SongSelect(_)
                    )
            }
            _ => false,
        };
        if of_the_report && matches!(report.stage, Stage::Reporting) {
            // `None` never ends.
            report.wait = report
                .wait
                .zip(now.checked_add(self.reply_timeout))
                .map(|(wait, again)| wait.max(again));
        }
    }

    /// Ends every wait that has run out at `now`, and reports each one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::process_inquiry::{Event, Initiator};
    /// # use tutti_ump::Instant;
    /// #
    /// # let own = Muid::new(0x42).unwrap();
    /// # let synth = Muid::new(0x43).unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let mut out: Vec<Action<Event>> = Vec::new();
    /// # let mut initiator = Initiator::new(own, synth, Duration::from_secs(1), now, &mut out);
    /// out.clear();
    /// // Nothing arrived in the second.
    /// initiator.on_timeout(Instant::from_micros(1_000_000), &mut out);
    /// assert_eq!(out.len(), 1);
    /// assert_eq!(initiator.deadline(), None);
    /// ```
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        if self.capabilities.on_timeout(now) {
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
