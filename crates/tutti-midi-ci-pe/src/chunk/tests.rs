//! Reassembly (M2-101 §8.3, §8.4; M2-103 §5.3, §12, §15). Each test names the
//! property of the spec it holds.

use std::time::Duration;
use tutti_midi_testing::collected;

use super::*;
use crate::chunk::split_message;
use crate::header::{self, ResourceName};
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi1::U14;

const KIND: MessageKind = MessageKind::SET_INQUIRY;

/// The message of Request ID `n` from Muid 1.
fn key(n: u8) -> Key {
    Key {
        peer: Muid::new(1).unwrap(),
        kind: KIND,
        request_id: request_id(n),
    }
}
const SECOND: Duration = Duration::from_secs(1);

fn request_id(n: u8) -> RequestId {
    RequestId::new(n).unwrap()
}

fn limits(streams: u8, bytes: usize) -> ReassemblyLimits {
    ReassemblyLimits {
        streams: MessageLimit::new(streams).unwrap(),
        bytes: BufferLimit::new(bytes).unwrap(),
    }
}

fn reassembler() -> Reassembler {
    Reassembler::new(limits(8, 1 << 20))
}

fn request() -> header::Data {
    header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()))
}

fn request_bytes() -> Vec<u8> {
    request()
        .encode(ReceivableMaximumSysExMessageSize::new(512).unwrap())
        .unwrap()
}

fn chunk(request: u8, total: u16, position: u16, data: &[u8]) -> Chunk {
    let header = if position == 1 {
        request_bytes()
    } else {
        vec![]
    };
    Chunk::new(
        request_id(request),
        ChunkNumber::total_from_wire(U14::new(total).unwrap()),
        NumberOfThisChunk::from(U14::new(position).unwrap()),
        header,
        data.to_vec(),
    )
    .unwrap()
}

fn body(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 128) as u8).collect()
}

/// Pushes without Flow Control at `now`.
fn push(
    r: &mut Reassembler,
    kind: MessageKind,
    c: Chunk,
    now: Instant,
) -> Result<Step, RefusedError> {
    r.push(Muid::new(1).unwrap(), kind, c, FlowControl::Off, now)
}

fn complete(step: Result<Step, RefusedError>) -> DataSet {
    match step {
        Ok(Step::Complete { message, .. }) => *message,
        other => panic!("not complete: {other:?}"),
    }
}

fn pending(step: Result<Step, RefusedError>) -> Option<Signal> {
    match step {
        Ok(Step::Pending { send }) => send,
        other => panic!("not pending: {other:?}"),
    }
}

fn refused(step: Result<Step, RefusedError>) -> RefusedError {
    step.expect_err("the chunk is refused")
}

// M2-101 §8.3: the chunks of a message, in order, are one message with the header
// of the first and the data of all.
/// Spec: m2-101/8.3#4, m2-101/8.3#3, m2-103/5.2#5
#[test]
fn the_chunks_of_a_message_reassemble_in_order() {
    let now = Instant::from_micros(0);
    let data = body(1000);
    let chunks = split_message(
        request_id(3),
        &request(),
        &data,
        ReceivableMaximumSysExMessageSize::new(128).unwrap(),
    )
    .unwrap();
    let mut r = reassembler();
    let last = chunks.len() - 1;
    for (i, c) in chunks.into_iter().enumerate() {
        let step = push(&mut r, KIND, c, now);
        if i == last {
            let got = complete(step);
            assert_eq!(got.header, request());
            assert_eq!(got.body, data);
            assert_eq!(
                (got.peer, got.kind, got.request_id),
                (Muid::new(1).unwrap(), KIND, request_id(3))
            );
        } else {
            assert_eq!(pending(step), None);
        }
    }
    assert_eq!(r.buffered(), Buffered::default());
}

// M2-101 §8.3.2: a message with no Property Data is one chunk, 1 of 1.
/// Spec: m2-101/8.3.2#1, m2-101/8.3.2#2
#[test]
fn a_header_only_message_is_complete_at_once() {
    let mut r = reassembler();
    let got = complete(push(
        &mut r,
        KIND,
        chunk(1, 1, 1, &[]),
        Instant::from_micros(0),
    ));
    assert!(got.body.is_empty());
    assert_eq!(r.buffered(), Buffered::default());
}

