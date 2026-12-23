//! The Property Exchange frame (M2-101 §8.3, Tables 33 to 35). Each test names the
//! property of the spec it holds.

use super::*;
use crate::property_exchange::ChunkNumber;
use crate::property_exchange::ChunkNumberError;
use crate::property_exchange::NumberOfThisChunk;
use tutti_midi1::U14;

fn request_id() -> RequestId {
    RequestId::new(5).unwrap()
}

// M2-103 §5.3: a Request ID is 0 to 127.
#[test]
fn a_request_id_is_0_to_127() {
    assert_eq!(RequestId::new(0).map(RequestId::get), Some(0));
    assert_eq!(RequestId::new(127).map(RequestId::get), Some(127));
    assert_eq!(RequestId::new(128), None);
    assert!(RequestId::try_from(128).is_err());
    assert_eq!(u8::from(RequestId::new(9).unwrap()), 9);
}

// M2-101 §8.3, Table 33: a chunk count and number are 14-bit, and count from 1.
/// Spec: m2-101/8.3#5
#[test]
fn chunk_numbers_count_from_1_in_14_bits() {
    assert_eq!(ChunkNumber::new(0), None);
    assert_eq!(ChunkNumber::new(1), Some(ChunkNumber::FIRST));
    assert_eq!(ChunkNumber::new(0x3FFF).map(ChunkNumber::get), Some(16383));
    assert_eq!(ChunkNumber::new(0x4000), None);
    assert_eq!(ChunkNumber::new(0x3FFF).unwrap().next(), None);
}

// M2-101 §8.3, Table 29: 0 is the unknown count, and a final chunk numbered 0
// abandons the message.
/// Spec: m2-101/8.3#7, m2-101/8.3#12
#[test]
fn zero_is_the_unknown_count_and_the_abandoning_number() {
    assert_eq!(ChunkNumber::total_from_wire(U14::MIN), None);
    assert_eq!(ChunkNumber::total_to_wire(None), U14::MIN);
    assert_eq!(
        NumberOfThisChunk::from(U14::MIN),
        NumberOfThisChunk::Unknown
    );
    assert_eq!(U14::from(NumberOfThisChunk::Unknown), U14::MIN);
    assert_eq!(
        ChunkNumber::total_from_wire(U14::new(6).unwrap()),
        Some(ChunkNumber::new(6).unwrap())
    );
    // No chunk number is zero, and the 14-bit wire value holds every other one.
    assert_eq!(ChunkNumber::try_from(U14::MIN), Err(ChunkNumberError));
    assert_eq!(
        ChunkNumber::try_from(U14::MAX).map(ChunkNumber::get),
        Ok(0x3FFF)
    );
    assert_eq!(U14::from(ChunkNumber::new(0x3FFF).unwrap()), U14::MAX);
}

// M2-101 §8.3.1: chunks 2 and higher have a header length of 0.
/// Spec: m2-101/8.3.1#2
#[test]
fn a_later_chunk_with_a_header_cannot_be_made_or_read() {
    let made = Chunk::new(
        request_id(),
        None,
        NumberOfThisChunk::Number(ChunkNumber::new(2).unwrap()),
        b"{}".to_vec(),
        vec![],
    );
    assert_eq!(made, Err(ChunkError::HeaderDataNotInFirstChunk));
    // Request ID 5, header length 2 then `{}`, counts 0 and 2, data length 0.
    let wire = [5, 2, 0, b'{', b'}', 0, 0, 2, 0, 0, 0];
    assert_eq!(
        Chunk::try_from(wire.as_slice()),
        Err(ChunkError::HeaderDataNotInFirstChunk)
    );
}

// M2-101 Table 33: lengths count the bytes that follow, and the message ends
// after the data.
#[test]
fn a_chunk_whose_lengths_do_not_fill_its_bytes_is_refused() {
    let good = Chunk::new(
        request_id(),
        Some(ChunkNumber::FIRST),
        NumberOfThisChunk::Number(ChunkNumber::FIRST),
        b"{}".to_vec(),
        b"ab".to_vec(),
    )
    .unwrap()
    .encode_fields();
    assert!(Chunk::try_from(good.as_slice()).is_ok());
    let mut long = good.clone();
    long.push(0);
    assert_eq!(Chunk::try_from(long.as_slice()), Err(ChunkError::Length));
    assert_eq!(
        Chunk::try_from(&good[..good.len() - 1]),
        Err(ChunkError::Length)
    );
    let mut high = good;
    high[3] = 0x80;
    assert!(matches!(
        Chunk::try_from(high.as_slice()),
        Err(ChunkError::NotSevenBit { .. })
    ));
}

// M2-101 Table 33: each length and count is two 7-bit bytes, and the error says which of the
// two has its top bit set.
#[test]
fn a_top_bit_in_a_length_or_count_is_reported_at_its_byte() {
    let good = Chunk::new(
        request_id(),
        Some(ChunkNumber::FIRST),
        NumberOfThisChunk::Number(ChunkNumber::FIRST),
        b"{}".to_vec(),
        b"ab".to_vec(),
    )
    .unwrap()
    .encode_fields();
    // Where the header length, the number of chunks, the number of this chunk and the data
    // length start.
    for start in [1, 5, 7, 9] {
        for offset in [0, 1] {
            let mut high = good.clone();
            high[start + offset] |= 0x80;
            assert_eq!(
                Chunk::try_from(high.as_slice()),
                Err(ChunkError::NotSevenBit { offset }),
                "byte {}",
                start + offset
            );
        }
    }
}

#[test]
fn the_numbers_are_range_checked_values() {
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};
    check_range_contract(&RangeContract {
        new: RequestId::new,
        get: RequestId::get,
        valid: &[0, 1, 127],
        invalid: &[128, 255],
    });
    check_range_contract(&RangeContract {
        new: ChunkNumber::new,
        get: ChunkNumber::get,
        valid: &[1, 2, 0x3FFF],
        invalid: &[0, 0x4000, u16::MAX],
    });
}
