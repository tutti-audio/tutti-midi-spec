//! Mixed Data Sets (M2-104 section 7.9): the header fields, the chunk
//! numbering and ending rules of sections 7.9 and 7.9.1, and the assembler's
//! drop counting, checked against UMPs built from the spec's fields as well as
//! against the writer.

use core::num::NonZeroU16;
use tutti_ump::sysex8;
use tutti_units::Losses;

use tutti_ump::assembler::Step;
use tutti_ump::mixed_data_set::{
    Assembler, ChunkUmps, Header, Message as Set, MfrId, Packet, Payload, ValidBytes,
};

use tutti_midi1::data_types::U4;
use tutti_ump::{Group, Message, Ump};

const GROUP_0: Group = Group::new(0).unwrap();
/// The Manufacturer ID, Device ID and Sub IDs of a header (section 7.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    manufacturer_id: MfrId,
    device_id: u16,
    sub_id_1: u16,
    sub_id_2: u16,
}

impl Identity {
    fn from_header(h: &Header) -> Self {
        Self {
            manufacturer_id: h.manufacturer_id,
            device_id: h.device_id,
            sub_id_1: h.sub_id_1,
            sub_id_2: h.sub_id_2,
        }
    }
}

const IDENTITY: Identity = Identity {
    manufacturer_id: MfrId::new(0x007D).unwrap(),
    device_id: 0xFFFF,
    sub_id_1: 0x0102,
    sub_id_2: 0x0304,
};

fn assembler(simultaneous: usize) -> Assembler<Vec<u8>> {
    Assembler::new(vec![0; 256 * simultaneous], 256, simultaneous).unwrap()
}

fn data(len: usize) -> Vec<u8> {
    (0..len).map(|i| 1 + i as u8).collect()
}

/// A header UMP from the spec's fields.
fn header(group: Group, mds: u8, size: u16, chunks: u16, chunk: u16) -> Ump {
    Ump::from(Message::MixedDataSet(
        group,
        Packet::Header(Header {
            mds_id: U4::new(mds).unwrap(),
            number_of_valid_bytes: ValidBytes::new(size).unwrap(),
            chunks: NonZeroU16::new(chunks),
            number_of_this_chunk: NonZeroU16::new(chunk),
            manufacturer_id: IDENTITY.manufacturer_id,
            device_id: IDENTITY.device_id,
            sub_id_1: IDENTITY.sub_id_1,
            sub_id_2: IDENTITY.sub_id_2,
        }),
    ))
}

fn payload(group: Group, mds: u8, bytes: &[u8]) -> Ump {
    let mut padded = [0u8; 14];
    padded[..bytes.len()].copy_from_slice(bytes);
    Ump::from(Message::MixedDataSet(
        group,
        Packet::Payload(Payload {
            mds_id: U4::new(mds).unwrap(),
            bytes: padded,
        }),
    ))
}

/// What a stream of UMPs completes: group, MDS id, identity, data.
type Done = (u8, u8, Identity, Vec<u8>);

fn feed(a: &mut Assembler<Vec<u8>>, umps: impl IntoIterator<Item = Ump>) -> Vec<Done> {
    umps.into_iter()
        .filter_map(|u| match a.push(u) {
            Step::Complete(s) => Some((
                s.group.get(),
                s.mds_id.get(),
                Identity {
                    manufacturer_id: s.manufacturer_id,
                    device_id: s.device_id,
                    sub_id_1: s.sub_id_1,
                    sub_id_2: s.sub_id_2,
                },
                s.data.to_vec(),
            )),
            _ => None,
        })
        .collect()
}

fn set(group: Group, mds: u8, data: &[u8]) -> Set<'_> {
    Set {
        group,
        mds_id: U4::new(mds).unwrap(),
        manufacturer_id: IDENTITY.manufacturer_id,
        device_id: IDENTITY.device_id,
        sub_id_1: IDENTITY.sub_id_1,
        sub_id_2: IDENTITY.sub_id_2,
        data,
    }
}