// M2-101 §8.3, Table 29, "Unknown Number": the count is 0 until the final chunk
// declares it equal to its own number.
/// Spec: m2-101/8.3#7, m2-101/8.3#9, m2-101/8.3#8
#[test]
fn an_unknown_count_ends_at_the_chunk_that_names_it() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    assert_eq!(
        pending(push(&mut r, KIND, chunk(1, 0, 1, b"ab"), now)),
        None
    );
    assert_eq!(
        pending(push(&mut r, KIND, chunk(1, 0, 2, b"cd"), now)),
        None
    );
    let got = complete(push(&mut r, KIND, chunk(1, 3, 3, b"ef"), now));
    assert_eq!(got.body, b"abcdef");
}

// M2-101 §8.3, Table 29, "Unexpected End Before Chunk 6, Property Data Remains
// Good": a message that declared 6 ends at chunk 3 by naming 3.
/// Spec: m2-101/8.3#11, m2-101/8.3#10
#[test]
fn a_known_count_may_end_early_by_naming_a_smaller_one() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    pending(push(&mut r, KIND, chunk(1, 6, 1, b"ab"), now));
    pending(push(&mut r, KIND, chunk(1, 6, 2, b"cd"), now));
    let got = complete(push(&mut r, KIND, chunk(1, 3, 3, b"ef"), now));
    assert_eq!(got.body, b"abcdef");
}

// M2-101 §8.3, Table 29, "Property Data is Bad": a final chunk numbered 0, for a
// declared count and for an unknown one, abandons the message and its data.
/// Spec: m2-101/8.3#12, m2-101/8.3#10
#[test]
fn a_final_chunk_numbered_zero_abandons_the_message() {
    for total in [6, 0] {
        let now = Instant::from_micros(0);
        let mut r = reassembler();
        pending(push(&mut r, KIND, chunk(1, total, 1, b"ab"), now));
        let step = push(&mut r, KIND, chunk(1, total, 0, b"cd"), now);
        assert_eq!(step, Ok(Step::Abandoned));
        assert_eq!(r.buffered(), Buffered::default());
        // The Request ID is free: a new message with it starts.
        pending(push(&mut r, KIND, chunk(1, 2, 1, b"xy"), now));
    }
}

// M2-101 §8.3: a chunk numbered 0 ends a message that was started.
#[test]
fn an_abandoning_chunk_with_no_message_is_refused() {
    let mut r = reassembler();
    let e = refused(push(
        &mut r,
        KIND,
        chunk(1, 2, 0, b""),
        Instant::from_micros(0),
    ));
    assert_eq!(e.error, ReassemblyError::NoMessage(request_id(1)));
}

// M2-101 §8.3: the count of Number of This Chunk starts from 1, so a message
// begins at its first chunk; a later one with no message before it is out of
// sequence (NAK 0x21).
/// Spec: m2-101/8.3#5
#[test]
fn a_later_chunk_with_no_first_is_out_of_sequence() {
    let mut r = reassembler();
    let e = refused(push(
        &mut r,
        KIND,
        chunk(1, 3, 2, b"ab"),
        Instant::from_micros(0),
    ));
    assert_eq!(e.error, ReassemblyError::NoMessage(request_id(1)));
    assert_eq!(
        e.send,
        Some(Signal::OutOfSequence {
            request_id: request_id(1)
        })
    );
}

// M2-101 §8.3: the chunks are numbered in sequence; a skipped number ends the
// message, which cannot be recovered (Table 16, NAK 0x21).
/// Spec: m2-101/8.3#4
#[test]
fn a_skipped_chunk_ends_the_message() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    pending(push(&mut r, KIND, chunk(1, 4, 1, b"ab"), now));
    let e = refused(push(&mut r, KIND, chunk(1, 4, 3, b"ef"), now));
    assert_eq!(
        e.error,
        ReassemblyError::OutOfSequence {
            expected: ChunkNumber::new(2).unwrap(),
            got: ChunkNumber::new(3).unwrap()
        }
    );
    assert_eq!(
        e.send,
        Some(Signal::OutOfSequence {
            request_id: request_id(1)
        })
    );
    assert_eq!(r.buffered(), Buffered::default());
}

