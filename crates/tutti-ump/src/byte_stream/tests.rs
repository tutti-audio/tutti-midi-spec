use super::*;
use crate::Form;
use crate::Ump;
use crate::midi2;
use crate::midi2::Bank;
use crate::midi2::ControlValue;
use crate::sysex7;
use crate::translation::Translation;
use crate::{Address, Group, Message};
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::{MidiChannel, U7};

fn parse(bytes: &[u8]) -> Vec<Message> {
    let mut out = Vec::new();
    Reader::new(Group::MIN).push_all(bytes, |message| out.push(message));
    out
}

// ---- spec-literal wire bytes ----------------------------------------------------

/// M2-104 Appendix D: Bank Select MSB is CC 0 and LSB is CC 32.
/// Spec: m1/p.13#6
#[test]
fn a_bank_is_cc0_msb_then_cc32_lsb() {
    let bank = Bank {
        msb: U7::new(3).unwrap(),
        lsb: U7::new(4).unwrap(),
    };
    let [msb, lsb] = bank.to_bytes(MidiChannel::new(2).unwrap());
    assert_eq!(msb.padded(), [0xB2, 0, 3]);
    assert_eq!(lsb.padded(), [0xB2, 32, 4]);
}

// ---- running status and real-time bytes ----------------------------------------

/// Every kind of message the parser makes carries the parser's group, not the
/// first group: a channel message, each system common and real-time message,
/// and each SysEx packet status; so does `message`.
#[test]
fn the_group_is_the_parsers() {
    let g = Group::new(5).unwrap();
    let mut wire = vec![0x93, 60, 100, 0xF1, 0x20, 0xF2, 1, 2, 0xF3, 4, 0xF6];
    wire.extend([0xF8, 0xFA, 0xFB, 0xFC, 0xFE, 0xFF]);
    wire.extend([0xF0, 1, 0xF7]);
    wire.extend((0xF0..=0xF0).chain(1..=13).chain([0xF7]));
    let mut messages: Vec<Message> = Vec::new();
    Reader::new(g).push_all(&wire, |message| messages.push(message));
    let groups: Vec<Group> = messages
        .iter()
        .map(|m| match *m {
            Message::Midi1ChannelVoice(a, _) => a.group,
            Message::System(group, _) | Message::SysEx7(group, _) => group,
            other => panic!("{other:?}"),
        })
        .collect();
    // 1 channel, 3 common with data, tune request, 6 real-time, 1 + 3 SysEx.
    assert_eq!(groups.len(), 1 + 3 + 1 + 6 + 1 + 3);
    assert!(groups.iter().all(|&group| group == g), "{groups:?}");
    for bytes in [&[0x90u8, 60, 100][..], &[0xF3, 4], &[0xF6], &[0xFA]] {
        let message = parse_exact(g, bytes).expect("a message");
        let (Message::Midi1ChannelVoice(Address { group, .. }, _) | Message::System(group, _)) =
            message
        else {
            panic!("{message:?}");
        };
        assert_eq!(group, g, "{bytes:02X?}");
    }
}

// ---- SysEx -----------------------------------------------------------------------

/// MIDI 1.0, System Exclusive: any status byte except a real-time one ends the message. A
/// message cut by a Note On after eight data bytes is a `Start`, then an `End` holding the
/// two bytes left, then the Note On.
/// Spec: m1/p.5#3
#[test]
fn a_status_byte_ends_a_sysex_message_with_its_end_packet() {
    let mut wire = vec![0xF0];
    wire.extend(1..=8u8);
    wire.extend([0x90, 60, 100]);
    let messages = parse(&wire);
    let [
        Message::SysEx7(_, start),
        Message::SysEx7(_, end),
        Message::Midi1ChannelVoice(..),
    ] = messages[..]
    else {
        panic!("{messages:?}");
    };
    assert_eq!((start.form(), start.bytes().len()), (Form::Start, 6));
    assert_eq!((end.form(), end.bytes().len()), (Form::End, 2));
}

/// A cut message the reader holds fewer than six bytes of ends as a `Complete`, and a second
/// `0xF0` starts a message after it; a real-time byte inside does not cut.
#[test]
fn a_second_start_ends_the_first_and_real_time_does_not_cut() {
    let messages = parse(&[0xF0, 1, 0xF8, 2, 0xF0, 3, 0xF7]);
    let forms: Vec<_> = messages
        .iter()
        .map(|m| match m {
            Message::SysEx7(_, packet) => Some((packet.form(), packet.bytes().len())),
            _ => None,
        })
        .collect();
    assert_eq!(
        forms,
        [None, Some((Form::Complete, 2)), Some((Form::Complete, 1))]
    );
}

