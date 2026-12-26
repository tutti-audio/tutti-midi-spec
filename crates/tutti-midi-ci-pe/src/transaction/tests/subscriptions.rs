use super::*;
use tutti_midi_ci::Action;

fn subscribe_reply(request: RequestId, id_text: &str) -> Vec<(MessageKind, Chunk)> {
    let mut reply = ok_reply(status::Code::Ok);
    reply.subscribe_id = SubscribeId::new(id_text);
    with_kind(
        reply_chunks(request, reply, b""),
        MessageKind::SUBSCRIPTION_REPLY,
    )
}

pub(super) fn subscribed(i: &mut Initiator, now: Instant, resource: &str, sub: &str) {
    let (request, _) =
        collected(|out| i.send(Inquiry::Subscribe(Get::new(name(resource))), now, out)).unwrap();
    deliver(i, subscribe_reply(request, sub), now);
}

/// A Subscription message of the Responder, its header as given.
pub(super) fn update_chunks(
    request: u8,
    header: header::Subscription,
    wire: &[u8],
) -> Vec<(MessageKind, Chunk)> {
    split_message(
        request_id(request),
        &header::Data::Subscription(header),
        wire,
        ReceivableMaximumSysExMessageSize::new(MAX).unwrap(),
    )
    .unwrap()
    .into_iter()
    .map(|c| (MessageKind::SUBSCRIPTION_INQUIRY, c))
    .collect()
}

pub(super) fn notify(sub: &str) -> header::Subscription {
    header::Subscription::Notify {
        subscribe_id: SubscribeId::new(sub).unwrap(),
        extra: Extra::default(),
    }
}

pub(super) fn update(change: Change, sub: &str, encoding: Option<Mutual>) -> header::Subscription {
    let update = header::Update {
        subscribe_id: SubscribeId::new(sub).unwrap(),
        mutual_encoding: encoding,
        media_type: None,
        extra: Extra::default(),
    };
    match change {
        Change::Full(()) => header::Subscription::Full(update),
        Change::Partial(()) => header::Subscription::Partial(update),
    }
}

fn reply_status(actions: &[Action<Event>]) -> (RequestId, header::Reply) {
    let chunks: Vec<_> = chunks(actions)
        .into_iter()
        .filter(|(kind, _)| *kind == MessageKind::SUBSCRIPTION_REPLY)
        .collect();
    let [(_, chunk)] = &chunks[..] else {
        panic!("one reply to the subscription message, got {actions:?}");
    };
    match header::Data::try_from(chunk.header_data()).unwrap() {
        header::Data::Reply(reply) => (chunk.request_id(), reply),
        other => panic!("not a reply: {other:?}"),
    }
}

// M2-103 §11.1: Start is the header of a Get with the command `start` first; the
// Responder assigns the Subscription Id in its reply, and the Initiator keeps a
// table of it to the Resource.
/// Spec: m2-103/11#4, m2-103/11.1#4, m2-101/8.11#1
#[test]
fn start_subscription_is_a_get_shaped_header_and_the_reply_names_the_id() {
    let (mut i, now) = ready(2);
    let (request, actions) =
        collected(|out| i.send(Inquiry::Subscribe(Get::new(name("ChannelList"))), now, out))
            .unwrap();
    let [(kind, chunk)] = &chunks(&actions)[..] else {
        panic!("one chunk");
    };
    assert_eq!(*kind, MessageKind::SUBSCRIPTION_INQUIRY);
    assert_eq!(
        chunk.header_data(),
        br#"{"command":"start","resource":"ChannelList"}"#
    );
    assert_eq!(i.subscriptions().count(), 0);
    let actions = deliver(&mut i, subscribe_reply(request, "sub1"), now);
    let (finished_id, result) = one_finished(&actions);
    assert_eq!(finished_id, request);
    assert_eq!(
        success(result).header.subscribe_id,
        SubscribeId::new("sub1")
    );
    let table: Vec<_> = i.subscriptions().collect();
    assert_eq!(table.len(), 1);
    assert_eq!(table[0].0, &SubscribeId::new("sub1").unwrap());
    assert_eq!(table[0].1.resource, name("ChannelList"));
}

