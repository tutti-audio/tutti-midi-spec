//! `Message::can_release` against every kind of message, and against what a `Record` does with
//! each.

use tutti_ump::midi1::control_change::ControllerNumber;
use tutti_ump::midi1::{MidiChannel, U7, U14, channel_voice};
use tutti_ump::midi2::{ChannelVoice, ControlValue, Velocity};
use tutti_ump::sender::Record;
use tutti_ump::{Message, Ump};

/// The values tried for each controller: the two ends and each side of the middle.
const VALUES_7: [u32; 5] = [0, 1, 63, 64, 127];
const VALUES_32: [u32; 4] = [0, 0x7FFF_FFFF, 0x8000_0000, u32::MAX];

/// A record with a note of each protocol sounding and every pedal and switch down, the wheel
/// and the pressure away from rest.
fn sounding() -> Record {
    let mut record = Record::new(16);
    let note = |number| channel_voice::NoteNumber::new(number).unwrap();
    let midi1 = |voice| Ump::from(Message::midi1(MidiChannel::MIN, voice));
    let midi2 = |voice| Ump::from(Message::midi2(MidiChannel::MIN, voice));
    let on = channel_voice::Message::note_on(note(60), U7::MAX);
    assert!(record.send(midi1(on), |_| true));
    let on = ChannelVoice::note_on(note(62), Velocity::MAX);
    assert!(record.send(midi2(on), |_| true));
    for number in 64..=69 {
        let pedal = ControllerNumber::new(number).unwrap();
        let down = channel_voice::Message::control_change(pedal, U7::MAX);
        assert!(record.send(midi1(down), |_| true));
    }
    let bend = channel_voice::Message::PitchBend(U14::MAX);
    assert!(record.send(midi1(bend), |_| true));
    let pressure = channel_voice::Message::ChannelPressure(U7::MAX);
    assert!(record.send(midi1(pressure), |_| true));
    // The two notes and the six pedals and switches.
    assert_eq!(record.release_count(), 8);
    record
}

/// Packets of every status of both channel voice protocols, of every System status and of
/// every other message type, on Group 1 and channel 1.
fn every_packet() -> Vec<Ump> {
    let mut packets = Vec::new();
    for status in 0x8..=0xEu32 {
        for first in 0..128 {
            for second in VALUES_7 {
                let word = 0x2000_0000 | status << 20 | first << 8 | second;
                packets.push(Ump::masked([word, 0, 0, 0]));
            }
        }
    }
    for status in 0x0..=0xFu32 {
        for first in 0..128 {
            for second in VALUES_32 {
                let word = 0x4000_0000 | status << 20 | first << 8;
                packets.push(Ump::masked([word, second, 0, 0]));
            }
        }
    }
    for status in 0xF0..=0xFFu32 {
        packets.push(Ump::masked([0x1000_0000 | status << 16, 0, 0, 0]));
    }
    // Utility, System Exclusive, Data 128, Flex Data and UMP Stream.
    for kind in [0x0, 0x3, 0x5, 0xD, 0xF_u32] {
        for second in 0..=0xFFu32 {
            packets.push(Ump::masked([kind << 28 | second << 16, 0, 0, 0]));
        }
    }
    packets
}

/// A record also lifts the three switches that keep no note sounding, so a message that lifts
/// one of them takes from what it releases, though nothing is lost where it is refused.
fn lifts_a_switch_that_keeps_nothing(packet: Ump) -> bool {
    let word = packet.words()[0];
    let is_off = match word >> 28 {
        0x2 => word & 0x7F < 64,
        _ => packet.words().get(1).is_some_and(|&value| value < 1 << 31),
    };
    let is_control_change = matches!(word >> 28, 0x2 | 0x4) && word >> 20 & 0xF == 0xB;
    is_control_change && matches!(word >> 8 & 0x7F, 65 | 67 | 68) && is_off
}

#[test]
fn whatever_leaves_a_record_with_less_to_release_can_release() {
    let mut shrank = 0;
    for packet in every_packet() {
        let Ok(message) = packet.decode() else {
            continue;
        };
        let mut record = sounding();
        assert!(record.send(packet, |_| true));
        if record.release_count() < 8 {
            shrank += 1;
            assert!(
                message.can_release() || lifts_a_switch_that_keeps_nothing(packet),
                "{message:?}"
            );
        }
    }
    // Of each of the Note Offs, six lifts, Reset All Controllers and System Reset.
    assert!(shrank > 20, "{shrank}");
}

#[test]
fn these_and_no_others_can_release() {
    let mut yes = 0;
    for packet in every_packet() {
        let Ok(message) = packet.decode() else {
            continue;
        };
        let word = packet.words()[0];
        let (kind, status) = (word >> 28, word >> 20 & 0xF);
        let (first, second) = (word >> 8 & 0x7F, word & 0x7F);
        // Whether the value of a Control Change is in the lower half of its range.
        let off = match kind {
            0x2 => second < 64,
            _ => packet.words().get(1).is_some_and(|&value| value < 1 << 31),
        };
        let control_change = matches!(kind, 0x2 | 0x4) && status == 0xB;
        let expected = match (kind, status) {
            (0x2 | 0x4, 0x8) => true,
            (0x2, 0x9) => second == 0,
            _ if control_change => match first {
                64 | 66 | 69 => off,
                120 | 121 | 123..=127 => true,
                _ => false,
            },
            _ => kind == 0x1 && word >> 16 & 0xFF == 0xFF,
        };
        assert_eq!(message.can_release(), expected, "{message:?}");
        yes += u32::from(expected);
    }
    assert!(yes > 1_000, "{yes}");
}

#[test]
fn a_note_on_a_pedal_down_and_the_rest_cannot_release() {
    let note = channel_voice::NoteNumber::new(60).unwrap();
    let midi1 = |voice| Message::midi1(MidiChannel::MIN, voice);
    let midi2 = |voice| Message::midi2(MidiChannel::MIN, voice);
    let change = |number, value| {
        let controller = ControllerNumber::new(number).unwrap();
        midi1(channel_voice::Message::control_change(
            controller,
            U7::new(value).unwrap(),
        ))
    };
    let system = |status: u32| {
        Ump::masked([0x1000_0000 | status << 16, 0, 0, 0])
            .decode()
            .unwrap()
    };
    let no = [
        midi1(channel_voice::Message::note_on(note, U7::MAX)),
        // A MIDI 2.0 Note On of velocity 0 is a Note On.
        midi2(ChannelVoice::note_on(note, Velocity::MIN)),
        // Pedals that go down, and switches that keep nothing.
        change(64, 64),
        change(66, 127),
        change(65, 0),
        change(67, 0),
        change(68, 0),
        // Local Control, the one Channel Mode message that ends nothing.
        change(122, 0),
        change(7, 0),
        midi1(channel_voice::Message::ProgramChange(U7::MIN)),
        midi1(channel_voice::Message::ChannelPressure(U7::MIN)),
        midi1(channel_voice::Message::PitchBend(U14::new(0x2000).unwrap())),
        midi2(ChannelVoice::control_change(
            ControllerNumber::DAMPER_PEDAL,
            ControlValue::MAX,
        )),
        // Clock, Start, Continue, Stop and Active Sensing.
        system(0xF8),
        system(0xFA),
        system(0xFB),
        system(0xFC),
        system(0xFE),
    ];
    for message in no {
        assert!(!message.can_release(), "{message:?}");
    }
}
