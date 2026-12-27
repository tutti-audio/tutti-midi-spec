//! What a report says and in which order (M2-101 §9.5 to §9.8).

use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::message::Message;
use tutti_midi_ci::process_inquiry::{
    self, Abort, ChannelControllerMessages as Controllers, MessageDataControl,
    NoteDataMessages as Notes, ReportEvent, ReportItem, ReportResponder, ReportScope,
    ReportSources, SystemMessages,
};
use tutti_midi_ci::tutti_midi_receiver::{ChannelSettings, midi1::receiver as midi1_receiver};
use tutti_midi_ci::{Muid, management, nak, property_exchange::Role};
use tutti_midi1::channel_mode::NumberOfChannels;
use tutti_midi1::channel_voice;
use tutti_midi1::system::{self, Common, QuarterFrame};
use tutti_ump::midi2::{Attribute, Bank, BendValue, ChannelVoice, ControlValue, Velocity};
use tutti_ump::stream::Protocol;
use tutti_ump::{Group, Message as UmpMessage, Ump};

use crate::rig::*;

/// What one packet of a report says, on one line.
#[derive(Clone, Debug, PartialEq)]
enum Said {
    On(u8, u8),
    Off(u8, u8),
    Cc(u8, u8),
    Program,
    Voice,
    System(Common),
}

fn said(packet: Ump) -> (u8, u8, Said) {
    let group = packet.group().map_or(0, |group| group.get());
    match packet.decode().unwrap() {
        UmpMessage::Midi1ChannelVoice(to, message) => {
            let channel = to.channel.get();
            let said = match message {
                channel_voice::Message::NoteOn { note, .. } => Said::On(channel, note.get()),
                channel_voice::Message::NoteOff { note, .. } => Said::Off(channel, note.get()),
                channel_voice::Message::ControlChange { controller, value } => {
                    Said::Cc(controller.get(), value.get())
                }
                channel_voice::Message::ProgramChange(_) => Said::Program,
                _ => Said::Voice,
            };
            (group, channel, said)
        }
        UmpMessage::Midi2ChannelVoice(to, message) => {
            let channel = to.channel.get();
            let said = match message {
                ChannelVoice::NoteOn { note, .. } => Said::On(channel, note.get()),
                ChannelVoice::NoteOff { note, .. } => Said::Off(channel, note.get()),
                ChannelVoice::ControlChange { controller, value } => {
                    Said::Cc(controller.get(), (value.get() >> 25) as u8)
                }
                ChannelVoice::ProgramChange { .. } => Said::Program,
                _ => Said::Voice,
            };
            (group, channel, said)
        }
        UmpMessage::System(_, system::Message::Common(common)) => (group, 0, Said::System(common)),
        other => panic!("a report does not carry {other:?}"),
    }
}

fn words(items: &[ReportItem]) -> Vec<Said> {
    packets(items)
        .into_iter()
        .map(|packet| said(packet).2)
        .collect()
}

/// The Sub-ID#2 and Device ID of each CI message.
fn ci_messages(items: &[ReportItem]) -> Vec<(u8, DeviceId)> {
    items
        .iter()
        .filter_map(|item| match item {
            ReportItem::Ci(message) => Some((message.sub_id2().get(), message.header().device_id)),
            ReportItem::Midi(_) => None,
        })
        .collect()
}

fn reply_scope(item: &ReportItem) -> ReportScope {
    let ReportItem::Ci(Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportReply(
        reply,
    ))) = item
    else {
        panic!("a Reply: {item:?}");
    };
    reply.scope
}

fn nak_of(item: &ReportItem) -> (DeviceId, u8, nak::Status) {
    let ReportItem::Ci(Message::Management(management::Message::Nak(refusal))) = item else {
        panic!("a NAK: {item:?}");
    };
    (
        refusal.header.device_id,
        refusal.nak.original_transaction_sub_id2.get(),
        refusal.nak.status,
    )
}

