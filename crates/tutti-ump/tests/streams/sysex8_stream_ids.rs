//! The Stream IDs of a System Exclusive 8 sender (M2-104 section 7.8, "Stream id", and section
//! 7.8.1's abort): which IDs are free, which have an abort pending, what the packets of a message
//! write, and a merger over them.

use assert_no_alloc::assert_no_alloc;
use tutti_ump::assembler::Step;
use tutti_ump::function_block::{self, GroupRange, MidiCiVersion};
use tutti_ump::sysex8::{self, StreamIds};
use tutti_ump::{Group, Ump};
use tutti_units::Losses;

const GROUP_0: Group = Group::new(0).unwrap();

/// The Stream ID in the first word of a packet (Figure 85, byte 3).
fn wire_id(ump: Ump) -> u8 {
    ((ump.words()[0] >> 8) & 0xFF) as u8
}

/// The first packet of `payload` on a freshly opened stream of `ids`, the
/// message left open.
fn start<'a>(ids: &'a StreamIds, payload: &'a [u8]) -> Option<(Ump, sysex8::Packets<'a>)> {
    let mut packets = ids.open()?.packets(GROUP_0, payload);
    Some((packets.next().unwrap(), packets))
}

/// Section 7.8, Stream id: a device with only one stream uses Stream ID 0,
/// whether it declared one stream or has not been discovered.
/// Spec: m2-104/7.8#5
#[test]
fn a_one_stream_device_uses_stream_id_0() {
    for ids in [
        StreamIds::default(),
        StreamIds::new(sysex8::MaxStreams::new(1)),
    ] {
        assert_eq!(ids.count(), sysex8::MaxStreams::new(1));
        for ump in ids.open().unwrap().packets(GROUP_0, &[0x80; 40]) {
            assert_eq!(wire_id(ump), 0);
        }
    }
}

/// Section 7.8, Stream id: without discovery of multi-stream support only one
/// stream is sent at a time: a second is refused while the first message is
/// open, never interleaved, and is available once the first is written.
/// Spec: m2-104/7.8#6
#[test]
fn without_discovery_a_second_concurrent_stream_is_refused() {
    let ids = StreamIds::default();
    let (_, first) = start(&ids, &[0x80; 40]).unwrap();
    assert!(ids.open().is_none());
    drop(first.collect::<Vec<_>>());
    assert_eq!(wire_id(start(&ids, &[1]).unwrap().0), 0);
}