/// Section 7.9, Number of Valid Bytes: the size counts the header and the
/// 16-byte UMPs, so 16 is a header alone, the payload UMPs are as many as the
/// size takes, and the data is what the payload UMPs hold past their prefix.
#[test]
fn chunk_size_counts_the_header_and_whole_umps() {
    let header_only = ValidBytes::new(16).unwrap();
    assert_eq!((header_only.payload_umps(), header_only.data_len()), (0, 0));
    let one = ValidBytes::new(32).unwrap();
    assert_eq!((one.payload_umps(), one.data_len()), (1, 14));
    // One byte into a payload UMP's prefix carries nothing: not a size.
    assert_eq!(ValidBytes::new(u16::MAX).unwrap().payload_umps(), 4095);
    for len in 0..300usize {
        let size = ValidBytes::from_data_len(len).unwrap();
        assert_eq!(usize::from(size.data_len()), len);
        assert_eq!(usize::from(size.payload_umps()), len.div_ceil(14));
    }
    assert_eq!(ValidBytes::from_data_len(usize::from(u16::MAX)), None);
}

/// Section 7.9: zero chunks is unknown, zero for this chunk is the unverified
/// end of 7.9.1, and every other count is a count.
/// Spec: m2-104/7.9#5
#[test]
fn chunk_counts_and_numbers_keep_their_special_zero() {
    // MT 5, status 8, MDS id 0, size 0x10; word 2 is the count and the number; the identity is
    // manufacturer 0x007D and device 0xFFFF.
    let decode = |counts: u32| {
        let Ok(Message::MixedDataSet(_, Packet::Header(h))) =
            Ump::masked([0x5080_0010, counts, 0x007D_FFFF, 0]).decode()
        else {
            panic!("not a Mixed Data header: {counts:#x}")
        };
        (
            h.chunks.map(NonZeroU16::get),
            h.number_of_this_chunk.map(NonZeroU16::get),
        )
    };
    assert_eq!(decode(0x0000_0000), (None, None));
    // And written: a header that knows neither writes zero for both.
    let written = Ump::masked([0x5080_0010, 0x0002_0001, 0x007D_FFFF, 0]);
    let Ok(Message::MixedDataSet(group, Packet::Header(header))) = written.decode() else {
        panic!("a Mixed Data header");
    };
    let unknown = Header {
        chunks: None,
        number_of_this_chunk: None,
        ..header
    };
    let ump = Ump::from(Message::MixedDataSet(group, Packet::Header(unknown)));
    assert_eq!(ump, Ump::masked([0x5080_0010, 0, 0x007D_FFFF, 0]));
    assert_eq!(decode(0x0000_0001), (None, Some(1)));
    assert_eq!(decode(0x0002_0000), (Some(2), None));
    assert_eq!(decode(0xFFFF_0001), (Some(0xFFFF), Some(1)));
    assert_eq!(ChunkUmps::new(4094).unwrap().get(), 4094);
}

/// Section 7.9, Figure 86 and the header fields: each header says its chunk
/// number counting from 1 and the set's chunk count (the same in every
/// chunk), the last chunk's number equals the count, its size matches the
/// payload UMPs after it, and an empty set is one header-only chunk (7.9.1).
/// Spec: m2-104/7.9#7
#[test]
fn headers_carry_numbers_counts_and_sizes() {
    let bytes = data(30);
    let s = set(GROUP_0, 6, &bytes);
    let umps: Vec<Ump> = s.packets(ChunkUmps::new(1).unwrap()).unwrap().collect();
    // Three chunks of a header and a payload UMP, the last holding two bytes.
    assert_eq!(umps.len(), 6);
    let headers: Vec<Header> = umps
        .iter()
        .filter_map(|u| match u.decode() {
            Ok(Message::MixedDataSet(_, Packet::Header(h))) => Some(h),
            _ => None,
        })
        .collect();
    assert_eq!(
        headers
            .iter()
            .map(|h| h.number_of_this_chunk.map(NonZeroU16::get))
            .collect::<Vec<_>>(),
        [Some(1), Some(2), Some(3)]
    );
    assert!(
        headers
            .iter()
            .all(|h| h.chunks.map(NonZeroU16::get) == Some(3) && h.mds_id == U4::new(6).unwrap())
    );
    assert!(headers.iter().all(|h| Identity::from_header(h) == IDENTITY));
    assert_eq!(
        headers
            .iter()
            .map(|h| h.number_of_valid_bytes.get())
            .collect::<Vec<_>>(),
        [32, 32, 16 + 2 + 2]
    );

    let empty = set(GROUP_0, 0, &[]);
    let umps: Vec<Ump> = empty.packets(ChunkUmps::new(4).unwrap()).unwrap().collect();
    assert_eq!(umps, [header(GROUP_0, 0, 16, 1, 1)]);
}

