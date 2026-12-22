//! System Exclusive 8 (M2-104 section 7.8): the packet shapes of Table 19, the
//! Stream ID's independence, section 7.8.1's abort and no-prohibition note,
//! and the assembler's drop counting, checked against packets built from the
//! spec's fields as well as against the writer.

use tutti_midi1::MidiChannel;
use tutti_ump::Form;
use tutti_ump::assembler::Step;
use tutti_ump::sysex7;
use tutti_ump::sysex8;
use tutti_ump::{Group, Message, Ump};
use tutti_units::Losses;

const GROUP_0: Group = Group::new(0).unwrap();

/// The packets of `payload` on stream `id`.
fn written(id: u8, group: Group, payload: &[u8]) -> Vec<Ump> {
    sysex8::Packets::new(group, sysex8::StreamId::new(id), payload).collect()
}

fn assembler(simultaneous: usize) -> sysex8::Assembler<Vec<u8>> {
    sysex8::Assembler::new(vec![0; 64 * simultaneous], 64, simultaneous).unwrap()
}

/// A packet from the spec's bit positions (Figure 85): message type 5, group,
/// status in 23-20, `# of bytes` in 19-16, stream id in byte 3, data after.
fn raw(group: u32, status: u32, count: u32, stream: u32, data: &[u8]) -> Ump {
    let mut bytes = [0u8; 13];
    bytes[..data.len()].copy_from_slice(data);
    let word = |i: usize| u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    Ump::masked([
        0x5000_0000
            | (group << 24)
            | (status << 20)
            | (count << 16)
            | (stream << 8)
            | u32::from(bytes[0]),
        word(1),
        word(5),
        word(9),
    ])
}

const COMPLETE: u32 = 0;
const START: u32 = 1;
const CONTINUE: u32 = 2;
const END: u32 = 3;

/// A packet with the right `# of bytes` for `data`.
fn sysex8_packet(status: u32, stream: u32, data: &[u8]) -> Ump {
    raw(0, status, data.len() as u32 + 1, stream, data)
}

/// The messages a stream of UMPs completes.
fn feed(
    a: &mut sysex8::Assembler<Vec<u8>>,
    umps: impl IntoIterator<Item = Ump>,
) -> Vec<(u8, u8, Vec<u8>)> {
    umps.into_iter()
        .filter_map(|u| match a.push(u) {
            Step::Complete(m) => Some((m.group.get(), m.stream_id.get(), m.payload.to_vec())),
            _ => None,
        })
        .collect()
}

fn payload(len: usize) -> Vec<u8> {
    (0..len).map(|i| 0x80 | i as u8).collect()
}

/// Section 7.8, Table 19: a payload that fits one UMP (13 bytes after the
/// Stream ID) is a Complete; otherwise a Start, Continues and an End, 13 bytes
/// each but the last. The Stream ID is in every packet, and `# of bytes`
/// counts it.
/// Spec: m2-104/7.8#1, m2-104/7.8#2
#[test]
fn packets_follow_table_19_at_boundary_sizes() {
    // (payload length, statuses, `# of bytes` of each packet)
    let cases: [(usize, &[u32], &[u32]); 8] = [
        (0, &[COMPLETE], &[1]),
        (1, &[COMPLETE], &[2]),
        (13, &[COMPLETE], &[14]),
        (14, &[START, END], &[14, 2]),
        (26, &[START, END], &[14, 14]),
        (27, &[START, CONTINUE, END], &[14, 14, 2]),
        (39, &[START, CONTINUE, END], &[14, 14, 14]),
        (40, &[START, CONTINUE, CONTINUE, END], &[14, 14, 14, 2]),
    ];
    for (len, statuses, counts) in cases {
        let data = payload(len);
        let (group, id, data) = (Group::new(3).unwrap(), 9, &data);
        let umps = written(id, group, data);

        let words: Vec<(u32, u32, u32)> = umps
            .iter()
            .map(|u| {
                let w = u.words()[0];
                ((w >> 20) & 0xF, (w >> 16) & 0xF, (w >> 8) & 0xFF)
            })
            .collect();
        let want: Vec<(u32, u32, u32)> = statuses
            .iter()
            .zip(counts)
            .map(|(&s, &c)| (s, c, 9))
            .collect();
        assert_eq!(words, want, "{len}");
        assert!(umps.iter().all(|u| u.words()[0] >> 24 == 0x53), "{len}");
    }
}

