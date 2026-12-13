//! `tutti_ump::sysex7::Packets` (`tutti_ump::sysex7::Message::packets` and `checked`): one payload as SysEx7 packets
//! (M2-104 section 7.7), and `tutti_ump::sysex7::Packet::bytes`.

use crate::common::payload;
use tutti_midi1::U7;
use tutti_ump::assembler::Step;
use tutti_ump::sysex7;
use tutti_ump::sysex7::Form;
use tutti_ump::sysex7::SysEx7Part;
use tutti_ump::sysex8;
use tutti_ump::{Message, MidiGroup, Ump};
use tutti_units::Losses;

/// The packets of a payload of 7-bit values, checked through `tutti_ump::sysex7::Payload::try_from`.
fn sysex7_packets(group: MidiGroup, payload: &[u8]) -> sysex7::Packets<'_> {
    sysex7::Packets::from_payload(
        group,
        sysex7::Payload::try_from(payload).expect("7-bit bytes"),
    )
}

fn raw(payload: &[u8]) -> Vec<u8> {
    payload.to_vec()
}

/// Each packet as its status and bytes, read back through `decode`.
fn decoded(group: MidiGroup, p: &[u8]) -> Vec<(Form, Vec<u8>)> {
    sysex7_packets(group, p)
        .map(|ump| {
            let Ok(Message::SysEx7(g, packet)) = ump.decode() else {
                panic!("not a SysEx7 packet");
            };
            assert_eq!(g, group);
            (packet.form(), packet.bytes().to_vec())
        })
        .collect()
}

use Form::{Complete, Continue, End, Start};

/// Up to six bytes is one `Complete`; empty is one `Complete` of no bytes.
/// Spec: m2-104/7.7#1
#[test]
fn a_short_payload_is_one_complete_packet() {
    assert_eq!(
        decoded(MidiGroup::new(0).unwrap(), &[]),
        [(Complete, vec![])]
    );
    let one = payload(1);
    assert_eq!(
        decoded(MidiGroup::new(0).unwrap(), &one),
        [(Complete, raw(&one))]
    );
    let six = payload(6);
    assert_eq!(
        decoded(MidiGroup::new(0).unwrap(), &six),
        [(Complete, raw(&six))]
    );
}

/// Seven bytes: `Start` with six, `End` with one.
/// Spec: m2-104/7.7#1
#[test]
fn seven_bytes_are_start_and_end() {
    let p = payload(7);
    let r = raw(&p);
    assert_eq!(
        decoded(MidiGroup::new(0).unwrap(), &p),
        [(Start, r[..6].to_vec()), (End, r[6..].to_vec())]
    );
}

/// Twelve bytes: `Start` and `End`, six each; thirteen: a `Continue` between.
/// Spec: m2-104/7.7#1, m2-104/7.7#2
#[test]
fn twelve_and_thirteen_bytes() {
    let p = payload(12);
    let r = raw(&p);
    assert_eq!(
        decoded(MidiGroup::new(0).unwrap(), &p),
        [(Start, r[..6].to_vec()), (End, r[6..].to_vec())]
    );
    let p = payload(13);
    let r = raw(&p);
    assert_eq!(
        decoded(MidiGroup::new(0).unwrap(), &p),
        [
            (Start, r[..6].to_vec()),
            (Continue, r[6..12].to_vec()),
            (End, r[12..].to_vec())
        ]
    );
}

/// A long payload: `Start`, `Continue`*, `End`, six bytes each but the last,
/// and nothing else between the `Start` and the `End`.
/// Spec: m2-104/7.7#1, m2-104/7.7#2, m2-104/7.7.1#1, m2-104/7.7.1#2
#[test]
fn a_long_payload_runs_start_continue_end() {
    let p = payload(1000);
    let got = decoded(MidiGroup::new(0).unwrap(), &p);
    assert_eq!(got.len(), 1000usize.div_ceil(6));
    assert_eq!(got[0].0, Start);
    assert_eq!(got.last().unwrap().0, End);
    assert!(got[1..got.len() - 1].iter().all(|(s, _)| *s == Continue));
    assert!(got[..got.len() - 1].iter().all(|(_, b)| b.len() == 6));
    assert_eq!(got.last().unwrap().1.len(), 1000 - 6 * 166);
    let joined: Vec<u8> = got.into_iter().flat_map(|(_, b)| b).collect();
    assert_eq!(joined, raw(&p));
}

