use super::*;
use tutti_midi_ci::property_exchange as ci_property_exchange;

fn set_body() -> Vec<u8> {
    (0..=255u8).cycle().take(300).collect()
}

pub(super) fn set(flow: FlowControl) -> Set {
    let mut set = Set::new(name("State"), set_body());
    set.mutual_encoding = Mutual::Mcoded7;
    set.flow_control = flow;
    set
}

// M2-103 §10, M2-101 §8.3: a Set encodes its Property Data, splits it so that each
// chunk fits the peer's receivable size, carries the header in chunk 1 only, and
// sends every chunk at once when no Flow Control was asked.
/// Spec: m2-101/8.9#1, m2-103/10#1, m2-103/10#2, m2-103/11#8
#[test]
fn a_set_sends_every_chunk_at_once_without_flow_control() {
    let (mut i, now) = ready(1);
    let (request, actions) =
        collected(|out| i.send(Inquiry::Set(set(FlowControl::Off)), now, out)).unwrap();
    let sent_chunks = chunks(&actions);
    assert!(sent_chunks.len() > 2);
    for (n, (kind, chunk)) in sent_chunks.iter().enumerate() {
        assert_eq!(*kind, MessageKind::SET_INQUIRY);
        assert_eq!(chunk.request_id(), request);
        assert!(chunk.sysex_len() <= MAX as usize);
        assert_eq!(chunk.header_data().is_empty(), n > 0);
    }
    let message = received(sent_chunks);
    let header::Data::Request(header) = &message.header else {
        panic!("not a request");
    };
    assert_eq!(header.resource, name("State"));
    assert_eq!(header.mutual_encoding, Some(Mutual::Mcoded7));
    assert_eq!(header.flow_control, FlowControl::Off);
    assert_eq!(header.set_scope, Change::Full(()));
    assert_eq!(
        decode_body(
            Mutual::Mcoded7,
            &message.body,
            BodyLimit::new(1 << 12).unwrap()
        )
        .unwrap(),
        set_body()
    );
    // The reply is the whole answer: the status of a Set (§7.4).
    let reply = reply_chunks(request, ok_reply(status::Code::Accepted), b"");
    let actions = deliver(&mut i, with_kind(reply, MessageKind::SET_REPLY), now);
    let (_, result) = one_finished(&actions);
    assert_eq!(success(result).status(), status::Code::Accepted);
}