/// Split then assemble gives the original at every boundary size, whatever the
/// byte values: SysEx8 data is 8-bit.
#[test]
fn a_written_message_reads_back_whole() {
    let mut a = assembler(1);
    for len in [0, 1, 12, 13, 14, 15, 26, 27, 28, 63, 64] {
        let data = payload(len);
        let (group, id, data) = (Group::new(5).unwrap(), 200, &data);
        assert_eq!(
            feed(&mut a, written(id, group, data)),
            [(5, 200, data.clone())],
            "{len}"
        );
    }
    assert_eq!(a.dropped(), Losses::ZERO);
}

/// Section 7.8: Start and Continue with fewer than 14 bytes are not a message
/// end, and a Start or Continue with only the Stream ID is allowed.
/// Spec: m2-104/7.8#4
#[test]
fn a_short_start_or_continue_does_not_end_the_message() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            sysex8_packet(START, 0, &[1, 2, 3]),
            sysex8_packet(CONTINUE, 0, &[]),
            sysex8_packet(CONTINUE, 0, &[4]),
            sysex8_packet(END, 0, &[5]),
        ],
    );
    assert_eq!(done, [(0, 0, vec![1, 2, 3, 4, 5])]);
}

/// Section 7.8.1: an End whose `# of bytes` is 1 (the Stream ID alone, data
/// zero) closes a message whose data is valid.
/// Spec: m2-104/7.8.1#1
#[test]
fn an_end_of_one_byte_closes_a_valid_message() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [sysex8_packet(START, 0, &[9; 13]), raw(0, END, 1, 0, &[])],
    );
    assert_eq!(done, [(0, 0, vec![9; 13])]);
    assert_eq!(a.dropped(), Losses::ZERO);
}

/// Section 7.8.1: an End with `# of bytes` 0xF aborts the stream's message:
/// nothing is delivered and it is counted; the stream is usable after.
/// Spec: m2-104/7.8.1#1
#[test]
fn an_end_of_fifteen_aborts_the_message_and_counts_it() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            sysex8_packet(START, 4, &[1; 13]),
            sysex8_packet(CONTINUE, 4, &[2; 13]),
            raw(0, END, 0xF, 4, &[]),
        ],
    );
    assert!(done.is_empty());
    assert_eq!(a.dropped(), Losses::lost(1));
    assert_eq!(
        feed(&mut a, [sysex8_packet(COMPLETE, 4, &[7])]),
        [(0, 4, vec![7])]
    );
    // An abort of a stream with nothing open has nothing to drop.
    feed(&mut a, [raw(0, END, 0xF, 4, &[])]);
    assert_eq!(a.dropped(), Losses::lost(1));
}

/// Section 7.8: `# of bytes` is 1 to 14 (the Stream ID is mandatory), 0xF only
/// in an End. A packet that breaks it is no packet: an open message goes on.
#[test]
fn a_packet_with_an_invalid_byte_count_is_ignored() {
    let mut a = assembler(1);
    let mut umps = vec![sysex8_packet(START, 0, &[1])];
    umps.push(raw(0, CONTINUE, 0, 0, &[]));
    umps.push(raw(0, CONTINUE, 0xF, 0, &[]));
    umps.push(raw(0, COMPLETE, 0, 0, &[]));
    umps.push(sysex8_packet(END, 0, &[2]));
    assert_eq!(feed(&mut a, umps), [(0, 0, vec![1, 2])]);
    assert_eq!(a.dropped(), Losses::ZERO);
}

/// Section 7.8, Stream id: streams of one Group interleave, each its own
/// message; so do Groups, with the same Stream ID.
#[test]
fn streams_and_groups_are_independent() {
    let mut a = assembler(4);
    let end_packet = |group, status, stream, data: &[u8]| {
        raw(group, status, data.len() as u32 + 1, stream, data)
    };
    let done = feed(
        &mut a,
        [
            end_packet(0, START, 0, &[1]),
            end_packet(0, START, 1, &[10]),
            end_packet(1, START, 0, &[100]),
            end_packet(0, CONTINUE, 1, &[11]),
            end_packet(0, CONTINUE, 0, &[2]),
            end_packet(1, END, 0, &[101]),
            end_packet(0, END, 0, &[3]),
            end_packet(0, END, 1, &[12]),
        ],
    );
    assert_eq!(
        done,
        [
            (1, 0, vec![100, 101]),
            (0, 0, vec![1, 2, 3]),
            (0, 1, vec![10, 11, 12])
        ]
    );
    assert_eq!(a.dropped(), Losses::ZERO);
}

