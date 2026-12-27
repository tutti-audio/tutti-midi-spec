//! The answer to a MIDI Message Report inquiry (M2-101 §9.4 to §9.8): the Reply, the channel
//! voice and system messages of the state, and the End, one item at a time.
//!
//! What a report says about one Channel, and in which order, is the receiver's
//! ([`ReportState::next_report`]). This module has the transaction around it: the CI messages,
//! the Channels and Groups and their order, the refusals and the early ends.

use tutti_midi_receiver::{
    ChannelKind, ChannelSettings, NoteKind, ReportAmount, ReportCursor, ReportKinds, ReportRequest,
    ReportState, SystemKind,
};
use tutti_midi_set::Set;
use tutti_midi1::MidiChannel;
use tutti_ump::stream::Protocol;
use tutti_ump::{Group, Ump};

use super::{
    ChannelControllerMessages, EndOfMidiMessageReport, Message as ProcessMessage,
    MessageDataControl, MidiMessageReportInquiry, MidiMessageReportReply, NoteDataMessages,
    ReportScope, SystemMessages,
};
use crate::device::Device;
use crate::header::{DeviceId, Header, Muid};
use crate::management;
use crate::message::{self, Decoded, MESSAGE_FORMAT_VERSION, nak_message};
use crate::nak;
use crate::property_exchange::Role;

/// The System Messages bits of the wire and the receiver's kinds (M2-101 Table 43).
const SYSTEM: [(SystemMessages, SystemKind); 3] = [
    (SystemMessages::MTC_QUARTER_FRAME, SystemKind::TimeCode),
    (SystemMessages::SONG_POSITION, SystemKind::SongPosition),
    (SystemMessages::SONG_SELECT, SystemKind::SongSelect),
];

/// The Channel Controller Messages bits of the wire and the receiver's kinds (M2-101 Table 43).
const CONTROLLERS: [(ChannelControllerMessages, ChannelKind); 6] = [
    (ChannelControllerMessages::PITCHBEND, ChannelKind::PitchBend),
    (
        ChannelControllerMessages::CONTROL_CHANGE,
        ChannelKind::ControlChange,
    ),
    (
        ChannelControllerMessages::REGISTERED_CONTROLLER,
        ChannelKind::Registered,
    ),
    (
        ChannelControllerMessages::ASSIGNABLE_CONTROLLER,
        ChannelKind::Assignable,
    ),
    (
        ChannelControllerMessages::PROGRAM_CHANGE,
        ChannelKind::Program,
    ),
    (
        ChannelControllerMessages::CHANNEL_PRESSURE,
        ChannelKind::Pressure,
    ),
];

/// The Note Data Messages bits of the wire and the receiver's kinds (M2-101 Table 43).
const NOTES: [(NoteDataMessages, NoteKind); 5] = [
    (NoteDataMessages::NOTES, NoteKind::Notes),
    (NoteDataMessages::POLY_PRESSURE, NoteKind::PolyPressure),
    (
        NoteDataMessages::PER_NOTE_PITCHBEND,
        NoteKind::PerNotePitchBend,
    ),
    (
        NoteDataMessages::REGISTERED_PER_NOTE_CONTROLLER,
        NoteKind::RegisteredPerNote,
    ),
    (
        NoteDataMessages::ASSIGNABLE_PER_NOTE_CONTROLLER,
        NoteKind::AssignablePerNote,
    ),
];

/// The kinds a scope's bitmaps name.
fn report_kinds(scope: &ReportScope) -> ReportKinds {
    ReportKinds {
        system: SYSTEM
            .iter()
            .filter(|(bit, _)| scope.system().contains(*bit))
            .map(|&(_, kind)| kind)
            .collect(),
        channel: CONTROLLERS
            .iter()
            .filter(|(bit, _)| scope.controllers().contains(*bit))
            .map(|&(_, kind)| kind)
            .collect(),
        note: NOTES
            .iter()
            .filter(|(bit, _)| scope.notes().contains(*bit))
            .map(|&(_, kind)| kind)
            .collect(),
    }
}

