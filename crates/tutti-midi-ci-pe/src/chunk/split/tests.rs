//! Chunking (M2-101 §8.3, M2-103 §5.2, §5.3). Each test names the property of
//! the spec it holds.

use super::*;
use crate::header::{self, ResourceName};

/// The smallest Receivable Maximum SysEx Message Size.
const SMALLEST: ReceivableMaximumSysExMessageSize =
    ReceivableMaximumSysExMessageSize::new(128).unwrap();

fn header() -> header::Data {
    header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()))
}

/// The bytes of [`header`]: `{"resource":"State"}`.
const HEADER_LEN: usize = 20;

fn request_id() -> RequestId {
    RequestId::new(5).unwrap()
}

fn body(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 128) as u8).collect()
}

fn joined(chunks: &[Chunk]) -> Vec<u8> {
    chunks
        .iter()
        .flat_map(|c| c.property_data().to_vec())
        .collect()
}

/// What the first chunk of a 128-byte message holds beside its data: the 24
/// bytes around the fields, and the header.
const FIRST_ROOM: usize = 128 - 24 - HEADER_LEN;
/// What each later chunk holds.
const NEXT_ROOM: usize = 128 - 24;

// M2-101 §8.3: a message whose SysEx fits the peer's maximum is not broken.
/// Spec: m2-101/8.3#2, m2-103/5.2#4
#[test]
fn a_body_that_fits_exactly_is_one_chunk() {
    let chunks = split_message(request_id(), &header(), &body(FIRST_ROOM), SMALLEST).unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].sysex_len(), 128);
    assert_eq!(
        chunks[0].number_of_chunks(),
        Some(ChunkNumber::new(1).unwrap())
    );
    assert_eq!(
        chunks[0].number_of_this_chunk(),
        NumberOfThisChunk::Number(ChunkNumber::FIRST)
    );
}

// M2-101 §8.3: a message past the maximum is broken into chunks, each labelled
// with the count and its number from 1.
/// Spec: m2-101/8.3#2, m2-101/8.3#4, m2-103/5.2#4, m2-101/8.4#2, m2-103/5.3#1, m2-101/8.3#1,
/// m2-103/5.2#1
#[test]
fn a_body_one_byte_over_is_two_chunks() {
    let body = body(FIRST_ROOM + 1);
    let chunks = split_message(request_id(), &header(), &body, SMALLEST).unwrap();
    assert_eq!(chunks.len(), 2);
    for (i, chunk) in chunks.iter().enumerate() {
        assert_eq!(chunk.number_of_chunks(), Some(ChunkNumber::new(2).unwrap()));
        assert_eq!(
            chunk.number_of_this_chunk(),
            NumberOfThisChunk::Number(ChunkNumber::new(i as u16 + 1).unwrap())
        );
        assert_eq!(chunk.request_id(), request_id());
    }
    assert_eq!(chunks[0].sysex_len(), 128);
    assert_eq!(chunks[1].property_data().len(), 1);
    assert_eq!(joined(&chunks), body);
}

// M2-101 §8.3.1: Header Data is in the first chunk only; the rest have none.
/// Spec: m2-101/8.3.1#1, m2-101/8.3.1#2, m2-103/5.2#3
#[test]
fn only_the_first_chunk_carries_the_header() {
    let chunks = split_message(request_id(), &header(), &body(1000), SMALLEST).unwrap();
    assert_eq!(chunks[0].header_data(), br#"{"resource":"State"}"#);
    assert!(chunks[1..].iter().all(|c| c.header_data().is_empty()));
}

// M2-101 §8.3: many chunks, each a SysEx message within the maximum, the count
// the same in all and the numbers sequential, the body intact.
/// Spec: m2-101/8.3#4
#[test]
fn many_chunks_each_fit_and_are_numbered_in_order() {
    let body = body(1000);
    let chunks = split_message(request_id(), &header(), &body, SMALLEST).unwrap();
    // 84 bytes in the first chunk, then 104 in each of 9 more.
    assert_eq!(chunks.len(), 1 + (1000 - FIRST_ROOM).div_ceil(NEXT_ROOM));
    assert_eq!(chunks.len(), 10);
    for (i, chunk) in chunks.iter().enumerate() {
        assert!(chunk.sysex_len() <= 128);
        assert_eq!(
            chunk.number_of_chunks(),
            Some(ChunkNumber::new(10).unwrap())
        );
        assert_eq!(
            chunk.number_of_this_chunk(),
            NumberOfThisChunk::Number(ChunkNumber::new(i as u16 + 1).unwrap())
        );
    }
    assert_eq!(joined(&chunks), body);
}

// M2-101 §8.3.2: a message with no Property Data is one chunk, 1 of 1.
/// Spec: m2-101/8.3#6, m2-101/8.3.2#1, m2-101/8.3.2#2, m2-103/5.2#2
#[test]
fn a_message_without_data_is_not_chunked() {
    let chunks = split_message(request_id(), &header(), &[], SMALLEST).unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].number_of_chunks(), Some(ChunkNumber::FIRST));
    assert_eq!(
        chunks[0].number_of_this_chunk(),
        NumberOfThisChunk::Number(ChunkNumber::FIRST)
    );
    assert!(chunks[0].property_data().is_empty());
}