/// Section 7.8.1, note: SysEx8 may be interspersed with other UMPs, unlike
/// SysEx7 (section 7.7.1): a voice message, a SysEx7 packet and a Mixed Data Set
/// header of the same Group inside a message end nothing.
#[test]
fn other_messages_inside_a_message_end_nothing() {
    let mut a = assembler(1);
    let note = Ump::from(Message::Midi1ChannelVoice(
        tutti_ump::Address {
            group: GROUP_0,
            channel: MidiChannel::new(0).unwrap(),
        },
        tutti_midi1::channel_voice::Message::NoteOn {
            note: tutti_midi1::channel_voice::NoteNumber::new(60).unwrap(),
            velocity: tutti_midi1::U7::new(64).unwrap(),
        },
    ));
    let sysex7_packet = Ump::from(Message::SysEx7(
        GROUP_0,
        sysex7::Packet::new(Form::Complete, &[1]).unwrap(),
    ));
    let mds = Ump::masked([0x5081_0010, 1, 0x0041_0000, 0]);
    let mut done = Vec::new();
    for ump in [
        sysex8_packet(START, 0, &[1]),
        note,
        sysex7_packet,
        mds,
        sysex8_packet(END, 0, &[2]),
    ] {
        match a.push(ump) {
            Step::Complete(m) => done.push(m.payload.to_vec()),
            Step::Ignored | Step::Consumed => {}
        }
    }
    assert_eq!(done, [vec![1, 2]]);
    assert_eq!(a.dropped(), Losses::ZERO);
}

/// Section 7.8: a message is a Complete, or a Start through an End. A Start
/// while the stream is open drops the open message, counted, and begins anew.
#[test]
fn a_start_inside_a_message_drops_it() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            sysex8_packet(START, 0, &[1]),
            sysex8_packet(START, 0, &[2]),
            sysex8_packet(END, 0, &[3]),
        ],
    );
    assert_eq!(done, [(0, 0, vec![2, 3])]);
    assert_eq!(a.dropped(), Losses::lost(1));
}

/// A Complete inside an open message on its stream drops the open one,
/// counted once, and is itself delivered; the dropped message's End is skipped.
#[test]
fn a_complete_inside_a_message_drops_it() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            sysex8_packet(START, 0, &[1]),
            sysex8_packet(COMPLETE, 0, &[2]),
        ],
    );
    assert_eq!(done, [(0, 0, vec![2])]);
    assert_eq!(a.dropped(), Losses::lost(1));
    // The Complete ends no skipping: the dropped message's End is not counted again.
    assert!(feed(&mut a, [sysex8_packet(END, 0, &[3])]).is_empty());
    assert_eq!(a.dropped(), Losses::lost(1));
}

/// Section 7.8, Stream id: a packet belongs to the open message of its own
/// stream id alone. A Continue or End of another id, while one stream is open,
/// has no message of its own to join: it is dropped, and the open message
/// ends with its own End carrying only its own bytes.
#[test]
fn a_packet_joins_only_the_message_of_its_stream_id() {
    let mut a = assembler(2);
    let done = feed(
        &mut a,
        [
            sysex8_packet(START, 3, &[1]),
            // Stream 4 has no open message: its packets are one dropped sequence.
            sysex8_packet(CONTINUE, 4, &[0xAA]),
            sysex8_packet(END, 4, &[0xBB]),
            sysex8_packet(END, 3, &[2]),
        ],
    );
    assert_eq!(done, [(0, 3, vec![1, 2])]);
    assert_eq!(a.dropped(), Losses::lost(1));
}

/// Section 7.8: a message begins with a Start. A Continue or End with none
/// open is dropped; a message's orphan packets are counted once.
#[test]
fn packets_with_no_start_are_dropped_and_counted_once() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            sysex8_packet(CONTINUE, 0, &[1]),
            sysex8_packet(CONTINUE, 0, &[2]),
            sysex8_packet(END, 0, &[3]),
        ],
    );
    assert!(done.is_empty());
    assert_eq!(a.dropped(), Losses::lost(1));
    assert!(feed(&mut a, [sysex8_packet(END, 0, &[4])]).is_empty());
    assert_eq!(a.dropped(), Losses::lost(2));
    assert_eq!(
        feed(&mut a, [sysex8_packet(COMPLETE, 0, &[5])]),
        [(0, 0, vec![5])]
    );
}

/// A message longer than the buffer is dropped whole, never cut, counted once,
/// its remaining packets skipped up to its End.
#[test]
fn an_over_long_message_is_dropped_whole_and_counted_once() {
    let mut a = sysex8::Assembler::new(vec![0; 20], 20, 1).unwrap();
    let data = payload(21);
    let (group, id, data) = (GROUP_0, 0, &data);
    assert!(feed_any(&mut a, written(id, group, data)).is_empty());
    assert_eq!(a.dropped(), Losses::lost(1));
    // The limit itself fits.
    let fits = payload(20);
    let (group, id, data) = (GROUP_0, 0, &fits);
    assert_eq!(
        feed_any(&mut a, written(id, group, data)),
        std::slice::from_ref(&fits)
    );
    assert_eq!(a.dropped(), Losses::lost(1));
}