/// The bitmaps that name `kinds`, at `address`. System kinds have no bit away from the Function
/// Block.
fn report_scope(address: DeviceId, kinds: ReportKinds) -> ReportScope {
    let system = SYSTEM
        .iter()
        .filter(|&&(_, kind)| kinds.system.contains(kind))
        .fold(SystemMessages::empty(), |bits, &(bit, _)| bits | bit);
    let controllers = CONTROLLERS
        .iter()
        .filter(|&&(_, kind)| kinds.channel.contains(kind))
        .fold(ChannelControllerMessages::empty(), |bits, &(bit, _)| {
            bits | bit
        });
    let notes = NOTES
        .iter()
        .filter(|&&(_, kind)| kinds.note.contains(kind))
        .fold(NoteDataMessages::empty(), |bits, &(bit, _)| bits | bit);
    match address {
        DeviceId::FunctionBlock => ReportScope::FunctionBlock {
            system,
            controllers,
            notes,
        },
        DeviceId::Group => ReportScope::Group { controllers, notes },
        DeviceId::Channel(channel) => ReportScope::Channel {
            channel,
            controllers,
            notes,
        },
    }
}

/// What a report is read from: the state of each Group of the Function Block with the Channels
/// in use there, and the values that count as default.
///
/// Write each state with [`Receiver::report_state_into`] just before
/// [`ReportResponder::begin`], and do not write it again while
/// [`is_pending`](ReportResponder::is_pending): a report is of one moment.
///
/// [`Receiver::report_state_into`]: tutti_midi_receiver::Receiver::report_state_into
#[derive(Clone, Copy, Debug)]
pub struct ReportSources<'a> {
    /// The Groups by number: `None` for a Group the Function Block does not have. The messages
    /// of a Group carry the Group of the receiver its state was written from.
    pub groups: [Option<(&'a ReportState, Set<MidiChannel>)>; 16],
    /// The values that count as default in a report of the non-default ones
    /// ([`ReportRequest::defaults`]).
    pub defaults: &'a ChannelSettings,
}

impl<'a> ReportSources<'a> {
    /// Creates the sources of a Function Block with no Group yet.
    #[must_use]
    pub const fn new(defaults: &'a ChannelSettings) -> Self {
        Self {
            groups: [None; 16],
            defaults,
        }
    }

    /// Adds `group`, read from `state`, with its `channels` in use.
    #[must_use]
    pub fn with_group(
        mut self,
        group: Group,
        state: &'a ReportState,
        channels: Set<MidiChannel>,
    ) -> Self {
        self.groups[group.index()] = Some((state, channels));
        self
    }
}

/// How a report that is ended early is refused (M2-101 §9.8.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Abort {
    /// The inquiry is terminated: status `0x20`.
    Terminate,
    /// Something went wrong and the peer can ask again: status `0x40`.
    Retry,
}

/// One thing to send to the peer. Send the items in the order they come, on one connection
/// (M2-101 §9.8.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ReportItem {
    /// A MIDI-CI message: the Reply, the End or a NAK.
    Ci(message::Message),
    /// A message of the report, in one packet.
    Midi(Ump),
}

/// Where a report's messages have come to: one Channel of one Group.
#[derive(Clone, Copy, Debug)]
struct Place {
    group: Group,
    channel: MidiChannel,
    /// The kinds read here: the system kinds only at a Group's first place.
    kinds: ReportKinds,
    cursor: ReportCursor,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    Reply,
    Messages(Place),
    End,
}

#[derive(Debug)]
struct Report {
    peer: Muid,
    /// The preamble of this device's messages of the report, on the inquiry's Device ID.
    header: Header,
    /// `None` for an inquiry that asks for the Reply and the End alone.
    amount: Option<ReportAmount>,
    /// What the Reply names.
    kinds: ReportKinds,
    arrived_on: Group,
    stage: Stage,
}