/// Every Note On has its Note Off before the End (M2-101 §9.7.2).
fn assert_every_note_on_is_ended(items: &[ReportItem]) {
    let mut on = Vec::new();
    for item in items {
        match item {
            ReportItem::Midi(packet) => match said(*packet) {
                (group, _, Said::On(channel, key)) => on.push((group, channel, key)),
                (group, _, Said::Off(channel, key)) => {
                    on.retain(|&at| at != (group, channel, key));
                }
                _ => {}
            },
            ReportItem::Ci(message) => {
                // 0x44 is End of MIDI Message Report.
                if message.sub_id2().get() == 0x44 {
                    assert_eq!(on, [], "Note Ons without their Note Off at the End");
                }
            }
        }
    }
    assert_eq!(on, []);
}

/// A source played in the MIDI 2.0 Protocol: controllers, program, parameters, notes and
/// per-note values on Channel 3.
fn midi2_source() -> Instrument {
    let mut source = Instrument::new(Group::MIN);
    let on = channel(2);
    let value = ControlValue::new;
    // Omni Off and Poly: told, so that the receiver that reads the report has been told alike.
    source.cc(on, 124, 0);
    source.cc(on, 127, 0);
    source.play(on, ChannelVoice::PitchBend(BendValue::new(0x9000_0001)));
    source.play(
        on,
        ChannelVoice::control_change(controller(7), value(0x1234_5678)),
    );
    source.play(
        on,
        ChannelVoice::control_change(controller(74), value(0xCAFE_0000)),
    );
    source.play(
        on,
        ChannelVoice::ProgramChange {
            program: u7(12),
            bank: Some(Bank {
                msb: u7(1),
                lsb: u7(2),
            }),
        },
    );
    source.play(on, ChannelVoice::ChannelPressure(value(0x4000_0003)));
    let rpn = tutti_midi1::parameter_number::Rpn::new(u7(0), u7(0));
    source.play(
        on,
        ChannelVoice::RegisteredController {
            controller: rpn,
            value: value(0x1800_0000),
        },
    );
    let nrpn = tutti_midi1::parameter_number::Nrpn::new(u7(5), u7(6));
    source.play(
        on,
        ChannelVoice::AssignableController {
            controller: nrpn,
            value: value(0x7777_0000),
        },
    );
    source.play(
        on,
        ChannelVoice::NoteOn {
            note: note(60),
            velocity: Velocity::new(0xABCD),
            attribute: Attribute::ManufacturerSpecific(0x0102),
        },
    );
    source.play(on, ChannelVoice::note_on(note(64), Velocity::new(0x0001)));
    source.play(
        on,
        ChannelVoice::PolyPressure {
            note: note(60),
            value: value(0x2222_2222),
        },
    );
    source.play(
        on,
        ChannelVoice::PerNotePitchBend {
            note: note(60),
            value: BendValue::new(0x8100_0000),
        },
    );
    source
}

/// The same, as a MIDI 1.0 cable brings it.
fn midi1_source() -> Instrument {
    let mut source = Instrument::new(Group::MIN);
    let on = channel(2);
    source.cc(on, 124, 0);
    source.cc(on, 127, 0);
    source.play_midi1(on, channel_voice::Message::PitchBend(u14(0x2345)));
    source.cc(on, 1, 11);
    source.cc(on, 33, 12);
    source.cc(on, 7, 100);
    source.cc(on, 39, 3);
    source.cc(on, 74, 90);
    source.cc(on, 0, 1);
    source.cc(on, 32, 2);
    source.play_midi1(on, channel_voice::Message::ProgramChange(u7(12)));
    source.play_midi1(on, channel_voice::Message::ChannelPressure(u7(33)));
    // RPN 0/0, then NRPN 5/6, each with its data.
    for (number, data) in [
        (101, 0),
        (100, 0),
        (6, 24),
        (38, 0),
        (99, 5),
        (98, 6),
        (6, 70),
        (38, 1),
    ] {
        source.cc(on, number, data);
    }
    // The Null Function ends both selections, as it ends them in a report.
    for number in [101, 100, 99, 98] {
        source.cc(on, number, 127);
    }
    source.play_midi1(on, channel_voice::Message::note_on(note(60), u7(101)));
    source.play_midi1(on, channel_voice::Message::note_on(note(64), u7(1)));
    source.play_midi1(
        on,
        channel_voice::Message::PolyphonicKeyPressure {
            note: note(60),
            pressure: u7(44),
        },
    );
    source
}