/// Section 7.8, Stream id: a receiver of N streams takes Stream IDs 0 to N-1
/// only, and a stream beyond N waits until a message is written.
/// Spec: m2-104/7.8#7
#[test]
fn n_streams_use_only_stream_ids_0_to_n_minus_1() {
    let ids = StreamIds::new(sysex8::MaxStreams::new(3));
    let open: Vec<_> = (0..3).map(|_| start(&ids, &[0x80; 40]).unwrap()).collect();
    assert_eq!(
        open.iter().map(|(u, _)| wire_id(*u)).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert!(ids.open().is_none(), "a fourth waits");
    let mut open = open;
    let (_, middle) = open.remove(1);
    drop(middle.collect::<Vec<_>>());
    assert_eq!(wire_id(start(&ids, &[1]).unwrap().0), 1);
    let all = StreamIds::new(sysex8::MaxStreams::new(255));
    let streams: Vec<_> = std::iter::from_fn(|| all.open()).collect();
    assert_eq!(streams.len(), 255);
}

/// Function Block Info: `Max Number of SysEx 8 Streams` 0 is a receiver that
/// takes no System Exclusive 8, so it hands out no stream.
#[test]
fn a_receiver_declaring_zero_streams_gets_none() {
    assert!(StreamIds::new(sysex8::MaxStreams::new(0)).open().is_none());
}

/// Section 7.8.1: the abort is an End with `# of bytes` 0xF and zero data on
/// the message's Stream ID, and it frees the ID.
/// Spec: m2-104/7.8.1#1
#[test]
fn an_abort_ends_the_message_and_frees_its_id() {
    let ids = StreamIds::new(sysex8::MaxStreams::new(2));
    let (_, _kept) = start(&ids, &[0x80; 40]).unwrap();
    let (_, packets) = start(&ids, &[0x80; 40]).unwrap();
    assert_eq!(packets.abort(), Ump::masked([0x503F_0100, 0, 0, 0]));
    assert_eq!(wire_id(start(&ids, &[1]).unwrap().0), 1);
}

/// Section 7.8.1: a message dropped part-way is open on the receiver, so its
/// Stream ID is not reopened; the abort it owes (an End with `# of bytes` 0xF
/// on the message's Group) is taken, and the ID is free again.
/// Spec: m2-104/7.8.1#1
#[test]
fn an_unfinished_message_keeps_its_id_until_its_abort_is_taken() {
    let ids = StreamIds::new(sysex8::MaxStreams::new(2));
    let g5 = Group::new(5).unwrap();
    let mut packets = ids.open().unwrap().packets(g5, &[0x80; 40]);
    packets.next().unwrap();
    drop(packets);
    // ID 0 has an abort pending: the next open is ID 1.
    assert_eq!(wire_id(start(&ids, &[1]).unwrap().0), 1);
    assert_eq!(ids.take_abort(), Some(Ump::masked([0x553F_0000, 0, 0, 0])));
    assert_eq!(ids.take_abort(), None);
    assert_eq!(wire_id(start(&ids, &[1]).unwrap().0), 0);
}

/// An opened stream dropped without writing frees its ID: nothing was sent.
#[test]
fn an_unused_stream_frees_its_id() {
    let ids = StreamIds::default();
    drop(ids.open().unwrap());
    assert_eq!(wire_id(start(&ids, &[1]).unwrap().0), 0);
    drop(ids.open().unwrap().packets(GROUP_0, &[1]));
    assert!(ids.open().is_some());
}

/// Section 7.8.1: a sender out of data ends the message with an End of zero
/// data and `# of bytes` 0x1 (the data so far is valid) or 0xF (incomplete or
/// unknown); either frees the ID.
/// Spec: m2-104/7.8.1#1
#[test]
fn an_early_end_is_an_end_of_one_or_f_bytes_and_frees_the_id() {
    let ids = StreamIds::default();
    let (_, packets) = start(&ids, &[0x80; 40]).unwrap();
    assert_eq!(packets.end(), Ump::masked([0x5031_0000, 0, 0, 0]));
    let (_, packets) = start(&ids, &[0x80; 40]).unwrap();
    assert_eq!(packets.abort(), Ump::masked([0x503F_0000, 0, 0, 0]));
    assert!(ids.open().is_some());
}

fn block() -> function_block::Builder {
    function_block::Builder::new(
        function_block::Direction::Input,
        GroupRange::single(Group::MIN),
    )
}

/// A merger of `sources` SysEx 8 payloads onto one receiver: each takes a
/// Stream ID of `ids` when one is free and waits when none is. Every running
/// message writes a packet in turn, and a message that is written frees its
/// ID. Returns the Stream IDs read off the wire words and what a receiver
/// assembles.
fn merge(ids: &StreamIds, sources: &[Vec<u8>]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let mut waiting: Vec<&Vec<u8>> = sources.iter().rev().collect();
    let mut running = Vec::new();
    let mut receiver = sysex8::Assembler::new(vec![0; 16 * 64], 64, 16).unwrap();
    let (mut on_wire, mut done) = (Vec::new(), Vec::new());
    while !waiting.is_empty() || !running.is_empty() {
        while let Some(&payload) = waiting.last() {
            let Some(stream) = ids.open() else { break };
            running.push(stream.packets(Group::MIN, payload));
            waiting.pop();
        }
        for packets in &mut running {
            let ump = packets.next().expect("a running message has a packet");
            on_wire.push(wire_id(ump));
            if let Step::Complete(m) = receiver.push(ump) {
                done.push(m.payload.to_vec());
            }
        }
        running.retain(|packets| packets.len() > 0);
    }
    assert_eq!(receiver.dropped(), Losses::ZERO);
    (on_wire, done)
}

/// Function Block Info's `Max Number of SysEx8 Streams`: 0 is a receiver
/// without System Exclusive 8, 1 is one stream (ID 0), N is N.
/// Spec: m2-104/7.8#5, m2-104/7.8#7
#[test]
fn a_block_declares_the_streams_a_sender_may_use() {
    for (declared, count) in [(0, 0), (1, 1), (2, 2), (3, 3), (255, 255)] {
        let block = block()
            .max_sysex8_streams(sysex8::MaxStreams::new(declared))
            .build()
            .unwrap();
        assert_eq!(
            StreamIds::new(block.max_sysex8_streams()).count().get(),
            count
        );
    }
}

/// A block that declares 0 streams, the default, takes no System Exclusive 8:
/// a sender gets no stream.
#[test]
fn a_block_with_no_sysex8_gives_a_sender_no_stream() {
    let block = block().build().unwrap();
    assert_eq!(block.max_sysex8_streams(), sysex8::MaxStreams::new(0));
    assert!(StreamIds::new(block.max_sysex8_streams()).open().is_none());
}

/// Before discovery of more than one stream, merged sources go one at a time on Stream ID 0.
/// Spec: m2-104/7.8#6, m2-104/7.8#8
#[test]
fn a_merger_without_discovery_sends_one_stream_at_a_time() {
    let sources = [vec![0x80; 30], vec![0x81; 30], vec![0x82; 20]];
    let (on_wire, done) = merge(&StreamIds::default(), &sources);
    assert!(on_wire.iter().all(|&id| id == 0));
    assert_eq!(done, sources);
}

/// A merger that discovered N streams uses only Stream IDs 0 to N-1: with N = 3 and five
/// sources, the fourth and fifth wait for an ID to be freed.
/// Spec: m2-104/7.8#7, m2-104/7.8#8
#[test]
fn a_merger_after_discovery_uses_only_stream_ids_below_the_count() {
    let block = block()
        .midi_ci(MidiCiVersion::new(1).unwrap())
        .max_sysex8_streams(sysex8::MaxStreams::new(3))
        .build()
        .unwrap();
    let sources: Vec<Vec<u8>> = (0..5)
        .map(|i| vec![0x90 + i; 40 + usize::from(i)])
        .collect();
    let (on_wire, done) = merge(&StreamIds::new(block.max_sysex8_streams()), &sources);
    assert!(on_wire.iter().all(|&id| id < 3));
    for id in 0..3 {
        assert!(on_wire.contains(&id), "stream {id} is used");
    }
    let mut got = done;
    got.sort();
    assert_eq!(got, sources);
}

/// Opening, writing, aborting and taking a pending abort allocate nothing: the allocator is
/// fixed-size and its packets are values.
#[test]
fn the_allocator_and_its_packets_allocate_nothing() {
    let ids = StreamIds::new(sysex8::MaxStreams::new(2));
    let payload = [0x80; 40];
    let mut written = 0;
    assert_no_alloc(|| {
        for ump in ids.open().unwrap().packets(GROUP_0, &payload) {
            written += usize::from(wire_id(ump) == 0);
        }
        let mut open = ids.open().unwrap().packets(GROUP_0, &payload);
        open.next();
        drop(open);
        let _ = ids.take_abort();
        let packets = ids.open().unwrap().packets(GROUP_0, &payload);
        let _ = packets.end();
    });
    assert_eq!(written, 4);
}

/// A set over the 256 Stream IDs holds each across its word boundaries, counts, and finds the
/// first member at or above a slot.
#[test]
fn a_stream_id_set_holds_every_id_across_the_word_boundaries() {
    use tutti_midi_set::Set;
    use tutti_ump::sysex8::StreamId;

    let mut ids = Set::<StreamId>::EMPTY;
    for id in [0u8, 127, 128, 255] {
        assert!(ids.insert(StreamId::new(id)));
    }
    assert_eq!(
        ids.iter().map(StreamId::get).collect::<Vec<_>>(),
        [0, 127, 128, 255]
    );
    assert_eq!(
        ids.iter().rev().map(StreamId::get).collect::<Vec<_>>(),
        [255, 128, 127, 0]
    );
    assert_eq!(
        ids.iter_from(StreamId::new(128)).next(),
        Some(StreamId::new(128))
    );
    assert_eq!(Set::<StreamId>::ALL.len(), 256);
}