fn feed_any(
    a: &mut sysex8::Assembler<Vec<u8>>,
    umps: impl IntoIterator<Item = Ump>,
) -> Vec<Vec<u8>> {
    feed(a, umps).into_iter().map(|(_, _, d)| d).collect()
}

/// With one region, a second stream's Start is dropped, counted; the first
/// message is intact.
#[test]
fn a_start_with_no_free_region_is_dropped_and_counted() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            sysex8_packet(START, 0, &[1]),
            sysex8_packet(START, 1, &[9]),
            sysex8_packet(END, 0, &[2]),
        ],
    );
    assert_eq!(done, [(0, 0, vec![1, 2])]);
    assert_eq!(a.dropped(), Losses::lost(1));
}

/// A message open at `reset` or `reset` is dropped, counted; nothing is
/// spliced onto it afterwards.
#[test]
fn reset_drops_open_messages() {
    let mut a = assembler(2);
    feed(
        &mut a,
        [sysex8_packet(START, 0, &[1]), sysex8_packet(START, 1, &[2])],
    );
    a.reset();
    assert_eq!(a.dropped(), Losses::lost(2));
    // The End of a lost message is skipped, not counted again.
    assert!(feed(&mut a, [sysex8_packet(END, 0, &[3])]).is_empty());
    assert_eq!(a.dropped(), Losses::lost(2));
    feed(&mut a, [sysex8_packet(START, 0, &[1])]);
    a.reset();
    assert_eq!(a.dropped(), Losses::lost(3));
}

/// UMPs that are not SysEx8 are for the caller; a SysEx8 packet is not.
#[test]
fn only_sysex8_packets_are_taken() {
    let mut a = assembler(1);
    assert_eq!(a.push(Ump::masked([0x0000_0000; 4])), Step::Ignored);
    assert_eq!(
        a.push(Ump::masked([0x5081_0010, 1, 0x0041_0000, 0])),
        Step::Ignored
    );
    assert_eq!(a.push(sysex8_packet(START, 0, &[1])), Step::Consumed);
    // Round trips through `Message` agree with the raw builder.
    let Ok(Message::SysEx8(_, p)) = sysex8_packet(START, 0, &[1]).decode() else {
        unreachable!()
    };
    assert_eq!(
        (p.form(), p.stream_id().get(), p.bytes()),
        (Form::Start, 0, &[1][..])
    );
}

/// Section 7.8, `# of bytes`: the bytes after the valid ones, the Stream ID
/// included in the count, are zero.
/// Spec: m2-104/7.8#3
#[test]
fn unused_bytes_of_a_packet_are_zero() {
    for len in 0..=40 {
        let data = vec![0xFF; len];
        let (group, id, data) = (GROUP_0, 0x55, &data);
        for ump in written(id, group, data) {
            let count = ((ump.words()[0] >> 16) & 0xF) as usize;
            let mut bytes = Vec::new();
            bytes.extend([ump.words()[0] >> 8, ump.words()[0]].map(|w| w as u8));
            for w in &ump.words()[1..] {
                bytes.extend(w.to_be_bytes());
            }
            // The first byte is the Stream ID, counted by `# of bytes`.
            assert_eq!(bytes[0], 0x55, "{len}");
            assert!(bytes[1..count].iter().all(|b| *b == 0xFF), "{len}");
            assert!(bytes[count..].iter().all(|b| *b == 0), "{len}");
        }
    }
}

/// The Stream ID in the first word of a packet (Figure 85, byte 3).
fn wire_id(ump: Ump) -> u8 {
    ((ump.words()[0] >> 8) & 0xFF) as u8
}

/// Section 7.8, Stream id: a message is written on the Stream ID the caller gives, in every packet,
/// for any byte value.
/// Spec: m2-104/7.8#5
#[test]
fn every_packet_of_a_message_carries_its_stream_id() {
    for id in [0, 1, 0x7F, 0x80, 0xFF] {
        let umps = written(id, GROUP_0, &[0x80; 40]);
        assert_eq!(umps.len(), 4);
        assert!(umps.iter().all(|ump| wire_id(*ump) == id), "stream {id}");
    }
}