/// `len()` is the packet count at every point, and the iterator is fused.
#[test]
fn len_counts_the_packets_left_and_the_iterator_is_fused() {
    for len in 0..=40 {
        let p = payload(len);
        let mut it = sysex7_packets(MidiGroup::new(0).unwrap(), &p);
        let mut left = len.div_ceil(6).max(1);
        assert_eq!(it.len(), left, "length {len}");
        while it.next().is_some() {
            left -= 1;
            assert_eq!(it.len(), left, "length {len}");
        }
        assert_eq!(it.next(), None);
        assert_eq!(it.next(), None);
        assert_eq!(it.len(), 0);
    }
}

/// Every packet carries the group it was asked for.
#[test]
fn the_group_is_on_every_packet() {
    let p = payload(20);
    for g in [0u8, 5, 15] {
        let group = MidiGroup::new(g).unwrap();
        let umps: Vec<Ump> = sysex7_packets(group, &p).collect();
        assert_eq!(umps.len(), 4);
        for ump in umps {
            assert_eq!((ump.words()[0] >> 24) & 0xF, u32::from(g));
            let Ok(Message::SysEx7(got, _)) = ump.decode() else {
                panic!()
            };
            assert_eq!(got, group);
        }
    }
}

/// The writer's packets assemble back into the message's payload, for every
/// length, through `tutti_ump::sysex7::Message::packets`.
#[test]
fn the_assembler_gives_back_the_message() {
    for len in 0..=40 {
        let p = payload(len);
        let mut framed = vec![0xF0];
        framed.extend(raw(&p));
        framed.push(0xF7);
        let message = sysex7::Message::try_from(&framed[..]).unwrap();
        let group = MidiGroup::new(3).unwrap();

        let mut asm = sysex7::Assembler::new(vec![0u8; 128], 64, 1).unwrap();
        let mut out = None;
        for ump in message.packets(group) {
            if let Step::Complete(done) = asm.push(ump) {
                assert!(out.replace(done.bytes().to_vec()).is_none());
            }
        }
        assert_eq!(
            out.as_deref(),
            Some(message.payload().bytes()),
            "length {len}"
        );
        assert_eq!(asm.dropped(), Losses::ZERO);
        // The two entry points agree.
        assert!(message.packets(group).eq(sysex7_packets(group, &p)));
    }
}

/// A packet of up to six bytes holds exactly the bytes it was made from, no padding.
#[test]
fn a_sysex7_packet_holds_exactly_the_bytes_it_was_made_from() {
    for len in 0..=6 {
        let given = raw(&payload(len));
        let packet = sysex7::Packet::new(Complete, &given).unwrap();
        assert_eq!(packet.bytes(), given);
    }
}

/// A SysEx7 packet holds six bytes at most and each is 7-bit; a SysEx8 packet holds thirteen
/// and every byte value.
#[test]
fn a_sysex_packet_refuses_more_than_its_capacity() {
    assert!(sysex7::Packet::new(Complete, &[0; 7]).is_err());
    assert!(sysex7::Packet::new(Complete, &[0x80]).is_err());
    assert!(sysex8::Packet::new(Complete, sysex8::StreamId::new(0), &[0xFF; 14]).is_err());
    let full = sysex8::Packet::new(Complete, sysex8::StreamId::new(0), &[0xFF; 13]).unwrap();
    assert_eq!(full.bytes(), [0xFF; 13]);
}

/// The words of a single packet from M2-104 Table 18: type 3, group, status 0,
/// byte count, then the bytes.
/// Spec: m2-104/msg/3/0
#[test]
fn a_single_packet_is_the_spec_words() {
    let words = |group, payload: &[u8]| {
        let mut packets = sysex7_packets(MidiGroup::new(group).unwrap(), payload);
        assert_eq!(packets.len(), 1);
        packets.next().unwrap().words().to_vec()
    };
    assert_eq!(
        words(3, &[0x7E, 0x7F, 0x06, 0x01]),
        [0x3304_7E7F, 0x0601_0000]
    );
    assert_eq!(words(0, &[]), [0x3000_0000, 0]);
    assert_eq!(words(15, &[1, 2, 3, 4, 5, 6]), [0x3F06_0102, 0x0304_0506]);
}

