//! `Sysex7Assembler`: SysEx7 packets in, complete `0xF0 .. 0xF7` messages out,
//! inside a buffer the caller provides.
//!
//! The assembler holds no `Vec`: it cannot allocate by construction, and the
//! two tests that push through `assert_no_alloc` pin it.

use crate::common::payload;
use assert_no_alloc::assert_no_alloc;
use tutti_ump::sysex::{Sysex7Assembler, Sysex7Packet};
use tutti_ump::{Form, Message, MidiGroup, Step, Ump};
use tutti_units::Losses;

/// The plugin layer's sizes: a longest message of 64 KiB of payload and two
/// delimiters, and a block of 256 packets.
const MAX_PAYLOAD: usize = 64 * 1024;
const LONGEST: usize = MAX_PAYLOAD + 2;
const BLOCK: usize = 256;

fn assembler() -> Sysex7Assembler<Vec<u8>> {
    assembler_with(1)
}

/// The plugin layer's sizes with `lanes` open messages at once.
fn assembler_with(lanes: usize) -> Sysex7Assembler<Vec<u8>> {
    Sysex7Assembler::new(
        vec![0; Sysex7Assembler::room_for(LONGEST, BLOCK, lanes)],
        LONGEST,
        lanes,
    )
    .unwrap()
}

/// The packet of `status` carrying `chunk` (at most six bytes).
fn packet(group: MidiGroup, status: Form, chunk: &[u8]) -> Ump {
    Ump::from(Message::Sysex7(
        group,
        Sysex7Packet::new(status, chunk).unwrap(),
    ))
}

/// `payload` as SysEx7 packets: a lone `Complete` (an empty payload is one
/// empty packet), or `Start`, `Continue`*, `End`, six bytes to a packet.
fn packets(group: MidiGroup, payload: &[u8]) -> Vec<Ump> {
    if payload.len() <= 6 {
        return vec![packet(group, Form::Complete, payload)];
    }
    let chunks: Vec<&[u8]> = payload.chunks(6).collect();
    let last = chunks.len() - 1;
    chunks
        .into_iter()
        .enumerate()
        .map(|(i, chunk)| {
            let status = match i {
                0 => Form::Start,
                i if i == last => Form::End,
                _ => Form::Continue,
            };
            packet(group, status, chunk)
        })
        .collect()
}

/// `payload` between its delimiters.
fn framed(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0xF0];
    out.extend_from_slice(payload);
    out.push(0xF7);
    out
}

/// Feed `events`, collecting each completed message's bytes.
fn feed(asm: &mut Sysex7Assembler<Vec<u8>>, events: &[Ump]) -> Vec<Vec<u8>> {
    let mut done = Vec::new();
    for e in events {
        if let Step::Complete(r) = asm.push(*e) {
            done.push(asm.message(r).bytes().to_vec());
        }
    }
    done
}

/// **A multi-packet message completes as one framed message on its
/// `END`**, with every payload byte in order.
#[test]
fn a_multi_packet_message_completes_on_its_end() {
    let body = payload(40);
    let mut asm = assembler();
    let pkts = packets(MidiGroup::MIN, &body);
    assert!(pkts.len() > 2, "START, CONTINUE…, END");
    let done = feed(&mut asm, &pkts);
    assert_eq!(done, vec![framed(&body)]);
    assert_eq!(asm.dropped(), Losses::ZERO);
}

/// **A message spans a block boundary**: an open run survives
/// `begin_block`, and completes in the next block.
#[test]
fn an_open_run_carries_across_blocks() {
    let body = payload(30);
    let pkts = packets(MidiGroup::MIN, &body);
    let mut asm = assembler();
    // A single first, so the run does not start at offset 0 and the
    // carry has to move it.
    let one = packets(MidiGroup::MIN, &[1, 2]);
    assert_eq!(feed(&mut asm, &one), vec![framed(&[1, 2])]);
    let (first, rest) = pkts.split_at(2);
    assert!(feed(&mut asm, first).is_empty());
    asm.begin_block();
    assert_eq!(feed(&mut asm, rest), vec![framed(&body)]);
    assert_eq!(asm.dropped(), Losses::ZERO);
}

