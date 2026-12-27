//! A receiver rebuilt part way through a stream, from the chase of the one that read it and its
//! [parser state](Receiver::parser_state), reads the rest of the stream as that one does.
//!
//! The rebuilt receiver is one that has read something else, then [`Receiver::reset`] and
//! [`Receiver::clear_tunings`].

use tutti_midi1::channel_voice::Message as Midi1;
use tutti_ump::midi2::{Bank, BendValue, PerNoteManagement};
use tutti_ump::{Message, Ump};
use tutti_universal_sysex::DeviceId;
use tutti_universal_sysex::controller_destination_setting::{self as setting, ControlSource};
use tutti_universal_sysex::dls;
use tutti_universal_sysex::tuning::{KeyTable, Name};

use super::paced::{Sent, SplitMix64, any, hear};
use super::*;

/// Streams of each family: each family's gaps show in more than one in ten.
const STREAMS: u64 = 120;

/// Two banks, so that a dump has a bank to name.
fn room() -> Config {
    let mut config = with_room(2, 3);
    config.channel_voice.reads_nrpn = true;
    config
}

enum Step {
    Sent(Sent),
    Midi1(MidiChannel, Midi1),
}

fn number(value: u8) -> ControllerNumber {
    ControllerNumber::new(value).unwrap()
}

/// What a MIDI 1.0 stream leaves waiting, which no chase writes: the Bank Select of the next
/// Program Change, the parameter Data Entry, Data Increment and Data Decrement go to, the
/// first byte of a Data Entry, and the High Resolution Velocity Prefix.
fn waiting(random: &mut SplitMix64) -> Step {
    let on = channel(random.below(3) as u8);
    let value = u7(random.seven());
    let change =
        |controller, value| Step::Midi1(on, Midi1::control_change(number(controller), value));
    match random.below(10) {
        0 => change(0, value),
        1 => change(32, u7(random.below(3) as u8)),
        2 => Step::Midi1(on, Midi1::ProgramChange(u7(random.below(3) as u8))),
        3 => change(101, u7(random.pick(&[0, 127]))),
        4 => change(100, u7(random.pick(&[0, 1, 2, 3, 4, 127]))),
        5 => change(99, u7(random.pick(&[1, 120, 127]))),
        6 => change(98, u7(random.below(3) as u8)),
        7 => change(random.pick(&[6, 38]), value),
        8 => change(random.pick(&[96, 97]), value),
        _ => change(88, value),
    }
}

/// What a channel is set to: controllers, pedals, modes and resets, program and bank, bend,
/// pressure, per-note values and its own registered parameters.
fn settings(random: &mut SplitMix64) -> Step {
    let on = channel(random.below(3) as u8);
    let value = ControlValue::from_u7(u7(random.seven()));
    let note = key(60 + random.below(3) as u8);
    let change = |controller, value| ChannelVoice::control_change(number(controller), value);
    let message = match random.below(10) {
        0 => change(
            random.pick(&[1, 7, 10, 11, 33, 39, 43, 70, 74, 84, 5]),
            value,
        ),
        1 => change(random.pick(&[64, 65, 66, 67, 68, 69]), value),
        2 => change(random.pick(&[120, 121, 123, 124, 125, 126, 127]), value),
        3 => ChannelVoice::PitchBend(BendValue::new(value.get())),
        4 => ChannelVoice::ChannelPressure(value),
        5 => ChannelVoice::ProgramChange {
            program: u7(random.below(3) as u8),
            bank: (random.below(2) == 0).then(|| Bank {
                msb: u7(random.below(2) as u8),
                lsb: u7(random.below(2) as u8),
            }),
        },
        6 => ChannelVoice::PerNotePitchBend {
            note,
            value: BendValue::new(value.get()),
        },
        7 => ChannelVoice::AssignablePerNoteController {
            note,
            controller: random.below(2) as u8,
            value,
        },
        8 => PerNoteManagement::Reset.voice(note),
        _ => registered(
            random.pick(&[
                Rpn::PITCH_BEND_SENSITIVITY,
                Rpn::CHANNEL_FINE_TUNING,
                Rpn::CHANNEL_COARSE_TUNING,
                Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
            ]),
            (random.below(3) as u32) << 25,
        ),
    };
    Step::Sent(Sent::Voice(on, message))
}

