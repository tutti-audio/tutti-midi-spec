//! Seeded streams in either Protocol and how a chase of one is given to a receiver, for the tests
//! of a jump in what is played.

use tutti_midi1::channel_voice::Message as Midi1;
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::translation::Translation;
use tutti_ump::{Message, Ump, byte_stream, soundfont_nrpn};
use tutti_universal_sysex::tuning::{
    Count, FrequencyData, KeyChange, KeyChanges, KeyTable, Name, NonRealTime, Offsets, RealTime,
    ScaleOctave, SingleNoteTuningChangeBank,
};

use super::checkpoint::{Step, stream};
use super::*;

pub(super) const SEEDS: u64 = 3;
const LENGTH: usize = 300;

const BANKS: u8 = 2;
const PROGRAMS: u8 = 3;

/// `config` with room for the tuning programs the messages here store.
pub(super) fn small(config: Config) -> Config {
    let count = |count| Count::new(count).unwrap();
    Config {
        tuning: Capacity::new(count(BANKS), count(PROGRAMS)),
        ..config
    }
}

/// The MIDI 1.0 messages of `voice` on the first Group, a SoundFont generator's by SoundFont's
/// rule.
fn to_midi1(on: MidiChannel, voice: ChannelVoice) -> Vec<Midi1> {
    if let ChannelVoice::AssignableController { controller, value } = voice
        && controller.bank() == soundfont_nrpn::BANK
        && let Some(sent) = soundfont_nrpn::control_changes(controller.index(), value)
    {
        return sent
            .map(|(controller, value)| Midi1::ControlChange { controller, value })
            .to_vec();
    }
    let address = tutti_ump::Address {
        group: Group::MIN,
        channel: on,
    };
    let Ok(messages) = Message::midi2(address, voice).to_midi1(Translation::Default) else {
        return Vec::new();
    };
    messages
        .filter_map(|bytes| byte_stream::parse_exact(Group::MIN, bytes.as_slice()))
        .filter_map(|message| match message {
            Message::Midi1ChannelVoice(_, voice) => Some(voice),
            _ => None,
        })
        .collect()
}

/// A word a quarter of a semitone or so above `key`, as `value` says.
fn change(key: u8, value: u8) -> KeyChange {
    let pitch = Semitones::new(f64::from(key) + f64::from(value) / 256.0);
    KeyChange {
        key: super::key(key),
        frequency: FrequencyData::nearest(pitch),
    }
}

/// A Key-Based Tuning Dump of three changed keys, with a name when `named`.
pub(super) fn dump(bank: U7, program: U7, value: u8, named: bool) -> Universal {
    let mut table = KeyTable::equal_temperament();
    for key in [30, 40 + value % 8, 45] {
        table.set(super::key(key), change(key, value).frequency);
    }
    let name = if named {
        Name::new([U7::new(b'a').unwrap(); 16])
    } else {
        Name::BLANK
    };
    Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(
        NonRealTime::KeyBasedTuningDump {
            bank,
            program,
            name,
            table,
        },
    ))
}

/// A Single Note Tuning Change of two keys, in real time when `real`.
fn note_change(bank: U7, program: U7, value: u8, real: bool) -> Universal {
    let mut changes = KeyChanges::new();
    for key in [40 + value % 6, 43] {
        changes.push_within_capacity(change(key, value)).unwrap();
    }
    let change = SingleNoteTuningChangeBank {
        bank,
        program,
        changes,
    };
    if real {
        Universal::RealTime(universal::RealTime::MidiTuningStandard(
            RealTime::SingleNoteTuningChangeWithBank(change),
        ))
    } else {
        Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(
            NonRealTime::SingleNoteTuningChangeWithBank(change),
        ))
    }
}

/// A Scale/Octave Tuning of `on` and the Channel above, of the one byte form when `coarse`.
fn scale_octave(on: u8, value: u8, coarse: bool) -> Universal {
    let channels = [channel(on), channel(on + 1)].into_iter().collect();
    let tuning = if coarse {
        let mut offsets = Offsets::<U7>::ZERO;
        offsets.0[usize::from(value % 12)] = u7(value);
        RealTime::ScaleOctaveTuning1Byte(ScaleOctave { channels, offsets })
    } else {
        let mut offsets = Offsets::<U14>::ZERO;
        offsets.0[usize::from(value % 12)] = U14::new(u16::from(value) * 100 + 1).unwrap();
        RealTime::ScaleOctaveTuning2Byte(ScaleOctave { channels, offsets })
    };
    Universal::RealTime(universal::RealTime::MidiTuningStandard(tuning))
}

/// The tuning programs, each Channel's Scale/Octave offsets and how far each of its keys sounds
/// from equal temperament.
pub(super) fn tunings(receiver: &Receiver<u32>) -> Vec<String> {
    let universal = receiver.universal_receiver();
    let store = universal.tuning();
    let keys = || (0..128).map(super::key);
    let mut tunings = Vec::new();
    for bank in (0..BANKS).map(u7) {
        for program in (0..PROGRAMS).map(u7) {
            let offsets: Vec<_> = keys()
                .map(|key| store.program_offset(bank, program, key))
                .collect();
            tunings.push(format!("{:?} {offsets:?}", store.name(bank, program)));
        }
    }
    for on in MidiChannel::all() {
        let octave: Vec<_> = keys()
            .take(12)
            .map(|key| store.scale_octave_offset(on, key))
            .collect();
        let sounding: Vec<_> = keys().map(|key| universal.key_tuning(on, key)).collect();
        tunings.push(format!("{octave:?} {sounding:?}"));
    }
    tunings
}