/// The source's values arrive in the Initiator's receiver, over a real Initiator and Device.
fn ends_with_the_source_values(protocol: Protocol, source: &Instrument) {
    let on = channel(2);
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[2]),
    );
    let scope = everything(DeviceId::Channel(on));
    let (mut initiator, items) = report(
        protocol,
        Group::MIN,
        MessageDataControl::NonDefault,
        scope,
        &sources,
    );

    let events = deliver(&mut initiator, &items);
    assert!(matches!(
        events[..],
        [
            process_inquiry::Event::Report(Ok(ReportEvent::Begin { .. })),
            process_inquiry::Event::Report(Ok(ReportEvent::End)),
        ]
    ));
    assert!(!initiator.is_pending());
    assert_every_note_on_is_ended(&items);

    let mut mirror = Instrument::new(Group::MIN);
    let mut at_the_notes = Vec::new();
    for packet in packets(&items) {
        if matches!(said(packet).2, Said::Off(..)) && at_the_notes.is_empty() {
            at_the_notes = mirror.active();
        }
        mirror.take(packet);
    }
    assert_eq!(at_the_notes, source.active());
    assert_eq!(at_the_notes.len(), 2);
    assert_eq!(mirror.active(), []);

    let (got, wanted) = (&mirror.receiver, &source.receiver);
    assert_eq!(got.channel(on), wanted.channel(on));
    assert_ne!(got.channel(on), &ChannelSettings::DEFAULT);
    assert_eq!(
        got.parameters(on).collect::<Vec<_>>(),
        wanted.parameters(on).collect::<Vec<_>>()
    );
    assert_eq!(wanted.parameters(on).count(), 1);
    for key in [60, 64] {
        assert_eq!(
            got.per_note_values(on, note(key)).collect::<Vec<_>>(),
            wanted.per_note_values(on, note(key)).collect::<Vec<_>>()
        );
    }
    assert!(wanted.per_note_values(on, note(60)).count() >= 1);
}

/// The MIDI 2.0 Protocol: every value at its full width, the attribute of a Note On, the bank
/// inside the Program Change.
///
/// Spec: m2-101/9.6#1, m2-101/9.7#1, m2-101/9.7.2#13, m2-101/9.7.2#15, m2-101/9.7.2#16, m2-101/9.8#1
#[test]
fn a_midi_2_report_brings_the_source_values() {
    let source = midi2_source();
    ends_with_the_source_values(Protocol::Midi2, &source);
}

/// The MIDI 1.0 Protocol: the bank goes before the Program Change, and each Note On has its
/// original velocity.
///
/// Spec: m2-101/9.6#1, m2-101/9.7#1, m2-101/9.7.2#11, m2-101/9.7.2#14, m2-101/9.7.2#16, m2-101/9.8#1
#[test]
fn a_midi_1_report_brings_the_source_values() {
    let source = midi1_source();
    ends_with_the_source_values(Protocol::Midi1, &source);
}

/// The packets of a NonDefault report of Channel 3 in the MIDI 1.0 Protocol.
fn midi1_words(source: &Instrument, scope: ReportScope) -> Vec<Said> {
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[2]),
    );
    let (_, items) = report(
        Protocol::Midi1,
        Group::MIN,
        MessageDataControl::NonDefault,
        scope,
        &sources,
    );
    words(&items)
}

fn only(controllers: Controllers, notes: Notes) -> ReportScope {
    ReportScope::Channel {
        channel: channel(2),
        controllers,
        notes,
    }
}

/// Each paired MSB is followed by its LSB; the other controllers go by number; the Mode is the
/// two messages of the current one; Bank Select and the parameter numbers are not Control
/// Changes of their own.
///
/// Spec: m2-101/9.7.2#2, m2-101/9.7.2#4, m2-101/9.7.2#5, m2-101/9.7.2#7, m2-101/9.7.2#8
#[test]
fn the_control_changes_of_a_report() {
    let mut source = midi1_source();
    source.cc(channel(2), 119, 7);
    source.cc(channel(2), 122, 0);
    let sent = midi1_words(&source, only(Controllers::CONTROL_CHANGE, Notes::empty()));
    assert_eq!(
        sent,
        [
            Said::Cc(1, 11),
            Said::Cc(33, 12),
            Said::Cc(7, 100),
            Said::Cc(39, 3),
            Said::Cc(74, 90),
            Said::Cc(119, 7),
            Said::Cc(122, 0),
            // Omni Off and Poly Mode On, the power-up mode of these channels.
            Said::Cc(124, 0),
            Said::Cc(127, 0),
        ]
    );
}

