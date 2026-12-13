//! Tests of the server subscription.

use crate::chunk::FlowControl;
use crate::chunk::split_message;
use crate::exchange;
use crate::header;
use crate::header::EndedBy;
use crate::header::PartialUpdate;
use crate::header::PartialValue;
use crate::header::ResourceName;
use crate::header::SubscribeId;
use crate::header::UpdateCommand;
use crate::resource::channels;
use crate::status;
use crate::testing::*;
use crate::*;
use tutti_midi_ci::Decoded;
use tutti_midi_ci::MaxSysexSize;
use tutti_midi_ci::Muid;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::header::Header;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::property_exchange;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_testing::collected;
use tutti_units::Losses;

// M2-103 §14.2, Table 15: 405 is a Set the entry does not allow, and a
// Subscription to a Resource that is not `canSubscribe`.
#[test]
fn the_responder_answers_405_for_a_set_or_subscribe_the_entry_does_not_allow() {
    let mut raw = Raw::new();
    let set = exchange::Set::new(ResourceName::new("DeviceInfo").unwrap(), b"{}".to_vec());
    assert_eq!(
        raw.status(exchange::Call::Set(set)),
        status::Code::NotAllowed
    );
    let resource_list =
        exchange::Set::new(ResourceName::new("ResourceList").unwrap(), b"[]".to_vec());
    assert_eq!(
        raw.status(exchange::Call::Set(resource_list)),
        status::Code::NotAllowed
    );
    assert_eq!(
        raw.status(exchange::Call::Subscribe(pe_get("DeviceInfo"))),
        status::Code::NotAllowed
    );
    // A Partial Set to a Resource whose `canSet` is `full`.
    let mut partial = exchange::Set::new(
        ResourceName::new("LocalOn").unwrap(),
        br#"{"":true}"#.to_vec(),
    );
    partial.scope = crate::header::SetScope::Partial;
    assert_eq!(
        raw.status(exchange::Call::Set(partial)),
        status::Code::NotAllowed
    );
}

// M2-103 §11.5: only an Invalidate MUID ends a Subscription without a message, so a
// peer served again (its Discovery repeated) keeps what it subscribed to and changes
// only its Receivable Maximum SysEx Message Size.
#[test]
fn serving_a_peer_again_keeps_its_subscriptions() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    let _ = link.call(made);
    let peer = Muid::new(OURS).unwrap();
    assert_eq!(link.resp.subscriptions().count(), 1);
    link.resp.accept(peer, MaxSysexSize::new(512).unwrap());
    assert_eq!(link.resp.subscriptions().count(), 1);
    assert!(link.resp.serves(peer));
    link.resp.forget(peer);
    assert_eq!(link.resp.subscriptions().count(), 0);
    assert!(!link.resp.serves(peer));
}

// A peer can start Subscriptions without end: the Responder holds a fixed number, answers
// the next Start 343 (M2-103 Table 15, too many requests) and counts it.
#[test]
fn a_start_past_the_subscription_limit_is_refused_and_counted() {
    let mut link = Link::new(store(), 256);
    let taken = std::mem::replace(
        &mut link.resp,
        ResourceResponder::new(Muid::new(PEER).unwrap(), responder_settings()),
    );
    link.resp = taken.max_subscriptions(1);
    link.resp
        .accept(Muid::new(OURS).unwrap(), MaxSysexSize::new(256).unwrap());
    let first = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    let _ = link.call(first);
    assert_eq!(link.resp.subscriptions().count(), 1);
    assert_eq!(link.resp.dropped(), Losses::ZERO);
    let second = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    let call = link.call(second);
    assert_eq!(link.resp.subscriptions().count(), 1);
    assert_eq!(link.resp.dropped(), Losses::lost(1));
    assert!(
        link.events.iter().any(|e| matches!(
            e,
            ResourceEvent::SubscribeFailed { call: c, .. } if *c == call
        )),
        "{:?}",
        link.events
    );
    assert_eq!(DEFAULT_MAX_SUBSCRIPTIONS, 256);
}

