//! `tutti_ump::sysex7::Assembler`: SysEx7 packets in, complete payloads out,
//! inside a buffer the caller provides.
//!
//! The assembler holds no `Vec`: it cannot allocate by construction, and the
//! two tests that push through `assert_no_alloc` pin it.

use crate::common::payload;
use assert_no_alloc::assert_no_alloc;
use tutti_ump::sysex7;
use tutti_ump::sysex8;

use tutti_ump::Form;
use tutti_ump::assembler::Step;
use tutti_ump::{Group, Message, Ump};
use tutti_units::Losses;

/// The plugin layer's size: a longest message of 64 KiB of payload.
const MAX_PAYLOAD: usize = 64 * 1024;
/// The packets of one block.
const BLOCK: usize = 256;

fn assembler() -> sysex7::Assembler<Vec<u8>> {
    assembler_with(1)
}

/// The plugin layer's sizes with `simultaneous` open messages at once.
fn assembler_with(simultaneous: usize) -> sysex7::Assembler<Vec<u8>> {
    sysex7::Assembler::new(
        vec![0; sysex7::Assembler::buffer_len(MAX_PAYLOAD, simultaneous)],
        MAX_PAYLOAD,
        simultaneous,
    )
    .unwrap()
}

/// The packet of `status` carrying `chunk` (at most six bytes).
fn packet(group: Group, status: Form, chunk: &[u8]) -> Ump {
    Ump::from(Message::SysEx7(
        group,
        sysex7::Packet::new(status, chunk).unwrap(),
    ))
}