/// **A message past capacity is dropped whole and counted once**; the
/// next message is delivered intact.
#[test]
fn a_message_past_capacity_is_dropped_whole_and_counted() {
    let mut asm =
        Sysex7Assembler::new(vec![0; Sysex7Assembler::room_for(20, BLOCK, 1)], 20, 1).unwrap();
    let long = payload(19); // 21 framed bytes: one past capacity
    assert!(feed(&mut asm, &packets(MidiGroup::MIN, &long)).is_empty());
    assert_eq!(asm.dropped(), Losses::lost(1));
    let fits = payload(18); // exactly 20 framed bytes
    assert_eq!(
        feed(&mut asm, &packets(MidiGroup::MIN, &fits)),
        vec![framed(&fits)]
    );
    assert_eq!(asm.dropped(), Losses::lost(1));
    assert!(asm.bytes().len() <= 20);
}

/// **A `START` with no `END` before the next `START` drops the open
/// message, counted**, and the second message is delivered whole.
#[test]
fn a_start_before_the_open_runs_end_drops_it() {
    let a = payload(20);
    let b = payload(15);
    let pa = packets(MidiGroup::MIN, &a);
    let pb = packets(MidiGroup::MIN, &b);
    let mut asm = assembler();
    // A's START and a CONTINUE, then B whole.
    assert!(feed(&mut asm, &pa[..2]).is_empty());
    assert_eq!(feed(&mut asm, &pb), vec![framed(&b)]);
    assert_eq!(asm.dropped(), Losses::lost(1));
    // A's tail is an orphan now: a loss, counted once for its rest.
    assert!(feed(&mut asm, &pa[2..]).is_empty());
    assert_eq!(asm.dropped(), Losses::lost(2));
}

/// **A `SINGLE` on another group completes beside an open run without
/// disturbing it**, and on the run's own group it ends the run.
#[test]
fn a_single_beside_an_open_run() {
    let body = payload(25);
    let pkts = packets(MidiGroup::MIN, &body);
    let other = MidiGroup::new(3).unwrap();
    let mut asm = assembler();
    assert!(feed(&mut asm, &pkts[..2]).is_empty());
    assert_eq!(
        feed(&mut asm, &packets(other, &[9, 8, 7])),
        vec![framed(&[9, 8, 7])]
    );
    assert_eq!(feed(&mut asm, &pkts[2..]), vec![framed(&body)]);
    assert_eq!(asm.dropped(), Losses::ZERO);

    // On the run's own group a SINGLE ends the run.
    assert!(feed(&mut asm, &pkts[..2]).is_empty());
    assert_eq!(
        feed(&mut asm, &packets(MidiGroup::MIN, &[5])),
        vec![framed(&[5])]
    );
    assert_eq!(asm.dropped(), Losses::lost(1));
}

/// **A UMP of the open message's Group ends it (M2-104 §7.7.1)**, dropped and
/// counted once, whatever kind it is that is not a Continue or a System Real
/// Time message: the packets left over are an orphan and are skipped.
/// Spec: m2-104/7.7.1#4
#[test]
fn another_message_on_the_group_ends_the_run() {
    let body = payload(20);
    let pkts = packets(MidiGroup::MIN, &body);
    let on_the_group = [
        ("MIDI 1.0 note", Ump([0x2090_3C40, 0, 0, 0])),
        ("MIDI 2.0 note", Ump([0x4090_3C00, 0x8000_0000, 0, 0])),
        ("System Common", Ump([0x10F1_0000, 0, 0, 0])),
        (
            "System Real Time status below 0xF8",
            Ump([0x10F6_0000, 0, 0, 0]),
        ),
        ("Flex Data", Ump([0xD010_0000, 0, 0, 0])),
        ("SysEx8", Ump([0x5001_0000, 0, 0, 0])),
        ("Mixed Data Set", Ump([0x5008_0000, 0, 0, 0])),
    ];
    for (what, other) in on_the_group {
        let mut asm = assembler();
        assert!(feed(&mut asm, &pkts[..2]).is_empty());
        assert_eq!(asm.push(other), Step::Unrelated, "{what}");
        assert_eq!(
            asm.dropped(),
            Losses::lost(1),
            "{what} ends the message, counted"
        );
        assert!(
            feed(&mut asm, &pkts[2..]).is_empty(),
            "{what}: the tail is an orphan"
        );
        assert_eq!(
            asm.dropped(),
            Losses::lost(1),
            "{what}: the tail of the lost message is skipped, not counted again"
        );
        // The Group is free for the next message.
        assert_eq!(feed(&mut asm, &pkts), vec![framed(&body)], "{what}");
    }
}

