//! A source device with its receiver, and an initiator with one of its own.

use core::num::NonZeroUsize;
use std::time::Duration;

use tutti_midi_ci::Action;
use tutti_midi_ci::device::{Device, Event};
use tutti_midi_ci::discovery::{Categories, ReceivableMaximumSysExMessageSize};
use tutti_midi_ci::header::{DeviceId, Muid};
use tutti_midi_ci::message::{Decoded, Message};
use tutti_midi_ci::process_inquiry::{
    self, ChannelControllerMessages, Initiator, MessageDataControl, NoteDataMessages, ReportItem,
    ReportRequest, ReportResponder, ReportScope, ReportSources, SystemMessages,
};
use tutti_midi_ci::tutti_midi_receiver::{
    ChannelSettings, Config, Receiver, ReportState, midi1::receiver as midi1_receiver,
};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::system;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::midi2::ChannelVoice;
use tutti_ump::stream::Protocol;
use tutti_ump::{Group, Instant, Message as UmpMessage, Ump};

pub(crate) const NOW: Instant = Instant::from_micros(0);
const TIMEOUT: Duration = Duration::from_secs(3);

/// The initiator's MUID.
pub(crate) fn asker() -> Muid {
    Muid::new(0x0100_0001).unwrap()
}

pub(crate) fn channel(number: u8) -> MidiChannel {
    MidiChannel::new(number).unwrap()
}

pub(crate) fn group(number: u8) -> Group {
    Group::new(number).unwrap()
}

