//! What a MIDI Message Report reads and writes (M2-101 9.4 to 9.8).

use tutti_midi_receiver::{
    CapacityMismatch, ChannelItem, ChannelKind, ChannelValue, NoteKind, Parameter, ReportAmount,
    ReportCursor, ReportKinds, ReportRequest, ReportState, ResetList, ResetLists, ResetValues,
    SystemKind, Unlisted,
};
use tutti_midi_set::Set;
use tutti_midi1::U14;
use tutti_midi1::data_types::U4;
use tutti_midi1::parameter_number::Nrpn;
use tutti_midi1::system::{Common, MessageType, QuarterFrame};
use tutti_ump::midi2::{Bank, BendValue, RegisteredPerNoteController};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_ump::{Message, Ump};

use super::record::any;
use super::*;

/// Every packet of the report on `on`.
fn report(
    state: &ReportState,
    on: u8,
    amount: ReportAmount,
    kinds: ReportKinds,
    protocol: Protocol,
) -> Vec<Ump> {
    let request = ReportRequest {
        amount,
        kinds,
        protocol,
        defaults: &INITIAL,
    };
    let mut cursor = ReportCursor::default();
    core::iter::from_fn(|| state.next_report(channel(on), &request, &mut cursor))
        .take(100_000)
        .collect()
}

fn state_of(receiver: &Receiver<u32>) -> ReportState {
    let mut state = ReportState::new(receiver.config());
    receiver.report_state_into(&mut state).unwrap();
    state
}

/// A receiver told one value of each kind on channel 1, two active notes and one that has
/// released, and every system message.
fn scripted() -> Receiver<u32> {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    let mut id = 0;
    let mut send = |receiver: &mut Receiver<u32>, message| {
        id += 1;
        receiver.receive(channel(0), message, id, |_| None);
    };
    let velocity = Velocity::new(0xC800);
    let on = |number| ChannelVoice::note_on(key(number), velocity);
    let off = |number| ChannelVoice::note_off(key(number), velocity);
    let messages = [
        control_change(1, 64),
        control_change(33, 5),
        control_change(7, 90),
        ChannelVoice::ProgramChange {
            program: U7::new(5).unwrap(),
            bank: Some(Bank {
                msb: U7::new(1).unwrap(),
                lsb: U7::new(2).unwrap(),
            }),
        },
        bend(u32::MAX),
        ChannelVoice::ChannelPressure(ControlValue::MAX),
        registered(0, 12 << 25),
        ChannelVoice::AssignableController {
            controller: Nrpn::new(U7::new(3).unwrap(), U7::new(4).unwrap()),
            value: ControlValue::MAX,
        },
        // Released before the pedal goes down: not active.
        on(60),
        off(60),
        control_change(64, 127),
        // Kept by the pedal: active.
        on(64),
        off(64),
        on(65),
        ChannelVoice::PolyPressure {
            note: key(65),
            value: ControlValue::MAX,
        },
        ChannelVoice::PerNotePitchBend {
            note: key(65),
            value: BendValue::MAX,
        },
    ];
    for message in messages {
        send(&mut receiver, message);
    }
    for piece in 0..8 {
        let nibble = U4::new(piece).unwrap();
        let frame = QuarterFrame::new(MessageType::new(piece).unwrap(), nibble);
        receiver.receive_system(Common::QuarterFrame(frame));
    }
    receiver.receive_system(Common::SongPositionPointer(U14::new(96).unwrap()));
    receiver.receive_system(Common::SongSelect(U7::new(3).unwrap()));
    receiver
}

