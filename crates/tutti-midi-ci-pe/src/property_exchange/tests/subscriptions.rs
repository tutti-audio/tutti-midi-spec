use super::*;
use tutti_midi_ci::Action;

fn subscribe_reply(request: PeRequestId, id_text: &str) -> Vec<(PeMessageKind, PeChunk)> {
    let mut reply = ok(PeStatus::Ok);
    reply.subscribe_id = SubscribeId::new(id_text);
    with_kind(
        reply_chunks(request, reply, b""),
        PeMessageKind::SUBSCRIPTION_REPLY,
    )
}

pub(super) fn subscribed(i: &mut PeInitiator, now: Instant, resource: &str, sub: &str) {
    let (request, _) =
        collected(|out| i.start(PeCall::Subscribe(PeGet::new(name(resource))), now, out)).unwrap();
    deliver(i, subscribe_reply(request, sub), now);
}

/// A Subscription message of the Responder, its header as given.
pub(super) fn update_chunks(
    request: u8,
    header: PeSubscription,
    wire: &[u8],
) -> Vec<(PeMessageKind, PeChunk)> {
    split_message(
        id(request),
        &PeHeader::Subscription(header),
        wire,
        MaxSysexSize::new(MAX).unwrap(),
    )
    .unwrap()
    .into_iter()
    .map(|c| (PeMessageKind::SUBSCRIPTION_INQUIRY, c))
    .collect()
}

pub(super) fn update(
    command: PeUpdateCommand,
    sub: &str,
    encoding: Option<PeEncoding>,
) -> PeSubscription {
    PeSubscription::Update {
        command,
        subscribe_id: SubscribeId::new(sub).unwrap(),
        mutual_encoding: encoding,
        media_type: None,
        extra: PeExtra::default(),
    }
}

fn reply_status(actions: &[Action<PeEvent>]) -> (PeRequestId, PeReply) {
    let chunks: Vec<_> = chunks(actions)
        .into_iter()
        .filter(|(kind, _)| *kind == PeMessageKind::SUBSCRIPTION_REPLY)
        .collect();
    let [(_, chunk)] = &chunks[..] else {
        panic!("one reply to the subscription message, got {actions:?}");
    };
    match PeHeader::try_from(chunk.header()).unwrap() {
        PeHeader::Reply(reply) => (chunk.request_id(), reply),
        other => panic!("not a reply: {other:?}"),
    }
}

