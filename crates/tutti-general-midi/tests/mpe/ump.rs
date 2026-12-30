//! A receiver and a record that are given whole UMP packets.

use core::ops::ControlFlow;

use tutti_general_midi::mpe::{ChaseCursor, Checkpoint, Receiver, Taken};
use tutti_midi1::{U14, channel_voice, system};
use tutti_ump::midi2::{ChannelVoice, Velocity};
use tutti_ump::{Group, Message, Ump, sysex7};
use tutti_units::Losses;
use tutti_universal_sysex::universal::Reader;
use tutti_universal_sysex::{DeviceId, Recipient};

use super::support::*;

fn reader() -> Reader {
    Reader::new(Group::MIN, DeviceId::DEFAULT)
}

fn voice(group: u8, on: u8, message: channel_voice::Message) -> Ump {
    let address = tutti_ump::Address {
        group: Group::new(group).unwrap(),
        channel: channel(on),
    };
    Message::midi1(address, message).into()
}

fn voice_two(message: ChannelVoice) -> Ump {
    let address = tutti_ump::Address {
        group: Group::MIN,
        channel: channel(0),
    };
    Message::midi2(address, message).into()
}

fn system_reset() -> Ump {
    let reset = system::Message::RealTime(system::RealTime::Reset);
    Message::System(Group::MIN, reset).into()
}

/// The packets of a System Exclusive message of `bytes` in Group 1.
fn exclusive(bytes: &[u8]) -> Vec<Ump> {
    let message = sysex7::Message::try_from(bytes).unwrap();
    message.packets(Group::MIN).collect()
}

/// A Scale/Octave Tuning of every channel to equal temperament (MIDI Tuning, sub-ID 08 08),
/// which takes four packets.
fn tuning() -> Vec<Ump> {
    let mut bytes = vec![0xF0, 0x7E, 0x7F, 0x08, 0x08, 0x03, 0x7F, 0x7F];
    bytes.extend([0x40; 12]);
    bytes.push(0xF7);
    exclusive(&bytes)
}

fn take(receiver: &mut Receiver<u32>, reader: &mut Reader, ump: Ump, id: u32) -> Taken<u32> {
    receiver.receive_ump(reader, ump, id, |_| None)
}

/// A MIDI 1.0 Note On and a MIDI 2.0 Note Off start and end a note, a Master Volume (CA-025:
/// `F0 7F 7F 04 01 ll mm F7`) is a Universal message, and a System Reset (M2-104 section 7.6)
/// leaves no note and nothing half received. A packet of another Group is none of them.
#[test]
fn each_kind_of_packet_is_taken() {
    let mut receiver = <Receiver<u32>>::new(Group::MIN, general_midi());
    let mut reader = reader();

    let other = voice(1, 0, note_on(60));
    assert_eq!(take(&mut receiver, &mut reader, other, 1), Taken::Nothing);
    assert_eq!(receiver.events(), []);

    let on = voice(0, 0, note_on(60));
    assert_eq!(
        take(&mut receiver, &mut reader, on, 2),
        Taken::ChannelVoice(Some(2))
    );
    let off = ChannelVoice::note_off(key(60), Velocity::CENTER);
    let off = voice_two(off);
    assert_eq!(
        take(&mut receiver, &mut reader, off, 3),
        Taken::ChannelVoice(Some(2))
    );
    assert_eq!(released(&receiver.events()), [2]);

    let volume = exclusive(&[0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x00, 0x00, 0xF7]);
    let [whole] = volume[..] else {
        panic!("{volume:?}")
    };
    let Taken::Universal { heard, reply } = take(&mut receiver, &mut reader, whole, 4) else {
        panic!("the message is complete");
    };
    assert_eq!(reply, None);
    assert_eq!(heard.device_id, Recipient::AllCall);
    let master = receiver.general_midi().universal_receiver().master();
    assert_eq!(master.volumes()[0], U14::MIN);

    let _ = take(&mut receiver, &mut reader, voice(0, 0, note_on(62)), 5);
    let _ = take(&mut receiver, &mut reader, tuning()[0], 6);
    assert!(reader.is_receiving());
    let reset = system_reset();
    assert_eq!(
        take(&mut receiver, &mut reader, reset, 6),
        Taken::SystemReset
    );
    assert!(!reader.is_receiving());
    assert_eq!(
        Reading::notes(&receiver)
            .channel_notes()
            .sounding_notes()
            .count(),
        0
    );
}

