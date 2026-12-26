use super::*;

// M2-103 §5.3: a Request ID is 0 to 127, no more requests are made at once than the
// peer's count, and an ID is free when its transaction is complete.
/// Spec: m2-101/8.4#4, m2-103/5.3#4, m2-103/5.3#8, m2-103/5.3#9, m2-101/8.4#1
#[test]
fn requests_use_distinct_ids_up_to_the_peers_count_and_ids_come_free() {
    let (mut i, now) = ready(2);
    let (a, _) = collected(|out| i.send(get("A"), now, out)).unwrap();
    let (b, _) = collected(|out| i.send(get("B"), now, out)).unwrap();
    assert_ne!(a, b);
    let refused = collected(|out| i.send(get("C"), now, out));
    assert_eq!(
        refused,
        Err(Error::TooManyRequests {
            limit: SimultaneousRequests::new(2).unwrap()
        })
    );
    assert_eq!(i.in_flight(), 2);
    // A reply to `a` ends it: another can be made, under an ID not in use.
    let actions = deliver(
        &mut i,
        reply_chunks(a, ok_reply(status::Code::Ok), b""),
        now,
    );
    assert_eq!(finished(&actions).len(), 1);
    let (c, _) = collected(|out| i.send(get("C"), now, out)).unwrap();
    assert_ne!(c, b);
    assert!(collected(|out| i.send(get("D"), now, out)).is_err());
}

// §5.3: the reply that answers a request ends it for that ID only; a timeout frees
// the ID too ("Requests that don't receive a response will time out and the Request ID
// can be reused").
/// Spec: m2-103/5.3#9
#[test]
fn a_timeout_frees_the_id_of_a_full_pool() {
    let (mut i, now) = ready(2);
    collected(|out| i.send(get("A"), now, out)).unwrap();
    collected(|out| i.send(get("B"), now + SECOND, out)).unwrap();
    assert!(collected(|out| i.send(get("C"), now + SECOND, out)).is_err());
    let actions = collected(|out| i.on_timeout(now + 3 * SECOND, out));
    assert_eq!(finished(&actions).len(), 1, "only the first is due");
    assert!(collected(|out| i.send(get("C"), now + 3 * SECOND, out)).is_ok());
}

// A request that cannot be built takes no ID, whether the Property Data does not
// encode or the Subscription is not kept.
#[test]
fn a_request_that_cannot_be_made_takes_no_id() {
    let (mut i, now) = ready(1);
    let mut call = Set::new(name("State"), vec![0xFF]);
    call.mutual_encoding = Mutual::Ascii;
    assert_eq!(
        collected(|out| i.send(Inquiry::Set(call), now, out)),
        Err(Error::Body(BodyError::NotAscii { offset: 0 }))
    );
    let unknown = SubscribeId::new("nope").unwrap();
    assert_eq!(
        collected(|out| i.send(Inquiry::Unsubscribe(unknown.clone()), now, out)),
        Err(Error::UnknownSubscription(unknown))
    );
    assert_eq!(i.in_flight(), 0);
    assert!(collected(|out| i.send(get("State"), now, out)).is_ok());
}

// M2-101 §8.3: a message that the peer cannot receive is refused when it is made.
#[test]
fn a_header_the_peer_cannot_receive_is_refused() {
    let (mut i, now) = ready(1);
    let mut call = Get::new(name("State"));
    call.res_id = Some(ResourceId::new(&"a".repeat(36)).unwrap());
    call.mutual_encoding = Mutual::ZlibMcoded7;
    call.flow_control = FlowControl::On;
    call.page = Some(header::Page {
        offset: u32::MAX,
        limit: std::num::NonZeroU32::new(u32::MAX).unwrap(),
    });
    assert!(matches!(
        collected(|out| i.send(Inquiry::Get(call), now, out)),
        Err(Error::Split(SplitError::Header(_)))
    ));
    assert_eq!(i.in_flight(), 0);
}