/// A written set reads back whole at the boundary sizes (none, one byte,
/// exactly one payload UMP, one more, a chunk's worth and one more), for
/// chunks of several sizes.
/// Spec: m2-104/7.9#2, m2-104/7.9#3
#[test]
fn a_written_set_reads_back_whole() {
    let mut a = assembler(1);
    for per_chunk in [1, 2, 8] {
        for len in [0, 1, 13, 14, 15, 27, 28, 29, 56, 57, 100] {
            let bytes = data(len);
            let s = set(Group::new(9).unwrap(), 15, &bytes);
            let packets = s.packets(ChunkUmps::new(per_chunk).unwrap()).unwrap();
            let expected = packets.len();
            let umps: Vec<Ump> = packets.collect();
            assert_eq!(umps.len(), expected, "{per_chunk} {len}");
            assert_eq!(
                feed(&mut a, umps),
                [(9, 15, IDENTITY, bytes)],
                "{per_chunk} {len}"
            );
        }
    }
    assert_eq!(a.dropped(), Losses::ZERO);
}

/// Section 7.9, MDS ID: sets with different ids on a Group, and the same id on
/// different Groups, are separate and may interleave.
#[test]
fn mds_ids_and_groups_are_independent() {
    let mut a = assembler(4);
    let (d1, d2, d3) = (data(20), data(21), data(22));
    let g1 = Group::new(1).unwrap();
    let streams = [
        set(GROUP_0, 1, &d1)
            .packets(ChunkUmps::new(1).unwrap())
            .unwrap(),
        set(GROUP_0, 2, &d2)
            .packets(ChunkUmps::new(1).unwrap())
            .unwrap(),
        set(g1, 1, &d3).packets(ChunkUmps::new(1).unwrap()).unwrap(),
    ];
    // Round-robin one UMP from each.
    let mut streams: Vec<_> = streams.into_iter().collect();
    let mut umps = Vec::new();
    while streams.iter().any(|s| s.len() > 0) {
        for s in &mut streams {
            umps.extend(s.next());
        }
    }
    let mut done = feed(&mut a, umps);
    done.sort_by_key(|d| (d.0, d.1));
    assert_eq!(
        done,
        [
            (0, 1, IDENTITY, d1),
            (0, 2, IDENTITY, d2),
            (1, 1, IDENTITY, d3)
        ]
    );
    assert_eq!(a.dropped(), Losses::ZERO);
}

/// Section 7.9.1, note: other UMPs, a SysEx8 packet and a voice message of the
/// same Group among them, end nothing.
#[test]
fn other_messages_inside_a_set_end_nothing() {
    let mut a = assembler(1);
    let bytes = data(20);
    let sysex8_packet = sysex8::Packets::new(GROUP_0, sysex8::StreamId::new(0), &[1])
        .next()
        .unwrap();
    let mut umps: Vec<Ump> = set(GROUP_0, 0, &bytes)
        .packets(ChunkUmps::new(1).unwrap())
        .unwrap()
        .collect();
    umps.insert(1, sysex8_packet);
    umps.insert(3, Ump::masked([0x2090_3C40, 0, 0, 0]));
    assert_eq!(feed(&mut a, umps), [(0, 0, IDENTITY, bytes)]);
    assert_eq!(a.dropped(), Losses::ZERO);
}