/// `tutti_ump::sysex7::Payload` refuses a byte of 128 or more instead of masking it, naming its
/// index, and accepts every 7-bit payload (M2-104 section 7.7).
#[test]
fn a_high_bit_is_refused_not_masked() {
    assert_eq!(
        sysex7::Payload::try_from(&[1, 0x80, 2][..]),
        Err(sysex7::Error::NotSevenBit { index: 1 })
    );
    assert_eq!(
        sysex7::Payload::try_from(&[0xF7][..]),
        Err(sysex7::Error::NotSevenBit { index: 0 })
    );
    assert!(sysex7::Payload::try_from(&[0x7F][..]).is_ok());
    assert!(sysex7::Payload::try_from(&[][..]).is_ok());
    for len in 0..=20 {
        assert!(sysex7::Payload::try_from(&raw(&payload(len))[..]).is_ok());
    }
}

/// `tutti_ump::sysex7::Payload::of` keeps a 7-bit literal as it is.
#[test]
fn of_keeps_a_seven_bit_literal() {
    assert_eq!(sysex7::Payload::of(&[1, 0x7F]).bytes(), [1, 0x7F]);
}

/// `tutti_ump::sysex7::Payload::of` panics on a byte of 128 or more.
#[test]
#[should_panic(expected = "below 128")]
fn of_panics_on_a_high_bit() {
    let _ = sysex7::Payload::of(&[1, 0x80]);
}

/// Section 7.7, `# of bytes`: the bytes after the valid ones are zero, and a
/// packet may hold fewer than six (the last of a message, any length).
/// Spec: m2-104/7.7#3, m2-104/7.7#4
#[test]
fn unused_bytes_of_a_packet_are_zero() {
    for len in 0..=13 {
        let body = vec![0x7F; len];
        for ump in sysex7_packets(MidiGroup::new(0).unwrap(), &body) {
            let count = ((ump.words()[0] >> 16) & 0xF) as usize;
            assert!(count <= 6);
            let bytes: Vec<u8> = [
                ump.words()[0] >> 8,
                ump.words()[0],
                ump.words()[1] >> 24,
                ump.words()[1] >> 16,
                ump.words()[1] >> 8,
                ump.words()[1],
            ]
            .iter()
            .map(|w| *w as u8)
            .collect();
            assert!(bytes[..count].iter().all(|b| *b == 0x7F), "{len}");
            assert!(bytes[count..].iter().all(|b| *b == 0), "{len}");
            assert_eq!(<[u32; 4]>::from(ump)[2..], [0, 0], "{len}");
        }
    }
}

/// One part of a message as its packets' status and bytes.
fn part_packets(data: &[u8], part: SysEx7Part) -> Vec<(Form, Vec<u8>)> {
    let data: Vec<U7> = data.iter().map(|&b| U7::new(b).expect("7-bit")).collect();
    sysex7::Packets::part(MidiGroup::new(0).unwrap(), &data, part)
        .map(|ump| {
            let Ok(Message::SysEx7(_, packet)) = ump.decode() else {
                panic!("not a SysEx7 packet");
            };
            (packet.form(), packet.bytes().to_vec())
        })
        .collect()
}

/// A message sent whole is one `Complete` of up to six bytes, none included;
/// seven bytes are a `Start` of six and an `End` of one.
/// Spec: m2-104/7.7#1, m2-104/7.7#2
#[test]
fn a_whole_message_part_is_complete_up_to_six_bytes() {
    assert_eq!(part_packets(&[], SysEx7Part::Only), [(Complete, vec![])]);
    let six = raw(&payload(6));
    assert_eq!(
        part_packets(&six, SysEx7Part::Only),
        [(Complete, six.clone())]
    );
    let seven = raw(&payload(7));
    assert_eq!(
        part_packets(&seven, SysEx7Part::Only),
        [(Start, seven[..6].to_vec()), (End, seven[6..].to_vec())]
    );
}