/// Tuning programs and their names, which a reset keeps: dumps and single keys into two banks,
/// and the selections that play them.
fn tunings(random: &mut SplitMix64) -> Step {
    let on = channel(random.below(3) as u8);
    let bank = random.below(2) as u8;
    let program = random.below(3) as u8;
    let message = match random.below(4) {
        0 => {
            let mut table = KeyTable::equal_temperament();
            let up = 60 + random.below(3) as u8;
            table.set(key(up), frequency_data(up + 1, 0));
            Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(
                NonRealTime::KeyBasedTuningDump {
                    bank: u7(bank),
                    program: u7(program),
                    name: random.pick(&[Name::BLANK, Name::new([u7(b'j'); 16])]),
                    table,
                },
            ))
        }
        1 => {
            let of = 60 + random.below(3) as u8;
            let change = key_change(of, frequency_data(of + 2, 0));
            note_change(Timing::NonRealTime, Some(bank), program, &[change])
        }
        2 => {
            let message = registered(Rpn::TUNING_PROGRAM_SELECT, u32::from(program) << 25);
            return Step::Sent(Sent::Voice(on, message));
        }
        _ => {
            let message = registered(Rpn::TUNING_BANK_SELECT, u32::from(bank) << 25);
            return Step::Sent(Sent::Voice(on, message));
        }
    };
    Step::Sent(Sent::Universal(Box::new(Addressed {
        device_id: Recipient::AllCall,
        message,
    })))
}

/// The Universal messages a receiver reads, among the voice messages they act on.
fn universals(random: &mut SplitMix64) -> Step {
    Step::Sent(any(random))
}

fn play(receiver: &mut Receiver<u32>, step: &Step) {
    match step {
        Step::Sent(Sent::Voice(on, message)) => hear(receiver, Sent::Voice(*on, *message)),
        Step::Sent(Sent::Universal(message)) => {
            hear(receiver, Sent::Universal(message.clone()));
        }
        Step::Midi1(on, message) => {
            if let Some(message) = receiver.translate(*on, *message) {
                receiver.receive(*on, message, 0, |_| None);
            }
        }
    }
}

fn chase(receiver: &Receiver<u32>) -> Vec<Ump> {
    let mut packets = Vec::new();
    receiver.chase(|packet| packets.push(packet));
    packets
}

/// The rebuilt receiver: `used`, emptied, then told `source`'s chase and parser state.
fn rebuild(mut used: Receiver<u32>, source: &Receiver<u32>) -> Receiver<u32> {
    used.reset();
    used.clear_tunings();
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    for packet in chase(source) {
        if let Ok(Message::Midi2ChannelVoice(address, message)) = packet.decode() {
            used.receive(address.channel, message, 0, |_| None);
        } else if let Some(universal::Received::Message(message)) = reader.push(packet) {
            used.receive_universal(message);
        }
    }
    used.restore_parser_state(&source.parser_state());
    used
}

/// The one difference a rebuilt receiver has: after DLS On, a Controller Destination Setting
/// that names no destination and DLS Off, its record says more than the history's, so its
/// chase writes controllers the history's leaves out. The values they end at are equal, which
/// [`assert_alike`] reads. Asserts that `b`, the rebuilt chase, is `a`, the history's, with
/// only Control Changes more.
fn assert_says_more_after_dls(a: &[Ump], b: &[Ump], what: &str) {
    let mut written = a.iter().peekable();
    for packet in b {
        if written.next_if_eq(&packet).is_none() {
            assert!(
                matches!(
                    packet.decode(),
                    Ok(Message::Midi2ChannelVoice(
                        _,
                        ChannelVoice::ControlChange { .. }
                    ))
                ),
                "{what}: more than a controller: {packet:?}"
            );
        }
    }
    assert_eq!(
        written.next(),
        None,
        "{what}: the rebuilt chase lacks a message"
    );
}