// M2-101 §8.3: a number lower than the last is out of sequence as well.
#[test]
fn an_earlier_chunk_than_the_last_ends_the_message() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    for n in 1..=3 {
        pending(push(&mut r, KIND, chunk(1, 5, n, b"ab"), now));
    }
    let e = refused(push(&mut r, KIND, chunk(1, 5, 2, b"ab"), now));
    assert!(matches!(e.error, ReassemblyError::OutOfSequence { .. }));
    assert_eq!(r.buffered(), Buffered::default());
}

// M2-103 §15.5: a Sender repeats a chunk whose ACK it did not get, so a repeat of
// the last chunk is taken once and, under Flow Control, acknowledged again.
#[test]
fn a_repeat_of_the_last_chunk_is_taken_once() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    pending(push(&mut r, KIND, chunk(1, 3, 1, b"ab"), now));
    pending(push(&mut r, KIND, chunk(1, 3, 2, b"cd"), now));
    assert_eq!(
        pending(push(&mut r, KIND, chunk(1, 3, 2, b"cd"), now)),
        None
    );
    let got = complete(push(&mut r, KIND, chunk(1, 3, 3, b"ef"), now));
    assert_eq!(got.body, b"abcdef");
}

// M2-103 §15.5: the same, with the ACK sent again.
#[test]
fn a_repeated_chunk_is_acknowledged_again_under_flow_control() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    let push_with_flow_control =
        |r: &mut Reassembler, c| r.push(Muid::new(1).unwrap(), KIND, c, FlowControl::On, now);
    pending(push_with_flow_control(&mut r, chunk(1, 3, 1, b"ab")));
    let again = pending(push_with_flow_control(&mut r, chunk(1, 3, 1, b"ab")));
    assert_eq!(
        again,
        Some(Signal::SendNextChunks {
            request_id: request_id(1),
            chunk: ChunkNumber::FIRST
        })
    );
    let got = complete({
        pending(push_with_flow_control(&mut r, chunk(1, 3, 2, b"cd")));
        push_with_flow_control(&mut r, chunk(1, 3, 3, b"ef"))
    });
    assert_eq!(got.body, b"abcdef");
}

// M2-103 §5.3: an ID is reused only after its transaction is complete, so a
// first chunk for an ID in use is refused, and the message in progress goes on.
#[test]
fn a_first_chunk_for_an_id_in_use_is_refused() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    pending(push(&mut r, KIND, chunk(1, 3, 1, b"ab"), now));
    pending(push(&mut r, KIND, chunk(1, 3, 2, b"cd"), now));
    let e = refused(push(&mut r, KIND, chunk(1, 2, 1, b"xy"), now));
    assert_eq!(e.error, ReassemblyError::RequestIdInUse(request_id(1)));
    let got = complete(push(&mut r, KIND, chunk(1, 3, 3, b"ef"), now));
    assert_eq!(got.body, b"abcdef");
}

// M2-103 §5.3: Request IDs may be reused after a Transaction is complete.
/// Spec: m2-103/5.3#9
#[test]
fn an_id_is_free_again_when_its_message_is_complete() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    complete(push(&mut r, KIND, chunk(1, 1, 1, b"ab"), now));
    let got = complete(push(&mut r, KIND, chunk(1, 1, 1, b"cd"), now));
    assert_eq!(got.body, b"cd");
}

// M2-103 §5.3: an ID is unique only to the pair of MUIDs, so the same ID from two
// peers is two messages; M2-101 §8.4: and an inquiry and a reply of one ID are two.
/// Spec: m2-103/5.3#10, m2-101/8.4#5
#[test]
fn an_id_is_unique_to_a_peer_and_a_direction() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    let push_from = |r: &mut Reassembler, p, kind, c| {
        r.push(Muid::new(p).unwrap(), kind, c, FlowControl::Off, now)
    };
    pending(push_from(&mut r, 1, KIND, chunk(1, 2, 1, b"aa")));
    pending(push_from(&mut r, 2, KIND, chunk(1, 2, 1, b"bb")));
    pending(push_from(
        &mut r,
        1,
        MessageKind::SET_REPLY,
        chunk(1, 2, 1, b"cc"),
    ));
    assert_eq!(r.buffered().streams, 3);
    assert_eq!(
        complete(push_from(&mut r, 2, KIND, chunk(1, 2, 2, b"yy"))).body,
        b"bbyy"
    );
    assert_eq!(
        complete(push_from(&mut r, 1, KIND, chunk(1, 2, 2, b"xx"))).body,
        b"aaxx"
    );
    assert_eq!(
        complete(push_from(
            &mut r,
            1,
            MessageKind::SET_REPLY,
            chunk(1, 2, 2, b"zz")
        ))
        .body,
        b"cczz"
    );
}