/// Section 7.8.1: the abort is an End with `# of bytes` 0xF and zero data on the message's Stream
/// ID and Group.
/// Spec: m2-104/7.8.1#1
#[test]
fn an_abort_is_an_end_of_f_bytes_on_the_messages_stream() {
    let mut packets = sysex8::Packets::new(GROUP_0, sysex8::StreamId::new(1), &[0x80; 40]);
    packets.next().unwrap();
    assert_eq!(packets.abort(), Ump::masked([0x503F_0100, 0, 0, 0]));
    let g5 = Group::new(5).unwrap();
    let packets = sysex8::Packets::new(g5, sysex8::StreamId::new(0), &[0x80; 40]);
    assert_eq!(packets.abort(), Ump::masked([0x553F_0000, 0, 0, 0]));
}

/// Section 7.8.1: a sender out of data ends the message with an End of zero data and `# of bytes`
/// 0x1 (the data so far is valid) or 0xF (incomplete or unknown).
/// Spec: m2-104/7.8.1#1
#[test]
fn an_early_end_is_an_end_of_one_or_f_bytes() {
    let packets = || sysex8::Packets::new(GROUP_0, sysex8::StreamId::new(0), &[0x80; 40]);
    assert_eq!(packets().end(), Ump::masked([0x5031_0000, 0, 0, 0]));
    assert_eq!(packets().abort(), Ump::masked([0x503F_0000, 0, 0, 0]));
}

/// **A message counts once, however it breaks, and the next one assembles
/// whole.**
mod counted_once {
    use super::*;

    fn body() -> Vec<u8> {
        payload(40)
    }

    fn then_the_next_message_is_whole(a: &mut sysex8::Assembler<Vec<u8>>) {
        let body = body();
        assert_eq!(feed(a, written(4, GROUP_0, &body)), [(0, 4, body)]);
        assert_eq!(
            a.dropped(),
            Losses::lost(1),
            "the next message adds nothing"
        );
    }

    #[test]
    fn a_message_interrupted_by_a_new_start_on_its_stream_counts_once() {
        let packets = written(4, GROUP_0, &body());
        let mut a = assembler(1);
        assert!(feed(&mut a, packets[..2].iter().copied()).is_empty());
        then_the_next_message_is_whole(&mut a);
    }

    #[test]
    fn a_complete_on_the_stream_is_delivered_and_the_lost_messages_end_is_skipped() {
        let packets = written(4, GROUP_0, &body());
        let mut a = assembler(1);
        assert!(feed(&mut a, packets[..2].iter().copied()).is_empty());
        assert_eq!(
            feed(&mut a, [sysex8_packet(COMPLETE, 4, &[7])]),
            [(0, 4, vec![7])]
        );
        assert!(feed(&mut a, packets[2..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut a);
    }

    #[test]
    fn a_message_past_the_buffer_counts_once_and_its_tail_is_skipped() {
        let mut a = sysex8::Assembler::new(vec![0; 16], 16, 1).unwrap();
        assert!(feed(&mut a, written(4, GROUP_0, &body())).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        assert_eq!(
            feed(&mut a, written(4, GROUP_0, &[1; 10])),
            [(0, 4, vec![1; 10])]
        );
        assert_eq!(a.dropped(), Losses::lost(1));
    }

    #[test]
    fn a_message_ended_by_reset_counts_once_and_its_tail_is_skipped() {
        let packets = written(4, GROUP_0, &body());
        let mut a = assembler(1);
        assert!(feed(&mut a, packets[..2].iter().copied()).is_empty());
        a.reset();
        assert!(feed(&mut a, packets[2..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut a);
    }

    #[test]
    fn a_lost_message_does_not_keep_its_region_from_another_stream() {
        let packets = written(4, GROUP_0, &body());
        let mut a = assembler(1);
        assert!(feed(&mut a, packets[..2].iter().copied()).is_empty());
        a.reset();
        assert_eq!(
            feed(&mut a, [sysex8_packet(COMPLETE, 5, &[1])]),
            [(0, 5, vec![1])]
        );
        assert_eq!(
            feed(&mut a, written(6, GROUP_0, &[2; 30])),
            [(0, 6, vec![2; 30])]
        );
        assert_eq!(a.dropped(), Losses::lost(1));
    }

    #[test]
    fn an_orphan_continue_and_its_end_count_one_lost_message() {
        let packets = written(4, GROUP_0, &body());
        let mut a = assembler(1);
        assert!(feed(&mut a, packets[1..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut a);
    }

    #[test]
    fn an_orphan_end_alone_counts_one_lost_message() {
        let packets = written(4, GROUP_0, &body());
        let mut a = assembler(1);
        assert!(feed(&mut a, packets[packets.len() - 1..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut a);
    }
}