/// `payload` as SysEx7 packets: a lone `Complete` (an empty payload is one
/// empty packet), or `Start`, `Continue`*, `End`, six bytes to a packet.
fn packets(group: Group, payload: &[u8]) -> Vec<Ump> {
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

/// Feed `events`, collecting each completed message's bytes.
fn feed(asm: &mut sysex7::Assembler<Vec<u8>>, events: &[Ump]) -> Vec<Vec<u8>> {
    let mut done = Vec::new();
    for e in events {
        if let Step::Complete(message) = asm.push(*e) {
            done.push(message.bytes().to_vec());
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
    let split = packets(Group::MIN, &body);
    assert!(split.len() > 2, "START, CONTINUE…, END");
    let done = feed(&mut asm, &split);
    assert_eq!(done, vec![body.clone()]);
    assert_eq!(asm.losses(), Losses::ZERO);
}

/// **A message spans a block boundary**: an open sequence survives
/// the end of a block, and completes in the next.
#[test]
fn an_open_sequence_carries_across_blocks() {
    let body = payload(30);
    let split = packets(Group::MIN, &body);
    let mut asm = assembler();
    // A single first, so the sequence does not start at offset 0 and the
    // carry has to move it.
    let one = packets(Group::MIN, &[1, 2]);
    assert_eq!(feed(&mut asm, &one), vec![vec![1, 2]]);
    let (first, rest) = split.split_at(2);
    assert!(feed(&mut asm, first).is_empty());
    assert_eq!(feed(&mut asm, rest), vec![body.clone()]);
    assert_eq!(asm.losses(), Losses::ZERO);
}

/// **A message past capacity is dropped whole and counted once**; the
/// next message is delivered intact.
#[test]
fn a_message_past_capacity_is_dropped_whole_and_counted() {
    let mut asm =
        sysex7::Assembler::new(vec![0; sysex7::Assembler::buffer_len(18, 1)], 18, 1).unwrap();
    let long = payload(19); // one byte past capacity
    assert!(feed(&mut asm, &packets(Group::MIN, &long)).is_empty());
    assert_eq!(asm.losses(), Losses::lost(1));
    let fits = payload(18); // exactly the capacity
    assert_eq!(
        feed(&mut asm, &packets(Group::MIN, &fits)),
        vec![fits.clone()]
    );
    assert_eq!(asm.losses(), Losses::lost(1));
}

/// **A `START` with no `END` before the next `START` drops the open
/// message, counted**, and the second message is delivered whole.
#[test]
fn a_start_before_the_open_sequence_ends_drops_it() {
    let a = payload(20);
    let b = payload(15);
    let pa = packets(Group::MIN, &a);
    let pb = packets(Group::MIN, &b);
    let mut asm = assembler();
    // A's START and a CONTINUE, then B whole.
    assert!(feed(&mut asm, &pa[..2]).is_empty());
    assert_eq!(feed(&mut asm, &pb), vec![b.clone()]);
    assert_eq!(asm.losses(), Losses::lost(1));
    // A's tail is an orphan now: a loss, counted once for its rest.
    assert!(feed(&mut asm, &pa[2..]).is_empty());
    assert_eq!(asm.losses(), Losses::lost(2));
}

/// `open_packets` counts the packets of the open messages alone: a second Group's message adds its
/// own, a dropped message leaves none, and a message in one packet is never open.
#[test]
fn open_packets_are_those_of_the_open_messages() {
    let other = Group::new(3).unwrap();
    let a = packets(Group::MIN, &payload(20));
    let b = packets(other, &payload(15));
    let mut asm = assembler_with(2);
    assert_eq!(asm.open_packets(), 0);
    feed(&mut asm, &a[..2]);
    assert_eq!(asm.open_packets(), 2);
    feed(&mut asm, &b[..1]);
    assert_eq!(asm.open_packets(), 3);
    // A Start drops the Group's open message and begins one.
    feed(&mut asm, &a[..1]);
    assert_eq!(asm.open_packets(), 2);
    feed(&mut asm, &packets(Group::MIN, &[5]));
    assert_eq!(asm.open_packets(), 1);
    feed(&mut asm, &b[1..]);
    assert_eq!(asm.open_packets(), 0);
}

/// **A `SINGLE` on another group completes beside an open sequence without
/// disturbing it**, and on the sequence's own group it ends the sequence.
#[test]
fn a_single_packet_beside_an_open_sequence_is_its_own_message() {
    let body = payload(25);
    let split = packets(Group::MIN, &body);
    let other = Group::new(3).unwrap();
    let mut asm = assembler();
    assert!(feed(&mut asm, &split[..2]).is_empty());
    assert_eq!(
        feed(&mut asm, &packets(other, &[9, 8, 7])),
        vec![vec![9, 8, 7]]
    );
    assert_eq!(feed(&mut asm, &split[2..]), vec![body.clone()]);
    assert_eq!(asm.losses(), Losses::ZERO);

    // On the sequence's own group a SINGLE ends the sequence.
    assert!(feed(&mut asm, &split[..2]).is_empty());
    assert_eq!(feed(&mut asm, &packets(Group::MIN, &[5])), vec![vec![5]]);
    assert_eq!(asm.losses(), Losses::lost(1));
}

/// **A UMP of the open message's Group ends it (M2-104 §7.7.1)**, dropped and
/// counted once, whatever kind it is that is not a Continue or a System Real
/// Time message: the packets left over are an orphan and are skipped.
/// Spec: m2-104/7.7.1#4
#[test]
fn another_message_on_the_group_ends_the_sequence() {
    let body = payload(20);
    let split = packets(Group::MIN, &body);
    let on_the_group = [
        ("MIDI 1.0 note", Ump::masked([0x2090_3C40, 0, 0, 0])),
        (
            "MIDI 2.0 note",
            Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]),
        ),
        ("System Common", Ump::masked([0x10F1_0000, 0, 0, 0])),
        (
            "System Real Time status below 0xF8",
            Ump::masked([0x10F6_0000, 0, 0, 0]),
        ),
        ("Flex Data", Ump::masked([0xD010_0000, 0, 0, 0])),
        ("SysEx8", Ump::masked([0x5001_0000, 0, 0, 0])),
        ("Mixed Data Set", Ump::masked([0x5008_0000, 0, 0, 0])),
    ];
    for (what, other) in on_the_group {
        let mut asm = assembler();
        assert!(feed(&mut asm, &split[..2]).is_empty());
        assert_eq!(asm.push(other), Step::Ignored, "{what}");
        assert_eq!(
            asm.losses(),
            Losses::lost(1),
            "{what} ends the message, counted"
        );
        assert!(
            feed(&mut asm, &split[2..]).is_empty(),
            "{what}: the tail is an orphan"
        );
        assert_eq!(
            asm.losses(),
            Losses::lost(1),
            "{what}: the tail of the lost message is skipped, not counted again"
        );
        // The Group is free for the next message.
        assert_eq!(feed(&mut asm, &split), vec![body.clone()], "{what}");
    }
}

/// **What the spec lets sit inside a message does not end it**: a System Real
/// Time message on its Group, a Groupless Utility or UMP Stream message, and
/// any message on another Group.
/// Spec: m2-104/7.7.1#3, m2-104/7.7.1#5
#[test]
fn what_may_be_interspersed_does_not_end_the_sequence() {
    let body = payload(20);
    let split = packets(Group::MIN, &body);
    let interspersed = [
        ("clock", Ump::masked([0x10F8_0000, 0, 0, 0])),
        ("active sensing", Ump::masked([0x10FE_0000, 0, 0, 0])),
        ("reset", Ump::masked([0x10FF_0000, 0, 0, 0])),
        ("JR Clock", Ump::masked([0x0010_0000, 0, 0, 0])),
        ("NOOP", Ump::masked([0x0000_0000, 0, 0, 0])),
        ("Endpoint Discovery", Ump::masked([0xF000_0101, 0, 0, 0])),
        (
            "note on Group 2",
            Ump::masked([0x4290_3C00, 0x8000_0000, 0, 0]),
        ),
        (
            "System Common on Group 2",
            Ump::masked([0x11F1_0000, 0, 0, 0]),
        ),
        ("Flex Data on Group 2", Ump::masked([0xD210_0000, 0, 0, 0])),
    ];
    let mut asm = assembler();
    assert!(feed(&mut asm, &split[..2]).is_empty());
    for (what, other) in interspersed {
        assert_eq!(asm.push(other), Step::Ignored, "{what}");
    }
    assert_eq!(feed(&mut asm, &split[2..]), vec![body.clone()]);
    assert_eq!(asm.losses(), Losses::ZERO);
}

/// **Two Groups' messages interleave** (M2-104 §2.1.2, §7.7.1), each
/// assembled apart, even across a block boundary.
/// Spec: m2-104/2.1.2#3, m2-104/7.7.1#5
#[test]
fn groups_interleave_their_messages() {
    let a = payload(40);
    let b: Vec<u8> = payload(33).iter().rev().copied().collect();
    let (ga, gb) = (Group::new(2).unwrap(), Group::new(9).unwrap());
    let (pa, pb) = (packets(ga, &a), packets(gb, &b));
    let mut asm = assembler_with(2);
    let mut done = Vec::new();
    for (x, y) in pa.iter().zip(&pb) {
        done.extend(feed(&mut asm, &[*x, *y]));
    }
    let longer = if pa.len() > pb.len() { &pa } else { &pb };
    let common = pa.len().min(pb.len());
    done.extend(feed(&mut asm, &longer[common..]));
    // B is the shorter, so it completes first.
    assert_eq!(done, vec![b.clone(), a.clone()]);
    assert_eq!(asm.losses(), Losses::ZERO);
}

/// **A `Start` with every region kept by another Group is dropped whole and
/// counted once**; the kept message completes, and the Group can send again.
#[test]
fn a_start_with_no_free_region_is_dropped() {
    let a = payload(20);
    let b = payload(20);
    let (pa, pb) = (
        packets(Group::new(1).unwrap(), &a),
        packets(Group::new(2).unwrap(), &b),
    );
    let mut asm = assembler_with(1);
    assert!(feed(&mut asm, &pa[..2]).is_empty());
    assert!(feed(&mut asm, &pb).is_empty(), "no region for Group 3");
    assert_eq!(asm.losses(), Losses::lost(1));
    assert_eq!(feed(&mut asm, &pa[2..]), vec![a.clone()]);
    // The region is free again.
    assert_eq!(feed(&mut asm, &pb), vec![b.clone()]);
    assert_eq!(asm.losses(), Losses::lost(1));
}

/// **Every Group can hold a message at once** with sixteen regions, without
/// allocating.
#[test]
fn sixteen_groups_assemble_at_once() {
    let bodies: Vec<Vec<u8>> = (0..16).map(|g| payload(20 + g)).collect();
    let per_group: Vec<Vec<Ump>> = bodies
        .iter()
        .enumerate()
        .map(|(g, body)| packets(Group::new(g as u8).unwrap(), body))
        .collect();
    let mut asm =
        sysex7::Assembler::new(vec![0; sysex7::Assembler::buffer_len(64, 16)], 64, 16).unwrap();
    let mut done = 0usize;
    assert_no_alloc(|| {
        let longest = per_group.iter().map(Vec::len).max().unwrap();
        for i in 0..longest {
            for packets in &per_group {
                if let Some(p) = packets.get(i)
                    && let Step::Complete(message) = asm.push(*p)
                {
                    let g = packets[0].group().unwrap().get() as usize;
                    assert_eq!(message.bytes(), bodies[g].as_slice());
                    done += 1;
                }
            }
        }
    });
    assert_eq!(done, 16);
    assert_eq!(asm.losses(), Losses::ZERO);
}

/// **An assembler with no room for a message drops (and counts) every message**, rather
/// than writing past its buffer: with a zero message cap, and with no region.
#[test]
fn an_assembler_with_no_room_drops_everything() {
    for (max_payload, simultaneous) in [(0, 1), (100, 0)] {
        let mut asm = sysex7::Assembler::new(Vec::<u8>::new(), max_payload, simultaneous).unwrap();
        assert!(feed(&mut asm, &packets(Group::MIN, &[1])).is_empty());
        assert!(feed(&mut asm, &packets(Group::MIN, &payload(20))).is_empty());
        assert_eq!(
            asm.losses(),
            Losses::lost(2),
            "max_payload {max_payload}, {simultaneous} simultaneous"
        );
    }
}

/// **A `Continue` or `End` with no open message on its Group is a loss, counted**: a `Continue`
/// once for the rest of its message (skipped up to its `End`), an `End` alone once; the next
/// message on the Group is read as usual.
#[test]
fn a_continue_or_end_with_no_open_message_is_counted() {
    let g = Group::MIN;
    let mut asm = assembler();
    assert!(feed(&mut asm, &[packet(g, Form::End, &[1])]).is_empty());
    assert_eq!(asm.losses(), Losses::lost(1));
    let orphaned = [
        packet(g, Form::Continue, &[1]),
        packet(g, Form::Continue, &[2]),
        packet(g, Form::End, &[3]),
    ];
    assert!(feed(&mut asm, &orphaned).is_empty());
    assert_eq!(asm.losses(), Losses::lost(2));
    // Another Group's orphan is its own loss, and leaves the first Group's sequence alone.
    let g5 = Group::new(5).unwrap();
    assert!(feed(&mut asm, &[packet(g5, Form::Continue, &[1])]).is_empty());
    assert_eq!(asm.losses(), Losses::lost(3));
    let whole = payload(20);
    assert_eq!(feed(&mut asm, &packets(g, &whole)), vec![whole.clone()]);
    assert_eq!(asm.losses(), Losses::lost(3));
}

/// **A region count the buffer cannot hold is refused**, never granted as fewer regions: more
/// regions than a stream has Groups, and a buffer shorter than the regions need, in each assembler.
#[test]
fn a_region_count_the_buffer_cannot_hold_is_refused() {
    use tutti_ump::assembler::CapacityError::{TooLittleRoom, TooMany};
    use tutti_ump::flex::TextAssembler;
    use tutti_ump::mixed_data_set::Assembler;

    let short = |have, need| Some(TooLittleRoom { have, need });
    assert_eq!(
        sysex7::Assembler::new(vec![0u8; 99], 50, 2).err(),
        short(99, 100)
    );
    assert_eq!(
        sysex8::Assembler::new(vec![0u8; 99], 50, 2).err(),
        short(99, 100)
    );
    assert_eq!(Assembler::new(vec![0u8; 99], 50, 2).err(), short(99, 100));
    assert_eq!(
        TextAssembler::<_, 50>::new(vec![0u8; 99], 2).err(),
        short(99, 100)
    );
    let many = Some(TooMany {
        simultaneous: 17,
        max: 16,
    });
    assert_eq!(sysex7::Assembler::new(vec![0u8; 1700], 100, 17).err(), many);
    assert_eq!(sysex7::Assembler::boxed(100, 17).err(), many);
    assert_eq!(sysex8::Assembler::new(vec![0u8; 1700], 100, 17).err(), many);
    assert_eq!(Assembler::new(vec![0u8; 1700], 100, 17).err(), many);
    assert_eq!(
        TextAssembler::<_, 100>::new(vec![0u8; 1700], 17).err(),
        many
    );
    // Exactly enough, and sixteen regions, are accepted.
    assert!(sysex7::Assembler::new(vec![0u8; 100], 50, 2).is_ok());
    assert!(sysex8::Assembler::new(vec![0u8; 1600], 100, 16).is_ok());
    assert!(sysex7::Assembler::boxed(100, 16).is_ok());
}

/// **The longest message fits, carried across blocks of a full MIDI cap
/// each, without allocating**, and the buffer's address never moves.
#[test]
fn the_longest_message_fits_without_allocating() {
    let body = payload(MAX_PAYLOAD);
    let split = packets(Group::MIN, &body);
    let mut asm = assembler();
    let singles: Vec<Ump> = (0..BLOCK)
        .flat_map(|_| packets(Group::new(1).unwrap(), &[1, 2, 3, 4, 5, 6]))
        .collect();
    let mut done = 0usize;
    assert_no_alloc(|| {
        // Packets one MIDI block at a time, the final block's room filled
        // with singles on another group.
        for chunk in split.chunks(BLOCK - 1) {
            for p in chunk {
                if let Step::Complete(message) = asm.push(*p) {
                    done += 1;
                    assert_eq!(message.bytes().len(), MAX_PAYLOAD);
                }
            }
        }
        for s in &singles[..BLOCK / 2] {
            if let Step::Complete(_) = asm.push(*s) {
                done += 1;
            }
        }
    });
    assert_eq!(asm.losses(), Losses::ZERO);
    assert_eq!(done, 1 + BLOCK / 2);
}

/// **A reset (a tail lost upstream) drops the open message, counted, and the rest
/// of its packets in a later block are not spliced onto it.**
#[test]
fn a_reset_between_blocks_drops_the_open_message() {
    let body = payload(60);
    let split = packets(Group::MIN, &body);
    let mut asm = assembler();
    assert!(feed(&mut asm, &split[..3]).is_empty());
    asm.reset(); // split[3..5] never arrive
    assert!(feed(&mut asm, &split[5..]).is_empty());
    // The tail that arrives belongs to the message already counted: skipped.
    assert_eq!(asm.losses(), Losses::lost(1));
    // The next message is whole.
    assert_eq!(feed(&mut asm, &split), vec![body.clone()]);
    assert_eq!(asm.losses(), Losses::lost(1));
}

/// **A reset drops every Group's open message**, each counted.
#[test]
fn a_reset_drops_every_groups_message() {
    let a = packets(Group::new(0).unwrap(), &payload(20));
    let b = packets(Group::new(5).unwrap(), &payload(20));
    let mut asm = assembler_with(2);
    assert!(feed(&mut asm, &a[..2]).is_empty());
    assert!(feed(&mut asm, &b[..2]).is_empty());
    asm.reset();
    assert_eq!(asm.losses(), Losses::lost(2));
    // Each Group's tail belongs to a message already counted: skipped.
    assert!(feed(&mut asm, &a[2..]).is_empty());
    assert!(feed(&mut asm, &b[2..]).is_empty());
    assert_eq!(asm.losses(), Losses::lost(2));
}

/// **A reset drops the open message, counted**, so its remaining packets
/// after the reset are skipped rather than completing it.
#[test]
fn a_reset_drops_the_open_message() {
    let body = payload(30);
    let split = packets(Group::MIN, &body);
    let mut asm = assembler();
    assert!(feed(&mut asm, &split[..2]).is_empty());
    asm.reset();
    assert_eq!(asm.losses(), Losses::lost(1));
    assert!(feed(&mut asm, &split[2..]).is_empty());
    assert_eq!(asm.losses(), Losses::lost(1));
}

/// **A packet that is not a well-formed SysEx7 packet is `Consumed` and has no
/// effect**, even inside an open sequence; a packet of another type is `NotSysex`.
#[test]
fn a_malformed_packet_is_consumed_and_ignored() {
    let body = payload(20);
    let split = packets(Group::MIN, &body);
    let mut asm = assembler();
    assert!(feed(&mut asm, &split[..2]).is_empty());
    // Seven bytes claimed (a packet holds six), then a data byte of 0x80.
    assert_eq!(
        asm.push(Ump::masked([0x3017_0000, 0, 0, 0])),
        Step::Consumed
    );
    assert_eq!(
        asm.push(Ump::masked([0x3021_8000, 0, 0, 0])),
        Step::Consumed
    );
    // A reserved status.
    assert_eq!(
        asm.push(Ump::masked([0x3051_0000, 0, 0, 0])),
        Step::Consumed
    );
    assert_eq!(asm.push(Ump::masked([0x0000_0000, 0, 0, 0])), Step::Ignored);
    assert_eq!(feed(&mut asm, &split[2..]), vec![body.clone()]);
    assert_eq!(asm.losses(), Losses::ZERO);
}

/// **A completed message is a checked `tutti_ump::sysex7::Payload`**: UMP SysEx7 carries no
/// `0xF0` or `0xF7` (M2-104 section 7.7), so the payload is the packets' bytes and nothing more.
#[test]
fn a_completed_message_is_the_payload_of_its_packets() {
    let body = payload(40);
    let mut asm = assembler();
    for p in packets(Group::MIN, &body) {
        if let Step::Complete(message) = asm.push(p) {
            assert_eq!(message.bytes(), body.as_slice());
            assert_eq!(sysex7::Payload::try_from(body.as_slice()), Ok(message));
        }
    }
}

/// **A completed message lasts until the next push**, and each is its own bytes: a one-packet
/// message and a multi-packet one, back to back, on one region.
#[test]
fn each_completed_message_is_its_own_bytes() {
    let mut asm = assembler();
    assert_eq!(
        feed(&mut asm, &packets(Group::MIN, &[1, 2])),
        vec![vec![1, 2]]
    );
    let body = payload(30);
    assert_eq!(
        feed(&mut asm, &packets(Group::MIN, &body)),
        vec![body.clone()]
    );
    assert_eq!(feed(&mut asm, &packets(Group::MIN, &[3])), vec![vec![3]]);
}

/// **A message counts once, however it breaks, and the next one assembles
/// whole.** The ways it breaks, each one lost message in `losses`.
mod counted_once {
    use super::*;

    /// A group-0 message of four packets.
    fn body() -> Vec<u8> {
        payload(20)
    }

    fn then_the_next_message_is_whole(asm: &mut sysex7::Assembler<Vec<u8>>) {
        let body = body();
        assert_eq!(feed(asm, &packets(Group::MIN, &body)), vec![body.clone()]);
        assert_eq!(
            asm.losses(),
            Losses::lost(1),
            "the next message adds nothing"
        );
    }

    #[test]
    fn a_message_interrupted_by_another_packet_of_its_group_counts_once() {
        let split = packets(Group::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &split[..2]).is_empty());
        assert_eq!(asm.push(Ump::masked([0x2090_3C40, 0, 0, 0])), Step::Ignored);
        assert!(feed(&mut asm, &split[2..]).is_empty());
        assert_eq!(asm.losses(), Losses::lost(1));
        then_the_next_message_is_whole(&mut asm);
    }

    #[test]
    fn a_message_interrupted_by_a_new_start_counts_once() {
        let split = packets(Group::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &split[..2]).is_empty());
        assert_eq!(feed(&mut asm, &split), vec![body()]);
        assert_eq!(asm.losses(), Losses::lost(1));
    }

    #[test]
    fn a_message_past_the_buffer_counts_once_and_its_tail_is_skipped() {
        let body = body();
        let mut asm = sysex7::Assembler::new(vec![0; 64], 16, 1).unwrap();
        assert!(feed(&mut asm, &packets(Group::MIN, &body)).is_empty());
        assert_eq!(asm.losses(), Losses::lost(1));
        let fits = payload(10);
        assert_eq!(
            feed(&mut asm, &packets(Group::MIN, &fits)),
            vec![fits.clone()]
        );
        assert_eq!(asm.losses(), Losses::lost(1));
    }

    #[test]
    fn a_message_ended_by_reset_counts_once_and_its_tail_is_skipped() {
        let split = packets(Group::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &split[..2]).is_empty());
        asm.reset();
        assert!(feed(&mut asm, &split[2..]).is_empty());
        assert_eq!(asm.losses(), Losses::lost(1));
        then_the_next_message_is_whole(&mut asm);
    }

    #[test]
    fn an_orphan_continue_and_its_end_count_one_lost_message() {
        let split = packets(Group::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &split[1..]).is_empty());
        assert_eq!(asm.losses(), Losses::lost(1));
        then_the_next_message_is_whole(&mut asm);
    }

    #[test]
    fn an_orphan_end_alone_counts_one_lost_message() {
        let split = packets(Group::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &split[3..]).is_empty());
        assert_eq!(asm.losses(), Losses::lost(1));
        then_the_next_message_is_whole(&mut asm);
    }

    #[test]
    fn a_complete_of_the_group_is_delivered_and_the_lost_messages_end_is_skipped() {
        let split = packets(Group::MIN, &body());
        let mut asm = assembler();
        assert!(feed(&mut asm, &split[..2]).is_empty());
        let whole = packets(Group::MIN, &[1, 2, 3]);
        assert_eq!(feed(&mut asm, &whole), vec![vec![1, 2, 3]]);
        assert!(feed(&mut asm, &split[2..]).is_empty());
        assert_eq!(asm.losses(), Losses::lost(1));
        then_the_next_message_is_whole(&mut asm);
    }
}