// M2-101 §8.3: a count that changes before the end, one smaller than the chunk's
// number, or a known count on a message that began unknown, is not a message.
#[test]
fn a_count_that_disagrees_ends_the_message() {
    let now = Instant::from_micros(0);
    let cases: [(u16, u16, u16); 3] = [(6, 5, 2), (6, 1, 2), (0, 4, 2)];
    for (declared, then, number) in cases {
        let mut r = reassembler();
        pending(push(&mut r, KIND, chunk(1, declared, 1, b"ab"), now));
        let e = refused(push(&mut r, KIND, chunk(1, then, number, b"cd"), now));
        assert_eq!(e.error, ReassemblyError::CountMismatch, "{declared} {then}");
        assert_eq!(r.buffered(), Buffered::default());
    }
    // An unknown count mid-way through a message that declared one.
    let mut r = reassembler();
    pending(push(&mut r, KIND, chunk(1, 6, 1, b"ab"), now));
    let e = refused(push(&mut r, KIND, chunk(1, 0, 2, b"cd"), now));
    assert_eq!(e.error, ReassemblyError::CountMismatch);
}

// M2-103 §12.2: the time between consecutive chunks is under 3 seconds, so the
// message times out at 3 seconds and not a nanosecond before, and the NAK is 0x42.
/// Spec: m2-103/12.2#2, m2-103/15.5#4
#[test]
fn a_message_times_out_after_three_seconds_from_its_last_chunk() {
    let t0 = Instant::from_micros(0);
    let mut r = reassembler();
    pending(push(&mut r, KIND, chunk(1, 3, 1, b"ab"), t0));
    assert_eq!(r.deadline(), Some(t0 + 3 * SECOND));
    // A chunk 2.9 s later moves the deadline to 3 s after it.
    pending(push(
        &mut r,
        KIND,
        chunk(1, 3, 2, b"cd"),
        t0 + 2900 * Duration::from_millis(1),
    ));
    assert!(collected(|out| r.on_timeout(t0 + 3 * SECOND, out)).is_empty());
    let deadline = t0 + Duration::from_millis(5900);
    assert_eq!(r.deadline(), Some(deadline));
    assert!(collected(|out| r.on_timeout(deadline - Duration::from_micros(1), out)).is_empty());
    assert_eq!(
        collected(|out| r.on_timeout(deadline, out)),
        vec![Expired {
            peer: Muid::new(1).unwrap(),
            kind: KIND,
            send: Signal::TimeoutHasOccurred {
                request_id: request_id(1)
            },
        }]
    );
    assert_eq!(r.buffered(), Buffered::default());
    assert_eq!(r.deadline(), None);
}

// M2-103 §12.2: a chunk that arrives at the deadline is late; the message has
// ended and its ID starts a new one.
#[test]
fn a_chunk_at_the_deadline_is_late() {
    let t0 = Instant::from_micros(0);
    let mut r = reassembler();
    pending(push(&mut r, KIND, chunk(1, 3, 1, b"ab"), t0));
    let at = t0 + 3 * SECOND - Duration::from_micros(1);
    pending(push(&mut r, KIND, chunk(1, 3, 2, b"cd"), at));
    let mut r = reassembler();
    pending(push(&mut r, KIND, chunk(1, 3, 1, b"ab"), t0));
    let e = refused(push(&mut r, KIND, chunk(1, 3, 2, b"cd"), t0 + 3 * SECOND));
    assert_eq!(e.error, ReassemblyError::NoMessage(request_id(1)));
}