// M2-103 §11, §11.1.1: when an Initiator's Set changes the data of a Resource it
// subscribed to, the Responder sends the update to the subscribers.
/// Spec: m2-103/11#5
#[test]
fn a_set_is_announced_to_the_subscribers() {
    let mut link = Link::new(store(), 256);
    let program = entry_target(custom("X-ProgramEdit"), "abcd");
    let made = collected(|out| {
        link.init
            .subscribe(&ResourceGet::new(program.clone()), link.now, out)
    });
    link.call(made);
    let update = PartialUpdate::new().with(
        pointer("/pitchEnvelope/levels/3"),
        PartialValue::Integer(99),
    );
    let made = collected(|out| {
        link.init
            .set(&ResourceSet::partial(program, update), link.now, out)
    });
    link.call(made);
    let updates = link.updates();
    let (_, data, how) = updates.last().unwrap();
    assert_eq!(*how, UpdateKind::Partial);
    let data::Property::Opaque(opaque) = data else {
        panic!("not opaque");
    };
    let OpaqueBody::Json(body) = opaque.body() else {
        panic!("not JSON");
    };
    assert_eq!(
        body.as_object().unwrap().get("pitchEnvelope"),
        Some(&json(r#"{"rates":[94,67,95,60],"levels":[50,50,50,99]}"#))
    );
}

// M2-103 §11.1.1: when the data does not fit one chunk the Responder sends `notify`,
// and the Initiator gets the Resource again.
/// Spec: m2-103/11.1.1#4, m2-103/11.1#8
#[test]
fn an_update_too_big_for_a_chunk_is_a_notify_and_a_get() {
    let mut link = Link::new(store(), 128);
    let made = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    link.call(made);
    let big: Vec<channels::Entry> = (1..=12)
        .map(|n| channel(n, &format!("Channel number {n}")))
        .collect();
    let data = data::Property::ChannelList(EntryList::new(big));
    let actions = collected(|out| {
        link.resp.publish(
            &mut link.store,
            &target(StandardResource::ChannelList),
            data.clone(),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    // The Subscription message the Responder sent is a `notify`, with no data.
    let notify = actions.iter().find_map(|a| match a {
        ResponderAction::Send(ci_message::Message::PropertyExchange(
            property_exchange::Message {
                message: PeCiMessage::Chunk { chunk, .. },
                ..
            },
        )) => header::Data::try_from(chunk.header()).ok(),
        _ => None,
    });
    assert!(matches!(
        notify,
        Some(header::Data::Subscription(header::Subscription::Update {
            command: UpdateCommand::Notify,
            ..
        }))
    ));
    link.publish(actions);
    let updates = link.updates();
    let (_, held, how) = updates.last().unwrap();
    assert_eq!(*how, UpdateKind::Refreshed);
    assert_eq!(*held, data);
}

// M2-103 §11.1, §11.5: the Responder ends a Subscription with `end` and
// `endedBy` `responder`.
#[test]
fn the_responder_ends_a_subscription() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    link.call(made);
    let subscribe_id = link.init.subscriptions().next().unwrap().0.clone();
    let actions = collected(|out| {
        link.resp
            .end_subscription(&mut link.store, &subscribe_id, link.now, out)
    });
    link.publish(actions);
    assert!(link.events.iter().any(|e| matches!(
        e,
        ResourceEvent::SubscriptionEnded { subscribe_id: s, .. } if *s == subscribe_id
    )));
    assert_eq!(link.init.subscriptions().count(), 0);
    assert_eq!(link.resp.subscriptions().count(), 0);
    let end = link.wire.iter().find_map(|(to_resp, m)| match m {
        ci_message::Message::PropertyExchange(property_exchange::Message {
            message: PeCiMessage::Chunk { chunk, .. },
            ..
        }) if !to_resp => match header::Data::try_from(chunk.header()) {
            Ok(header::Data::Subscription(header::Subscription::End { ended_by, .. })) => {
                Some(ended_by)
            }
            _ => None,
        },
        _ => None,
    });
    assert_eq!(end, Some(Some(EndedBy::Responder)));
}

// M2-103 §14.2: a Subscription to a Resource that is not `canSubscribe` is refused.
#[test]
fn a_subscription_the_entry_does_not_allow_is_refused() {
    let mut link = Link::new(store(), 256);
    assert!(matches!(
        collected(|out| link
            .init
            .subscribe(&get(StandardResource::DeviceInfo), link.now, out)),
        Err(CallError::Refused(RequestRefusedError::CannotSubscribe(_)))
    ));
}

// M2-103 §11.2: a Subscription message for a Subscription the device does not hold
// is answered with a failure.
#[test]
fn an_update_for_an_unknown_subscription_is_answered_with_400() {
    let (mut script, _) = subscribed_script();
    script.subscription(
        9,
        update(UpdateCommand::Full, &SubscribeId::new("zz").unwrap()),
        b"true",
    );
    let reply = script.sent.iter().rev().find_map(|m| match m {
        ci_message::Message::PropertyExchange(property_exchange::Message {
            message: PeCiMessage::Chunk { kind, chunk },
            ..
        }) if *kind == PeMessageKind::SUBSCRIPTION_REPLY => {
            match header::Data::try_from(chunk.header()) {
                Ok(header::Data::Reply(r)) => Some(r.status),
                _ => None,
            }
        }
        _ => None,
    });
    assert_eq!(reply, Some(status::Code::BadRequest));
}

// M2-103 §11.2: a failure in reply to a Subscription message may end the
// Subscription, which this Responder does.
/// Spec: m2-103/11.2#2
#[test]
fn a_failed_reply_to_an_update_ends_the_subscription() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    link.call(made);
    let data = data::Property::ChannelList(EntryList::new(vec![channel(2, "Next")]));
    let actions = collected(|out| {
        link.resp.publish(
            &mut link.store,
            &target(StandardResource::ChannelList),
            data,
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    let request_id = actions
        .iter()
        .find_map(|a| match a {
            ResponderAction::Send(ci_message::Message::PropertyExchange(
                property_exchange::Message {
                    message: PeCiMessage::Chunk { chunk, .. },
                    ..
                },
            )) => Some(chunk.request_id()),
            _ => None,
        })
        .unwrap();
    // The Initiator never saw the update: the reply is the test's.
    let reply = header::Reply::new(status::Code::BadRequest);
    let chunks = split_message(
        request_id,
        &header::Data::Reply(reply),
        &[],
        MaxSysexSize::new(256).unwrap(),
    )
    .unwrap();
    let mut out = Vec::new();
    for chunk in chunks {
        let message = ci_message::Message::PropertyExchange(property_exchange::Message {
            header: Header::new(Muid::new(OURS).unwrap()),
            destination: Muid::new(PEER).unwrap(),
            message: PeCiMessage::Chunk {
                kind: PeMessageKind::SUBSCRIPTION_REPLY,
                chunk,
            },
        });
        out.extend(collected(|out| {
            link.resp
                .on_message(&mut link.store, &Decoded::Message(message), link.now, out)
        }));
    }
    assert_eq!(link.resp.subscriptions().count(), 0);
    assert!(out.iter().any(|a| matches!(
        a,
        ResponderAction::Event(ResponderEvent::Unsubscribed {
            by: EndedBy::Responder,
            ..
        })
    )));
}

// M2-103 §11: a Resource is subscribable when the ResourceList reply says so, and a
// Subscription to one the reply does not mark is refused.
/// Spec: m2-103/11#3
#[test]
fn the_resource_list_reply_marks_exactly_the_subscribable_resources() {
    let mut raw = Raw::new();
    let list = resource_list_on_the_wire(&mut raw);
    let marked: Vec<&str> = list
        .as_slice()
        .iter()
        .filter(|e| e.can_subscribe())
        .map(|e| e.resource().as_str())
        .collect();
    assert_eq!(
        marked,
        ["ChannelList", "X-ProgramEdit", "X-Blob", "X-BigBlob"]
    );
    let mut raw = Raw::new();
    for entry in list.as_slice() {
        let mut start = pe_get_of(entry, entry_id_of(entry.resource()));
        start.flow_control = FlowControl::Off;
        let status = raw.status(exchange::Call::Subscribe(start));
        let want = if entry.can_subscribe() {
            status::Code::Ok
        } else {
            status::Code::NotAllowed
        };
        assert_eq!(status, want, "{}", entry.resource());
    }
}