/// M2-101 9.7 over the MIDI 1.0 Protocol: the order of the bitmaps; all eight quarter
/// frames; CC 1 before its LSB, CC 33; each RPN and NRPN, then the Null Function of each;
/// Bank Select before the Program Change; a Note On for each active note with its velocity,
/// and a Note Off for each at the end.
#[test]
fn a_midi1_report_is_what_the_specification_orders() {
    let state = state_of(&scripted());
    let kinds = state.reportable(Protocol::Midi1);
    let sent: Vec<u32> = report(&state, 0, ReportAmount::NonDefault, kinds, Protocol::Midi1)
        .into_iter()
        .map(|packet| packet.words()[0])
        .collect();
    let quarter_frames = (0..8).map(|piece| 0x10F1_0000 + piece * 0x1100);
    let expected: Vec<u32> = quarter_frames
        .chain([
            0x10F2_6000,
            0x10F3_0300,
            // Pitch Bend.
            0x20E0_7F7F,
            // Control Changes.
            0x20B0_0140,
            0x20B0_2105,
            0x20B0_075A,
            0x20B0_407F,
            // The Mode: Omni Off and Poly.
            0x20B0_7C00,
            0x20B0_7F00,
            // RPN 00/00, then the Null Function by RPN.
            0x20B0_6500,
            0x20B0_6400,
            0x20B0_060C,
            0x20B0_2600,
            0x20B0_657F,
            0x20B0_647F,
            // NRPN 03/04, then the Null Function by NRPN.
            0x20B0_6303,
            0x20B0_6204,
            0x20B0_067F,
            0x20B0_267F,
            0x20B0_637F,
            0x20B0_627F,
            // Bank Select and Program Change.
            0x20B0_0001,
            0x20B0_2002,
            0x20C0_0500,
            // Channel Pressure.
            0x20D0_7F00,
            // The active notes, Poly Pressure, and their Note Offs.
            0x2090_4064,
            0x2090_4164,
            0x20A0_417F,
            0x2080_4040,
            0x2080_4140,
        ])
        .collect();
    assert_eq!(sent, expected, "{sent:08X?}");
}

/// The channel voice messages of a MIDI 2.0 report.
fn voices(packets: Vec<Ump>) -> Vec<ChannelVoice> {
    packets
        .into_iter()
        .filter_map(|packet| match packet.decode() {
            Ok(Message::Midi2ChannelVoice(_, voice)) => Some(voice),
            _ => None,
        })
        .collect()
}

/// M2-101 9.5.1: a Full report has every controller, the current Mode, and for the notes that
/// are not active a Note Off each, so that each of the 128 has a Note On or a Note Off.
#[test]
fn a_full_report_has_every_controller_and_every_note() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    receiver.receive(channel(0), note_on(60), 1, |_| None);
    let state = state_of(&receiver);
    let kinds = state.reportable(Protocol::Midi2);
    let sent = voices(report(
        &state,
        0,
        ReportAmount::Full,
        kinds,
        Protocol::Midi2,
    ));

    let controllers: Vec<u8> = sent
        .iter()
        .filter_map(|voice| match voice {
            ChannelVoice::ControlChange { controller, .. } => Some(controller.get()),
            _ => None,
        })
        .collect();
    let not_plain = [
        0, 6, 32, 38, 84, 88, 96, 97, 98, 99, 100, 101, 120, 121, 123,
    ];
    let expected: Vec<u8> = (0..32)
        .flat_map(|number| [number, number + 32])
        .chain(64..128)
        // The current Mode alone: Omni Off and Poly.
        .filter(|number| !not_plain.contains(number) && ![125, 126].contains(number))
        .collect();
    assert_eq!(controllers, expected);

    let count = |of: fn(&ChannelVoice) -> bool| sent.iter().filter(|voice| of(voice)).count();
    assert_eq!(count(|v| matches!(v, ChannelVoice::NoteOn { .. })), 1);
    // 127 for the other keys and one for the Note On.
    assert_eq!(count(|v| matches!(v, ChannelVoice::NoteOff { .. })), 128);
    assert_eq!(
        count(|v| matches!(v, ChannelVoice::RegisteredController { .. })),
        7
    );
    assert_eq!(
        count(|v| matches!(v, ChannelVoice::AssignableController { .. })),
        100
    );
}