/// A request whose header is `len` bytes: the resource and a media type.
fn header_of(len: usize) -> header::Data {
    let mut request = header::Request::new(ResourceName::new("State").unwrap());
    // `{"resource":"State","mediaType":""}` is 35 bytes around the media type.
    request.media_type = crate::header::MediaType::new(&"a".repeat(len - 35));
    header::Data::Request(request)
}

// M2-101 §5.5.3: 128 is the smallest maximum, and a header that fills the first
// chunk leaves it no data; the body goes in the later chunks, whole.
#[test]
fn the_smallest_maximum_still_carries_a_body() {
    let chunks = split_message(request_id(), &header_of(104), &body(300), SMALLEST).unwrap();
    assert_eq!(chunks.len(), 1 + 300usize.div_ceil(NEXT_ROOM));
    assert!(chunks[0].property_data().is_empty());
    assert_eq!(chunks[0].sysex_len(), 128);
    assert!(chunks.iter().all(|c| c.sysex_len() <= 128));
    assert_eq!(joined(&chunks), body(300));
}

// M2-101 Tables 33 to 35: a SysEx message is the preamble, the Request ID, the
// header length, the header, three 2-byte fields, the data and `F7`.
#[test]
fn the_fields_take_the_bytes_the_tables_lay_out() {
    let chunks = split_message(request_id(), &header(), &body(300), SMALLEST).unwrap();
    for chunk in &chunks {
        let fields = chunk.encode_fields();
        // F0, 13 bytes of preamble up to the destination MUID, then F7.
        assert_eq!(fields.len() + 15, chunk.sysex_len());
        assert_eq!(Chunk::try_from(fields.as_slice()).as_ref(), Ok(chunk));
    }
    let first = chunks[0].encode_fields();
    assert_eq!(first[0], 5);
    // Header length 20, least significant byte first.
    assert_eq!(first[1..3], [20, 0]);
    // Number of Chunks in Message 4, Number of This Chunk 1.
    assert_eq!(first[3 + 20..3 + 20 + 4], [4, 0, 1, 0]);
}

// M2-101 §8.3: a chunk number is 14-bit, so a message is at most 16383 chunks.
#[test]
fn a_message_may_take_16383_chunks_and_no_more() {
    let most = FIRST_ROOM + 16382 * NEXT_ROOM;
    let chunks = split_message(request_id(), &header(), &body(most), SMALLEST).unwrap();
    assert_eq!(chunks.len(), 16383);
    assert_eq!(
        chunks.last().unwrap().number_of_this_chunk(),
        NumberOfThisChunk::Number(ChunkNumber::new(16383).unwrap())
    );
    assert_eq!(
        split_message(request_id(), &header(), &body(most + 1), SMALLEST),
        Err(SplitError::TooManyChunks { needed: 16384 })
    );
}

// M2-101 Table 33: the Property Data length of a chunk is 14-bit, whatever the
// peer's maximum.
#[test]
fn a_chunk_holds_at_most_16383_data_bytes() {
    let huge =
        ReceivableMaximumSysExMessageSize::new(ReceivableMaximumSysExMessageSize::MAX).unwrap();
    let chunks = split_message(request_id(), &header(), &body(16383), huge).unwrap();
    assert_eq!(chunks.len(), 1);
    let chunks = split_message(request_id(), &header(), &body(16384), huge).unwrap();
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[1].property_data().len(), 1);
    let wire = Chunk::new(
        request_id(),
        None,
        NumberOfThisChunk::Unknown,
        vec![],
        vec![0; 16384],
    );
    assert_eq!(wire, Err(ChunkError::DataTooLong { len: 16384 }));
}

// M2-101 §8.3.2: a header is not chunked, so it has to fit the maximum on its own.
#[test]
fn a_header_past_the_maximum_is_refused() {
    assert!(split_message(request_id(), &header_of(104), &[], SMALLEST).is_ok());
    assert_eq!(
        split_message(request_id(), &header_of(105), &[], SMALLEST),
        Err(SplitError::Header(header::SizeError {
            len: 105,
            limit: 104
        }))
    );
}

// M2-103 §6.1.6: the data of a SysEx message is 7-bit.
#[test]
fn a_body_with_a_top_bit_is_refused() {
    assert_eq!(
        split_message(request_id(), &header(), &[1, 2, 0x80], SMALLEST),
        Err(SplitError::Chunk(ChunkError::NotSevenBit { offset: 2 }))
    );
}