/// The Responder of one MIDI Message Report at a time (M2-101 §9.4 to §9.8).
///
/// Give it each [`Event::MidiMessageReportInquiry`] with [`begin`](Self::begin), then take what
/// to send with [`next_item`](Self::next_item), as many at a time as you have room for. Give it
/// the messages that arrive with [`on_message`](Self::on_message), so that a NAK ends the report.
/// It has a fixed size, and allocates nothing.
///
/// A report that a NAK, [`abort`](Self::abort) or a second inquiry of the same peer ends early
/// is followed by the Note Off of each Note On that went out and had none.
///
/// [`Event::MidiMessageReportInquiry`]: crate::device::Event::MidiMessageReportInquiry
///
/// # Examples
///
/// ```
/// # use core::num::NonZeroUsize;
/// # use tutti_midi_ci::device::{Device, Event};
/// # use tutti_midi_ci::Muid;
/// # use tutti_ump::Instant;
/// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
/// # use tutti_midi1::sysex::ManufacturerId;
/// # use tutti_midi1::{MidiChannel, U7, U14, receiver as midi1};
/// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// # use tutti_midi_ci::header::DeviceId;
/// # use tutti_midi_ci::tutti_midi_receiver::{ChannelSettings, Config, Receiver, ReportState};
/// # let zero = U7::MIN;
/// # let identity = IdentityReply {
/// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
/// #     family_code: U14::MIN,
/// #     family_member_code: U14::MIN,
/// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
/// # };
/// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// # let now = Instant::from_micros(0);
/// # let mut next_muid = 100;
/// # let device = Device::builder(identity, size, 8)
/// #     .start(move || { next_muid += 1; next_muid }, now, &mut Vec::new());
/// use tutti_midi_ci::process_inquiry::{
///     MessageDataControl, ReportItem, ReportResponder, ReportScope, ReportSources,
/// };
/// use tutti_midi_set::Set;
/// use tutti_ump::{Group, stream::Protocol};
///
/// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
/// # let config = Config::new(notes, ChannelSettings::DEFAULT);
/// let receiver = Receiver::<u32>::new(Group::MIN, config);
/// let mut state = ReportState::new(config);
/// let mut responder = ReportResponder::new(Protocol::Midi2);
///
/// // An inquiry about Channel 1.
/// receiver.report_state_into(&mut state)?;
/// let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
///     Group::MIN,
///     &state,
///     Set::from([MidiChannel::MIN]),
/// );
/// let scope = ReportScope::empty(DeviceId::Channel(MidiChannel::MIN));
/// let peer = Muid::new(0x42).unwrap();
/// responder
///     .begin(&device, peer, MessageDataControl::Full, scope, Group::MIN, &sources)
///     .expect("the Channel is in use");
///
/// let mut sent = 0;
/// while let Some(_item) = responder.next_item(&sources) {
///     sent += 1;
/// }
/// // The inquiry asked for no kind: the Reply and the End.
/// assert_eq!(sent, 2);
/// # Ok::<(), tutti_midi_ci::tutti_midi_receiver::CapacityMismatch>(())
/// ```
#[derive(Debug)]
pub struct ReportResponder {
    protocol: Protocol,
    /// Where a report ended early, and its amount: the Note Offs it still needs are sent before
    /// anything else.
    note_offs: Option<(Place, ReportAmount)>,
    /// The refusal of a report that was aborted. Sent after the Note Offs.
    nak: Option<message::Message>,
    report: Option<Report>,
}

impl ReportResponder {
    /// Creates a Responder that writes its reports in `protocol`, the one the connection uses.
    #[must_use]
    pub const fn new(protocol: Protocol) -> Self {
        Self {
            protocol,
            note_offs: None,
            nak: None,
            report: None,
        }
    }

    /// Returns `true` until [`next_item`](Self::next_item) has nothing left. After a report ends
    /// early it stays so until `next_item` has been asked, though there may be nothing to send.
    #[must_use]
    pub const fn is_pending(&self) -> bool {
        self.report.is_some() || self.note_offs.is_some() || self.nak.is_some()
    }

