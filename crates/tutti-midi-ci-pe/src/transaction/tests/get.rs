use super::*;

// M2-101 Table 33 and M2-103 §15.2 Table 95: a Get is one chunk of Header Data and
// no Property Data, numbered 1 of 1 (M2-101 §8.3.2), to the Function Block.
/// Spec: m2-101/8.3.2#1, m2-101/8.3.2#2, m2-101/8.7#1, m2-103/15#3
#[test]
fn a_get_is_one_header_only_chunk() {
    let (mut i, now) = ready(2);
    let mut get = Get::new(name("State"));
    get.res_id = Some(ResourceId::new("buffer").unwrap());
    get.mutual_encoding = Mutual::Mcoded7;
    get.flow_control = FlowControl::On;
    let (request, actions) = collected(|out| i.send(Inquiry::Get(get), now, out)).unwrap();
    let [message] = sent(&actions)[..] else {
        panic!("one message");
    };
    let text =
        br#"{"resource":"State","resId":"buffer","mutualEncoding":"Mcoded7","flowControl":true}"#;
    let mut expected = vec![
        0x7E,
        0x7F,
        0x0D,
        0x34,
        0x02, // preamble, Get Property Data, version 2
        0x01,
        0,
        0,
        0x08, // our MUID
        0x02,
        0,
        0,
        0x10, // the peer's MUID
        request.get(),
        u8::try_from(text.len()).unwrap(),
        0,
    ];
    expected.extend(text);
    expected.extend([1, 0, 1, 0, 0, 0]);
    assert_eq!(message.encode().as_bytes().to_vec(), expected);
}

// M2-103 §9, §6.2: the reply is reassembled whatever its chunks, its Property
// Data decoded by the encoding the reply names, and the status, header and body
// delivered together.
/// Spec: m2-104/1.6.1#3, m2-116/1.4.1#2, m2-103/6.1.6#4
#[test]
fn a_get_reply_of_many_chunks_is_decoded_by_its_mutual_encoding() {
    let (mut i, now) = ready(2);
    let mut call = Get::new(name("State"));
    call.mutual_encoding = Mutual::Mcoded7;
    let (request, _) = collected(|out| i.send(Inquiry::Get(call), now, out)).unwrap();
    let body: Vec<u8> = (0..=255).cycle().take(300).collect();
    let mut reply = ok_reply(status::Code::Ok);
    reply.mutual_encoding = Some(Mutual::Mcoded7);
    reply.cache_time = Some(CacheTime::from_secs(30));
    let wire = encode_body(Mutual::Mcoded7, &body).unwrap();
    let chunks = reply_chunks(request, reply.clone(), &wire);
    assert!(chunks.len() > 2);
    let early = &chunks[..chunks.len() - 1];
    for (kind, chunk) in early {
        let actions =
            collected(|out| i.on_message(&chunk_from_peer(*kind, chunk.clone()), now, out));
        assert!(actions.is_empty(), "no Flow Control was asked: {actions:?}");
    }
    let actions = deliver(&mut i, chunks[chunks.len() - 1..].to_vec(), now);
    let (finished_id, result) = one_finished(&actions);
    assert_eq!(finished_id, request);
    let response = success(result);
    assert_eq!(response.status(), status::Code::Ok);
    assert_eq!(response.header, reply);
    assert_eq!(response.body, body);
}