/// Every value of the reports of the four channels, taken as commands by a fresh receiver,
/// gives it the source's (M2-101 9.4).
#[test]
fn a_report_played_into_a_fresh_receiver_gives_it_the_values() {
    for stream in 0..30_u64 {
        let mut random = SplitMix64(0x2E90 ^ (stream + 1));
        let mut source = Receiver::<u32>::new(Group::MIN, POLY);
        for id in 0..random.below(150) as u32 {
            let (on, message) = any(&mut random);
            source.receive(on, message, id, |_| None);
        }
        let state = state_of(&source);
        let kinds = state.reportable(Protocol::Midi2);
        let mut heard = Receiver::<u32>::new(Group::MIN, POLY);
        let mut id = 0;
        let mut sent: [Vec<u8>; 4] = Default::default();
        for on in 0..4 {
            let packets = report(&state, on, ReportAmount::NonDefault, kinds, Protocol::Midi2);
            for voice in voices(packets) {
                if let ChannelVoice::ControlChange { controller, .. } = voice {
                    sent[usize::from(on)].push(controller.get());
                }
                id += 1;
                heard.receive(channel(on), voice, id, |_| None);
            }
        }
        for (number, sent) in (0..4).zip(&sent) {
            let on = channel(number);
            // The MSBs and the pairs, bit for bit.
            let msbs: Vec<_> = (0..32)
                .filter_map(ControllerNumber::new)
                .filter(|&msb| {
                    heard.channel(on).controller(msb) != source.channel(on).controller(msb)
                })
                .collect();
            assert_eq!(msbs, [], "stream {stream}: {on:?}");
            let (wanted, had) = (source.items(on), heard.items(on));
            let differing: Vec<_> = ChannelItem::all()
                // A pending glide source is spent on the report's own Note Ons.
                .filter(|&item| item != ChannelItem::Value(ChannelValue::PortamentoSource))
                .filter(|&item| had.message(item) != wanted.message(item))
                // The number of an LSB whose MSB was told as a word says nothing of that word,
                // and is not sent.
                .filter(|&item| {
                    !matches!(item, ChannelItem::Controller(lsb)
                        if (32..64).contains(&lsb.get().get()) && !sent.contains(&lsb.get().get()))
                })
                .collect();
            assert_eq!(differing, [], "stream {stream}: {on:?}");
            for (parameter, value) in source.parameters(on) {
                assert_eq!(
                    heard.parameter(on, parameter),
                    Some(value),
                    "stream {stream}"
                );
            }
        }
    }
}

const NEUTRAL: Parameter =
    Parameter::registered(Rpn::new(U7::new(3).unwrap(), U7::new(4).unwrap())).unwrap();

static RETURNS_ONE: ResetList = ResetList {
    controllers: &[],
    parameters: &[(NEUTRAL, ControlValue::CENTER)],
    settings: &[],
    unlisted: Unlisted::Rp015,
    values: ResetValues::Any,
};

/// A parameter or a per-note value told the value that changes nothing is no non-default
/// value (M2-101 9.5.1), and a Full report has it.
#[test]
fn a_value_at_its_default_is_reported_only_in_full() {
    let mut lists = ResetLists::NONE;
    lists.push(&RETURNS_ONE).unwrap();
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    receiver.set_reset_lists(channel(0), lists);
    let volume = |value| ChannelVoice::RegisteredPerNoteController {
        note: key(60),
        controller: MaybeReserved::Value(RegisteredPerNoteController::Volume),
        value,
    };
    for message in [
        ChannelVoice::RegisteredController {
            controller: NEUTRAL.rpn().unwrap(),
            value: ControlValue::CENTER,
        },
        volume(ControlValue::MAX),
        ChannelVoice::control_change(
            ControllerNumber::CHANNEL_VOLUME,
            INITIAL.controller(ControllerNumber::CHANNEL_VOLUME),
        ),
    ] {
        receiver.receive(channel(0), message, 1, |_| None);
    }
    let state = state_of(&receiver);
    let kinds = ReportKinds {
        system: Set::EMPTY,
        channel: Set::from([ChannelKind::ControlChange, ChannelKind::Registered]),
        note: Set::from([NoteKind::RegisteredPerNote]),
    };
    let of = |amount| voices(report(&state, 0, amount, kinds, Protocol::Midi2));
    // The Mode alone, which always goes.
    assert_eq!(
        of(ReportAmount::NonDefault),
        [control_change(124, 0), control_change(127, 0)]
    );
    let full = of(ReportAmount::Full);
    assert!(full.contains(&volume(ControlValue::MAX)), "{full:?}");
    assert!(
        full.iter().any(|voice| matches!(
            voice,
            ChannelVoice::RegisteredController { controller, .. }
                if *controller == NEUTRAL.rpn().unwrap()
        )),
        "{full:?}"
    );
}