/// The first part of a divided message opens with a `Start` and never ends the
/// message; a middle part is `Continue`s; the last part closes with an `End`.
/// Spec: m2-104/7.7#1, m2-104/7.7#2
#[test]
fn the_parts_of_a_divided_message_are_start_continue_end() {
    let seven = raw(&payload(7));
    assert_eq!(
        part_packets(&seven, SysEx7Part::First),
        [
            (Start, seven[..6].to_vec()),
            (Continue, seven[6..].to_vec())
        ]
    );
    assert_eq!(
        part_packets(&seven, SysEx7Part::Middle),
        [
            (Continue, seven[..6].to_vec()),
            (Continue, seven[6..].to_vec())
        ]
    );
    assert_eq!(
        part_packets(&seven, SysEx7Part::Last),
        [(Continue, seven[..6].to_vec()), (End, seven[6..].to_vec())]
    );
    let three = raw(&payload(3));
    assert_eq!(
        part_packets(&three, SysEx7Part::First),
        [(Start, three.clone())]
    );
    assert_eq!(
        part_packets(&three, SysEx7Part::Middle),
        [(Continue, three.clone())]
    );
    assert_eq!(part_packets(&three, SysEx7Part::Last), [(End, three)]);
}

/// An empty part is one packet of no bytes.
/// Spec: m2-104/7.7#1, m2-104/7.7#4
#[test]
fn an_empty_part_is_one_packet_of_no_bytes() {
    assert_eq!(part_packets(&[], SysEx7Part::First), [(Start, vec![])]);
    assert_eq!(part_packets(&[], SysEx7Part::Middle), [(Continue, vec![])]);
    assert_eq!(part_packets(&[], SysEx7Part::Last), [(End, vec![])]);
}

/// `len()` of a part counts its packets.
#[test]
fn a_part_reports_its_packet_count() {
    let data: Vec<U7> = (0..13).map(|raw| U7::new(raw).unwrap()).collect();
    let mut it = sysex7::Packets::part(MidiGroup::new(0).unwrap(), &data, SysEx7Part::Middle);
    assert_eq!(it.len(), 3);
    it.next();
    assert_eq!(it.len(), 2);
    let mut it = sysex7::Packets::part(MidiGroup::new(0).unwrap(), &data, SysEx7Part::First);
    assert_eq!(it.len(), 3);
    it.by_ref().for_each(drop);
    assert_eq!(it.len(), 0);
    let mut it = sysex7::Packets::part(MidiGroup::new(0).unwrap(), &data, SysEx7Part::Only);
    assert_eq!(it.len(), 3);
    it.next();
    assert_eq!(it.len(), 2);
}

/// A part of exactly six bytes is one packet: a First opens (Start, never
/// Complete), a Middle continues and a Last ends, with no empty packet after.
/// Spec: m2-104/7.7#1, m2-104/7.7#2
#[test]
fn a_six_byte_part_is_one_packet_of_its_place() {
    let six = raw(&payload(6));
    assert_eq!(
        part_packets(&six, SysEx7Part::First),
        [(Start, six.clone())]
    );
    assert_eq!(
        part_packets(&six, SysEx7Part::Middle),
        [(Continue, six.clone())]
    );
    assert_eq!(part_packets(&six, SysEx7Part::Last), [(End, six)]);
}

/// Twelve bytes: a whole message is Start and End of six each; a last part is
/// Continue then End.
/// Spec: m2-104/7.7#1, m2-104/7.7#2
#[test]
fn a_twelve_byte_part_is_two_full_packets() {
    let twelve = raw(&payload(12));
    assert_eq!(
        part_packets(&twelve, SysEx7Part::Only),
        [(Start, twelve[..6].to_vec()), (End, twelve[6..].to_vec())]
    );
    assert_eq!(
        part_packets(&twelve, SysEx7Part::Last),
        [
            (Continue, twelve[..6].to_vec()),
            (End, twelve[6..].to_vec())
        ]
    );
}

/// The refusal of a packet names its cause, not only that there is one.
#[test]
fn a_refused_sysex_packet_names_its_cause() {
    assert_eq!(
        sysex7::Packet::new(Complete, &[0; 7]),
        Err(sysex7::PacketError::TooLong)
    );
    assert_eq!(
        sysex7::Packet::new(Complete, &[0x80]),
        Err(sysex7::PacketError::NotSevenBit)
    );
    assert_eq!(
        sysex8::Packet::new(Complete, sysex8::StreamId::new(0), &[0; 14]),
        Err(sysex8::PacketTooLong)
    );
}