/// Mono Mode On says how many channels the device plays on: M as far as its 4 voices go, and all
/// of them for an M of 0 (MIDI 1.0 Detailed Specification p. 23).
///
/// Spec: m2-101/9.7.2#6
#[test]
fn mono_mode_is_reported_with_its_channel_count() {
    let four = NumberOfChannels::new(4).unwrap();
    let instrument = midi1_receiver::Instrument::new(channel(0))
        .with_mode_4(midi1_receiver::Mode4::Voices(four));
    let mut config = config();
    config.channel_notes = config
        .channel_notes
        .with_basic_channels(midi1_receiver::BasicChannels::One(instrument));
    for (asked, count) in [(1, 1), (3, 3), (7, 4), (0, 4)] {
        let mut source = Instrument::with_config(Group::MIN, config);
        // Omni Off, then Mono Mode On.
        source.cc(channel(0), 124, 0);
        source.cc(channel(0), 126, asked);
        let state = source.state();
        let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
            Group::MIN,
            &state,
            channels(&[0]),
        );
        let scope = ReportScope::Channel {
            channel: channel(0),
            controllers: Controllers::CONTROL_CHANGE,
            notes: Notes::empty(),
        };
        let (_, items) = report(
            Protocol::Midi1,
            Group::MIN,
            MessageDataControl::NonDefault,
            scope,
            &sources,
        );
        assert_eq!(words(&items), [Said::Cc(124, 0), Said::Cc(126, count)]);
    }
}

/// In the MIDI 1.0 Protocol the RPNs end with the Null Function, and so do the NRPNs.
///
/// Spec: m2-101/9.7.2#9, m2-101/9.7.2#10
#[test]
fn the_null_function_follows_the_midi_1_parameters() {
    let source = midi1_source();
    let registered = midi1_words(
        &source,
        only(Controllers::REGISTERED_CONTROLLER, Notes::empty()),
    );
    assert_eq!(
        registered,
        [
            Said::Cc(101, 0),
            Said::Cc(100, 0),
            Said::Cc(6, 24),
            Said::Cc(38, 0),
            Said::Cc(101, 127),
            Said::Cc(100, 127),
        ]
    );
    let assignable = midi1_words(
        &source,
        only(Controllers::ASSIGNABLE_CONTROLLER, Notes::empty()),
    );
    assert_eq!(
        assignable,
        [
            Said::Cc(99, 5),
            Said::Cc(98, 6),
            Said::Cc(6, 70),
            Said::Cc(38, 1),
            Said::Cc(99, 127),
            Said::Cc(98, 127),
        ]
    );
}

/// With a bank selected, Bank Select MSB and LSB go before the Program Change; a device that
/// was never sent one sends the Program Change alone.
///
/// Spec: m2-101/9.7.2#11, m2-101/9.7.2#12
#[test]
fn bank_select_goes_before_a_midi_1_program_change() {
    let program = only(Controllers::PROGRAM_CHANGE, Notes::empty());
    assert_eq!(
        midi1_words(&midi1_source(), program),
        [Said::Cc(0, 1), Said::Cc(32, 2), Said::Program]
    );
    let mut plain = Instrument::new(Group::MIN);
    plain.play_midi1(channel(2), channel_voice::Message::ProgramChange(u7(12)));
    assert_eq!(midi1_words(&plain, program), [Said::Program]);
}

/// Time code goes as its eight quarter frames, once per Group.
///
/// Spec: m2-101/9.7.2#1
#[test]
fn time_code_is_reported_as_eight_quarter_frames() {
    let mut source = Instrument::new(Group::MIN);
    // The eight pieces of one time, each with its Message Type in the high nibble.
    let frames = [0x04, 0x10, 0x23, 0x30, 0x42, 0x50, 0x61, 0x72]
        .map(|data| QuarterFrame::from_data(u7(data)));
    for frame in frames {
        source.receiver.receive_system(Common::QuarterFrame(frame));
    }
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[0, 1]),
    );
    let scope = ReportScope::FunctionBlock {
        system: SystemMessages::MTC_QUARTER_FRAME,
        controllers: Controllers::empty(),
        notes: Notes::empty(),
    };
    let (_, items) = report(
        Protocol::Midi2,
        Group::MIN,
        MessageDataControl::NonDefault,
        scope,
        &sources,
    );
    let wanted: Vec<_> = frames
        .into_iter()
        .map(|frame| Said::System(Common::QuarterFrame(frame)))
        .collect();
    assert_eq!(words(&items), wanted);
}