    /// Accepts an [`Event::MidiMessageReportInquiry`] of `device`, whose fields are `peer`,
    /// `message_data_control` and `scope`, and which arrived on the Group `arrived_on`.
    ///
    /// The same peer asking again on the same Device ID starts over: the Note Offs the old report
    /// still needs come first, then the new Reply.
    ///
    /// # Errors
    ///
    /// The NAK to send instead of a report. Its status is "not in use" (`0x03`) for a Channel or
    /// a Group that `sources` does not have (M2-101 §9.5), and "error, retry" (`0x40`) while
    /// another report is pending. The Responder is then as it was.
    ///
    /// [`Event::MidiMessageReportInquiry`]: crate::device::Event::MidiMessageReportInquiry
    pub fn begin<R: FnMut() -> u32>(
        &mut self,
        device: &Device<R>,
        peer: Muid,
        message_data_control: MessageDataControl,
        scope: ReportScope,
        arrived_on: Group,
        sources: &ReportSources<'_>,
    ) -> Result<(), message::Message> {
        // A report that ended before any Note On has nothing left to send.
        if let Some((mut place, amount)) = self.note_offs
            && place.next_packet(sources, self.protocol, amount).is_none()
        {
            self.note_offs = None;
        }
        let address = scope.device_id();
        let group = sources.groups[arrived_on.index()];
        let in_use = match address {
            DeviceId::Channel(channel) => {
                group.is_some_and(|(_, channels)| channels.contains(channel))
            }
            DeviceId::Group => group.is_some(),
            DeviceId::FunctionBlock => sources.groups.iter().any(Option::is_some),
        };
        if !in_use {
            return Err(device.nak_message_report_inquiry(peer, scope));
        }
        let header = Header {
            device_id: address,
            message_format_version: MESSAGE_FORMAT_VERSION,
            source: device.muid(),
        };
        let starts_over = match &self.report {
            Some(old) => old.peer == peer && old.header.device_id == address,
            None => self.note_offs.is_none() && self.nak.is_none(),
        };
        if !starts_over {
            return Err(refusal(header, peer, nak::Status::Error));
        }
        self.end_report();

        let reportable = sources
            .groups
            .iter()
            .enumerate()
            .filter(|&(number, _)| {
                address == DeviceId::FunctionBlock || number == arrived_on.index()
            })
            .filter_map(|(_, group)| group.as_ref())
            .map(|(state, _)| state.reportable(self.protocol))
            .fold(ReportKinds::default(), |all, one| ReportKinds {
                system: all.system.union(one.system),
                channel: all.channel.union(one.channel),
                note: all.note.union(one.note),
            });
        let asked = report_kinds(&scope);
        self.report = Some(Report {
            peer,
            header,
            amount: match message_data_control {
                MessageDataControl::NoData => None,
                MessageDataControl::NonDefault => Some(ReportAmount::NonDefault),
                MessageDataControl::Full => Some(ReportAmount::Full),
            },
            kinds: ReportKinds {
                system: asked.system.intersection(reportable.system),
                channel: asked.channel.intersection(reportable.channel),
                note: asked.note.intersection(reportable.note),
            },
            arrived_on,
            stage: Stage::Reply,
        });
        Ok(())
    }

    /// Returns the next thing to send, or `None` when nothing is left.
    ///
    /// The order: the Note Offs a report that ended early still needs, and its NAK; then the
    /// Reply, the messages, and the End (M2-101 §9.6 to §9.8). With Device ID `7E` the Channels
    /// in use of the Group go in ascending order, each whole before the next; with `7F` so does
    /// every Group of `sources`, each with its system messages first (§9.7.1).
    ///
    /// Pass the same `sources` until [`is_pending`](Self::is_pending) is `false`.
    pub fn next_item(&mut self, sources: &ReportSources<'_>) -> Option<ReportItem> {
        if let Some(packet) = self.next_note_off(sources) {
            return Some(ReportItem::Midi(packet));
        }
        if let Some(nak) = self.nak.take() {
            return Some(ReportItem::Ci(nak));
        }
        let report = self.report.as_mut()?;
        loop {
            match &mut report.stage {
                Stage::Reply => {
                    let reply = MidiMessageReportReply {
                        message_format_version: report.header.message_format_version,
                        source: report.header.source,
                        destination: report.peer,
                        scope: report_scope(report.header.device_id, report.kinds),
                    };
                    report.stage = report
                        .amount
                        .and_then(|_| report.place_from(sources, 0, 0))
                        .map_or(Stage::End, Stage::Messages);
                    return Some(ci(ProcessMessage::MidiMessageReportReply(reply)));
                }
                Stage::Messages(place) => {
                    if let Some(amount) = report.amount
                        && let Some(packet) = place.next_packet(sources, self.protocol, amount)
                    {
                        return Some(ReportItem::Midi(packet));
                    }
                    let (group, channel) = (place.group.index(), place.channel.index());
                    report.stage = report
                        .place_from(sources, group, channel + 1)
                        .map_or(Stage::End, Stage::Messages);
                }
                Stage::End => {
                    let end = EndOfMidiMessageReport {
                        header: report.header,
                        destination: report.peer,
                    };
                    self.report = None;
                    return Some(ci(ProcessMessage::EndOfMidiMessageReport(end)));
                }
            }
        }
    }

