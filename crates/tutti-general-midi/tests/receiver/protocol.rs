//! Seeded streams in either Protocol and how a chase of one is given to a receiver, for the tests
//! of a jump in what is played.

use tutti_midi1::channel_voice::Message as Midi1;
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::translation::Translation;
use tutti_ump::{Message, Ump, byte_stream, soundfont_nrpn};
use tutti_universal_sysex::tuning::Count;

use super::checkpoint::{Step, stream};
use super::*;

pub(super) const SEEDS: u64 = 3;
const LENGTH: usize = 300;

/// `config` with room for one tuning program: no message here stores one.
pub(super) fn small(config: Config) -> Config {
    let one = Count::new(1).unwrap();
    Config {
        tuning: Capacity::new(one, one),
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

/// The `turn`th of the messages the stream lacks, for the channel `on`: the halves of a
/// SoundFont generator's NRPN and its Data Entry (SoundFont 2.04 section 9.6), one at a time so
/// that a split falls between them, the Channel Mode messages, and the Master Volume, Balance and
/// Fine Tuning, to both IDs.
fn extra(turn: usize, on: u8, midi1: bool) -> Step {
    let generator = u8::try_from(turn / 9 % 3).unwrap() + 8;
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
        if (turn / 9).is_multiple_of(2) {
            Step::Universal(message)
        } else {
            Step::Own(message)
        }
    };
    match turn % 9 {
        4 => Step::Voice(on, control_change(126, 1)),
        6 => master(device_control::Message::MasterVolume(wide)),
        7 => master(device_control::Message::MasterBalance(wide)),
        8 => master(device_control::Message::MasterFineTuning(wide)),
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
        1 => controller(98, if turn % 36 == 1 { 100 } else { generator }),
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
            let added = (place % 5 == 4).then(|| {
                extras += 1;
                extra(extras - 1, [0, 9, 10][extras / 7 % 3], midi1)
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
        } else if let Some(universal::Received::Message(heard)) = reader.push(ump) {
            receiver.receive_universal(heard);
        }
    }
    assert_eq!(reader.dropped(), Losses::ZERO);
}

pub(super) fn chase(receiver: &Receiver<u32>) -> Vec<Ump> {
    let mut packets = Vec::new();
    receiver.chase(|ump| packets.push(ump));
    packets
}