/// The kinds go in the order of the bitmaps: the controllers, then all notes, then Poly
/// Pressure, then the per-note values, then the Note Offs.
///
/// Spec: m2-101/9.7.1#2
#[test]
fn the_kinds_go_in_the_order_of_the_bitmaps() {
    let source = midi2_source();
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[2]),
    );
    let scope = everything(DeviceId::Channel(channel(2)));
    let (_, items) = report(
        Protocol::Midi2,
        Group::MIN,
        MessageDataControl::NonDefault,
        scope,
        &sources,
    );
    let kinds: Vec<_> = packets(&items)
        .into_iter()
        .map(|packet| {
            let Ok(UmpMessage::Midi2ChannelVoice(_, message)) = packet.decode() else {
                panic!("a voice message");
            };
            match message {
                ChannelVoice::PitchBend { .. } => 0,
                ChannelVoice::ControlChange { .. } => 1,
                ChannelVoice::RegisteredController { .. } => 2,
                ChannelVoice::AssignableController { .. } => 3,
                ChannelVoice::ProgramChange { .. } => 4,
                ChannelVoice::ChannelPressure { .. } => 5,
                ChannelVoice::NoteOn { .. } => 6,
                ChannelVoice::PolyPressure { .. } => 7,
                ChannelVoice::PerNotePitchBend { .. } => 8,
                ChannelVoice::NoteOff { .. } => 9,
                other => panic!("not told: {other:?}"),
            }
        })
        .collect();
    let mut sorted = kinds.clone();
    sorted.sort_unstable();
    assert_eq!(kinds, sorted);
    sorted.dedup();
    assert_eq!(sorted, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
}

/// A full report has a Note On or a Note Off for every Note Number.
///
/// Spec: m2-101/9.5.1#1
#[test]
fn a_full_report_names_every_note() {
    let source = midi1_source();
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[2]),
    );
    let scope = only(Controllers::empty(), Notes::NOTES);
    let (_, items) = report(
        Protocol::Midi1,
        Group::MIN,
        MessageDataControl::Full,
        scope,
        &sources,
    );
    let sent = words(&items);
    for key in 0..128 {
        let named = sent.contains(&Said::On(2, key)) || sent.contains(&Said::Off(2, key));
        assert!(named, "Note Number {key}");
    }
    assert_every_note_on_is_ended(&items);
}

/// The Reply names the kinds that are asked for and can be sent, on the inquiry's Device ID,
/// and nothing else is sent. MIDI 1.0 has no per-note pitch bend or controller.
///
/// Spec: m2-101/9.6#2, m2-101/9.6#4, m2-101/9.6#5
#[test]
fn the_reply_names_what_is_sent() {
    let source = midi2_source();
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[2]),
    );
    let asked = only(
        Controllers::CONTROL_CHANGE,
        Notes::NOTES | Notes::PER_NOTE_PITCHBEND,
    );
    for (protocol, notes) in [
        (Protocol::Midi2, Notes::NOTES | Notes::PER_NOTE_PITCHBEND),
        (Protocol::Midi1, Notes::NOTES),
    ] {
        let (_, items) = report(
            protocol,
            Group::MIN,
            MessageDataControl::NonDefault,
            asked,
            &sources,
        );
        assert_eq!(
            reply_scope(&items[0]),
            only(Controllers::CONTROL_CHANGE, notes)
        );
        assert_eq!(
            ci_messages(&items),
            [
                (0x43, DeviceId::Channel(channel(2))),
                (0x44, DeviceId::Channel(channel(2)))
            ]
        );
        for packet in packets(&items) {
            let word = said(packet).2;
            let per_note_bend = protocol == Protocol::Midi2 && word == Said::Voice;
            assert!(
                matches!(word, Said::On(..) | Said::Off(..) | Said::Cc(..)) || per_note_bend,
                "not asked for: {word:?}"
            );
        }
    }
}