/// Section 7.9, Number of This Chunk: incrementing from 1. A header that is not
/// the next number drops the set, counted once, and its payload is skipped.
/// Spec: m2-104/7.9#7
#[test]
fn a_chunk_out_of_order_drops_the_set() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            header(GROUP_0, 0, 32, 3, 1),
            payload(GROUP_0, 0, &[1; 14]),
            header(GROUP_0, 0, 32, 3, 3),
            payload(GROUP_0, 0, &[2; 14]),
        ],
    );
    assert!(done.is_empty());
    assert_eq!(a.dropped(), Losses::lost(1));
    // A repeated number is out of order too.
    let done = feed(
        &mut a,
        [
            header(GROUP_0, 1, 32, 3, 1),
            payload(GROUP_0, 1, &[1; 14]),
            header(GROUP_0, 1, 32, 3, 2),
            payload(GROUP_0, 1, &[1; 14]),
            header(GROUP_0, 1, 32, 3, 2),
            payload(GROUP_0, 1, &[1; 14]),
        ],
    );
    assert!(done.is_empty());
    assert_eq!(a.dropped(), Losses::lost(2));
}

/// A set begins with chunk 1: a first header with another number, and the
/// payload UMPs that follow, are one dropped set.
#[test]
fn a_set_that_does_not_begin_with_chunk_one_is_dropped_once() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            header(GROUP_0, 0, 48, 2, 2),
            payload(GROUP_0, 0, &[1; 14]),
            payload(GROUP_0, 0, &[2; 14]),
        ],
    );
    assert!(done.is_empty());
    assert_eq!(a.dropped(), Losses::lost(1));
    // A payload UMP with no header before it is one dropped set as well.
    feed(
        &mut a,
        [payload(GROUP_0, 3, &[1]), payload(GROUP_0, 3, &[2])],
    );
    assert_eq!(a.dropped(), Losses::lost(2));
}

/// Chunk 1 of a set whose id is open begins a new set: the open one is
/// dropped, counted.
#[test]
fn chunk_one_again_restarts_the_set() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            header(GROUP_0, 0, 32, 2, 1),
            payload(GROUP_0, 0, &[1; 14]),
            header(GROUP_0, 0, 32, 1, 1),
            payload(GROUP_0, 0, &[2; 14]),
        ],
    );
    assert_eq!(done, [(0, 0, IDENTITY, vec![2; 14])]);
    assert_eq!(a.dropped(), Losses::lost(1));
}

/// Section 7.9, Number of Valid Bytes: the payload UMPs of a chunk are as many
/// as its size takes. A header before they are all in, or a payload UMP past
/// them, drops the set.
#[test]
fn a_chunk_with_too_few_or_too_many_payload_umps_drops_the_set() {
    let mut a = assembler(4);
    // Two payload UMPs promised, one sent.
    let done = feed(
        &mut a,
        [
            header(GROUP_0, 0, 48, 2, 1),
            payload(GROUP_0, 0, &[1; 14]),
            header(GROUP_0, 0, 48, 2, 2),
            payload(GROUP_0, 0, &[1; 14]),
            payload(GROUP_0, 0, &[1; 14]),
        ],
    );
    assert!(done.is_empty());
    assert_eq!(a.dropped(), Losses::lost(1));
    // One promised, two sent.
    let done = feed(
        &mut a,
        [
            header(GROUP_0, 1, 32, 2, 1),
            payload(GROUP_0, 1, &[1; 14]),
            payload(GROUP_0, 1, &[1; 14]),
        ],
    );
    assert!(done.is_empty());
    assert_eq!(a.dropped(), Losses::lost(2));
    // A header-only chunk promises none.
    let done = feed(&mut a, [header(GROUP_0, 2, 16, 1, 1)]);
    assert_eq!(done, [(0, 2, IDENTITY, vec![])]);
}