// M2-103 §5.3: a request that times out frees its ID.
#[test]
fn an_id_is_free_again_after_a_timeout() {
    let t0 = Instant::from_micros(0);
    let mut r = reassembler();
    pending(push(&mut r, KIND, chunk(1, 3, 1, b"ab"), t0));
    assert_eq!(collected(|out| r.on_timeout(t0 + 3 * SECOND, out)).len(), 1);
    pending(push(&mut r, KIND, chunk(1, 2, 1, b"xy"), t0 + 3 * SECOND));
}

// M2-103 §12.2.1, Example 1: a wait of 0x3C (6 s) is added to the 3 s in hand, so
// the message times out at 9 s.
/// Spec: m2-103/12.2.1#2
#[test]
fn a_timeout_wait_extends_the_deadline_by_the_wait() {
    let t0 = Instant::from_micros(0);
    let mut r = reassembler();
    pending(push(&mut r, KIND, chunk(1, 3, 1, b"ab"), t0));
    assert!(r.extend_timeout(key(1), timeout::Wait::new(0x3C).unwrap()));
    assert!(
        collected(|out| r.on_timeout(t0 + 9 * SECOND - Duration::from_micros(1), out)).is_empty()
    );
    assert_eq!(collected(|out| r.on_timeout(t0 + 9 * SECOND, out)).len(), 1);
    assert!(!r.extend_timeout(key(1), timeout::Wait::new(1).unwrap()));
}

// M2-103 §12.1: a Terminate NAK concludes the transaction at once.
#[test]
fn a_terminate_drops_the_message() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    pending(push(&mut r, KIND, chunk(1, 3, 1, b"ab"), now));
    assert!(r.terminate(key(1)));
    assert!(!r.terminate(key(1)));
    assert_eq!(r.buffered(), Buffered::default());
}

// M2-101 §8.3 (and §5.5.3's `Number of Simultaneous Property Exchange Requests Supported` of M2-103 §5.3): the messages
// kept at once are capped, and the one past the cap is refused with the others kept.
#[test]
fn a_message_past_the_stream_limit_is_refused() {
    let now = Instant::from_micros(0);
    let mut r = Reassembler::new(limits(2, 1 << 20));
    pending(push(&mut r, KIND, chunk(1, 2, 1, b"aa"), now));
    pending(push(&mut r, KIND, chunk(2, 2, 1, b"bb"), now));
    let e = refused(push(&mut r, KIND, chunk(3, 2, 1, b"cc"), now));
    assert_eq!(
        e.error,
        ReassemblyError::TooManyStreams(MessageLimit::new(2).unwrap())
    );
    assert_eq!(r.buffered().streams, 2);
    complete(push(&mut r, KIND, chunk(1, 2, 2, b"AA"), now));
    pending(push(&mut r, KIND, chunk(3, 2, 1, b"cc"), now));
}

#[test]
fn the_limits_are_ranges() {
    assert_eq!(MessageLimit::new(0), None);
    assert_eq!(MessageLimit::new(128).map(MessageLimit::get), Some(128));
    assert_eq!(MessageLimit::new(129), None);
    assert_eq!(BufferLimit::new(0), None);
}

// The buffer is capped over Header Data and Property Data across all messages;
// one byte over drops the message and tells the sender to stop (NAK 0x20).
#[test]
fn the_buffer_cap_counts_headers_and_data_and_is_exact() {
    let now = Instant::from_micros(0);
    let header = request_bytes().len();
    let cap = header + 4;
    let mut r = Reassembler::new(limits(8, cap));
    pending(push(&mut r, KIND, chunk(1, 3, 1, b"abcd"), now));
    assert_eq!(
        r.buffered(),
        Buffered {
            streams: 1,
            bytes: cap
        }
    );
    let e = refused(push(&mut r, KIND, chunk(1, 3, 2, b"e"), now));
    assert_eq!(
        e.error,
        ReassemblyError::Overflow(BufferLimit::new(cap).unwrap())
    );
    assert_eq!(
        e.send,
        Some(Signal::Terminate {
            request_id: request_id(1),
            ended_by: Role::Responder
        })
    );
    assert_eq!(r.buffered(), Buffered::default());
    // A reply's receiver is the Initiator.
    let reply = MessageKind::GET_REPLY;
    pending(push(&mut r, reply, chunk(1, 3, 1, b"abcd"), now));
    let e = refused(push(&mut r, reply, chunk(1, 3, 2, b"e"), now));
    assert_eq!(
        e.send,
        Some(Signal::Terminate {
            request_id: request_id(1),
            ended_by: Role::Initiator
        })
    );
    // Exactly at the cap, a message completes.
    let mut r = Reassembler::new(limits(8, header + 4));
    complete(push(&mut r, KIND, chunk(1, 1, 1, b"abcd"), now));
}