/// Data control `0x00`: the Reply, with the bitmaps a report would have, and the End.
#[test]
fn no_data_is_the_reply_and_the_end() {
    let source = midi2_source();
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[2]),
    );
    let scope = everything(DeviceId::Group);
    let (_, items) = report(
        Protocol::Midi2,
        Group::MIN,
        MessageDataControl::NoData,
        scope,
        &sources,
    );
    assert_eq!(items.len(), 2);
    assert_eq!(reply_scope(&items[0]), scope);
}

/// Two Groups with notes on two Channels each and a Group with no Channel in use, each with a
/// song selected.
fn block() -> [Instrument; 3] {
    let mut instruments = [0, 1, 2].map(|number| Instrument::new(group(number)));
    for (number, instrument) in (0..).zip(&mut instruments) {
        instrument
            .receiver
            .receive_system(Common::SongSelect(u7(number)));
        for on in [9, 3] {
            instrument.play(
                channel(on),
                ChannelVoice::note_on(note(60 + number), Velocity::new(0x8000)),
            );
        }
    }
    instruments
}

/// Device ID `7F`: every Group in ascending order, each whole before the next; in each, its
/// system messages, then its Channels in ascending order; one Reply and one End. `7E`: the
/// Channels of the Group the inquiry arrived on, without system messages.
///
/// Spec: m2-101/9.5#5, m2-101/9.6#6, m2-101/9.7.1#3, m2-101/9.7.1#4, m2-101/9.7.1#5, m2-101/9.7.1#6
#[test]
fn the_groups_and_channels_of_a_function_block() {
    let instruments = block();
    let states = instruments.each_ref().map(Instrument::state);
    let sources = ReportSources::new(&ChannelSettings::DEFAULT)
        .with_group(group(2), &states[2], channels(&[]))
        .with_group(group(1), &states[1], channels(&[9, 3]))
        .with_group(group(0), &states[0], channels(&[9, 3]));
    let song = |number: u8| Said::System(Common::SongSelect(u7(number)));
    let notes_of = |group: u8, on: u8| {
        let key = 60 + group;
        [
            (group, on, Said::On(on, key)),
            (group, on, Said::Off(on, key)),
        ]
    };
    let scope = ReportScope::FunctionBlock {
        system: SystemMessages::SONG_SELECT,
        controllers: Controllers::empty(),
        notes: Notes::NOTES,
    };
    let (_, items) = report(
        Protocol::Midi2,
        group(1),
        MessageDataControl::NonDefault,
        scope,
        &sources,
    );
    let wanted: Vec<_> = [(0, 0, song(0))]
        .into_iter()
        .chain(notes_of(0, 3))
        .chain(notes_of(0, 9))
        .chain([(1, 0, song(1))])
        .chain(notes_of(1, 3))
        .chain(notes_of(1, 9))
        .chain([(2, 0, song(2))])
        .collect();
    let sent: Vec<_> = packets(&items).into_iter().map(said).collect();
    assert_eq!(sent, wanted);
    assert_eq!(
        ci_messages(&items),
        [
            (0x43, DeviceId::FunctionBlock),
            (0x44, DeviceId::FunctionBlock)
        ]
    );

    let (_, items) = report(
        Protocol::Midi2,
        group(1),
        MessageDataControl::NonDefault,
        everything(DeviceId::Group),
        &sources,
    );
    let channel_notes: Vec<_> = packets(&items)
        .into_iter()
        .map(said)
        .filter(|(.., word)| matches!(word, Said::On(..) | Said::Off(..) | Said::System(_)))
        .collect();
    let wanted: Vec<_> = notes_of(1, 3).into_iter().chain(notes_of(1, 9)).collect();
    assert_eq!(channel_notes, wanted);
    assert_eq!(
        ci_messages(&items),
        [(0x43, DeviceId::Group), (0x44, DeviceId::Group)]
    );

    // A Channel's Device ID reports that Channel alone.
    let (_, items) = report(
        Protocol::Midi2,
        group(1),
        MessageDataControl::NonDefault,
        everything(DeviceId::Channel(channel(9))),
        &sources,
    );
    let channel_notes: Vec<_> = packets(&items)
        .into_iter()
        .map(said)
        .filter(|(.., word)| matches!(word, Said::On(..) | Said::Off(..) | Said::System(_)))
        .collect();
    assert_eq!(channel_notes, notes_of(1, 9));
}

