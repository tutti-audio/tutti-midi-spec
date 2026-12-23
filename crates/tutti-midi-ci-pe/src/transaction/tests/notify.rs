use super::set::set;
use super::subscriptions::{subscribed, update, update_chunks};
use super::*;
use tutti_midi_ci::Action;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::property_exchange;

// An ACK or reply from another device, and a message addressed to another, change
// nothing.
#[test]
fn messages_from_another_device_or_to_another_are_not_this_peers() {
    let (mut i, now) = ready(1);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let (kind, chunk) = reply_chunks(request, ok_reply(status::Code::Ok), b"").remove(0);
    for (source, destination) in [(OTHER, OURS), (PEER, OTHER)] {
        let message = Decoded::Message(ci_message::Message::PropertyExchange(
            property_exchange::Message::from_kind(
                kind,
                Header::new(Muid::new(source).unwrap()),
                Muid::new(destination).unwrap(),
                chunk.clone(),
            ),
        ));
        assert!(collected(|out| i.on_message(&message, now, out)).is_empty());
    }
    assert_eq!(i.in_flight(), 1);
    // A reply to an ID nothing waits on is ignored too.
    let (kind, stray) = reply_chunks(request_id(100), ok_reply(status::Code::Ok), b"").remove(0);
    assert!(collected(|out| i.on_message(&chunk_from_peer(kind, stray), now, out)).is_empty());
    assert_eq!(i.in_flight(), 1);
}

// M2-101 §8.2: the Device ID of every Property Exchange message is the Function
// Block, and a message is sent from our MUID to the peer's.
/// Spec: m2-101/8.2#1
#[test]
fn every_message_is_addressed_to_the_function_block_from_us_to_the_peer() {
    let (mut i, now) = ready(2);
    let (_, actions) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let (_, more) = collected(|out| i.send(Inquiry::Set(set(FlowControl::Off)), now, out)).unwrap();
    for message in sent(&actions).into_iter().chain(sent(&more)) {
        assert_eq!(
            message.header().device_id,
            tutti_midi_ci::header::DeviceId::FunctionBlock
        );
        assert_eq!(message.header().source, Muid::new(OURS).unwrap());
        assert_eq!(
            message.destination(),
            tutti_midi_ci::header::Destination::Muid(Muid::new(PEER).unwrap())
        );
    }
}

fn notify(request: RequestId, status: status::Code) -> Decoded {
    notify_from_peer(crate::status::notify(request, status))
}