/// Section 7.9, Number of Chunks (zero is unknown): chunks go on until one
/// declares a count equal to its own number, which ends the set.
#[test]
fn an_unknown_count_ends_at_the_chunk_that_declares_it() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            header(GROUP_0, 0, 32, 0, 1),
            payload(GROUP_0, 0, &[1; 14]),
            header(GROUP_0, 0, 32, 0, 2),
            payload(GROUP_0, 0, &[2; 14]),
            header(GROUP_0, 0, 32, 3, 3),
            payload(GROUP_0, 0, &[3; 14]),
        ],
    );
    let mut want = vec![1; 14];
    want.extend([2; 14]);
    want.extend([3; 14]);
    assert_eq!(done, [(0, 0, IDENTITY, want)]);
    assert_eq!(a.dropped(), Losses::ZERO);
}

/// Section 7.9.1: a sender out of data sends one more header-only chunk
/// (size 16) that declares the count equal to its number, which closes the
/// set with the data sent valid.
#[test]
fn a_header_only_chunk_that_declares_its_number_closes_the_set() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            header(GROUP_0, 0, 32, 0, 1),
            payload(GROUP_0, 0, &[5; 14]),
            header(GROUP_0, 0, 16, 2, 2),
        ],
    );
    assert_eq!(done, [(0, 0, IDENTITY, vec![5; 14])]);
    assert_eq!(a.dropped(), Losses::ZERO);
}

/// A known count is also the end: chunk number equal to it, and a number
/// above it is not a chunk of the set.
#[test]
fn a_chunk_numbered_past_the_count_drops_the_set() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [header(GROUP_0, 0, 32, 1, 1), payload(GROUP_0, 0, &[1; 14])],
    );
    assert_eq!(done.len(), 1);
    // Count 1, chunk 2 follows a chunk 1 that declared 2 and is not the last.
    let done = feed(
        &mut a,
        [
            header(GROUP_0, 0, 32, 2, 1),
            payload(GROUP_0, 0, &[1; 14]),
            header(GROUP_0, 0, 32, 1, 2),
            payload(GROUP_0, 0, &[1; 14]),
        ],
    );
    assert!(done.is_empty());
    assert_eq!(a.dropped(), Losses::lost(1));
}

/// Section 7.9.1: a final chunk numbered zero ends the set with its data not
/// vouched for: the set is dropped, counted. One that closes nothing counts
/// nothing, and its payload is skipped.
#[test]
fn an_unverified_end_drops_the_set() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            header(GROUP_0, 0, 32, 0, 1),
            payload(GROUP_0, 0, &[1; 14]),
            header(GROUP_0, 0, 16, 0, 0),
        ],
    );
    assert!(done.is_empty());
    assert_eq!(a.dropped(), Losses::lost(1));
    // The id and the region are free again: another id's set is taken.
    let done = feed(&mut a, [header(GROUP_0, 7, 16, 1, 1)]);
    assert_eq!(done.len(), 1);
    // With nothing open: no drop, and the payload of the chunk is skipped.
    feed(
        &mut a,
        [header(GROUP_0, 5, 32, 0, 0), payload(GROUP_0, 5, &[1; 14])],
    );
    assert_eq!(a.dropped(), Losses::lost(1));
    let done = feed(&mut a, [header(GROUP_0, 5, 16, 1, 1)]);
    assert_eq!(done.len(), 1);
}

/// A set past the buffer is dropped whole, never cut, counted once; one that
/// fills it exactly is delivered.
#[test]
fn an_over_long_set_is_dropped_whole_and_counted_once() {
    let mut a = Assembler::new(vec![0; 40], 40, 1).unwrap();
    let bytes = data(41);
    let s = set(GROUP_0, 0, &bytes);
    assert!(feed(&mut a, s.packets(ChunkUmps::new(1).unwrap()).unwrap()).is_empty());
    assert_eq!(a.dropped(), Losses::lost(1));
    let fits = data(40);
    let s = set(GROUP_0, 0, &fits);
    assert_eq!(
        feed(&mut a, s.packets(ChunkUmps::new(2).unwrap()).unwrap()),
        [(0, 0, IDENTITY, fits)]
    );
    assert_eq!(a.dropped(), Losses::lost(1));
}