/// A Channel or a Group the Function Block does not use is refused with "not in use".
///
/// Spec: m2-101/9.5#6
#[test]
fn a_channel_not_in_use_is_refused() {
    let source = midi1_source();
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[2]),
    );
    let none = ReportSources::new(&ChannelSettings::DEFAULT);
    for (scope, arrived_on, sources) in [
        (
            everything(DeviceId::Channel(channel(3))),
            Group::MIN,
            &sources,
        ),
        (
            everything(DeviceId::Channel(channel(2))),
            group(1),
            &sources,
        ),
        (everything(DeviceId::Group), group(1), &sources),
        (everything(DeviceId::FunctionBlock), Group::MIN, &none),
    ] {
        let mut device = device();
        let (_, peer, control, scope) = inquiry(&mut device, MessageDataControl::Full, scope);
        let mut responder = ReportResponder::new(Protocol::Midi1);
        let refused = responder
            .begin(&device, peer, control, scope, arrived_on, sources)
            .unwrap_err();
        assert_eq!(
            nak_of(&ReportItem::Ci(refused)),
            (scope.device_id(), 0x42, nak::Status::NotInUse)
        );
        assert!(!responder.is_pending());
        assert_eq!(responder.next_item(sources), None);
    }
}

/// A report of Channel 3, taken as far as its `count`th Note On.
struct Running {
    responder: ReportResponder,
    peer: Muid,
    device_muid: Muid,
    sent: Vec<ReportItem>,
}

fn running(sources: &ReportSources<'_>, count: usize) -> Running {
    let mut device = device();
    let scope = everything(DeviceId::Channel(channel(2)));
    let (_, peer, control, scope) = inquiry(&mut device, MessageDataControl::NonDefault, scope);
    let mut responder = ReportResponder::new(Protocol::Midi2);
    responder
        .begin(&device, peer, control, scope, Group::MIN, sources)
        .unwrap();
    let mut sent = Vec::new();
    let mut ons = 0;
    while ons < count {
        let item = responder.next_item(sources).unwrap();
        if let ReportItem::Midi(packet) = &item
            && matches!(said(*packet).2, Said::On(..))
        {
            ons += 1;
        }
        sent.push(item);
    }
    Running {
        responder,
        peer,
        device_muid: device.muid(),
        sent,
    }
}

/// An aborted report sends the Note Offs of the Note Ons that went out, then a NAK with status `0x20` or
/// `0x40`, and no End. Before any Note On, the NAK alone.
///
/// Spec: m2-101/9.8.1#1
#[test]
fn an_aborted_report_ends_its_notes_and_sends_a_nak() {
    let source = midi2_source();
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[2]),
    );
    for (how, status, ons, offs) in [
        (
            Abort::Terminate,
            nak::Status::TerminatesTransaction(Role::Responder),
            1,
            &[Said::Off(2, 60)][..],
        ),
        (
            Abort::Retry,
            nak::Status::Error,
            2,
            &[Said::Off(2, 60), Said::Off(2, 64)][..],
        ),
    ] {
        let mut run = running(&sources, ons);
        run.responder.abort(how);
        let rest = drain(&mut run.responder, &sources);
        let [ends @ .., last] = &rest[..] else {
            panic!("a NAK at least");
        };
        assert_eq!(words(ends), offs);
        assert_eq!(nak_of(last), (DeviceId::Channel(channel(2)), 0x42, status));
    }

    // After the Reply and two controllers, before the first Note On.
    let mut early = running(&sources, 0);
    for _ in 0..3 {
        early.responder.next_item(&sources).unwrap();
    }
    early.responder.abort(Abort::Terminate);
    let rest = drain(&mut early.responder, &sources);
    assert_eq!(rest.len(), 1);
    nak_of(&rest[0]);

    // With nothing pending there is nothing to abort.
    early.responder.abort(Abort::Retry);
    assert!(!early.responder.is_pending());
}