// ---- one message at the start of a fixed field ------------------------------------

// ---- round trips ------------------------------------------------------------------

// ---- framing ----------------------------------------------------------------------

/// Spec: m1/p.5#5
#[test]
fn framing_adds_the_delimiters_and_knows_its_length() {
    let f = system_exclusive(&[1u8, 2, 3]);
    assert_eq!(f.len(), 5);
    assert_eq!(f.collect::<Vec<_>>(), [0xF0, 1, 2, 3, 0xF7]);
    assert_eq!(
        system_exclusive::<u8>(&[]).collect::<Vec<_>>(),
        [0xF0, 0xF7]
    );

    let payload = [U7::new(9).unwrap()];
    let mut f = system_exclusive(&payload);
    assert_eq!(f.len(), 3);
    assert_eq!(f.next(), Some(0xF0));
    assert_eq!(f.len(), 2);
    assert_eq!(f.next(), Some(9));
    assert_eq!(f.next(), Some(0xF7));
    assert_eq!((f.len(), f.next(), f.next()), (0, None, None));
}

#[test]
fn only_a_complete_packet_has_a_framed_form() {
    let complete = sysex7::Packet::new(Form::Complete, &[7, 8]).unwrap();
    assert_eq!(
        complete.framed().unwrap().collect::<Vec<_>>(),
        [0xF0, 7, 8, 0xF7]
    );
    for s in [Form::Start, Form::Continue, Form::End] {
        assert!(sysex7::Packet::new(s, &[1]).unwrap().framed().is_none());
    }
}

/// What the parser emits for a message is what `frame` frames: the framed
/// bytes of a `Complete` packet parse back to it.
#[test]
fn a_framed_packet_parses_back_to_itself() {
    for n in 0..=6u8 {
        let payload: Vec<u8> = (1..=n).collect();
        let packet = sysex7::Packet::new(Form::Complete, &payload).unwrap();
        let wire: Vec<u8> = packet.framed().unwrap().collect();
        assert_eq!(parse(&wire), [Message::SysEx7(Group::MIN, packet)]);
    }
}

// ---- a packet's MIDI 1.0 bytes -------------------------------------------------

fn midi1_bytes(first: u32) -> Option<Vec<u8>> {
    let message = Ump::masked([first, 0, 0, 0]).decode().ok()?;
    let mut sent = message.to_midi1(Translation::Default).ok()?;
    sent.next().map(|b| b.as_slice().to_vec())
}

/// M2-104 section 7.3 and 7.6: a type 2 word is a channel voice message and a
/// type 1 word a system one, the status byte in bits 23-16.
#[test]
fn a_type_2_or_type_1_word_is_its_midi1_bytes() {
    assert_eq!(midi1_bytes(0x2090_3C64), Some(vec![0x90, 0x3C, 0x64]));
    assert_eq!(midi1_bytes(0x20C3_0A00), Some(vec![0xC3, 0x0A]));
    assert_eq!(midi1_bytes(0x10F8_0000), Some(vec![0xF8]));
    assert_eq!(midi1_bytes(0x10F2_0102), Some(vec![0xF2, 0x01, 0x02]));
}

/// A byte the message does not use is not part of it.
#[test]
fn bytes_a_message_does_not_use_are_not_read() {
    assert_eq!(midi1_bytes(0x20C3_0A7F), Some(vec![0xC3, 0x0A]));
    assert_eq!(midi1_bytes(0x10F8_FFFF), Some(vec![0xF8]));
}

#[test]
fn a_status_that_does_not_belong_to_the_type_has_no_bytes() {
    // F4 is undefined; F8 is not channel voice; 90 is not system; 70 is no status.
    for first in [0x10F4_0000, 0x20F8_0000, 0x1090_3C64, 0x2070_0000] {
        assert_eq!(midi1_bytes(first), None, "{first:#010x}");
    }
}

/// Utility (0), Data 64 (3) and Flex Data (D) have no MIDI 1.0 form.
#[test]
fn another_message_type_has_no_bytes() {
    for first in [0x0000_0000, 0x3004_7E7F, 0xD010_0000] {
        assert_eq!(midi1_bytes(first), None, "{first:#010x}");
    }
}

/// The decoder reads a data byte's low 7 bits (M2-104 section 7.3): bit 7 of a byte a MIDI 1.0
/// message uses is not part of its value.
#[test]
fn a_data_byte_with_bit_7_set_is_read_by_its_low_seven_bits() {
    assert_eq!(midi1_bytes(0x2090_3C80), Some(vec![0x90, 0x3C, 0x00]));
    assert_eq!(midi1_bytes(0x2090_80E4), Some(vec![0x90, 0x00, 0x64]));
}