/// **What the spec lets sit inside a message does not end it**: a System Real
/// Time message on its Group, a Groupless Utility or UMP Stream message, and
/// any message on another Group.
/// Spec: m2-104/7.7.1#3, m2-104/7.7.1#5
#[test]
fn what_may_be_interspersed_does_not_end_the_run() {
    let body = payload(20);
    let pkts = packets(MidiGroup::MIN, &body);
    let interspersed = [
        ("clock", Ump([0x10F8_0000, 0, 0, 0])),
        ("active sensing", Ump([0x10FE_0000, 0, 0, 0])),
        ("reset", Ump([0x10FF_0000, 0, 0, 0])),
        ("JR Clock", Ump([0x0010_0000, 0, 0, 0])),
        ("NOOP", Ump([0x0000_0000, 0, 0, 0])),
        ("Endpoint Discovery", Ump([0xF000_0101, 0, 0, 0])),
        ("note on Group 2", Ump([0x4290_3C00, 0x8000_0000, 0, 0])),
        ("System Common on Group 2", Ump([0x11F1_0000, 0, 0, 0])),
        ("Flex Data on Group 2", Ump([0xD210_0000, 0, 0, 0])),
    ];
    let mut asm = assembler();
    assert!(feed(&mut asm, &pkts[..2]).is_empty());
    for (what, other) in interspersed {
        assert_eq!(asm.push(other), Step::Unrelated, "{what}");
    }
    assert_eq!(feed(&mut asm, &pkts[2..]), vec![framed(&body)]);
    assert_eq!(asm.dropped(), Losses::ZERO);
}

/// **Two Groups' messages interleave** (M2-104 §2.1.2, §7.7.1), each
/// assembled apart, even across a block boundary.
/// Spec: m2-104/2.1.2#3, m2-104/7.7.1#5
#[test]
fn groups_interleave_their_messages() {
    let a = payload(40);
    let b: Vec<u8> = payload(33).iter().rev().copied().collect();
    let (ga, gb) = (MidiGroup::new(2).unwrap(), MidiGroup::new(9).unwrap());
    let (pa, pb) = (packets(ga, &a), packets(gb, &b));
    let mut asm = assembler_with(2);
    let mut done = Vec::new();
    for (i, (x, y)) in pa.iter().zip(&pb).enumerate() {
        if i == 2 {
            asm.begin_block();
        }
        done.extend(feed(&mut asm, &[*x, *y]));
    }
    let longer = if pa.len() > pb.len() { &pa } else { &pb };
    let common = pa.len().min(pb.len());
    done.extend(feed(&mut asm, &longer[common..]));
    // B is the shorter, so it completes first.
    assert_eq!(done, vec![framed(&b), framed(&a)]);
    assert_eq!(asm.dropped(), Losses::ZERO);
}