// §11.1: a reply that starts a Subscription without an id leaves none in the table;
// a failure status leaves none either.
#[test]
fn a_start_that_gives_no_id_or_fails_holds_no_subscription() {
    let (mut i, now) = ready(2);
    let (request, _) =
        collected(|out| i.send(Inquiry::Subscribe(Get::new(name("X"))), now, out)).unwrap();
    let no_id = with_kind(
        reply_chunks(request, ok_reply(status::Code::Ok), b""),
        MessageKind::SUBSCRIPTION_REPLY,
    );
    let result = one_finished(&deliver(&mut i, no_id, now)).1;
    assert_eq!(
        result,
        Err(TransactionError::Unreadable(ReplyError::NoSubscribeId))
    );
    let (request, _) =
        collected(|out| i.send(Inquiry::Subscribe(Get::new(name("X"))), now, out)).unwrap();
    let refused = with_kind(
        reply_chunks(request, ok_reply(status::Code::ResourceNotFound), b""),
        MessageKind::SUBSCRIPTION_REPLY,
    );
    let result = one_finished(&deliver(&mut i, refused, now)).1;
    assert!(matches!(result, Err(TransactionError::Failed(_))));
    assert_eq!(i.subscriptions().count(), 0);
}

// M2-103 §11.1, §11.2: the Responder's `full` and `partial` updates carry Property
// Data in the encoding they name; each is answered with a Reply to Subscription of
// the same Request ID and status 200, and handed out against its Resource.
/// Spec: m2-101/8.12#1, m2-103/11#10, m2-103/11.2#1, m2-103/11.1#3
#[test]
fn a_full_and_a_partial_update_are_answered_and_handed_out() {
    let (mut i, now) = ready(2);
    subscribed(&mut i, now, "ChannelList", "sub1");
    for (command, request) in [(Change::Full(()), 40u8), (Change::Partial(()), 41)] {
        let wire = encode_body(Mutual::Mcoded7, br#"[{"title":"x"}]"#).unwrap();
        let chunks = update_chunks(
            request,
            update(command, "sub1", Some(Mutual::Mcoded7)),
            &wire,
        );
        let actions = deliver(&mut i, chunks, now);
        let (answered, reply) = reply_status(&actions);
        assert_eq!(answered, request_id(request));
        assert_eq!(reply.status, status::Code::Ok);
        let notes: Vec<_> = actions
            .iter()
            .filter_map(|a| match a {
                Action::Event(Event::Subscription(n)) => Some(n.clone()),
                _ => None,
            })
            .collect();
        let body = br#"[{"title":"x"}]"#.to_vec();
        let subscribe_id = SubscribeId::new("sub1").unwrap();
        let resource = name("ChannelList");
        let data = Ok(body);
        let media_type = None;
        let want = match command {
            Change::Full(()) => Subscription::Full {
                subscribe_id,
                resource,
                data,
                media_type,
            },
            Change::Partial(()) => Subscription::Partial {
                subscribe_id,
                resource,
                data,
                media_type,
            },
        };
        assert_eq!(notes, [want]);
    }
}

// §11.1: `notify` has no Property Data; it asks the Initiator to Get.
#[test]
fn a_notify_update_has_no_body() {
    let (mut i, now) = ready(2);
    subscribed(&mut i, now, "ChannelList", "sub1");
    let chunks = update_chunks(5, notify("sub1"), b"");
    let actions = deliver(&mut i, chunks, now);
    assert_eq!(reply_status(&actions).1.status, status::Code::Ok);
    assert!(
        actions.contains(&Action::Event(Event::Subscription(Subscription::Notify {
            subscribe_id: SubscribeId::new("sub1").unwrap(),
            resource: name("ChannelList"),
        })))
    );
}

// §11.2: an update the Initiator cannot read is still answered with success, and the
// Initiator Gets the Resource to stay in step: the change says so.
#[test]
fn an_unreadable_update_is_answered_with_success_and_flagged() {
    let (mut i, now) = ready(2);
    subscribed(&mut i, now, "ChannelList", "sub1");
    let chunks = update_chunks(
        6,
        update(Change::Full(()), "sub1", Some(Mutual::ZlibMcoded7)),
        b"junk",
    );
    let actions = deliver(&mut i, chunks, now);
    assert_eq!(reply_status(&actions).1.status, status::Code::Ok);
    assert!(actions.iter().any(|a| matches!(
        a,
        Action::Event(Event::Subscription(Subscription::Full { data: Err(_), .. }))
    )));
}

// §11.2: every Subscription message is answered; one for a Subscription the table
// lacks is answered with a failure status and handed out to nobody.
#[test]
fn an_update_for_an_unknown_subscription_is_refused() {
    let (mut i, now) = ready(2);
    let chunks = update_chunks(9, update(Change::Full(()), "ghost", None), b"1");
    let actions = deliver(&mut i, chunks, now);
    let (answered, reply) = reply_status(&actions);
    assert_eq!(answered, request_id(9));
    assert_eq!(reply.status, status::Code::BadRequest);
    assert!(
        !actions
            .iter()
            .any(|a| matches!(a, Action::Event(Event::Subscription(_))))
    );
}

/// Spec: m2-101/8.11#2, m2-103/11.1#1, m2-103/11.4#1
// §11.5, §11.1: the Responder ends a Subscription with `end`; it is answered and
// leaves the table, and an update after it is refused.
#[test]
fn the_responder_ends_a_subscription() {
    let (mut i, now) = ready(2);
    subscribed(&mut i, now, "ChannelList", "sub1");
    subscribed(&mut i, now, "State", "sub2");
    let end = header::Subscription::End {
        subscribe_id: SubscribeId::new("sub1").unwrap(),
        ended_by: Some(Role::Responder),
        extra: Extra::default(),
    };
    let actions = deliver(&mut i, update_chunks(3, end, b""), now);
    assert_eq!(reply_status(&actions).1.status, status::Code::Ok);
    assert!(
        actions.contains(&Action::Event(Event::Subscription(Subscription::End {
            subscribe_id: SubscribeId::new("sub1").unwrap(),
            resource: name("ChannelList"),
        })))
    );
    let table: Vec<_> = i.subscriptions().map(|(id, _)| id.as_str()).collect();
    assert_eq!(table, ["sub2"]);
    let late = update_chunks(4, update(Change::Full(()), "sub1", None), b"1");
    assert_eq!(
        reply_status(&deliver(&mut i, late, now)).1.status,
        status::Code::BadRequest
    );
}

// §11.5, §11.1: the Initiator ends it with `end` and `endedBy` `initiator`, which
// leaves the table at once, and the reply is the end of the transaction.
/// Spec: m2-103/11.5#1, m2-103/11.1#3
#[test]
fn the_initiator_ends_a_subscription() {
    let (mut i, now) = ready(2);
    subscribed(&mut i, now, "ChannelList", "sub1");
    let (request, actions) = collected(|out| {
        i.send(
            Inquiry::Unsubscribe(SubscribeId::new("sub1").unwrap()),
            now,
            out,
        )
    })
    .unwrap();
    let [(kind, chunk)] = &chunks(&actions)[..] else {
        panic!("one chunk");
    };
    assert_eq!(*kind, MessageKind::SUBSCRIPTION_INQUIRY);
    assert_eq!(
        chunk.header_data(),
        br#"{"command":"end","subscribeId":"sub1","endedBy":"initiator"}"#
    );
    assert_eq!(i.subscriptions().count(), 0);
    let reply = with_kind(
        reply_chunks(request, ok_reply(status::Code::Ok), b""),
        MessageKind::SUBSCRIPTION_REPLY,
    );
    let (finished_id, result) = one_finished(&deliver(&mut i, reply, now));
    assert_eq!(finished_id, request);
    assert_eq!(success(result).status(), status::Code::Ok);
}

// M2-103 §11.5: time does not end a subscription; only `end` from either side and
// an Invalidate MUID do, the last by dropping this Initiator.
/// Spec: m2-103/11.5#2
#[test]
fn a_subscription_stays_until_one_side_ends_it() {
    let (mut i, now) = ready(1);
    subscribed(&mut i, now, "State", "sub1");
    let later = now + Duration::from_secs(24 * 60 * 60);
    assert!(collected(|out| i.on_timeout(later, out)).is_empty());
    assert_eq!(i.subscriptions().count(), 1);
    let end = header::Subscription::End {
        subscribe_id: SubscribeId::new("sub1").unwrap(),
        ended_by: Some(Role::Responder),
        extra: Extra::default(),
    };
    deliver(&mut i, update_chunks(3, end, b""), later);
    assert_eq!(i.subscriptions().count(), 0);
}