/// A controller's four Control Changes are the longest sequence one message makes (D.2.3).
#[test]
fn a_registered_controller_is_four_control_changes_of_three_bytes() {
    let rpn = Message::Midi2ChannelVoice(
        Address {
            group: Group::MIN,
            channel: MidiChannel::MIN,
        },
        midi2::ChannelVoice::RegisteredController {
            controller: Rpn::PITCH_BEND_SENSITIVITY,
            value: ControlValue::new(12 << 25),
        },
    );
    let sent: Vec<usize> = rpn
        .to_midi1(Translation::Default)
        .unwrap()
        .map(|b| b.as_slice().len())
        .collect();
    assert_eq!(sent, [3, 3, 3, 3]);
}

mod writer {
    use tutti_midi1::channel_voice::{self, NoteNumber};
    use tutti_midi1::system::{self, RealTime};
    use tutti_midi1::{MidiChannel, U7};

    use crate::Ump;
    use crate::byte_stream::{Wire, Writer};

    fn ump(first: u32, second: u32) -> Ump {
        Ump::masked([first, second, 0, 0])
    }

    /// M2-104 section 6.2: the three MIDI 1.0 types and the Utility NOOP have a form; MIDI 2.0
    /// Channel Voice, Data 128, Flex Data, UMP Stream and the Utility messages but the NOOP do not.
    #[test]
    fn a_packet_has_a_byte_stream_form_by_its_message_type() {
        for first in [0x2090_3C64, 0x10F8_0000, 0x3004_7E7F, 0x0000_0000] {
            assert!(ump(first, 0).has_byte_stream_form(), "{first:#010x}");
        }
        for first in [
            0x4090_3C00,
            0x5001_0000,
            0xD010_0000,
            0xF000_0000,
            0x0010_0000, // JR Clock
            0x0020_0000, // JR Timestamp
        ] {
            assert!(!ump(first, 0).has_byte_stream_form(), "{first:#010x}");
        }
    }