// M2-103 §6.1.6: Property Data is JSON in ASCII by default, so a reply that names
// no encoding is ASCII; zlib+Mcoded7 inflates.
/// Spec: m2-103/6#1
#[test]
fn a_reply_without_an_encoding_is_ascii_and_a_zlib_reply_inflates() {
    let (mut i, now) = ready(2);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let chunks = reply_chunks(request, ok_reply(status::Code::Ok), br#"{"a":1}"#);
    let result = one_finished(&deliver(&mut i, chunks, now)).1;
    assert_eq!(success(result).body, br#"{"a":1}"#);

    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let body = vec![b'x'; 2000];
    let mut reply = ok_reply(status::Code::Ok);
    reply.mutual_encoding = Some(Mutual::ZlibMcoded7);
    let wire = encode_body(Mutual::ZlibMcoded7, &body).unwrap();
    let result = one_finished(&deliver(&mut i, reply_chunks(request, reply, &wire), now)).1;
    assert_eq!(success(result).body, body);
}

// A body that does not decode in the encoding named is a reply that cannot be used.
#[test]
fn a_body_that_does_not_decode_is_unreadable() {
    let (mut i, now) = ready(2);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let mut reply = ok_reply(status::Code::Ok);
    reply.mutual_encoding = Some(Mutual::ZlibMcoded7);
    let result = one_finished(&deliver(
        &mut i,
        reply_chunks(request, reply, b"not zlib"),
        now,
    ))
    .1;
    assert!(matches!(
        result,
        Err(TransactionError::Unreadable(ReplyError::Body(_)))
    ));
}

/// Spec: m2-103/5.3#6, m2-103/5.3#7, m2-103/7.4#4, m2-103/7.4#6, m2-103/7.4.1#2
// M2-103 §7.4.1 Table 15: 200-299 do not retry, 300-399 should, 400-499 fail, 500
// is a major error. Each ends the request with its status; none is resent.
#[test]
fn every_status_ends_the_request_with_its_status_and_nothing_is_retried() {
    for (status, class) in [
        (status::Code::Ok, 'S'),
        (status::Code::Accepted, 'S'),
        (status::Code::ResourceCurrentlyUnavailable, 'R'),
        (status::Code::BadData, 'R'),
        (status::Code::TooManyRequests, 'R'),
        (status::Code::BadRequest, 'F'),
        (status::Code::ResourceNotFound, 'F'),
        (status::Code::PayloadTooLarge, 'F'),
        (status::Code::InternalDeviceError, 'F'),
    ] {
        let (mut i, now) = ready(2);
        let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
        let mut reply = ok_reply(status);
        reply.message = header::Message::new("why");
        let actions = deliver(&mut i, reply_chunks(request, reply.clone(), b""), now);
        assert_eq!(sent(&actions).len(), 0, "{status:?} is not retried");
        let result = one_finished(&actions).1;
        let response = match (class, result) {
            ('S', Ok(r)) => r,
            ('R', Err(TransactionError::Retry(r))) | ('F', Err(TransactionError::Failed(r))) => *r,
            (class, other) => panic!("{status:?} is {class}, got {other:?}"),
        };
        assert_eq!(response.status(), status);
        assert_eq!(response.header, reply);
        assert_eq!(i.in_flight(), 0);
    }
}

// M2-103 §7.4.1: a Reply carries only the codes of Table 15; a Notify status in
// one is not a reply.
#[test]
fn a_notify_status_is_not_a_reply_status() {
    let (mut i, now) = ready(2);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let result = one_finished(&deliver(
        &mut i,
        reply_chunks(request, ok_reply(status::Code::TimeoutHasOccurred), b""),
        now,
    ))
    .1;
    assert_eq!(
        result,
        Err(TransactionError::Unreadable(ReplyError::NotAReplyStatus(
            status::Code::TimeoutHasOccurred
        )))
    );
}

// M2-103 §15, §15.2: under Flow Control each chunk of the reply is acknowledged
// with ACK 0x11 naming the chunk (Table 94), and the last too for a Get.
/// Spec: m2-103/15.2#1, m2-104/1.6.1#6, m2-116/1.4.1#5
#[test]
fn a_get_under_flow_control_acknowledges_every_chunk_including_the_last() {
    let (mut i, now) = ready(2);
    let mut call = Get::new(name("State"));
    call.mutual_encoding = Mutual::Mcoded7;
    call.flow_control = FlowControl::On;
    let (request, _) = collected(|out| i.send(Inquiry::Get(call), now, out)).unwrap();
    let mut reply = ok_reply(status::Code::Ok);
    reply.mutual_encoding = Some(Mutual::Mcoded7);
    let wire = encode_body(Mutual::Mcoded7, &[7u8; 200]).unwrap();
    let chunks = reply_chunks(request, reply, &wire);
    let count = chunks.len();
    assert!(count >= 3);
    for (n, (kind, chunk)) in chunks.into_iter().enumerate() {
        let actions = collected(|out| i.on_message(&chunk_from_peer(kind, chunk), now, out));
        let [ack] = acks(&actions)[..] else {
            panic!("chunk {}: one ACK, got {actions:?}", n + 1);
        };
        assert_eq!(ack.original_transaction_sub_id2.get(), 0x34);
        assert_eq!(ack.status.code().get(), 0x11);
        assert_eq!(
            detail_bytes(&ack.details),
            [request.get(), (n + 1) as u8, 0, 0, 0]
        );
        assert_eq!(finished(&actions).len(), usize::from(n + 1 == count));
    }
}

// M2-103 §12.2: the time to a reply is under 3 seconds: the request is over at its
// deadline, a message arriving at that instant is late, and the NAK 0x42 says so
// (§12.2.3); the Request ID is free again.
/// Spec: m2-103/12.2.3#2, m2-103/12.2.3#1, m2-103/12.2.4#1
#[test]
fn a_request_times_out_at_three_seconds_and_its_id_is_free() {
    let (mut i, now) = ready(1);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    assert_eq!(i.deadline(), Some(now + 3 * SECOND));
    assert!(
        collected(|out| i.on_timeout(now + 3 * SECOND - Duration::from_micros(1), out)).is_empty()
    );
    let actions = collected(|out| i.on_timeout(now + 3 * SECOND, out));
    let [nak] = naks(&actions)[..] else {
        panic!("one NAK");
    };
    assert_eq!(nak.original_transaction_sub_id2.get(), 0x34);
    assert_eq!(nak.status, nak::Status::Timeout);
    assert!(
        chunks(&actions).is_empty(),
        "no Notify message: {actions:?}"
    );
    assert_eq!(detail_bytes(&nak.details)[0], request.get());
    assert_eq!(
        one_finished(&actions),
        (request, Err(TransactionError::TimedOut))
    );
    assert_eq!(i.in_flight(), 0);
    assert_eq!(i.deadline(), None);
    // The Transaction is concluded: a reply that comes after it is for nothing, and
    // draws no answer.
    let late = reply_chunks(request, ok_reply(status::Code::Ok), b"{}");
    assert!(deliver(&mut i, late, now + 3 * SECOND).is_empty());
    // The one request the peer takes can be made again.
    assert!(collected(|out| i.send(get("State"), now + 3 * SECOND, out)).is_ok());
}

// M2-103 §12.1.2: an Initiator that terminates a Get sends the Terminate NAK and
// concludes the Transaction without waiting for a reply: the chunks that follow are
// for nothing and draw no answer.
/// Spec: m2-103/12.1.2#4, m2-103/12.1.2#1, m2-103/12.1.3#1
#[test]
fn a_get_the_initiator_terminates_is_concluded_without_a_reply() {
    let (mut i, now) = ready(1);
    let mut get = Get::new(name("State"));
    get.body_limit = Some(BodyLimit::new(20).unwrap());
    let (request, _) = collected(|out| i.send(Inquiry::Get(get), now, out)).unwrap();
    let chunks = reply_chunks(request, ok_reply(status::Code::Ok), &[b'1'; 300]);
    assert!(chunks.len() >= 3, "{} chunks", chunks.len());
    let mut at = 0;
    let ended = loop {
        let (kind, chunk) = chunks[at].clone();
        let actions = collected(|out| i.on_message(&chunk_from_peer(kind, chunk), now, out));
        at += 1;
        if !finished(&actions).is_empty() {
            break actions;
        }
        assert!(at < chunks.len(), "the limit never ended the request");
    };
    let [nak] = naks(&ended)[..] else {
        panic!("one NAK, got {ended:?}");
    };
    assert_eq!(
        nak.status,
        nak::Status::TerminatesTransaction(Role::Initiator)
    );
    assert!(
        super::chunks(&ended).is_empty(),
        "no Notify message: {ended:?}"
    );
    assert!(matches!(
        one_finished(&ended).1,
        Err(TransactionError::TooLarge(_))
    ));
    assert_eq!(i.in_flight(), 0);
    assert_eq!(i.deadline(), None);
    for (kind, chunk) in chunks[at..].iter().cloned() {
        let after = collected(|out| i.on_message(&chunk_from_peer(kind, chunk), now, out));
        assert!(after.is_empty(), "{after:?}");
    }
}