/// The bitmaps of a Reply: a system kind only once it was told, the time code once all eight
/// of its quarter frames have arrived, and no per-note bend or controller on MIDI 1.0. The
/// report is of the moment it was taken.
#[test]
fn the_reportable_kinds_follow_the_state_and_the_protocol() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    for piece in 0..7 {
        let frame = QuarterFrame::new(MessageType::new(piece).unwrap(), U4::new(0).unwrap());
        receiver.receive_system(Common::QuarterFrame(frame));
    }
    let state = state_of(&receiver);
    assert_eq!(state.reportable(Protocol::Midi2).system, Set::EMPTY);
    assert_eq!(state.reportable(Protocol::Midi2).note.len(), 5);
    assert_eq!(
        state.reportable(Protocol::Midi1).note,
        Set::from([NoteKind::Notes, NoteKind::PolyPressure])
    );

    receiver.receive_system(Common::SongSelect(U7::new(1).unwrap()));
    receiver.receive(channel(0), note_on(60), 1, |_| None);
    let kinds = state.reportable(Protocol::Midi2);
    assert_eq!(kinds.system, Set::EMPTY);
    // The note struck after the state was taken is not in its report.
    let notes = ReportKinds {
        channel: Set::EMPTY,
        ..kinds
    };
    assert_eq!(
        report(&state, 0, ReportAmount::NonDefault, notes, Protocol::Midi2),
        []
    );
    assert_eq!(
        state_of(&receiver).reportable(Protocol::Midi2).system,
        Set::from([SystemKind::SongSelect])
    );
}

/// A state with other room for notes is refused at the call.
#[test]
fn a_report_state_of_other_room_is_refused() {
    let receiver = Receiver::<u32>::new(Group::MIN, POLY);
    let notes = midi1::Config::new(NonZeroUsize::new(8).unwrap());
    let mut state = ReportState::new(Config::new(notes, INITIAL));
    assert_eq!(
        receiver.report_state_into(&mut state),
        Err(CapacityMismatch::Notes {
            state: 8,
            receiver: 16
        })
    );
}

/// M2-101 9.7.2: a controller read as a pair is its MSB, then its LSB. One told as a 32-bit word
/// goes as that word alone, which is its whole value: an LSB after it would change it, and one
/// before it is not its LSB. A receiver that reads the report has the word, bit for bit.
#[test]
fn a_controller_told_as_a_word_goes_alone() {
    let word = 0x1234_5678;
    let modulation = ControllerNumber::MODULATION_WHEEL;
    let word_message = ChannelVoice::control_change(modulation, ControlValue::new(word));
    let pairs_first = [control_change(33, 5), word_message];
    for told in [&[word_message][..], &pairs_first] {
        let mut source = Receiver::<u32>::new(Group::MIN, POLY);
        for &message in told {
            source.receive(channel(0), message, 1, |_| None);
        }
        let state = state_of(&source);
        let kinds = state.reportable(Protocol::Midi2);
        for amount in [ReportAmount::NonDefault, ReportAmount::Full] {
            let sent = voices(report(&state, 0, amount, kinds, Protocol::Midi2));
            let pair: Vec<_> = sent
                .iter()
                .filter(|voice| {
                    matches!(voice, ChannelVoice::ControlChange { controller, .. }
                        if matches!(controller.get(), 1 | 33))
                })
                .copied()
                .collect();
            assert_eq!(pair, [word_message], "{amount:?}, told {told:?}");

            let mut reader = Receiver::<u32>::new(Group::MIN, POLY);
            for voice in sent {
                reader.receive(channel(0), voice, 2, |_| None);
            }
            assert_eq!(
                reader.channel(channel(0)).controller(modulation),
                ControlValue::new(word),
                "{amount:?}, told {told:?}"
            );
        }
    }
}