/// Whether `steps` have DLS On, a setting that names no destination and DLS Off, in that
/// order.
fn dls_and_an_empty_setting(steps: &[Step]) -> bool {
    let mut found = 0;
    for step in steps {
        let Step::Sent(Sent::Universal(addressed)) = step else {
            continue;
        };
        let next = match (found, &addressed.message) {
            (0, Universal::NonRealTime(universal::NonRealTime::Dls(message))) => {
                *message == dls::Message::On
            }
            (1, Universal::RealTime(universal::RealTime::ControllerDestinationSetting(m))) => {
                m.destinations().is_empty()
            }
            (2, Universal::NonRealTime(universal::NonRealTime::Dls(message))) => {
                *message == dls::Message::Off
            }
            _ => false,
        };
        found += usize::from(next);
    }
    found == 3
}

/// Asserts that the two read alike: their tunings, what a chase writes of each, and the notes
/// struck next.
fn assert_alike(history: &mut Receiver<u32>, rebuilt: &mut Receiver<u32>, dls: bool, what: &str) {
    for bank in [0, 1].map(u7) {
        for program in [0, 1, 2].map(u7) {
            let (a, b) = (history.tuning(), rebuilt.tuning());
            assert_eq!(a.name(bank, program), b.name(bank, program), "{what}");
            for number in (0..128).filter_map(NoteNumber::new) {
                assert_eq!(
                    a.program_offset(bank, program, number),
                    b.program_offset(bank, program, number),
                    "{what}: bank {bank:?} program {program:?} {number:?}"
                );
            }
        }
    }
    for on in MidiChannel::all() {
        let read = |receiver: &Receiver<u32>| {
            let settings = receiver.channel_voice_receiver().channel(on);
            // But Data Entry, Data Increment and Decrement and the parameter selections,
            // which are commands.
            (0..120)
                .filter(|controller| !matches!(controller, 6 | 38 | 96..=101))
                .map(|controller| settings.controller(number(controller)))
                .collect::<Vec<_>>()
        };
        assert_eq!(read(history), read(rebuilt), "{what}: {on:?}");
    }
    let (a, b) = (chase(history), chase(rebuilt));
    if dls && a != b {
        assert_says_more_after_dls(&a, &b, what);
    } else {
        assert_eq!(a, b, "{what}");
    }
    let mut id = 1;
    for on in (0..3).map(channel) {
        for number in [36, 60, 61, 62] {
            let strike = Midi1::NoteOn {
                note: key(number),
                velocity: u7(100),
            };
            let (a, b) = (history.translate(on, strike), rebuilt.translate(on, strike));
            assert_eq!(a, b, "{what}: {on:?}");
            let Some(message) = a else { continue };
            history.receive(on, message, id, |_| None);
            rebuilt.receive(on, message, id, |_| None);
            let read = |receiver: &Receiver<u32>| {
                (
                    receiver.note_tuning(id),
                    receiver.channel_voice_receiver().pitch(id),
                )
            };
            assert_eq!(read(history), read(rebuilt), "{what}: {on:?} {number}");
            id += 1;
        }
    }
}