// The cap is across messages: the bytes of one count against the room of another.
#[test]
fn the_buffer_cap_is_shared_by_all_messages() {
    let now = Instant::from_micros(0);
    let header = request_bytes().len();
    let mut r = Reassembler::new(limits(8, 2 * header + 5));
    pending(push(&mut r, KIND, chunk(1, 2, 1, b"abc"), now));
    let e = refused(push(&mut r, KIND, chunk(2, 2, 1, b"abc"), now));
    assert!(matches!(e.error, ReassemblyError::Overflow(_)));
    assert_eq!(r.buffered().streams, 1);
}

fn flow_request(flow: FlowControl) -> Vec<u8> {
    let mut request = header::Request::new(ResourceName::new("State").unwrap());
    request.flow_control = flow;
    header::Data::Request(request)
        .encode(ReceivableMaximumSysExMessageSize::new(512).unwrap())
        .unwrap()
}

fn with_header(header: Vec<u8>, total: u16, position: u16, data: &[u8]) -> Chunk {
    Chunk::new(
        request_id(1),
        ChunkNumber::total_from_wire(U14::new(total).unwrap()),
        NumberOfThisChunk::from(U14::new(position).unwrap()),
        if position == 1 { header } else { vec![] },
        data.to_vec(),
    )
    .unwrap()
}

fn send_next(chunk: u16) -> Option<Signal> {
    Some(Signal::SendNextChunks {
        request_id: request_id(1),
        chunk: ChunkNumber::new(chunk).unwrap(),
    })
}

// M2-103 §15.3: a Set whose header has `flowControl` true has each chunk
// acknowledged with ACK 0x11, and the last is not: the Reply to Set is its ACK.
#[test]
fn flow_control_acknowledges_each_chunk_of_a_set_but_the_last() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    let header = flow_request(FlowControl::On);
    let first = with_header(header.clone(), 3, 1, b"ab");
    assert_eq!(pending(push(&mut r, KIND, first, now)), send_next(1));
    assert_eq!(
        pending(push(
            &mut r,
            KIND,
            with_header(header.clone(), 3, 2, b"cd"),
            now
        )),
        send_next(2)
    );
    match push(&mut r, KIND, with_header(header, 3, 3, b"ef"), now) {
        Ok(Step::Complete { send, .. }) => assert_eq!(send, None),
        other => panic!("{other:?}"),
    }
}

// M2-103 §15.2: a Get reply under Flow Control is acknowledged on every chunk,
// the last included (the Initiator's ACK says all chunks arrived). The reply's
// header does not say, so the caller does.
#[test]
fn flow_control_acknowledges_every_chunk_of_a_get_reply() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    let kind = MessageKind::GET_REPLY;
    let reply = header::Data::Reply(crate::header::Reply::new(crate::status::Code::Ok))
        .encode(ReceivableMaximumSysExMessageSize::new(512).unwrap())
        .unwrap();
    let push_with_flow_control =
        |r: &mut Reassembler, c| r.push(Muid::new(1).unwrap(), kind, c, FlowControl::On, now);
    assert_eq!(
        pending(push_with_flow_control(
            &mut r,
            with_header(reply.clone(), 2, 1, b"ab")
        )),
        send_next(1)
    );
    match push_with_flow_control(&mut r, with_header(reply, 2, 2, b"cd")) {
        Ok(Step::Complete { send, message }) => {
            assert_eq!(send, send_next(2));
            assert_eq!(message.body, b"abcd");
        }
        other => panic!("{other:?}"),
    }
}