/// With one region, another id's set is dropped, counted; the open one is intact.
#[test]
fn a_set_with_no_free_region_is_dropped_and_counted() {
    let mut a = assembler(1);
    let done = feed(
        &mut a,
        [
            header(GROUP_0, 0, 32, 1, 1),
            header(GROUP_0, 1, 16, 1, 1),
            payload(GROUP_0, 0, &[4; 14]),
        ],
    );
    assert_eq!(done, [(0, 0, IDENTITY, vec![4; 14])]);
    assert_eq!(a.dropped(), Losses::lost(1));
}

/// A set open at `reset` or `reset` is dropped, counted.
#[test]
fn reset_drops_open_sets() {
    let mut a = assembler(2);
    feed(
        &mut a,
        [header(GROUP_0, 0, 32, 2, 1), header(GROUP_0, 1, 32, 2, 1)],
    );
    a.reset();
    assert_eq!(a.dropped(), Losses::lost(2));
    feed(&mut a, [header(GROUP_0, 0, 32, 2, 1)]);
    a.reset();
    assert_eq!(a.dropped(), Losses::lost(3));
}

/// UMPs that are not Mixed Data Set UMPs are for the caller.
#[test]
fn only_mixed_data_umps_are_taken() {
    let mut a = assembler(1);
    assert_eq!(a.push(Ump::masked([0; 4])), Step::Ignored);
    assert_eq!(a.push(Ump::masked([0x5003_0100, 0, 0, 0])), Step::Ignored);
    assert_eq!(a.push(header(GROUP_0, 0, 32, 1, 1)), Step::Consumed);
}

/// Section 7.9, Number of Valid Bytes: when the data does not fill the last
/// payload UMP, the pad bytes are zero.
/// Spec: m2-104/7.9#4
#[test]
fn the_last_payload_ump_is_padded_with_zero() {
    for len in 1..=42usize {
        let bytes = data(len);
        let last = set(GROUP_0, 6, &bytes)
            .packets(ChunkUmps::new(4094).unwrap())
            .unwrap()
            .filter_map(|u| match u.decode() {
                Ok(Message::MixedDataSet(_, Packet::Payload(Payload { bytes, .. }))) => Some(bytes),
                _ => None,
            })
            .last()
            .unwrap();
        let used = match len % 14 {
            0 => 14,
            r => r,
        };
        assert_eq!(last[..used], bytes[len - used..], "{len}");
        assert_eq!(last[used..], [0u8; 14][used..], "{len}");
    }
}

/// Section 7.9, Device ID and Sub IDs: the header carries the 16-bit device id
/// (`0xFFFF` is the all-call value) and both sub ids as written, whatever the
/// manufacturer, so a manufacturer is free to define them.
/// Spec: m2-104/7.9#8, m2-104/7.9#9, m2-104/7.9#10, m2-104/7.9#11
#[test]
fn the_header_carries_device_and_sub_ids_as_written() {
    let manufacturers = [
        MfrId::new(0x007D).unwrap(),
        MfrId::new(0x007E).unwrap(),
        MfrId::new(0x007F).unwrap(),
    ];
    for (manufacturer, (device, sub_id_1, sub_id_2)) in manufacturers.into_iter().zip([
        (0xFFFF, 0, 0xFFFF),
        (0, 0x1234, 0x5678),
        (0xABCD, 0xFFFF, 1),
    ]) {
        let identity = Identity {
            manufacturer_id: manufacturer,
            device_id: device,
            sub_id_1,
            sub_id_2,
        };
        let ump = Ump::from(Message::MixedDataSet(
            GROUP_0,
            Packet::Header(Header {
                mds_id: U4::new(1).unwrap(),
                number_of_valid_bytes: ValidBytes::HEADER_ONLY,
                chunks: NonZeroU16::new(1),
                number_of_this_chunk: NonZeroU16::new(1),
                manufacturer_id: identity.manufacturer_id,
                device_id: identity.device_id,
                sub_id_1: identity.sub_id_1,
                sub_id_2: identity.sub_id_2,
            }),
        ));
        // Word 2 is the manufacturer then the device, word 3 the two sub ids.
        assert_eq!(
            ump.words()[2],
            u32::from(manufacturer.get()) << 16 | u32::from(device)
        );
        assert_eq!(
            ump.words()[3],
            u32::from(sub_id_1) << 16 | u32::from(sub_id_2)
        );
        let Ok(Message::MixedDataSet(_, Packet::Header(h))) = ump.decode() else {
            panic!("not a header");
        };
        assert_eq!(Identity::from_header(&h), identity);
    }
}