    #[test]
    fn packets_become_wire_messages_and_sysex_joins() {
        let mut writer = Writer::new(16);
        let note_on =
            channel_voice::Message::note_on(NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
        assert_eq!(
            writer.push(ump(0x2093_3C64, 0)).wire,
            Wire::ChannelVoice(MidiChannel::new(3).unwrap(), note_on)
        );
        assert_eq!(
            writer.push(ump(0x10F8_0000, 0)).wire,
            Wire::System(system::Message::RealTime(RealTime::TimingClock))
        );
        assert_eq!(writer.push(ump(0, 0)).wire, Wire::Nothing, "NOOP");
        // F0 1 2 3 4 5 6 7 8 F7 as a Start and an End.
        assert_eq!(
            writer.push(ump(0x3016_0102, 0x0304_0506)).wire,
            Wire::Nothing
        );
        let Wire::SysEx(payload) = writer.push(ump(0x3032_0708, 0)).wire else {
            panic!("the End completes the message");
        };
        assert_eq!(payload.bytes(), [1, 2, 3, 4, 5, 6, 7, 8]);
        assert!(payload.data().map(U7::get).eq(1..=8));
    }

    /// MIDI 1.0 p. A-2: a sender that uses Running Status sends the status byte again every few
    /// seconds, for a receiver that connects late. This writer leaves out none.
    ///
    /// Spec: m1/p.A2#3
    #[test]
    fn a_repeated_status_byte_is_written_every_time() {
        let mut writer = Writer::new(16);
        let mut wire = |first| writer.push(ump(first, 0)).wire.bytes().collect::<Vec<u8>>();
        assert_eq!(wire(0x2090_3C64), [0x90, 0x3C, 0x64]);
        assert_eq!(wire(0x2090_3E64), [0x90, 0x3E, 0x64]);
    }

    /// Each message has its status byte, and as many data bytes as its status takes.
    /// Spec: m1/p.5#5
    #[test]
    fn the_bytes_are_the_midi_1_message() {
        let mut writer = Writer::new(16);
        for (first, bytes) in [
            (0x2091_3C64, &[0x91, 0x3C, 0x64][..]),
            (0x20C3_0A00, &[0xC3, 0x0A]),
            (0x10F2_0102, &[0xF2, 0x01, 0x02]),
            (0x10F8_0000, &[0xF8]),
            (0x3002_7E09, &[0xF0, 0x7E, 0x09, 0xF7]),
            (0x3000_0000, &[0xF0, 0xF7]),
            (0x0000_0000, &[]),
        ] {
            let wire = writer.push(ump(first, 0)).wire;
            assert!(wire.bytes().eq(bytes.iter().copied()), "{first:#010x}");
        }
    }

    #[test]
    fn a_sysex_past_the_capacity_is_dropped_and_counted() {
        let mut writer = Writer::new(4);
        assert_eq!(
            writer.push(ump(0x3016_0102, 0x0304_0506)).wire,
            Wire::Nothing
        );
        assert_eq!(writer.push(ump(0x3032_0708, 0)).wire, Wire::Nothing);
        assert_eq!(writer.losses().lost, 1);
    }

    /// A packet's counts: what `wire` was made from, the messages lost and the packets given up.
    fn counts(writer: &mut Writer, first: u32) -> (usize, u64, usize) {
        let pushed = writer.push(ump(first, 0x0102_0304));
        (pushed.packets, pushed.lost.lost, pushed.abandoned_packets)
    }

    const START: u32 = 0x3016_0102;
    const CONTINUE: u32 = 0x3026_0102;
    const END: u32 = 0x3036_0102;
    const COMPLETE: u32 = 0x3002_7E09;

    /// A port that refuses a System Exclusive message of three packets has lost the three, and
    /// one that takes it has lost none. A message the writer breaks off is lost either way.
    #[test]
    fn what_is_not_sent_counts_the_packets() {
        let mut writer = Writer::new(64);
        for first in [START, CONTINUE] {
            assert_eq!(
                writer.push(ump(first, 0x0102_0304)).not_sent(true),
                tutti_units::Losses::ZERO
            );
        }
        let whole = writer.push(ump(END, 0x0102_0304));
        assert_eq!(whole.not_sent(true), tutti_units::Losses::lost(3));
        assert_eq!(whole.not_sent(false), tutti_units::Losses::ZERO);

        let _ = writer.push(ump(START, 0x0102_0304));
        // A new message of the Group ends the one of one packet that is open.
        let broken = writer.push(ump(COMPLETE, 0));
        assert_eq!(broken.not_sent(false), tutti_units::Losses::lost(1));
        assert_eq!(broken.not_sent(true), tutti_units::Losses::lost(2));
    }

    /// A System Exclusive message counts every packet it was made from, and a message of one
    /// packet or a note counts one.
    #[test]
    fn a_push_says_how_many_packets_its_wire_message_has() {
        let mut writer = Writer::new(64);
        assert_eq!(counts(&mut writer, START), (0, 0, 0));
        assert_eq!(counts(&mut writer, CONTINUE), (0, 0, 0));
        assert_eq!(counts(&mut writer, END), (3, 0, 0));
        assert_eq!(counts(&mut writer, COMPLETE), (1, 0, 0));
        assert_eq!(counts(&mut writer, 0x2090_3C64), (1, 0, 0));
        assert_eq!(counts(&mut writer, 0), (0, 0, 0), "NOOP");
    }

    /// M2-104 section 7.7: another packet of the Group ends a System Exclusive message. The
    /// packets it had are given up, whatever ended it, and it is one message lost.
    #[test]
    fn a_broken_off_sysex_gives_up_its_packets() {
        for (ending, packets) in [(0x2090_3C64, 1), (COMPLETE, 1), (START, 0)] {
            let mut writer = Writer::new(64);
            let _ = writer.push(ump(START, 0));
            let _ = writer.push(ump(CONTINUE, 0));
            assert_eq!(
                counts(&mut writer, ending),
                (packets, 1, 2),
                "{ending:#010x}"
            );
        }
        // Another Group and a clock leave it open (section 7.7.1).
        let mut writer = Writer::new(64);
        let _ = writer.push(ump(START, 0));
        assert_eq!(counts(&mut writer, 0x2190_3C64), (1, 0, 0));
        assert_eq!(counts(&mut writer, 0x10F8_0000), (1, 0, 0));
        assert_eq!(counts(&mut writer, END), (2, 0, 0));
    }

    /// The rest of a lost message is given up packet by packet, and the message counted once.
    #[test]
    fn the_rest_of_a_lost_sysex_is_given_up() {
        let mut writer = Writer::new(8);
        assert_eq!(counts(&mut writer, START), (0, 0, 0));
        assert_eq!(counts(&mut writer, CONTINUE), (0, 1, 2), "past the room");
        assert_eq!(counts(&mut writer, CONTINUE), (0, 0, 1));
        assert_eq!(counts(&mut writer, END), (0, 0, 1));
        // With its Start missed, an End is a message lost.
        assert_eq!(counts(&mut writer, END), (0, 1, 1));
    }
}