/// A message of the Group that is no continuation ends an open System Exclusive message (M2-104
/// section 7.7.1), a channel voice message too: what follows completes nothing.
#[test]
fn a_channel_voice_message_ends_an_open_exclusive_message() {
    let mut receiver = <Receiver<u32>>::new(Group::MIN, general_midi());
    let mut reader = reader();
    let tuning = tuning();
    let Some((&first, rest)) = tuning.split_first() else {
        panic!("{tuning:?}")
    };
    assert_eq!(rest.len(), 3);
    let _ = take(&mut receiver, &mut reader, first, 1);
    let _ = take(&mut receiver, &mut reader, voice(0, 0, note_on(60)), 2);
    for &part in rest {
        assert_eq!(take(&mut receiver, &mut reader, part, 3), Taken::Nothing);
    }
    assert_eq!(reader.losses(), Losses::lost(1));
}

/// A record that was given the packets a target was sent has what the target has, so a chase to
/// where the target is has nothing to send: a volume, a bend, a Master Volume and, after a
/// System Reset, nothing of any of them.
#[test]
fn a_record_of_whole_packets_leaves_nothing_to_send() {
    let sent = |receiver: &Receiver<u32>, record: &mut Checkpoint| {
        let mut packets = Vec::new();
        let mut cursor = ChaseCursor::default();
        let mut record = record.clone();
        let _ = receiver
            .chase_paced(&mut record, &mut cursor, |packet| {
                packets.push(packet);
                ControlFlow::Continue(())
            })
            .unwrap();
        packets
    };
    let mut receiver = <Receiver<u32>>::new(Group::MIN, general_midi());
    let mut record = <Checkpoint>::new(general_midi());
    let (mut input, mut output) = (reader(), reader());

    let mut packets = vec![
        voice(0, 0, control_change(7, 20)),
        voice(0, 0, bend(0x3000)),
    ];
    packets.extend(exclusive(&[0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x00, 0x20, 0xF7]));
    for &packet in &packets {
        let _ = take(&mut receiver, &mut input, packet, 1);
    }
    assert!(!sent(&receiver, &mut record).is_empty());
    for &packet in &packets {
        record.record_sent_ump(&mut output, packet);
    }
    assert_eq!(sent(&receiver, &mut record), []);

    let reset = system_reset();
    record.record_sent_ump(&mut output, reset);
    assert!(!sent(&receiver, &mut record).is_empty());
    let _ = take(&mut receiver, &mut input, reset, 2);
    assert_eq!(sent(&receiver, &mut record), []);
}

/// The rule of the channels reaches the record of an MPE player.
#[test]
fn a_record_of_an_unknown_instrument_takes_what_was_said_at_its_start() {
    let config = general_midi();
    let mut source = <Receiver<u32>>::new(Group::MIN, config);
    // The reverb send, CC 91, at the 40 General MIDI starts it at.
    let reverb = tutti_midi1::control_change::ControllerNumber::new(91).unwrap();
    let start = ChannelVoice::control_change(reverb, tutti_midi1::U7::new(40).unwrap().into());
    source.receive(tutti_midi1::MidiChannel::MIN, start, 0, |_| None);
    let count = |mut told: Checkpoint| {
        let mut count = 0;
        let flow = source.chase_paced(&mut told, &mut Default::default(), |_| {
            count += 1;
            core::ops::ControlFlow::Continue(())
        });
        assert!(flow.is_ok());
        count
    };
    let fresh = count(<Checkpoint>::new(config));
    assert_eq!(
        count(<Checkpoint>::for_unknown_instrument(config)),
        fresh + 1
    );
}