// M2-103 §15.2: without `flowControl` the Responder sends the data with no ACK
// between chunks, so none is sent.
#[test]
fn no_flow_control_means_no_acknowledgement() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    let header = flow_request(FlowControl::Off);
    assert_eq!(
        pending(push(&mut r, KIND, with_header(header, 2, 1, b"ab"), now)),
        None
    );
}

// M2-103 §15.4: a receiver that cannot use a chunk asks for the most recent one
// again, naming the last it received intact.
#[test]
fn a_resend_request_names_the_last_good_chunk() {
    let now = Instant::from_micros(0);
    let mut r = reassembler();
    assert_eq!(r.resend_request(key(1)), None);
    pending(push(&mut r, KIND, chunk(1, 4, 1, b"ab"), now));
    pending(push(&mut r, KIND, chunk(1, 4, 2, b"cd"), now));
    assert_eq!(
        r.resend_request(key(1)),
        Some(Signal::ResendMostRecentChunk {
            request_id: request_id(1),
            last_good: Some(ChunkNumber::new(2).unwrap())
        })
    );
}

// M2-103 §7: the first chunk's header is read; one that is not a header
// ends the message with NAK 0x41, and nothing is buffered.
#[test]
fn a_first_chunk_with_a_bad_header_is_malformed() {
    let mut r = reassembler();
    let bad = Chunk::new(
        request_id(1),
        Some(ChunkNumber::new(2).unwrap()),
        NumberOfThisChunk::Number(ChunkNumber::FIRST),
        b"{oops".to_vec(),
        b"ab".to_vec(),
    )
    .unwrap();
    let e = refused(push(&mut r, KIND, bad, Instant::from_micros(0)));
    assert!(matches!(e.error, ReassemblyError::Header(_)));
    assert_eq!(
        e.send,
        Some(Signal::Malformed {
            request_id: request_id(1)
        })
    );
    assert_eq!(r.buffered(), Buffered::default());
}

#[test]
fn the_stream_and_buffer_limits_are_range_checked_values() {
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};
    check_range_contract(&RangeContract {
        new: MessageLimit::new,
        get: MessageLimit::get,
        valid: &[1, 128],
        invalid: &[0, 129, 255],
    });
    check_range_contract(&RangeContract {
        new: BufferLimit::new,
        get: BufferLimit::get,
        valid: &[1, usize::MAX],
        invalid: &[0],
    });
}

/// M2-103 §15.4: under Flow Control a missing chunk is asked for again, three times, and the
/// message goes on when it comes; without Flow Control the message is dropped.
///
/// Spec: m2-103/15.4#1
#[test]
fn a_gap_under_flow_control_asks_for_the_last_chunk_again() {
    let now = Instant::from_micros(0);
    let started = || {
        let mut reassembly = reassembler();
        let header = flow_request(FlowControl::On);
        pending(push(
            &mut reassembly,
            KIND,
            with_header(header, 4, 1, b"ab"),
            now,
        ));
        reassembly
    };
    let again = Some(Signal::ResendMostRecentChunk {
        request_id: request_id(1),
        last_good: Some(ChunkNumber::FIRST),
    });
    let third = || chunk(1, 4, 3, b"ef");
    let mut reassembly = started();
    for _ in 0..3 {
        assert_eq!(pending(push(&mut reassembly, KIND, third(), now)), again);
    }
    // The missing one comes: the message goes on, and may be asked for afresh.
    pending(push(&mut reassembly, KIND, chunk(1, 4, 2, b"cd"), now));
    let resent = pending(push(&mut reassembly, KIND, chunk(1, 4, 4, b"gh"), now));
    assert!(matches!(resent, Some(Signal::ResendMostRecentChunk { .. })));

    // A fourth gap in a row ends it.
    let mut reassembly = started();
    for _ in 0..3 {
        pending(push(&mut reassembly, KIND, third(), now));
    }
    assert!(push(&mut reassembly, KIND, third(), now).is_err());
    assert_eq!(reassembly.resend_request(key(1)), None);

    let mut reassembly = reassembler();
    pending(push(&mut reassembly, KIND, chunk(1, 4, 1, b"ab"), now));
    assert!(push(&mut reassembly, KIND, chunk(1, 4, 3, b"ef"), now).is_err());
    assert_eq!(reassembly.resend_request(key(1)), None);
}