// M2-103 §10.2: a Partial Set says so in its header.
/// Spec: m2-103/10#4, m2-103/10#5
#[test]
fn a_partial_set_says_so() {
    let (mut i, now) = ready(1);
    let mut call = Set::new(name("State"), br#"{"a":1}"#.to_vec());
    call.scope = Change::Partial(());
    let (_, actions) = collected(|out| i.send(Inquiry::Set(call), now, out)).unwrap();
    let message = received(chunks(&actions));
    let header::Data::Request(header) = message.header else {
        panic!("not a request");
    };
    assert_eq!(header.set_scope, Change::Partial(()));
    assert_eq!(message.body, br#"{"a":1}"#);
}

fn ack_next(request: RequestId, chunk: u16) -> Decoded {
    signal_message(
        ci_property_exchange::Transaction::Set,
        Signal::SendNextChunks {
            request_id: request,
            chunk: ChunkNumber::new(chunk).unwrap(),
        },
    )
}

fn resend_nak(request: RequestId, last_good: Option<u16>) -> Decoded {
    signal_message(
        ci_property_exchange::Transaction::Set,
        Signal::ResendMostRecentChunk {
            request_id: request,
            last_good: last_good.map(|raw| ChunkNumber::new(raw).unwrap()),
        },
    )
}

// M2-103 §15, §15.3: under Flow Control the Sender sends chunk 1, and each next
// chunk after the ACK for the one before; the last needs no ACK, since the reply
// acknowledges the data.
/// Spec: m2-103/15.3#1
#[test]
fn a_set_under_flow_control_sends_a_chunk_per_ack_and_needs_none_for_the_last() {
    let (mut i, now) = ready(1);
    let (request, actions) =
        collected(|out| i.send(Inquiry::Set(set(FlowControl::On)), now, out)).unwrap();
    let first = chunks(&actions);
    assert_eq!(first.len(), 1, "only chunk 1 until it is acknowledged");
    let total = match first[0].1.number_of_chunks() {
        Some(n) => n.get(),
        None => panic!("unknown count"),
    };
    assert!(total >= 3);
    let mut all = first;
    for n in 1..total {
        // An ACK of another chunk, or twice, sends nothing.
        if n > 1 {
            assert!(collected(|out| i.on_message(&ack_next(request, n - 1), now, out)).is_empty());
        }
        let actions = collected(|out| i.on_message(&ack_next(request, n), now, out));
        let next = chunks(&actions);
        assert_eq!(next.len(), 1, "after the ACK of chunk {n}");
        assert_eq!(
            next[0].1.number_of_this_chunk(),
            NumberOfThisChunk::Number(ChunkNumber::new(n + 1).unwrap())
        );
        all.extend(next);
        assert!(collected(|out| i.on_message(&ack_next(request, n), now, out)).is_empty());
    }
    // The ACK of the last chunk, if one comes, asks for nothing more.
    assert!(collected(|out| i.on_message(&ack_next(request, total), now, out)).is_empty());
    let message = received(all);
    assert_eq!(
        decode_body(
            Mutual::Mcoded7,
            &message.body,
            BodyLimit::new(1 << 12).unwrap()
        )
        .unwrap(),
        set_body()
    );
    let reply = reply_chunks(request, ok_reply(status::Code::Ok), b"");
    let actions = deliver(&mut i, with_kind(reply, MessageKind::SET_REPLY), now);
    assert_eq!(success(one_finished(&actions).1).status(), status::Code::Ok);
}

// M2-103 §15.4: a NAK 0x12 asks for the most recent chunk again, and it is the
// same chunk; a chunk is sent again at most three times (§15.5), and then the
// transaction ends with a Terminate NAK from the Initiator (status data 1).
/// Spec: m2-103/15.3#4
#[test]
fn a_resend_nak_sends_the_chunk_again_and_the_fourth_ends_the_transaction() {
    let (mut i, now) = ready(1);
    let (request, _) =
        collected(|out| i.send(Inquiry::Set(set(FlowControl::On)), now, out)).unwrap();
    let actions = collected(|out| i.on_message(&ack_next(request, 1), now, out));
    let second = chunks(&actions);
    assert_eq!(
        second[0].1.number_of_this_chunk(),
        NumberOfThisChunk::Number(ChunkNumber::new(2).unwrap())
    );
    for _ in 0..3 {
        let actions = collected(|out| i.on_message(&resend_nak(request, Some(1)), now, out));
        assert_eq!(chunks(&actions), second, "the most recent chunk, as it was");
    }
    let actions = collected(|out| i.on_message(&resend_nak(request, Some(1)), now, out));
    let [nak] = naks(&actions)[..] else {
        panic!("one NAK, got {actions:?}");
    };
    assert_eq!(
        nak.status,
        nak::Status::TerminatesTransaction(Role::Initiator)
    );
    assert_eq!(nak.original_transaction_sub_id2.get(), 0x36);
    assert_eq!(
        one_finished(&actions).1,
        Err(TransactionError::Terminated(Role::Initiator))
    );
    assert_eq!(i.in_flight(), 0);
}

// An ACK in between gives the chunk after it a fresh count.
#[test]
fn an_ack_resets_the_count_of_resends() {
    let (mut i, now) = ready(1);
    let (request, _) =
        collected(|out| i.send(Inquiry::Set(set(FlowControl::On)), now, out)).unwrap();
    for n in 1..=2 {
        collected(|out| i.on_message(&ack_next(request, n), now, out));
        for _ in 0..3 {
            let actions = collected(|out| i.on_message(&resend_nak(request, Some(n)), now, out));
            assert_eq!(chunks(&actions).len(), 1);
        }
    }
    assert_eq!(i.in_flight(), 1);
}

// M2-103 §15.5: no ACK within 3 seconds of a chunk sends it again, three times;
// then the Sender fails and sends a Terminate NAK.
/// Spec: m2-103/15.5#2, m2-103/15.5#3, m2-103/15.5#5
#[test]
fn a_chunk_with_no_ack_is_sent_again_after_three_seconds_and_given_up_after_three_resends() {
    let (mut i, now) = ready(1);
    let (request, actions) =
        collected(|out| i.send(Inquiry::Set(set(FlowControl::On)), now, out)).unwrap();
    let first = chunks(&actions);
    assert_eq!(i.deadline(), Some(now + 3 * SECOND));
    assert!(
        collected(|out| i.on_timeout(now + 3 * SECOND - Duration::from_micros(1), out)).is_empty()
    );
    let mut at = now;
    for _ in 0..3 {
        at += 3 * SECOND;
        let actions = collected(|out| i.on_timeout(at, out));
        assert_eq!(chunks(&actions), first);
        assert!(finished(&actions).is_empty());
        assert_eq!(i.deadline(), Some(at + 3 * SECOND));
    }
    at += 3 * SECOND;
    let actions = collected(|out| i.on_timeout(at, out));
    let [nak] = naks(&actions)[..] else {
        panic!("one NAK, got {actions:?}");
    };
    assert_eq!(
        nak.status,
        nak::Status::TerminatesTransaction(Role::Initiator)
    );
    assert_eq!(
        one_finished(&actions),
        (request, Err(TransactionError::TimedOut))
    );
}

// M2-103 §12.2.1 holds for the wait on an ACK too.
/// Spec: m2-103/12.2.1#2
#[test]
fn a_timeout_wait_holds_a_chunk_that_waits_for_its_ack() {
    let (mut i, now) = ready(1);
    let (request, _) =
        collected(|out| i.send(Inquiry::Set(set(FlowControl::On)), now, out)).unwrap();
    collected(|out| {
        i.on_message(
            &signal_message(
                ci_property_exchange::Transaction::Set,
                Signal::TimeoutWait {
                    request_id: request,
                    wait: timeout::Wait::new(0x1E).unwrap(),
                    chunk: Some(ChunkNumber::FIRST),
                },
            ),
            now,
            out,
        )
    });
    assert!(collected(|out| i.on_timeout(now + 3 * SECOND, out)).is_empty());
    assert_eq!(
        chunks(&collected(|out| i.on_timeout(now + 6 * SECOND, out))).len(),
        1
    );
}

// M2-103 §12.1.1: after the Responder's Terminate NAK no further chunk of the Set
// goes out, even if an ACK for the one before arrives late.
/// Spec: m2-103/12.1.1#3
#[test]
fn a_set_the_responder_terminates_sends_no_more_chunks() {
    let (mut i, now) = ready(1);
    let (request, actions) =
        collected(|out| i.send(Inquiry::Set(set(FlowControl::On)), now, out)).unwrap();
    assert_eq!(chunks(&actions).len(), 1);
    let terminate = signal_message(
        ci_property_exchange::Transaction::Set,
        Signal::Terminate {
            request_id: request,
            ended_by: Role::Responder,
        },
    );
    let actions = collected(|out| i.on_message(&terminate, now, out));
    assert!(sent(&actions).is_empty());
    let late = collected(|out| i.on_message(&ack_next(request, 1), now, out));
    assert!(chunks(&late).is_empty(), "{late:?}");
    assert_eq!(i.in_flight(), 0);
}