/// M2-101 9.7.2: the two halves of a pair go together, MSB first, also where only the LSB
/// differs from the default.
#[test]
fn a_pair_goes_msb_first() {
    let mut source = Receiver::<u32>::new(Group::MIN, POLY);
    source.receive(channel(0), control_change(33, 5), 1, |_| None);
    let state = state_of(&source);
    let kinds = state.reportable(Protocol::Midi1);
    let sent: Vec<u32> = report(&state, 0, ReportAmount::NonDefault, kinds, Protocol::Midi1)
        .into_iter()
        .map(|packet| packet.words()[0])
        .collect();
    // CC 1 at 0, CC 33 at 5, then the Mode.
    assert_eq!(sent, [0x20B0_0100, 0x20B0_2105, 0x20B0_7C00, 0x20B0_7F00]);
}

/// Where a report is ended early, after any number of its messages, what follows is the Note Off
/// of each Note On that went out and had none, once each, and nothing else (M2-101 9.7.2).
#[test]
fn a_report_ended_early_ends_the_notes_it_began() {
    let mut source = Receiver::<u32>::new(Group::MIN, POLY);
    // The notes of another channel lie between those reported.
    for (id, (on, note)) in [(0, 60), (1, 61), (0, 62), (1, 63), (0, 64)]
        .into_iter()
        .enumerate()
    {
        source.receive(channel(on), note_on(note), id as u32, |_| None);
    }
    source.receive(channel(0), control_change(7, 90), 9, |_| None);
    let state = state_of(&source);
    for protocol in [Protocol::Midi1, Protocol::Midi2] {
        for amount in [ReportAmount::NonDefault, ReportAmount::Full] {
            let request = ReportRequest {
                amount,
                kinds: state.reportable(protocol),
                protocol,
                defaults: &INITIAL,
            };
            let whole = report(&state, 0, amount, request.kinds, protocol);
            for stop in 0..=whole.len() {
                let mut cursor = ReportCursor::default();
                let mut open = Vec::new();
                for _ in 0..stop {
                    let packet = state.next_report(channel(0), &request, &mut cursor);
                    match packet.and_then(note_of) {
                        Some((true, note)) => open.push(note),
                        Some((false, note)) => open.retain(|&at| at != note),
                        None => {}
                    }
                }
                cursor.skip_to_note_offs();
                let rest: Vec<_> =
                    core::iter::from_fn(|| state.next_report(channel(0), &request, &mut cursor))
                        .take(200)
                        .map(note_of)
                        .collect();
                let wanted: Vec<_> = open.iter().map(|&note| Some((false, note))).collect();
                assert_eq!(rest, wanted, "{protocol:?} {amount:?} after {stop}");
            }
        }
    }
}

/// Whether a packet is a Note On (`true`) or a Note Off, and its note.
fn note_of(packet: Ump) -> Option<(bool, u8)> {
    match packet.decode() {
        Ok(Message::Midi1ChannelVoice(_, voice)) => voice
            .started_note()
            .map(|note| (true, note.get()))
            .or_else(|| voice.ended_note().map(|note| (false, note.get()))),
        Ok(Message::Midi2ChannelVoice(_, voice)) => voice
            .started_note()
            .map(|note| (true, note.get()))
            .or_else(|| voice.ended_note().map(|note| (false, note.get()))),
        _ => None,
    }
}
