use super::*;
use tutti_midi_ci::management;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::property_exchange as ci_property_exchange;

// M2-103 §12.2: the time between chunks is under 3 seconds, from each chunk.
/// Spec: m2-103/12.2#2
#[test]
fn the_time_between_chunks_counts_from_each_chunk() {
    let (mut i, now) = ready(1);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let mut reply = ok_reply(status::Code::Ok);
    reply.mutual_encoding = Some(Mutual::Mcoded7);
    let wire = encode_body(Mutual::Mcoded7, &[1u8; 200]).unwrap();
    let chunks = reply_chunks(request, reply, &wire);
    assert!(chunks.len() >= 3);
    let (kind, first) = chunks[0].clone();
    collected(|out| i.on_message(&chunk_from_peer(kind, first), now + 2 * SECOND, out));
    assert_eq!(i.deadline(), Some(now + 5 * SECOND));
    assert!(
        collected(|out| i.on_timeout(now + 5 * SECOND - Duration::from_micros(1), out)).is_empty()
    );
    let actions = collected(|out| i.on_timeout(now + 5 * SECOND, out));
    assert_eq!(one_finished(&actions).1, Err(TransactionError::TimedOut));
    assert_eq!(naks(&actions).len(), 1);
    // The reply's remaining chunks are for nothing now.
    let (kind, second) = chunks[1].clone();
    assert!(
        collected(|out| i.on_message(&chunk_from_peer(kind, second), now + 6 * SECOND, out))
            .is_empty()
    );
}

fn timeout_wait(request: RequestId, tenths: u8) -> Decoded {
    signal_message(
        ci_property_exchange::Transaction::Get,
        Signal::TimeoutWait {
            request_id: request,
            wait: timeout::Wait::new(tenths).unwrap(),
            chunk: None,
        },
    )
}

// M2-103 §12.2.1: ACK 0x10 adds its wait, in tenths of a second, to the time that
// is left; a wait of 0 adds nothing, and each wait counts on from the deadline.
/// Spec: m2-103/12.2.1#2
#[test]
fn a_timeout_wait_adds_its_period_to_the_deadline() {
    let (mut i, now) = ready(1);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    // Example 1 of §12.2.1: 0x3C is 6 seconds, 9 seconds in all.
    assert!(
        collected(|out| i.on_message(&timeout_wait(request, 0x3C), now + SECOND, out)).is_empty()
    );
    assert_eq!(i.deadline(), Some(now + 9 * SECOND));
    assert!(
        collected(|out| i.on_timeout(now + 9 * SECOND - Duration::from_micros(1), out)).is_empty()
    );
    // A second wait adds to it again; 0 adds nothing.
    collected(|out| i.on_message(&timeout_wait(request, 0x1E), now + 8 * SECOND, out));
    assert_eq!(i.deadline(), Some(now + 12 * SECOND));
    collected(|out| i.on_message(&timeout_wait(request, 0), now + 9 * SECOND, out));
    assert_eq!(i.deadline(), Some(now + 12 * SECOND));
    assert_eq!(
        one_finished(&collected(|out| i.on_timeout(now + 12 * SECOND, out))).1,
        Err(TransactionError::TimedOut)
    );
}

// An ACK for a request that is not in flight, or of another transaction, or from
// another device, extends nothing.
#[test]
fn a_timeout_wait_for_nothing_in_flight_extends_nothing() {
    let (mut i, now) = ready(2);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    collected(|out| i.on_message(&timeout_wait(request_id(request.get() ^ 1), 0x7F), now, out));
    let set_wait = signal_message(
        ci_property_exchange::Transaction::Set,
        Signal::TimeoutWait {
            request_id: request,
            wait: timeout::Wait::new(0x7F).unwrap(),
            chunk: None,
        },
    );
    collected(|out| i.on_message(&set_wait, now, out));
    let Decoded::Message(ci_message::Message::Management(management::Message::Ack(
        management::Ack {
            destination, ack, ..
        },
    ))) = timeout_wait(request, 0x7F)
    else {
        unreachable!()
    };
    let other = Decoded::Message(ci_message::Message::Management(management::Message::Ack(
        management::Ack {
            header: Header::new(Muid::new(OTHER).unwrap()),
            destination,
            ack,
        },
    )));
    collected(|out| i.on_message(&other, now, out));
    assert_eq!(i.deadline(), Some(now + 3 * SECOND));
}

// The wait also holds a reply that has begun: the chunk after a late one is on time.
#[test]
fn a_timeout_wait_holds_a_reply_that_has_begun() {
    let (mut i, now) = ready(1);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let mut reply = ok_reply(status::Code::Ok);
    reply.mutual_encoding = Some(Mutual::Mcoded7);
    let wire = encode_body(Mutual::Mcoded7, &[1u8; 200]).unwrap();
    let chunks = reply_chunks(request, reply, &wire);
    let (kind, first) = chunks[0].clone();
    collected(|out| i.on_message(&chunk_from_peer(kind, first), now, out));
    collected(|out| i.on_message(&timeout_wait(request, 0x3C), now + SECOND, out));
    assert_eq!(i.deadline(), Some(now + 9 * SECOND));
    assert!(collected(|out| i.on_timeout(now + 8 * SECOND, out)).is_empty());
    let last = deliver(&mut i, chunks[1..].to_vec(), now + 8 * SECOND);
    assert!(success(one_finished(&last).1).body.len() == 200);
}

// M2-103 §12.1.1: a NAK with Terminate and status data 0 from the Responder ends
// the request, and both sides consider it concluded.
/// Spec: m2-103/12.1.1#2, m2-103/12.1.1#4
#[test]
fn a_terminate_nak_ends_the_request() {
    let (mut i, now) = ready(1);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let terminate = signal_message(
        ci_property_exchange::Transaction::Get,
        Signal::Terminate {
            request_id: request,
            ended_by: Role::Responder,
        },
    );
    let actions = collected(|out| i.on_message(&terminate, now, out));
    assert_eq!(
        one_finished(&actions),
        (request, Err(TransactionError::Terminated(Role::Responder)))
    );
    assert!(sent(&actions).is_empty());
    assert_eq!(i.in_flight(), 0);
    assert_eq!(i.deadline(), None);
}

// M2-101 Table 16: a NAK of out of sequence, malformed or timeout ends the request
// and says which.
#[test]
fn the_other_chunk_naks_end_the_request_with_their_signal() {
    for signal in [
        Signal::OutOfSequence {
            request_id: request_id(0),
        },
        Signal::Malformed {
            request_id: request_id(0),
        },
        Signal::TimeoutHasOccurred {
            request_id: request_id(0),
        },
    ] {
        let (mut i, now) = ready(1);
        let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
        assert_eq!(request, request_id(0));
        let actions = collected(|out| {
            i.on_message(
                &signal_message(ci_property_exchange::Transaction::Get, signal),
                now,
                out,
            )
        });
        assert_eq!(
            one_finished(&actions).1,
            Err(TransactionError::Refused(signal))
        );
    }
}