/// A NAK from the peer, or the end of its MUID, ends the report: the Note Offs, and no End.
/// Another sender's NAK changes nothing.
#[test]
fn the_peer_ends_a_report() {
    use tutti_midi_ci::header::Header;
    use tutti_midi_ci::management::StatusMessage;

    let source = midi2_source();
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[2]),
    );
    let naks = |from: Muid, to: Muid, original: u8| {
        Message::Management(management::Message::Nak(management::Nak {
            header: Header::new(from),
            destination: to,
            nak: StatusMessage::new(u7(original), nak::Status::Nak),
        }))
    };
    let gives_up = |from: Muid, target: Muid| {
        Message::Management(management::Message::InvalidateMuid(
            management::InvalidateMuid {
                header: Header::new(from),
                target,
            },
        ))
    };
    let other = Muid::new(0x0100_0009).unwrap();

    let ignored = running(&sources, 1);
    let (peer, own) = (ignored.peer, ignored.device_muid);
    for unrelated in [
        naks(other, own, 0x43),
        naks(peer, other, 0x43),
        // A NAK of a Get Property Data.
        naks(peer, own, 0x34),
        gives_up(peer, other),
    ] {
        let mut run = running(&sources, 1);
        run.responder.on_message(&wire(&unrelated));
        let mut all = run.sent;
        all.extend(drain(&mut run.responder, &sources));
        assert_eq!(ci_messages(&all).len(), 2, "{unrelated:?}");
    }

    for ends_it in [
        naks(peer, own, 0x43),
        gives_up(other, peer),
        gives_up(peer, own),
    ] {
        let mut run = running(&sources, 1);
        run.responder.on_message(&wire(&ends_it));
        let rest = drain(&mut run.responder, &sources);
        assert_eq!(words(&rest), [Said::Off(2, 60)], "{ends_it:?}");
        assert_eq!(rest.len(), 1);
    }
}

/// While a report is pending another peer is told to retry; the same peer asking again starts
/// over, after the Note Offs of the old one.
#[test]
fn a_second_inquiry() {
    let source = midi2_source();
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[2]),
    );
    let device = device();
    let scope = everything(DeviceId::Channel(channel(2)));
    let other = Muid::new(0x0100_0009).unwrap();

    let mut run = running(&sources, 1);
    let refused = run
        .responder
        .begin(
            &device,
            other,
            MessageDataControl::NonDefault,
            scope,
            Group::MIN,
            &sources,
        )
        .unwrap_err();
    assert_eq!(
        nak_of(&ReportItem::Ci(refused)),
        (scope.device_id(), 0x42, nak::Status::Error)
    );

    let peer = run.peer;
    run.responder
        .begin(
            &device,
            peer,
            MessageDataControl::NonDefault,
            scope,
            Group::MIN,
            &sources,
        )
        .unwrap();
    let rest = drain(&mut run.responder, &sources);
    assert_eq!(words(&rest[..1]), [Said::Off(2, 60)]);
    assert_eq!(
        ci_messages(&rest),
        [(0x43, scope.device_id()), (0x44, scope.device_id())]
    );
    assert!(matches!(rest[1], ReportItem::Ci(_)));
    assert_every_note_on_is_ended(&rest[1..]);
}

/// A report that ended before any Note On leaves nothing that keeps another peer waiting.
#[test]
fn a_report_ended_before_its_notes_makes_room() {
    use tutti_midi_ci::header::Header;
    use tutti_midi_ci::management::StatusMessage;

    let source = midi2_source();
    let state = source.state();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        channels(&[2]),
    );
    let mut run = running(&sources, 0);
    for _ in 0..3 {
        run.responder.next_item(&sources).unwrap();
    }
    let refused = Message::Management(management::Message::Nak(management::Nak {
        header: Header::new(run.peer),
        destination: run.device_muid,
        nak: StatusMessage::new(u7(0x43), nak::Status::Nak),
    }));
    run.responder.on_message(&wire(&refused));
    run.responder
        .begin(
            &device(),
            Muid::new(0x0100_0009).unwrap(),
            MessageDataControl::NonDefault,
            everything(DeviceId::Channel(channel(2))),
            Group::MIN,
            &sources,
        )
        .unwrap();
}