pub(crate) fn note(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

pub(crate) fn controller(number: u8) -> ControllerNumber {
    ControllerNumber::new(number).unwrap()
}

pub(crate) fn u7(value: u8) -> U7 {
    U7::new(value).unwrap()
}

pub(crate) fn u14(value: u16) -> U14 {
    U14::new(value).unwrap()
}

pub(crate) fn config() -> Config {
    let notes = midi1_receiver::Config::new(NonZeroUsize::new(16).unwrap());
    let mut config = Config::new(notes, ChannelSettings::DEFAULT);
    config.reads_nrpn = true;
    config
}

/// A receiver of `group` and what names its notes.
pub(crate) struct Instrument {
    pub(crate) receiver: Receiver<u32>,
    next: u32,
}

impl Instrument {
    pub(crate) fn new(on: Group) -> Self {
        Self::with_config(on, config())
    }

    pub(crate) fn with_config(on: Group, config: Config) -> Self {
        Self {
            receiver: Receiver::new(on, config),
            next: 0,
        }
    }

    /// A MIDI 2.0 message.
    pub(crate) fn play(&mut self, on: MidiChannel, message: ChannelVoice) {
        self.next += 1;
        self.receiver.receive(on, message, self.next, |_| None);
    }

    /// A MIDI 1.0 message.
    pub(crate) fn play_midi1(&mut self, on: MidiChannel, message: channel_voice::Message) {
        if let Some(read) = self.receiver.translate(on, message) {
            self.play(on, read);
        }
    }

    pub(crate) fn cc(&mut self, on: MidiChannel, number: u8, value: u8) {
        self.play_midi1(
            on,
            channel_voice::Message::ControlChange {
                controller: controller(number),
                value: u7(value),
            },
        );
    }

    /// A packet of a report.
    pub(crate) fn take(&mut self, packet: Ump) {
        match packet.decode().unwrap() {
            UmpMessage::Midi1ChannelVoice(to, message) => self.play_midi1(to.channel, message),
            UmpMessage::Midi2ChannelVoice(to, message) => self.play(to.channel, message),
            UmpMessage::System(_, system::Message::Common(message)) => {
                self.receiver.receive_system(message);
            }
            other => panic!("a report does not carry {other:?}"),
        }
    }

    /// The active notes: what each was started with.
    pub(crate) fn active(&self) -> Vec<(MidiChannel, NoteNumber, u16, String)> {
        let mut notes: Vec<_> = self
            .receiver
            .channel_notes()
            .active_notes()
            .map(|(on, key)| {
                let data = key.velocity;
                (
                    on,
                    key.key,
                    data.velocity.get(),
                    format!("{:?}", data.attribute),
                )
            })
            .collect();
        notes.sort();
        notes
    }

    pub(crate) fn state(&self) -> ReportState {
        let mut state = ReportState::new(config());
        self.receiver.report_state_into(&mut state).unwrap();
        state
    }
}

/// The device that answers.
pub(crate) fn device() -> Device<impl FnMut() -> u32> {
    let zero = U7::MIN;
    let identity = IdentityReply {
        manufacturer: ManufacturerId::try_from([u7(0x7D), zero, zero]).unwrap(),
        family_code: U14::MIN,
        family_member_code: U14::MIN,
        software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    };
    let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    let mut muid = 100;
    Device::builder(identity, size, 8)
        .categories(Categories::PROCESS_INQUIRY)
        .unwrap()
        .start(
            move || {
                muid += 1;
                muid
            },
            NOW,
            &mut Vec::new(),
        )
}

/// A CI message as it arrives: encoded, then decoded.
pub(crate) fn wire(message: &Message) -> Decoded {
    Message::decode(message.encode().payload())
}

/// Every kind at `address`.
pub(crate) fn everything(address: DeviceId) -> ReportScope {
    ReportScope::from_wire(
        address,
        match address {
            DeviceId::FunctionBlock => SystemMessages::all().bits(),
            _ => 0,
        },
        ChannelControllerMessages::all().bits(),
        NoteDataMessages::all().bits(),
    )
    .unwrap()
}

/// The arguments of an accepted inquiry.
pub(crate) fn inquiry(
    device: &mut Device<impl FnMut() -> u32>,
    control: MessageDataControl,
    scope: ReportScope,
) -> (Initiator, Muid, MessageDataControl, ReportScope) {
    let mut out = Vec::new();
    let mut initiator = Initiator::new(asker(), device.muid(), TIMEOUT, NOW, &mut out);
    out.clear();
    initiator
        .request_midi_message_report(ReportRequest { control, scope }, NOW, &mut out)
        .unwrap();
    let [Action::Send(sent)] = &out[..] else {
        panic!("one inquiry: {out:?}");
    };
    let mut events = Vec::new();
    device.on_message(&wire(sent), NOW, &mut events);
    let [
        Action::Event(Event::MidiMessageReportInquiry {
            peer,
            message_data_control,
            scope,
        }),
    ] = events[..]
    else {
        panic!("one inquiry event: {events:?}");
    };
    (initiator, peer, message_data_control, scope)
}

/// Everything a Responder has to send.
pub(crate) fn drain(
    responder: &mut ReportResponder,
    sources: &ReportSources<'_>,
) -> Vec<ReportItem> {
    let items: Vec<_> = core::iter::from_fn(|| responder.next_item(sources))
        .take(10_000)
        .collect();
    assert!(!responder.is_pending());
    items
}

/// Gives the items to `initiator`, and returns what it reports of them.
pub(crate) fn deliver(
    initiator: &mut Initiator,
    items: &[ReportItem],
) -> Vec<process_inquiry::Event> {
    let mut events = Vec::new();
    for item in items {
        let mut out = Vec::new();
        match item {
            ReportItem::Ci(message) => initiator.on_message(&wire(message), NOW, &mut out),
            ReportItem::Midi(packet) => initiator.on_report_data(*packet, NOW),
        }
        events.extend(out.into_iter().filter_map(|action| match action {
            Action::Event(event) => Some(event),
            Action::Send(_) => None,
        }));
    }
    events
}

/// One whole report of `sources`: the inquiry, then everything sent for it.
pub(crate) fn report(
    protocol: Protocol,
    arrived_on: Group,
    control: MessageDataControl,
    scope: ReportScope,
    sources: &ReportSources<'_>,
) -> (Initiator, Vec<ReportItem>) {
    let mut device = device();
    let (initiator, peer, control, scope) = inquiry(&mut device, control, scope);
    let mut responder = ReportResponder::new(protocol);
    responder
        .begin(&device, peer, control, scope, arrived_on, sources)
        .unwrap();
    (initiator, drain(&mut responder, sources))
}

pub(crate) fn packets(items: &[ReportItem]) -> Vec<Ump> {
    items
        .iter()
        .filter_map(|item| match item {
            ReportItem::Midi(packet) => Some(*packet),
            ReportItem::Ci(_) => None,
        })
        .collect()
}

pub(crate) fn channels(numbers: &[u8]) -> Set<MidiChannel> {
    numbers.iter().map(|&number| channel(number)).collect()
}