fn check(family: fn(&mut SplitMix64) -> Step, name: &str) {
    for seed in 0..STREAMS {
        let mut random = SplitMix64(seed);
        let mut history = Receiver::new(Group::MIN, room());
        let mut used = Receiver::new(Group::MIN, room());
        for _ in 0..40 {
            play(&mut used, &family(&mut random));
        }
        let mut steps: Vec<Step> = (0..random.below(60)).map(|_| family(&mut random)).collect();
        for step in &steps {
            play(&mut history, step);
        }
        let mut rebuilt = rebuild(used, &history);
        for _ in 0..random.below(30) {
            let step = family(&mut random);
            play(&mut history, &step);
            play(&mut rebuilt, &step);
            steps.push(step);
        }
        let dls = dls_and_an_empty_setting(&steps);
        assert_alike(&mut history, &mut rebuilt, dls, &format!("{name} {seed}"));
    }
}

#[test]
fn a_rebuilt_receiver_reads_on_from_midi1_waiting_state() {
    check(waiting, "waiting");
}

#[test]
fn a_rebuilt_receiver_reads_on_from_channel_settings() {
    check(settings, "settings");
}

#[test]
fn a_rebuilt_receiver_reads_on_from_tuning_programs() {
    check(tunings, "tunings");
}

#[test]
fn a_rebuilt_receiver_reads_on_from_universal_messages() {
    check(universals, "universal");
}

#[test]
fn a_rebuilt_record_says_more_after_dls_and_an_empty_setting() {
    let dls = |message| Universal::NonRealTime(universal::NonRealTime::Dls(message));
    let empty = |source: u8| {
        let source = ControlSource::ControlChange(setting::ControllerNumber::new(source).unwrap());
        Universal::RealTime(universal::RealTime::ControllerDestinationSetting(
            setting::Message::new(source, channel(1)),
        ))
    };
    let mut history = Receiver::new(Group::MIN, room());
    for message in [dls(dls::Message::On), empty(1), empty(11)] {
        history.receive_universal(Addressed {
            device_id: Recipient::AllCall,
            message,
        });
    }
    let mut rebuilt = rebuild(Receiver::new(Group::MIN, room()), &history);
    for receiver in [&mut history, &mut rebuilt] {
        receiver.receive_universal(Addressed {
            device_id: Recipient::AllCall,
            message: dls(dls::Message::Off),
        });
    }
    let (a, b) = (chase(&history), chase(&rebuilt));
    assert_ne!(a, b, "the difference is gone: take its allowance out");
    assert_alike(&mut history, &mut rebuilt, true, "pinned");
}

#[test]
fn clearing_tunings_returns_every_program_and_moves_the_notes_on_one() {
    let mut rig = Rig::new(room());
    let change = key_change(60, frequency_data(61, 0));
    rig.universal(note_change(Timing::NonRealTime, Some(0), 0, &[change]));
    let mut table = KeyTable::equal_temperament();
    table.set(key(60), frequency_data(62, 0));
    rig.receiver.set_table(u7(1), u7(2), table).unwrap();
    rig.receiver
        .set_name(u7(1), u7(2), Name::new([u7(b'm'); 16]))
        .unwrap();
    rig.select(1, Rpn::TUNING_PROGRAM_SELECT, 1);
    let on_stored = rig.strike(0, 60);
    let on_unstored = rig.strike(1, 60);
    assert_eq!(rig.tuning_of(on_stored), Some(1.0));
    rig.receiver.take_changes();

    rig.receiver.clear_tunings();
    assert_eq!(retunes(&rig.receiver.events()), [(on_stored, 60.0)]);
    assert!(rig.receiver.take_changes().tuning);
    assert_eq!(rig.tuning_of(on_unstored), Some(0.0));
    let fresh = Receiver::<u32>::new(Group::MIN, room());
    for bank in [0, 1].map(u7) {
        for program in [0, 1, 2].map(u7) {
            let (a, b) = (rig.receiver.tuning(), fresh.tuning());
            assert!(!a.is_stored(bank, program));
            assert_eq!(a.table(bank, program), b.table(bank, program));
            assert_eq!(a.name(bank, program), Some(Name::BLANK));
        }
    }

    rig.receiver.clear_tunings();
    assert_eq!(rig.receiver.events(), []);
    assert!(!rig.receiver.take_changes().tuning);
}