/// **A `Start` with every lane held by another Group is dropped whole and
/// counted once**; the held message completes, and the Group can send again.
#[test]
fn a_start_with_no_free_lane_is_dropped() {
    let a = payload(20);
    let b = payload(20);
    let (pa, pb) = (
        packets(MidiGroup::new(1).unwrap(), &a),
        packets(MidiGroup::new(2).unwrap(), &b),
    );
    let mut asm = assembler_with(1);
    assert!(feed(&mut asm, &pa[..2]).is_empty());
    assert!(feed(&mut asm, &pb).is_empty(), "no lane for Group 3");
    assert_eq!(asm.dropped(), Losses::lost(1));
    assert_eq!(feed(&mut asm, &pa[2..]), vec![framed(&a)]);
    // The lane is free again.
    assert_eq!(feed(&mut asm, &pb), vec![framed(&b)]);
    assert_eq!(asm.dropped(), Losses::lost(1));
}

/// **Every Group can hold a message at once** with sixteen lanes, without
/// allocating.
#[test]
fn sixteen_groups_assemble_at_once() {
    let bodies: Vec<Vec<u8>> = (0..16).map(|g| payload(20 + g)).collect();
    let per_group: Vec<Vec<Ump>> = bodies
        .iter()
        .enumerate()
        .map(|(g, body)| packets(MidiGroup::new(g as u8).unwrap(), body))
        .collect();
    let mut asm =
        Sysex7Assembler::new(vec![0; Sysex7Assembler::room_for(64, BLOCK, 16)], 64, 16).unwrap();
    let mut done = 0usize;
    assert_no_alloc(|| {
        let longest = per_group.iter().map(Vec::len).max().unwrap();
        for i in 0..longest {
            for packets in &per_group {
                if let Some(p) = packets.get(i)
                    && let Step::Complete(r) = asm.push(*p)
                {
                    let g = packets[0].group().unwrap().get() as usize;
                    assert_eq!(asm.message(r).payload().bytes(), bodies[g].as_slice());
                    done += 1;
                }
            }
        }
    });
    assert_eq!(done, 16);
    assert_eq!(asm.dropped(), Losses::ZERO);
}

/// **An assembler with no room for a message drops (and counts) every message**, rather
/// than writing past its buffer: with a zero message cap, and with no lane.
#[test]
fn an_assembler_with_no_room_drops_everything() {
    for (max_message, lanes) in [(0, 1), (100, 0)] {
        let mut asm = Sysex7Assembler::new(Vec::<u8>::new(), max_message, lanes).unwrap();
        assert!(feed(&mut asm, &packets(MidiGroup::MIN, &[1])).is_empty());
        assert!(feed(&mut asm, &packets(MidiGroup::MIN, &payload(20))).is_empty());
        assert_eq!(
            asm.dropped(),
            Losses::lost(2),
            "max_message {max_message}, {lanes} lanes"
        );
        assert_eq!(asm.bytes().len(), 0);
    }
}

/// **A `Continue` or `End` with no open message on its Group is a loss, counted**: a `Continue`
/// once for the rest of its message (skipped up to its `End`), an `End` alone once; the next
/// message on the Group is read as usual.
#[test]
fn a_continue_or_end_with_no_open_message_is_counted() {
    let g = MidiGroup::MIN;
    let mut asm = assembler();
    assert!(feed(&mut asm, &[packet(g, Form::End, &[1])]).is_empty());
    assert_eq!(asm.dropped(), Losses::lost(1));
    let orphaned = [
        packet(g, Form::Continue, &[1]),
        packet(g, Form::Continue, &[2]),
        packet(g, Form::End, &[3]),
    ];
    assert!(feed(&mut asm, &orphaned).is_empty());
    assert_eq!(asm.dropped(), Losses::lost(2));
    // Another Group's orphan is its own loss, and leaves the first Group's run alone.
    let g5 = MidiGroup::new(5).unwrap();
    assert!(feed(&mut asm, &[packet(g5, Form::Continue, &[1])]).is_empty());
    assert_eq!(asm.dropped(), Losses::lost(3));
    let whole = payload(20);
    assert_eq!(feed(&mut asm, &packets(g, &whole)), vec![framed(&whole)]);
    assert_eq!(asm.dropped(), Losses::lost(3));
}