// M2-103 §12.1.3: a receiver terminates the request a Notify with status 144
// names, whatever the transaction, and no NAK answers it.
/// Spec: m2-103/12.1.3#3, m2-103/12.1.3#2, m2-101/8.13#2
#[test]
fn a_notify_terminate_ends_a_get_and_a_set_by_request_id() {
    let (mut i, now) = ready(2);
    let (get_id, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let (set_id, _) =
        collected(|out| i.send(Inquiry::Set(set(FlowControl::Off)), now, out)).unwrap();
    let actions =
        collected(|out| i.on_message(&notify(set_id, status::Code::TerminateInquiry), now, out));
    assert_eq!(
        one_finished(&actions),
        (set_id, Err(TransactionError::Terminated(Role::Responder)))
    );
    assert!(sent(&actions).is_empty());
    let actions =
        collected(|out| i.on_message(&notify(get_id, status::Code::TerminateInquiry), now, out));
    assert_eq!(
        one_finished(&actions),
        (get_id, Err(TransactionError::Terminated(Role::Responder)))
    );
    assert_eq!(i.in_flight(), 0);
    // Both IDs are free again.
    assert!(collected(|out| i.send(get("State"), now, out)).is_ok());
}

// M2-103 §12.2.4: status 408 is handled as the NAK for a timeout: the request
// ends with that signal, and nothing is sent back.
/// Spec: m2-103/12.2.4#2
#[test]
fn a_notify_timed_out_ends_the_request_as_a_timeout_nak() {
    let (mut i, now) = ready(1);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let actions =
        collected(|out| i.on_message(&notify(request, status::Code::TimeoutHasOccurred), now, out));
    assert_eq!(
        one_finished(&actions),
        (
            request,
            Err(TransactionError::Refused(Signal::TimeoutHasOccurred {
                request_id: request
            }))
        )
    );
    assert!(sent(&actions).is_empty());
    assert_eq!(i.in_flight(), 0);
}

// M2-103 §12.2.2: status 100 is handled as the Timeout Wait ACK. A Notify names no
// period, so the request is kept one more timeout, and a reply that has begun is
// kept with it.
/// Spec: m2-103/12.2.2#2
#[test]
fn a_notify_timeout_wait_holds_the_request_and_a_reply_that_has_begun() {
    let (mut i, now) = ready(1);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    assert!(
        collected(|out| i.on_message(
            &notify(request, status::Code::TimeoutWait),
            now + SECOND,
            out
        ))
        .is_empty()
    );
    assert_eq!(i.deadline(), Some(now + 6 * SECOND));
    assert!(
        collected(|out| i.on_timeout(now + 6 * SECOND - Duration::from_micros(1), out)).is_empty()
    );

    let mut reply = ok_reply(status::Code::Ok);
    reply.mutual_encoding = Some(Mutual::Mcoded7);
    let wire = encode_body(Mutual::Mcoded7, &[1u8; 200]).unwrap();
    let chunks = reply_chunks(request, reply, &wire);
    let (kind, first) = chunks[0].clone();
    collected(|out| i.on_message(&chunk_from_peer(kind, first), now + 5 * SECOND, out));
    collected(|out| {
        i.on_message(
            &notify(request, status::Code::TimeoutWait),
            now + 6 * SECOND,
            out,
        )
    });
    assert_eq!(i.deadline(), Some(now + 11 * SECOND));
    let last = deliver(&mut i, chunks[1..].to_vec(), now + 10 * SECOND);
    assert_eq!(success(one_finished(&last).1).body.len(), 200);
}

// A Notify of another Request ID, from another device, to another device or with
// a status other than the three of §12 changes nothing.
#[test]
fn a_notify_that_is_not_for_a_request_in_flight_changes_nothing() {
    let (mut i, now) = ready(2);
    let (request, _) = collected(|out| i.send(get("State"), now, out)).unwrap();
    let other = request_id(request.get() ^ 1);
    for status in [
        status::Code::TerminateInquiry,
        status::Code::TimeoutHasOccurred,
        status::Code::TimeoutWait,
    ] {
        assert!(collected(|out| i.on_message(&notify(other, status), now, out)).is_empty());
    }
    for status in [status::Code::Ok, status::Code::InternalDeviceError] {
        assert!(collected(|out| i.on_message(&notify(request, status), now, out)).is_empty());
    }
    let chunk = crate::status::notify(request, status::Code::TerminateInquiry);
    for (source, destination) in [(OTHER, OURS), (PEER, OTHER)] {
        let message = Decoded::Message(ci_message::Message::PropertyExchange(
            property_exchange::Message::Notify(property_exchange::Notify {
                header: Header::new(Muid::new(source).unwrap()),
                destination: Muid::new(destination).unwrap(),
                chunk: chunk.clone(),
            }),
        ));
        assert!(collected(|out| i.on_message(&message, now, out)).is_empty());
    }
    assert_eq!(i.in_flight(), 1);
    assert_eq!(i.deadline(), Some(now + 3 * SECOND));
}

// M2-103 §12.1.3: all inquiries of the Request ID cease, so a Subscription message
// the peer was sending in chunks is dropped by a Notify Terminate and its later
// chunks start nothing.
/// Spec: m2-103/12.1.3#3
#[test]
fn a_notify_terminate_drops_a_subscription_message_the_peer_was_sending() {
    let (mut i, now) = ready(2);
    subscribed(&mut i, now, "ChannelList", "sub1");
    let wire = encode_body(Mutual::Mcoded7, &[b'a'; 400]).unwrap();
    let chunks = update_chunks(
        40,
        update(Change::Full(()), "sub1", Some(Mutual::Mcoded7)),
        &wire,
    );
    assert!(chunks.len() >= 3);
    assert!(deliver(&mut i, chunks[..1].to_vec(), now).is_empty());
    assert!(
        collected(|out| i.on_message(
            &notify(request_id(40), status::Code::TerminateInquiry),
            now,
            out
        ))
        .is_empty()
    );
    // The rest of the message continues nothing: no update is handed out, and
    // the stray chunk is refused as out of sequence.
    let mut told = Vec::new();
    for (kind, chunk) in chunks[1..].iter().cloned() {
        told.extend(collected(|out| {
            i.on_message(&chunk_from_peer(kind, chunk), now, out)
        }));
    }
    assert!(
        !told
            .iter()
            .any(|a| matches!(a, Action::Event(Event::Subscription(_)))),
        "{told:?}"
    );
    assert!(
        naks(&told)
            .iter()
            .all(|nak| nak.status == nak::Status::ChunksOutOfSequence),
        "{told:?}"
    );
}