/// **A one-packet message longer than `max_payload` is dropped and counted**, and one that fits
/// is delivered, with the room of one region.
#[test]
fn a_complete_past_max_payload_is_dropped_and_a_fitting_one_is_delivered() {
    let mut asm =
        sysex7::Assembler::new(vec![0; sysex7::Assembler::buffer_len(3, 1)], 3, 1).unwrap();
    // Four payload bytes are one past the capacity of three.
    assert!(feed(&mut asm, &packets(Group::MIN, &[1, 2, 3, 4])).is_empty());
    assert_eq!(asm.losses(), Losses::lost(1));
    assert_eq!(
        feed(&mut asm, &packets(Group::MIN, &[1, 2, 3])),
        vec![vec![1, 2, 3]]
    );
    assert_eq!(asm.losses(), Losses::lost(1));
}

/// A size no buffer can have is an error of the call, and a count past the 16 Groups is named
/// before any buffer is made.
#[test]
fn a_size_no_buffer_can_have_is_refused() {
    use tutti_ump::assembler::CapacityError::TooMany;
    assert!(sysex7::Assembler::boxed(usize::MAX, 2).is_err());
    assert!(sysex7::Assembler::boxed(usize::MAX / 4, 1).is_err());
    assert_eq!(
        sysex7::Assembler::boxed(usize::MAX, 17).err(),
        Some(TooMany {
            simultaneous: 17,
            max: 16
        })
    );
}

/// A length past `usize` is the most there is, which no buffer has room for.
#[test]
fn a_buffer_length_does_not_overflow() {
    assert_eq!(sysex7::Assembler::buffer_len(usize::MAX, 2), usize::MAX);
    assert_eq!(
        tutti_ump::sysex8::Assembler::<Vec<u8>>::buffer_len(usize::MAX, 2),
        usize::MAX
    );
    assert_eq!(
        tutti_ump::mixed_data_set::Assembler::<Vec<u8>>::buffer_len(usize::MAX, 2),
        usize::MAX
    );
    assert_eq!(
        tutti_ump::flex::TextAssembler::<(), 64>::buffer_len(usize::MAX),
        usize::MAX
    );
}