/// **A set counts once, however it breaks, and the next one assembles whole.**
mod counted_once {
    use super::*;

    /// 42 bytes in three chunks of one payload UMP: six UMPs, a header then a
    /// payload UMP, three times.
    fn umps(bytes: &[u8]) -> Vec<Ump> {
        set(GROUP_0, 0, bytes)
            .packets(ChunkUmps::new(1).unwrap())
            .unwrap()
            .collect()
    }

    fn then_the_next_set_is_whole(a: &mut Assembler<Vec<u8>>) {
        let bytes = data(42);
        assert_eq!(feed(a, umps(&bytes)), [(0, 0, IDENTITY, bytes)]);
        assert_eq!(a.dropped(), Losses::lost(1), "the next set adds nothing");
    }

    #[test]
    fn a_set_interrupted_by_chunk_one_counts_once() {
        let mut a = assembler(1);
        assert!(feed(&mut a, umps(&data(42))[..3].iter().copied()).is_empty());
        then_the_next_set_is_whole(&mut a);
    }

    #[test]
    fn a_set_interrupted_by_a_chunk_out_of_order_counts_once_and_its_rest_is_skipped() {
        let all = umps(&data(42));
        let mut a = assembler(1);
        assert!(feed(&mut a, all[..2].iter().copied()).is_empty());
        assert!(feed(&mut a, all[4..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_set_is_whole(&mut a);
    }

    #[test]
    fn a_set_past_the_buffer_counts_once_and_its_rest_is_skipped() {
        let mut a = Assembler::new(vec![0; 30], 30, 1).unwrap();
        assert!(feed(&mut a, umps(&data(42))).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        let fits = data(28);
        let again = set(GROUP_0, 0, &fits)
            .packets(ChunkUmps::new(1).unwrap())
            .unwrap();
        assert_eq!(feed(&mut a, again), [(0, 0, IDENTITY, fits)]);
        assert_eq!(a.dropped(), Losses::lost(1));
    }

    #[test]
    fn a_set_ended_by_reset_counts_once_and_its_rest_is_skipped() {
        let all = umps(&data(42));
        let mut a = assembler(1);
        assert!(feed(&mut a, all[..3].iter().copied()).is_empty());
        a.reset();
        assert!(feed(&mut a, all[3..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_set_is_whole(&mut a);
    }

    #[test]
    fn a_lost_set_does_not_keep_its_region_from_another_id() {
        let all = umps(&data(42));
        let mut a = assembler(1);
        assert!(feed(&mut a, all[..3].iter().copied()).is_empty());
        a.reset();
        let other = [header(GROUP_0, 1, 32, 1, 1), payload(GROUP_0, 1, &[5; 14])];
        assert_eq!(feed(&mut a, other), [(0, 1, IDENTITY, vec![5; 14])]);
        assert_eq!(a.dropped(), Losses::lost(1));
    }

    #[test]
    fn an_orphan_payload_and_the_rest_of_its_set_count_one_lost_set() {
        let all = umps(&data(42));
        let mut a = assembler(1);
        assert!(feed(&mut a, all[1..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_set_is_whole(&mut a);
    }

    #[test]
    fn an_orphan_last_chunk_alone_counts_one_lost_set() {
        let all = umps(&data(42));
        let mut a = assembler(1);
        assert!(feed(&mut a, all[4..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_set_is_whole(&mut a);
    }
}