    /// Handles a message that arrived: a NAK of the report from the peer that asked, or the end of
    /// either MUID (M2-101 §5.9, §9.8.1), ends the report. No End is sent, only the Note Offs the
    /// report still needs.
    pub fn on_message(&mut self, decoded: &Decoded) {
        let Some(report) = &self.report else {
            return;
        };
        let Decoded::Message(message::Message::Management(message)) = decoded else {
            return;
        };
        let ends = match message {
            management::Message::Nak(management::Nak {
                header,
                destination,
                nak,
            }) => {
                header.source == report.peer
                    && *destination == report.header.source
                    && [
                        MidiMessageReportInquiry::SUB_ID_2,
                        MidiMessageReportReply::SUB_ID_2,
                        EndOfMidiMessageReport::SUB_ID_2,
                    ]
                    .contains(&nak.original_transaction_sub_id2)
            }
            management::Message::InvalidateMuid(management::InvalidateMuid { target, .. }) => {
                *target == report.peer || *target == report.header.source
            }
            _ => false,
        };
        if ends {
            self.end_report();
        }
    }

    /// Ends the pending report early: [`next_item`](Self::next_item) gives the Note Offs it still
    /// needs, then a NAK with the status of `how` (M2-101 §9.8.1). Does nothing with no report
    /// pending.
    pub fn abort(&mut self, how: Abort) {
        let Some((header, peer)) = self.report.as_ref().map(|r| (r.header, r.peer)) else {
            return;
        };
        let status = match how {
            Abort::Terminate => nak::Status::TerminatesTransaction(Role::Responder),
            Abort::Retry => nak::Status::Error,
        };
        self.end_report();
        self.nak = Some(refusal(header, peer, status));
    }

    /// Drops the report, and keeps the Note Offs that the Channel it was in needs.
    fn end_report(&mut self) {
        if let Some(Report {
            stage: Stage::Messages(mut place),
            amount: Some(amount),
            ..
        }) = self.report.take()
        {
            place.cursor.skip_to_note_offs();
            self.note_offs = Some((place, amount));
        }
    }

    /// The next of the Note Offs of the Channel a report ended in.
    fn next_note_off(&mut self, sources: &ReportSources<'_>) -> Option<Ump> {
        let (place, amount) = self.note_offs.as_mut()?;
        let packet = place.next_packet(sources, self.protocol, *amount);
        if packet.is_none() {
            self.note_offs = None;
        }
        packet
    }
}

impl Place {
    /// The next message of this Channel's report; `None` at its end, or where `sources` no
    /// longer has its Group.
    fn next_packet(
        &mut self,
        sources: &ReportSources<'_>,
        protocol: Protocol,
        amount: ReportAmount,
    ) -> Option<Ump> {
        let (state, _) = sources.groups[self.group.index()]?;
        let request = ReportRequest {
            amount,
            kinds: self.kinds,
            protocol,
            defaults: sources.defaults,
        };
        state.next_report(self.channel, &request, &mut self.cursor)
    }
}

impl Report {
    /// The first place at Channel `channel` of Group `group` or after it: a Channel in use, or,
    /// for a Function Block report with system kinds, a Group that has none.
    fn place_from(
        &self,
        sources: &ReportSources<'_>,
        group: usize,
        channel: usize,
    ) -> Option<Place> {
        let address = self.header.device_id;
        Group::all()
            .skip(group)
            .filter(|&at| address == DeviceId::FunctionBlock || at == self.arrived_on)
            .find_map(|at| {
                let (_, mut channels) = sources.groups[at.index()]?;
                if let DeviceId::Channel(asked) = address {
                    channels = channels.intersection(Set::from([asked]));
                }
                let from = if at.index() == group { channel } else { 0 };
                let first = channels.first();
                let mut kinds = self.kinds;
                let next = if let Some(next) = channels.iter().find(|c| c.index() >= from) {
                    if Some(next) != first {
                        kinds.system = Set::default();
                    }
                    next
                } else if first.is_none() && from == 0 && !kinds.system.is_empty() {
                    // A Group with no Channel in use still has its system messages (§9.5).
                    kinds.channel = Set::default();
                    kinds.note = Set::default();
                    MidiChannel::MIN
                } else {
                    return None;
                };
                Some(Place {
                    group: at,
                    channel: next,
                    kinds,
                    cursor: ReportCursor::default(),
                })
            })
    }
}

fn ci(message: ProcessMessage) -> ReportItem {
    ReportItem::Ci(message::Message::ProcessInquiry(message))
}

/// The NAK of a report's inquiry, on its Device ID.
fn refusal(header: Header, peer: Muid, status: nak::Status) -> message::Message {
    nak_message(
        header,
        peer,
        MidiMessageReportInquiry::SUB_ID_2,
        status,
        None,
    )
}