/// **A lane count the buffer cannot hold is refused**, never granted as fewer lanes: more
/// lanes than a stream has Groups, and a buffer shorter than the lanes need, in each assembler.
#[test]
fn a_lane_count_the_buffer_cannot_hold_is_refused() {
    use tutti_ump::LaneCountError::{TooLittleRoom, TooMany};
    use tutti_ump::flex::FlexTextAssembler;
    use tutti_ump::mds::MixedDataAssembler;
    use tutti_ump::sysex::Sysex8Assembler;

    let short = |have, need| Some(TooLittleRoom { have, need });
    assert_eq!(
        Sysex7Assembler::new(vec![0u8; 99], 50, 2).err(),
        short(99, 100)
    );
    assert_eq!(
        Sysex8Assembler::new(vec![0u8; 99], 50, 2).err(),
        short(99, 100)
    );
    assert_eq!(
        MixedDataAssembler::new(vec![0u8; 99], 50, 2).err(),
        short(99, 100)
    );
    assert_eq!(
        FlexTextAssembler::<_, 50>::new(vec![0u8; 99], 2).err(),
        short(99, 100)
    );
    let many = Some(TooMany { lanes: 17, max: 16 });
    assert_eq!(Sysex7Assembler::new(vec![0u8; 1700], 100, 17).err(), many);
    assert_eq!(Sysex7Assembler::boxed(100, 8, 17).err(), many);
    assert_eq!(Sysex8Assembler::new(vec![0u8; 1700], 100, 17).err(), many);
    assert_eq!(
        MixedDataAssembler::new(vec![0u8; 1700], 100, 17).err(),
        many
    );
    assert_eq!(
        FlexTextAssembler::<_, 100>::new(vec![0u8; 1700], 17).err(),
        many
    );
    // Exactly enough, and sixteen lanes, are accepted.
    assert!(Sysex7Assembler::new(vec![0u8; 100], 50, 2).is_ok());
    assert!(Sysex8Assembler::new(vec![0u8; 1600], 100, 16).is_ok());
    assert!(Sysex7Assembler::boxed(100, 8, 16).is_ok());
}

/// **The longest message fits, carried across blocks of a full MIDI cap
/// each, without allocating**, and the buffer's address never moves.
#[test]
fn the_longest_message_fits_without_allocating() {
    let body = payload(MAX_PAYLOAD);
    let pkts = packets(MidiGroup::MIN, &body);
    let mut asm = assembler();
    let base = asm.bytes().as_ptr();
    let singles: Vec<Ump> = (0..BLOCK)
        .flat_map(|_| packets(MidiGroup::new(1).unwrap(), &[1, 2, 3, 4, 5, 6]))
        .collect();
    let mut done = 0usize;
    assert_no_alloc(|| {
        // Packets one MIDI block at a time, the final block's room filled
        // with singles on another group.
        for chunk in pkts.chunks(BLOCK - 1) {
            asm.begin_block();
            for p in chunk {
                if let Step::Complete(r) = asm.push(*p) {
                    done += 1;
                    assert_eq!(r.range().len(), LONGEST);
                }
            }
        }
        for s in &singles[..BLOCK / 2] {
            if let Step::Complete(_) = asm.push(*s) {
                done += 1;
            }
        }
    });
    assert_eq!(asm.dropped(), Losses::ZERO);
    assert_eq!(done, 1 + BLOCK / 2);
    assert_eq!(asm.bytes().as_ptr(), base, "the buffer never moved");
}

/// **More packets in one block than the buffer has room for drop the
/// message that would overflow it, counted, without allocating.** A
/// complete longest message fills the message part of the buffer; the
/// next message, short of the message cap but past the room, is dropped.
#[test]
fn more_packets_than_room_drop_without_allocating() {
    let longest = packets(MidiGroup::MIN, &payload(MAX_PAYLOAD));
    // Twice a block of packets: more than the room left after `longest`.
    let next = packets(MidiGroup::MIN, &payload(2 * BLOCK * 6));
    assert!(next.len() > BLOCK);
    let mut asm = assembler();
    let mut done = 0usize;
    assert_no_alloc(|| {
        asm.begin_block();
        for p in longest.iter().chain(&next) {
            if let Step::Complete(_) = asm.push(*p) {
                done += 1;
            }
        }
    });
    assert_eq!(done, 1, "the longest message, not the one past the room");
    assert_eq!(asm.dropped(), Losses::lost(1));
}