// M2-103 §11.1: Start is the header of a Get with the command `start` first; the
// Responder assigns the Subscription Id in its reply, and the Initiator keeps a
// table of it to the Resource.
/// Spec: m2-103/11#4, m2-103/11.1#4, m2-103/11.1#2
#[test]
fn start_subscription_is_a_get_shaped_header_and_the_reply_names_the_id() {
    let (mut i, now) = ready(2);
    let (request, actions) =
        collected(|out| i.start(PeCall::Subscribe(PeGet::new(name("ChannelList"))), now, out))
            .unwrap();
    let [(kind, chunk)] = &chunks(&actions)[..] else {
        panic!("one chunk");
    };
    assert_eq!(*kind, PeMessageKind::SUBSCRIPTION_INQUIRY);
    assert_eq!(
        chunk.header(),
        br#"{"command":"start","resource":"ChannelList"}"#
    );
    assert_eq!(i.subscriptions().count(), 0);
    let actions = deliver(&mut i, subscribe_reply(request, "sub1"), now);
    let (finished_id, outcome) = one_finished(&actions);
    assert_eq!(finished_id, request);
    assert_eq!(
        success(outcome).header.subscribe_id,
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
        collected(|out| i.start(PeCall::Subscribe(PeGet::new(name("X"))), now, out)).unwrap();
    let no_id = with_kind(
        reply_chunks(request, ok(PeStatus::Ok), b""),
        PeMessageKind::SUBSCRIPTION_REPLY,
    );
    let outcome = one_finished(&deliver(&mut i, no_id, now)).1;
    assert_eq!(
        outcome,
        Err(PeTransactionError::Unreadable(PeReplyError::NoSubscribeId))
    );
    let (request, _) =
        collected(|out| i.start(PeCall::Subscribe(PeGet::new(name("X"))), now, out)).unwrap();
    let refused = with_kind(
        reply_chunks(request, ok(PeStatus::NotFound), b""),
        PeMessageKind::SUBSCRIPTION_REPLY,
    );
    let outcome = one_finished(&deliver(&mut i, refused, now)).1;
    assert!(matches!(outcome, Err(PeTransactionError::Failed(_))));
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
    for (command, request) in [
        (PeUpdateCommand::Full, 40u8),
        (PeUpdateCommand::Partial, 41),
    ] {
        let wire = encode_body(PeEncoding::Mcoded7, br#"[{"title":"x"}]"#).unwrap();
        let chunks = update_chunks(
            request,
            update(command, "sub1", Some(PeEncoding::Mcoded7)),
            &wire,
        );
        let actions = deliver(&mut i, chunks, now);
        let (answered, reply) = reply_status(&actions);
        assert_eq!(answered, id(request));
        assert_eq!(reply.status, PeStatus::Ok);
        let notes: Vec<_> = actions
            .iter()
            .filter_map(|a| match a {
                Action::Event(PeEvent::Notification(n)) => Some(n.clone()),
                _ => None,
            })
            .collect();
        let body = br#"[{"title":"x"}]"#.to_vec();
        let change = if command == PeUpdateCommand::Full {
            PeChange::Full(body)
        } else {
            PeChange::Partial(body)
        };
        assert_eq!(
            notes,
            [PeNotification::Changed {
                subscribe_id: SubscribeId::new("sub1").unwrap(),
                resource: name("ChannelList"),
                change,
                media_type: None,
            }]
        );
    }
}

// §11.1: `notify` has no Property Data; it asks the Initiator to Get.
#[test]
fn a_notify_update_has_no_body() {
    let (mut i, now) = ready(2);
    subscribed(&mut i, now, "ChannelList", "sub1");
    let chunks = update_chunks(5, update(PeUpdateCommand::Notify, "sub1", None), b"");
    let actions = deliver(&mut i, chunks, now);
    assert_eq!(reply_status(&actions).1.status, PeStatus::Ok);
    assert!(actions.contains(&Action::Event(PeEvent::Notification(
        PeNotification::Changed {
            subscribe_id: SubscribeId::new("sub1").unwrap(),
            resource: name("ChannelList"),
            change: PeChange::Notify,
            media_type: None,
        }
    ))));
}

// §11.2: an update the Initiator cannot read is still answered with success, and the
// Initiator Gets the Resource to stay in step: the change says so.
#[test]
fn an_unreadable_update_is_answered_with_success_and_flagged() {
    let (mut i, now) = ready(2);
    subscribed(&mut i, now, "ChannelList", "sub1");
    let chunks = update_chunks(
        6,
        update(PeUpdateCommand::Full, "sub1", Some(PeEncoding::ZlibMcoded7)),
        b"junk",
    );
    let actions = deliver(&mut i, chunks, now);
    assert_eq!(reply_status(&actions).1.status, PeStatus::Ok);
    assert!(actions.iter().any(|a| matches!(
        a,
        Action::Event(PeEvent::Notification(PeNotification::Changed {
            change: PeChange::Unreadable(_),
            ..
        }))
    )));
}

// §11.2: every Subscription message is answered; one for a Subscription the table
// lacks is answered with a failure status and handed out to nobody.
#[test]
fn an_update_for_an_unknown_subscription_is_refused() {
    let (mut i, now) = ready(2);
    let chunks = update_chunks(9, update(PeUpdateCommand::Full, "ghost", None), b"1");
    let actions = deliver(&mut i, chunks, now);
    let (answered, reply) = reply_status(&actions);
    assert_eq!(answered, id(9));
    assert_eq!(reply.status, PeStatus::BadRequest);
    assert!(
        !actions
            .iter()
            .any(|a| matches!(a, Action::Event(PeEvent::Notification(_))))
    );
}

// §11.5, §11.1: the Responder ends a Subscription with `end`; it is answered and
// leaves the table, and an update after it is refused.
#[test]
fn the_responder_ends_a_subscription() {
    let (mut i, now) = ready(2);
    subscribed(&mut i, now, "ChannelList", "sub1");
    subscribed(&mut i, now, "State", "sub2");
    let end = PeSubscription::End {
        subscribe_id: SubscribeId::new("sub1").unwrap(),
        ended_by: Some(PeEndedBy::Responder),
        extra: PeExtra::default(),
    };
    let actions = deliver(&mut i, update_chunks(3, end, b""), now);
    assert_eq!(reply_status(&actions).1.status, PeStatus::Ok);
    assert!(actions.contains(&Action::Event(PeEvent::Notification(
        PeNotification::Ended {
            subscribe_id: SubscribeId::new("sub1").unwrap(),
            resource: name("ChannelList"),
        }
    ))));
    let table: Vec<_> = i.subscriptions().map(|(id, _)| id.as_str()).collect();
    assert_eq!(table, ["sub2"]);
    let late = update_chunks(4, update(PeUpdateCommand::Full, "sub1", None), b"1");
    assert_eq!(
        reply_status(&deliver(&mut i, late, now)).1.status,
        PeStatus::BadRequest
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
        i.start(
            PeCall::Unsubscribe(SubscribeId::new("sub1").unwrap()),
            now,
            out,
        )
    })
    .unwrap();
    let [(kind, chunk)] = &chunks(&actions)[..] else {
        panic!("one chunk");
    };
    assert_eq!(*kind, PeMessageKind::SUBSCRIPTION_INQUIRY);
    assert_eq!(
        chunk.header(),
        br#"{"command":"end","subscribeId":"sub1","endedBy":"initiator"}"#
    );
    assert_eq!(i.subscriptions().count(), 0);
    let reply = with_kind(
        reply_chunks(request, ok(PeStatus::Ok), b""),
        PeMessageKind::SUBSCRIPTION_REPLY,
    );
    let (finished_id, outcome) = one_finished(&deliver(&mut i, reply, now));
    assert_eq!(finished_id, request);
    assert_eq!(success(outcome).status(), PeStatus::Ok);
}