/// The `turn`th of the messages the stream lacks, for the channel `on`: the halves of a
/// SoundFont generator's NRPN and its Data Entry (SoundFont 2.04 section 9.6), one at a time so
/// that a split falls between them, the Channel Mode messages, the Master Volume, Balance and
/// Fine Tuning, to both IDs, the MIDI Tuning messages and selections, and the Per-Note Pitch Bend
/// Sensitivity.
fn extra(turn: usize, on: u8, midi1: bool) -> Step {
    let generator = u8::try_from(turn / 14 % 3).unwrap() + 8;
    let value = u8::try_from(turn * 7 % 128).unwrap();
    let controller = |controller, value| {
        let controller = ControllerNumber::new(controller).unwrap();
        let value = u7(value);
        Step::Midi1(on, Midi1::ControlChange { controller, value })
    };
    let wide = U14::new(u16::from(value) << 7 | u16::from(value)).unwrap();
    let master = |message| {
        let message = Box::new(device_message(message));
        // Every other one to the device's own ID.
        if (turn / 14).is_multiple_of(2) {
            Step::Universal(message)
        } else {
            Step::Own(message)
        }
    };
    let round = turn / 14;
    let bank = u7(u8::try_from(round % 3 / 2).unwrap());
    let program = u7(u8::try_from(round % 3).unwrap());
    let registered = |rpn, value: u32| {
        let voice = ChannelVoice::RegisteredController {
            controller: rpn,
            value: ControlValue::new(value),
        };
        Step::Voice(on, voice)
    };
    match turn % 14 {
        4 => Step::Voice(on, control_change(126, 1)),
        6 => master(device_control::Message::MasterVolume(wide)),
        7 => master(device_control::Message::MasterBalance(wide)),
        8 => master(device_control::Message::MasterFineTuning(wide)),
        9 => Step::Universal(Box::new(dump(bank, program, value, round % 4 == 1))),
        10 => Step::Universal(Box::new(note_change(
            bank,
            program,
            value,
            round.is_multiple_of(2),
        ))),
        11 => Step::Universal(Box::new(scale_octave(on, value, round.is_multiple_of(2)))),
        12 => registered(
            if round % 5 == 4 {
                Rpn::TUNING_BANK_SELECT
            } else {
                Rpn::TUNING_PROGRAM_SELECT
            },
            u32::from(u8::try_from(round % 4 % 3).unwrap()) << 25,
        ),
        13 => registered(
            Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
            u32::from(value) << 23,
        ),
        5 => Step::Voice(on, control_change(124 + 3 * u8::from(turn % 12 == 11), 0)),
        _ if !midi1 => Step::Voice(
            on,
            ChannelVoice::AssignableController {
                controller: Nrpn::new(soundfont_nrpn::BANK, u7(generator)),
                value: ControlValue::new(u32::from(value) << 25),
            },
        ),
        0 => controller(99, 120),
        // One past the generators too, which leaves a receiver waiting for a second LSB.
        1 => controller(98, if turn % 56 == 1 { 100 } else { generator }),
        2 => controller(38, value),
        _ => controller(6, value),
    }
}

/// The stream of `seed` with the [`extra`] messages among it, all of its Channel Voice messages
/// in the MIDI 1.0 Protocol when `midi1`, and none of them when not.
pub(super) fn history(seed: u64, midi1: bool) -> Vec<Step> {
    let mut extras = 0;
    stream(seed, LENGTH, 40)
        .into_iter()
        .enumerate()
        .flat_map(|(place, step)| {
            let added = (place % 3 == 2).then(|| {
                extras += 1;
                extra(extras - 1, [0, 9, 10][extras / 14 % 3], midi1)
            });
            [Some(step), added].into_iter().flatten()
        })
        .flat_map(|step| match step {
            Step::Voice(on, voice) if midi1 => to_midi1(channel(on), voice)
                .into_iter()
                .map(|message| Step::Midi1(on, message))
                .collect(),
            Step::Midi1(..) if !midi1 => Vec::new(),
            step => vec![step],
        })
        .collect()
}

/// Gives `receiver` the packets of a chase, its Channel Voice messages in the MIDI 1.0 Protocol
/// when `midi1`, read as a device reads them.
pub(super) fn feed(receiver: &mut Receiver<u32>, packets: &[Ump], midi1: bool) {
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    for &ump in packets {
        if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() {
            let on = address.channel;
            if midi1 {
                for message in to_midi1(on, voice) {
                    if let Some(voice) = receiver.translate(on, message) {
                        receiver.receive(on, voice, 0, |_| None);
                    }
                }
            } else {
                receiver.receive(on, voice, 0, |_| None);
            }
        } else if let Ok(Message::Midi1ChannelVoice(address, message)) = ump.decode() {
            if let Some(voice) = receiver.translate(address.channel, message) {
                receiver.receive(address.channel, voice, 0, |_| None);
            }
        } else if let Some(universal::Received::Message(heard)) = reader.push(ump) {
            receiver.receive_universal(heard);
        }
    }
    assert_eq!(reader.losses(), Losses::ZERO);
}

pub(super) fn chase(receiver: &Receiver<u32>) -> Vec<Ump> {
    let mut packets = Vec::new();
    receiver.chase(|ump| packets.push(ump));
    packets
}
