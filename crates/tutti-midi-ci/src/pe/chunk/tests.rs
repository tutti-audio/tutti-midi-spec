//! The Property Exchange frame (M2-101 §8.3, Tables 33 to 35). Each test names the
//! property of the spec it holds.

use super::*;
use tutti_midi1::U14;

fn id() -> PeRequestId {
    PeRequestId::new(5).unwrap()
}

// M2-103 §5.3: a Request ID is 0 to 127.
#[test]
fn a_request_id_is_0_to_127() {
    assert_eq!(PeRequestId::new(0).map(PeRequestId::get), Some(0));
    assert_eq!(PeRequestId::new(127).map(PeRequestId::get), Some(127));
    assert_eq!(PeRequestId::new(128), None);
    assert!(PeRequestId::try_from(128).is_err());
    assert_eq!(u8::from(PeRequestId::new(9).unwrap()), 9);
}

// M2-101 §8.3, Table 33: a chunk count and number are 14-bit, and count from 1.
/// Spec: m2-101/8.3#5
#[test]
fn chunk_numbers_count_from_1_in_14_bits() {
    assert_eq!(ChunkNo::new(0), None);
    assert_eq!(ChunkNo::new(1), Some(ChunkNo::FIRST));
    assert_eq!(ChunkNo::new(0x3FFF).map(ChunkNo::get), Some(16383));
    assert_eq!(ChunkNo::new(0x4000), None);
    assert_eq!(ChunkNo::new(0x3FFF).unwrap().next(), None);
}

// M2-101 §8.3, Table 29: 0 is the unknown count, and a final chunk numbered 0
// abandons the message.
/// Spec: m2-101/8.3#7, m2-101/8.3#12
#[test]
fn zero_is_the_unknown_count_and_the_abandoning_number() {
    assert_eq!(ChunkTotal::from(U14::MIN), ChunkTotal::Unknown);
    assert_eq!(U14::from(ChunkTotal::Unknown), U14::MIN);
    assert_eq!(ChunkPosition::from(U14::MIN), ChunkPosition::Abandoned);
    assert_eq!(U14::from(ChunkPosition::Abandoned), U14::MIN);
    assert_eq!(
        ChunkTotal::from(U14::new(6).unwrap()),
        ChunkTotal::Known(ChunkNo::new(6).unwrap())
    );
    // No chunk number is zero, and the 14-bit wire value holds every other one.
    assert_eq!(ChunkNo::try_from(U14::MIN), Err(NoChunkZero));
    assert_eq!(ChunkNo::try_from(U14::MAX).map(ChunkNo::get), Ok(0x3FFF));
    assert_eq!(U14::from(ChunkNo::new(0x3FFF).unwrap()), U14::MAX);
}

// M2-101 §8.3.1: chunks 2 and higher have a header length of 0.
/// Spec: m2-101/8.3.1#2
#[test]
fn a_later_chunk_with_a_header_cannot_be_made_or_read() {
    let made = PeChunk::new(
        id(),
        ChunkTotal::Unknown,
        ChunkPosition::Number(ChunkNo::new(2).unwrap()),
        b"{}".to_vec(),
        vec![],
    );
    assert_eq!(made, Err(PeChunkError::HeaderNotInFirst));
    // Request ID 5, header length 2 then `{}`, counts 0 and 2, data length 0.
    let wire = [5, 2, 0, b'{', b'}', 0, 0, 2, 0, 0, 0];
    assert_eq!(
        PeChunk::try_from(wire.as_slice()),
        Err(PeChunkError::HeaderNotInFirst)
    );
}

// M2-101 Table 33: lengths count the bytes that follow, and the message ends
// after the data.
#[test]
fn a_chunk_whose_lengths_do_not_fill_its_bytes_is_refused() {
    let good = PeChunk::new(
        id(),
        ChunkTotal::Known(ChunkNo::FIRST),
        ChunkPosition::Number(ChunkNo::FIRST),
        b"{}".to_vec(),
        b"ab".to_vec(),
    )
    .unwrap()
    .encode_fields();
    assert!(PeChunk::try_from(good.as_slice()).is_ok());
    let mut long = good.clone();
    long.push(0);
    assert_eq!(
        PeChunk::try_from(long.as_slice()),
        Err(PeChunkError::Length)
    );
    assert_eq!(
        PeChunk::try_from(&good[..good.len() - 1]),
        Err(PeChunkError::Length)
    );
    let mut high = good;
    high[3] = 0x80;
    assert!(matches!(
        PeChunk::try_from(high.as_slice()),
        Err(PeChunkError::NotSevenBit { .. })
    ));
}

#[test]
fn the_numbers_are_range_checked_values() {
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};
    check_range_contract(&RangeContract {
        new: PeRequestId::new,
        get: PeRequestId::get,
        valid: &[0, 1, 127],
        invalid: &[128, 255],
    });
    check_range_contract(&RangeContract {
        new: ChunkNo::new,
        get: ChunkNo::get,
        valid: &[1, 2, 0x3FFF],
        invalid: &[0, 0x4000, u16::MAX],
    });
}
