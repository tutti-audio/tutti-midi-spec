use alloc::vec;
use alloc::vec::Vec;

use super::*;
use crate::Ump;
use crate::assembler::Step;
use crate::mixed_data_set::{Assembler, Header, Message, Packet};
use tutti_midi1::sysex::ManufacturerId;

fn identity() -> Identity {
    Identity {
        group: Group::MIN,
        mds_id: U4::MIN,
        manufacturer_id: MfrId::from(ManufacturerId::NON_COMMERCIAL),
        device_id: 0xFFFF,
        sub_id_1: 1,
        sub_id_2: 2,
    }
}

fn data_set_message(data: &[u8]) -> Message<'_> {
    let Identity {
        group,
        mds_id,
        manufacturer_id,
        device_id,
        sub_id_1,
        sub_id_2,
    } = identity();
    Message {
        group,
        mds_id,
        manufacturer_id,
        device_id,
        sub_id_1,
        sub_id_2,
        data,
    }
}

/// The count and number of each chunk header, 0 for a field written as zero.
fn headers(umps: &[Ump]) -> Vec<(u16, u16, u16)> {
    umps.iter()
        .filter_map(|ump| match ump.decode() {
            Ok(crate::Message::MixedDataSet(_, Packet::Header(header))) => {
                Some(header_numbers(&header))
            }
            _ => None,
        })
        .collect()
}

fn header_numbers(header: &Header) -> (u16, u16, u16) {
    let count =
        |number: Option<core::num::NonZeroU16>| number.map_or(0, core::num::NonZeroU16::get);
    (
        count(header.chunks),
        count(header.number_of_this_chunk),
        header.number_of_valid_bytes.get(),
    )
}

/// Feeds `umps` to an assembler and returns the data it delivered and what it dropped.
fn deliver(umps: &[Ump]) -> (Option<Vec<u8>>, u64) {
    let mut assembler = Assembler::new([0u8; 128], 128, 1).unwrap();
    let mut data = None;
    for &ump in umps {
        if let Step::Complete(message) = assembler.push(ump) {
            data = Some(message.data.to_vec());
        }
    }
    (data, assembler.losses().dropped())
}

/// M2-104 section 7.9.1: with the data known valid, the final chunk states as the count its
/// own number; it is header-only, 16 bytes, and the chunk under way is finished first.
///
/// Spec: m2-104/7.9.1#1, m2-104/7.9.1#2, m2-104/7.9.1#4
#[test]
fn a_known_ending_states_the_count_of_the_chunks_sent() {
    let data: Vec<u8> = (0..84).collect();
    // Three chunks of 28 bytes; stop inside the first, after its header and one payload.
    let mut packets = data_set_message(&data)
        .packets(ChunkUmps::new(2).unwrap())
        .unwrap();
    let mut sent: Vec<Ump> = packets.by_ref().take(2).collect();
    let closing: Vec<Ump> = packets.end_early(Validity::Known).collect();
    sent.extend(&closing);
    assert_eq!(headers(&sent), [(3, 1, 48), (2, 2, 16)]);
    assert_eq!(closing.len(), 2, "the rest of chunk 1, then the header");
    assert_eq!(deliver(&sent), (Some(data[..28].to_vec()), 0));
}

/// M2-104 section 7.9.1: with the data not known valid, the final chunk's number is zero, so
/// the receiver closes the set and keeps nothing.
///
/// Spec: m2-104/7.9.1#3
#[test]
fn an_unknown_ending_is_numbered_zero_and_delivers_nothing() {
    let data = [9u8; 56];
    let mut packets = data_set_message(&data)
        .packets(ChunkUmps::new(2).unwrap())
        .unwrap();
    let mut sent: Vec<Ump> = packets.by_ref().take(3).collect();
    let closing: Vec<Ump> = packets.end_early(Validity::Unknown).collect();
    assert_eq!(headers(&closing), [(2, 0, 16)]);
    assert_eq!(closing.len(), 1);
    sent.extend(closing);
    assert_eq!(deliver(&sent), (None, 1));
}

/// Nothing opened the set, or it is already complete: there is nothing to close.
///
/// Spec: m2-104/7.9.1#1
#[test]
fn a_set_not_begun_or_complete_closes_with_nothing() {
    let data = [1u8; 14];
    let umps = ChunkUmps::new(1).unwrap();
    for validity in [Validity::Known, Validity::Unknown] {
        let fresh = data_set_message(&data).packets(umps).unwrap();
        assert_eq!(fresh.end_early(validity).count(), 0);
        let mut done = data_set_message(&data).packets(umps).unwrap();
        assert_eq!(done.by_ref().take(2).count(), 2);
        assert_eq!(done.end_early(validity).count(), 0);
        assert_eq!(Writer::new(identity()).end_early(validity).count(), 0);
    }
}

/// M2-104 section 7.9: an unknown count is written as zero, and the final chunk states the
/// count that matches its number.
///
/// Spec: m2-104/7.9#6
#[test]
fn a_stream_states_its_count_on_the_last_chunk() {
    let mut writer = Writer::new(identity());
    let mut sent: Vec<Ump> = writer.chunk(&[1; 14]).unwrap().collect();
    sent.extend(writer.chunk(&[2; 14]).unwrap());
    sent.extend(writer.finish(&[3; 3]).unwrap());
    assert_eq!(headers(&sent), [(0, 1, 32), (0, 2, 32), (3, 3, 21)]);
    let mut data = vec![1; 14];
    data.extend([2; 14]);
    data.extend([3; 3]);
    assert_eq!(deliver(&sent), (Some(data), 0));
}

/// M2-104 section 7.9.1, for a stream: the two endings.
///
/// Spec: m2-104/7.9.1#2, m2-104/7.9.1#3
#[test]
fn a_stream_cut_short_is_closed_by_one_header() {
    for (validity, header, expected) in [
        (Validity::Known, (2, 2, 16), (Some(vec![5; 14]), 0)),
        (Validity::Unknown, (0, 0, 16), (None, 1)),
    ] {
        let mut writer = Writer::new(identity());
        let mut sent: Vec<Ump> = writer.chunk(&[5; 14]).unwrap().collect();
        let closing: Vec<Ump> = writer.end_early(validity).collect();
        assert_eq!(headers(&closing), [header], "{validity:?}");
        sent.extend(closing);
        assert_eq!(deliver(&sent), expected, "{validity:?}");
    }
}

/// A chunk carries at most 4094 payload packets of 14 bytes, and the last chunk number stays
/// free for the one that states the count.
#[test]
fn a_chunk_too_long_and_the_last_number_are_refused() {
    let mut writer = Writer::new(identity());
    let long = vec![0u8; 4094 * 14 + 1];
    assert_eq!(writer.chunk(&long).err(), Some(WriterError::TooLong));
    assert!(writer.chunk(&long[1..]).is_ok());
    let writer = match writer.finish(&long) {
        Err((writer, WriterError::TooLong)) => writer,
        other => panic!("{other:?}"),
    };
    let mut writer = writer;
    while writer.chunk(&[]).is_ok() {}
    assert_eq!(writer.chunk(&[]).err(), Some(WriterError::OutOfNumbers));
    let last: Vec<Ump> = writer.finish(&[]).unwrap().collect();
    assert_eq!(headers(&last), [(u16::MAX, u16::MAX, 16)]);
}