/// **A tail lost upstream drops the open message, counted, and the rest
/// of its packets in a later block are not spliced onto it.**
#[test]
fn a_lost_tail_drops_the_open_message() {
    let body = payload(60);
    let pkts = packets(MidiGroup::MIN, &body);
    let mut asm = assembler();
    assert!(feed(&mut asm, &pkts[..3]).is_empty());
    asm.lost_tail(); // pkts[3..5] never arrive
    asm.begin_block();
    assert!(feed(&mut asm, &pkts[5..]).is_empty());
    // The tail that arrives belongs to the message already counted: skipped.
    assert_eq!(asm.dropped(), Losses::lost(1));
    // The next message is whole.
    assert_eq!(feed(&mut asm, &pkts), vec![framed(&body)]);
    assert_eq!(asm.dropped(), Losses::lost(1));
}

/// **A lost tail and a reset drop every Group's open message**, each counted.
#[test]
fn a_lost_tail_and_a_reset_drop_every_groups_message() {
    let a = packets(MidiGroup::new(0).unwrap(), &payload(20));
    let b = packets(MidiGroup::new(5).unwrap(), &payload(20));
    for lost in [true, false] {
        let mut asm = assembler_with(2);
        assert!(feed(&mut asm, &a[..2]).is_empty());
        assert!(feed(&mut asm, &b[..2]).is_empty());
        if lost {
            asm.lost_tail();
        } else {
            asm.reset();
        }
        assert_eq!(asm.dropped(), Losses::lost(2));
        // Each Group's tail belongs to a message already counted: skipped.
        assert!(feed(&mut asm, &a[2..]).is_empty());
        assert!(feed(&mut asm, &b[2..]).is_empty());
        assert_eq!(asm.dropped(), Losses::lost(2));
    }
}

/// **A reset drops the open message, counted**, so its remaining packets
/// after the reset are skipped rather than completing it.
#[test]
fn a_reset_drops_the_open_message() {
    let body = payload(30);
    let pkts = packets(MidiGroup::MIN, &body);
    let mut asm = assembler();
    assert!(feed(&mut asm, &pkts[..2]).is_empty());
    asm.reset();
    assert_eq!(asm.dropped(), Losses::lost(1));
    assert!(asm.bytes().is_empty());
    assert!(feed(&mut asm, &pkts[2..]).is_empty());
    assert_eq!(asm.dropped(), Losses::lost(1));
}

/// **A packet that is not a well-formed SysEx7 packet is `Held` and has no
/// effect**, even inside an open run; a packet of another type is `NotSysex`.
#[test]
fn a_malformed_packet_is_held_and_ignored() {
    let body = payload(20);
    let pkts = packets(MidiGroup::MIN, &body);
    let mut asm = assembler();
    assert!(feed(&mut asm, &pkts[..2]).is_empty());
    // Seven bytes claimed (a packet holds six), then a data byte of 0x80.
    assert_eq!(asm.push(Ump([0x3017_0000, 0, 0, 0])), Step::Held);
    assert_eq!(asm.push(Ump([0x3021_8000, 0, 0, 0])), Step::Held);
    // A reserved status.
    assert_eq!(asm.push(Ump([0x3051_0000, 0, 0, 0])), Step::Held);
    assert_eq!(asm.push(Ump([0x0000_0000, 0, 0, 0])), Step::Unrelated);
    assert_eq!(feed(&mut asm, &pkts[2..]), vec![framed(&body)]);
    assert_eq!(asm.dropped(), Losses::ZERO);
}

/// **A completed message is a checked `Sysex7Message`**, and its payload is
/// the bytes between the delimiters.
#[test]
fn a_completed_message_is_a_sysex_message() {
    let body = payload(40);
    let mut asm = assembler();
    for p in packets(MidiGroup::MIN, &body) {
        if let Step::Complete(r) = asm.push(p) {
            let message = asm.message(r);
            assert_eq!(message.payload().bytes(), body.as_slice());
            assert_eq!(r.range().len(), body.len() + 2);
        }
    }
}

/// **A new block forgets the last block's completed messages** and keeps the
/// buffer's use bounded.
#[test]
fn a_new_block_forgets_the_completed_messages() {
    let mut asm = assembler();
    assert_eq!(
        feed(&mut asm, &packets(MidiGroup::MIN, &[1, 2])),
        vec![framed(&[1, 2])]
    );
    assert_eq!(asm.bytes(), framed(&[1, 2]));
    asm.begin_block();
    assert!(asm.bytes().is_empty());
}

/// **A message counts once, however it breaks, and the next one assembles
/// whole.** The ways it breaks, each one lost message in `dropped`.
mod counted_once {
    use super::*;

    /// A group-0 message of four packets.
    fn body() -> Vec<u8> {
        payload(20)
    }

    fn then_the_next_message_is_whole(asm: &mut Sysex7Assembler<Vec<u8>>) {
        let body = body();
        assert_eq!(
            feed(asm, &packets(MidiGroup::MIN, &body)),
            vec![framed(&body)]
        );
        assert_eq!(
            asm.dropped(),
            Losses::lost(1),
            "the next message adds nothing"
        );
    }

    #[test]
    fn a_message_interrupted_by_another_packet_of_its_group_counts_once() {
        let pkts = packets(MidiGroup::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &pkts[..2]).is_empty());
        assert_eq!(asm.push(Ump([0x2090_3C40, 0, 0, 0])), Step::Unrelated);
        assert!(feed(&mut asm, &pkts[2..]).is_empty());
        assert_eq!(asm.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut asm);
    }

    #[test]
    fn a_message_interrupted_by_a_new_start_counts_once() {
        let pkts = packets(MidiGroup::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &pkts[..2]).is_empty());
        assert_eq!(feed(&mut asm, &pkts), vec![framed(&body())]);
        assert_eq!(asm.dropped(), Losses::lost(1));
    }

    #[test]
    fn a_message_past_the_buffer_counts_once_and_its_tail_is_skipped() {
        let body = body();
        let mut asm = Sysex7Assembler::new(vec![0; 64], 16, 1).unwrap();
        assert!(feed(&mut asm, &packets(MidiGroup::MIN, &body)).is_empty());
        assert_eq!(asm.dropped(), Losses::lost(1));
        let fits = payload(10);
        assert_eq!(
            feed(&mut asm, &packets(MidiGroup::MIN, &fits)),
            vec![framed(&fits)]
        );
        assert_eq!(asm.dropped(), Losses::lost(1));
    }

    #[test]
    fn a_message_ended_by_lost_tail_counts_once_and_its_tail_is_skipped() {
        let pkts = packets(MidiGroup::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &pkts[..2]).is_empty());
        asm.lost_tail();
        assert!(feed(&mut asm, &pkts[2..]).is_empty());
        assert_eq!(asm.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut asm);
    }

    #[test]
    fn an_orphan_continue_and_its_end_count_one_lost_message() {
        let pkts = packets(MidiGroup::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &pkts[1..]).is_empty());
        assert_eq!(asm.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut asm);
    }

    #[test]
    fn an_orphan_end_alone_counts_one_lost_message() {
        let pkts = packets(MidiGroup::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &pkts[3..]).is_empty());
        assert_eq!(asm.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut asm);
    }

    #[test]
    fn a_complete_of_the_group_is_delivered_and_the_lost_messages_end_is_skipped() {
        let pkts = packets(MidiGroup::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &pkts[..2]).is_empty());
        let whole = packets(MidiGroup::MIN, &[1, 2, 3]);
        assert_eq!(feed(&mut asm, &whole), vec![framed(&[1, 2, 3])]);
        assert!(feed(&mut asm, &pkts[2..]).is_empty());
        assert_eq!(asm.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut asm);
    }
}
