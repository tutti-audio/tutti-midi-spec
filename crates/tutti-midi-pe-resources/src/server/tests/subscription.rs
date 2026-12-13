//! Tests of the server subscription.

use crate::testing::*;
use crate::*;
use std::time::Duration;
use tutti_midi_ci::CiHeader;
use tutti_midi_ci::CiMessage;
use tutti_midi_ci::Decoded;
use tutti_midi_ci::MaxSysexSize;
use tutti_midi_ci::Muid;
use tutti_midi_ci::PartialUpdate;
use tutti_midi_ci::PartialValue;
use tutti_midi_ci::PeCall;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::PeEncoding;
use tutti_midi_ci::PeEndedBy;
use tutti_midi_ci::PeFlowControl;
use tutti_midi_ci::PeHeader;
use tutti_midi_ci::PeJson;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::PeReply;
use tutti_midi_ci::PeRequestId;
use tutti_midi_ci::PeSet;
use tutti_midi_ci::PeSignal;
use tutti_midi_ci::PeStatus;
use tutti_midi_ci::PeSubscription;
use tutti_midi_ci::PeTerminator;
use tutti_midi_ci::PeTransaction;
use tutti_midi_ci::PeUpdateCommand;
use tutti_midi_ci::ResourceName;
use tutti_midi_ci::SimultaneousRequests;
use tutti_midi_ci::SubscribeId;
use tutti_midi_ci::TimeoutWait;
use tutti_midi_ci::split_message;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_test_support::collected;
use tutti_units::Losses;

// M2-103 §14.2, Table 15: 405 is a Set the entry does not allow, and a
// Subscription to a Resource that is not `canSubscribe`.
#[test]
fn the_responder_answers_405_for_a_set_or_subscribe_the_entry_does_not_allow() {
    let mut raw = Raw::new();
    let set = PeSet::new(ResourceName::new("DeviceInfo").unwrap(), b"{}".to_vec());
    assert_eq!(raw.status(PeCall::Set(set)), PeStatus::NotAllowed);
    let resource_list = PeSet::new(ResourceName::new("ResourceList").unwrap(), b"[]".to_vec());
    assert_eq!(raw.status(PeCall::Set(resource_list)), PeStatus::NotAllowed);
    assert_eq!(
        raw.status(PeCall::Subscribe(pe_get("DeviceInfo"))),
        PeStatus::NotAllowed
    );
    // A Partial Set to a Resource whose `canSet` is `full`.
    let mut partial = PeSet::new(
        ResourceName::new("LocalOn").unwrap(),
        br#"{"":true}"#.to_vec(),
    );
    partial.scope = tutti_midi_ci::PeSetScope::Partial;
    assert_eq!(raw.status(PeCall::Set(partial)), PeStatus::NotAllowed);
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

// M2-103 §11.1, §11.4: Start Subscription gets a `subscribeId` from the Responder, the
// Initiator has the data, and a `full` update replaces it.
/// Spec: m2-103/11.1#7
#[test]
fn a_full_update_replaces_the_data_of_a_subscription() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    let call = link.call(made);
    let Some(ResourceEvent::Subscribed { subscribe_id, .. }) = link
        .events
        .iter()
        .find(|e| matches!(e, ResourceEvent::Subscribed { call: c, .. } if *c == call))
    else {
        panic!("{:?}", link.events);
    };
    let subscribe_id = subscribe_id.clone();
    assert!(subscribe_id.as_str().len() <= 8);
    let updates = link.updates();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].2, UpdateKind::Seeded);
    assert_eq!(link.resp.subscriptions().count(), 1);

    let channels = PeData::ChannelList(EntryList::new(vec![channel(3, "Strings")]));
    let actions = collected(|out| {
        link.resp.publish(
            &mut link.store,
            &target(StandardResource::ChannelList),
            channels.clone(),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    link.publish(actions);
    let updates = link.updates();
    assert_eq!(updates.len(), 2);
    assert_eq!(
        updates[1],
        (subscribe_id.clone(), channels.clone(), UpdateKind::Full)
    );
    // The data the Initiator holds is the Responder's.
    let held = link
        .init
        .subscriptions()
        .find(|(id, _, _)| **id == subscribe_id)
        .and_then(|(_, _, data)| data.cloned());
    assert_eq!(held, Some(channels));
}

// M2-103 §11.1, §10.2: a `partial` update uses the format of a Partial Set, and the
// Initiator applies it to the data it holds.
/// Spec: m2-103/11.1#5, m2-103/11.1#6
#[test]
fn a_partial_update_changes_the_data_the_initiator_holds() {
    let mut link = Link::new(store(), 256);
    let program = entry_target(custom("X-ProgramEdit"), "abcd");
    let made = collected(|out| {
        link.init
            .subscribe(&ResourceGet::new(program.clone()), link.now, out)
    });
    link.call(made);
    let update = PartialUpdate::new().with(pointer("/lfoSpeed"), PartialValue::Integer(10));
    let actions = collected(|out| {
        link.resp
            .change(&mut link.store, &program, update, link.now, out)
    })
    .map(|((), v)| v)
    .unwrap();
    link.publish(actions);
    let updates = link.updates();
    let (_, data, how) = updates.last().unwrap();
    assert_eq!(*how, UpdateKind::Partial);
    let expected = PeData::decode(
        custom("X-ProgramEdit"),
        &json(
            r#"{"name":"PIANO 4","lfoSpeed":10,"lfoWaveform":"triangle",
            "pitchEnvelope":{"rates":[94,67,95,60],"levels":[50,50,50,50]}}"#,
        ),
    )
    .unwrap();
    assert_eq!(*data, expected);
    // The Responder's data is the changed data too.
    assert_eq!(link.store.get(&program), Some(&expected));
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
    let PeData::Opaque(opaque) = data else {
        panic!("not opaque");
    };
    assert_eq!(
        opaque
            .body()
            .json()
            .unwrap()
            .as_object()
            .unwrap()
            .get("pitchEnvelope"),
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
    let big: Vec<PeChannelEntry> = (1..=12)
        .map(|n| channel(n, &format!("Channel number {n}")))
        .collect();
    let data = PeData::ChannelList(EntryList::new(big));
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
        ResponderAction::Send(CiMessage::PropertyExchange {
            message: PeCiMessage::Chunk { chunk, .. },
            ..
        }) => PeHeader::try_from(chunk.header()).ok(),
        _ => None,
    });
    assert!(matches!(
        notify,
        Some(PeHeader::Subscription(PeSubscription::Update {
            command: PeUpdateCommand::Notify,
            ..
        }))
    ));
    link.publish(actions);
    let updates = link.updates();
    let (_, held, how) = updates.last().unwrap();
    assert_eq!(*how, UpdateKind::Refreshed);
    assert_eq!(*held, data);
}

// M2-103 §11.5: the Initiator ends a Subscription, and the Responder's table has none.
/// Spec: m2-103/11.5#1
#[test]
fn the_initiator_ends_a_subscription() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    link.call(made);
    let (subscribe_id, _, _) = link
        .init
        .subscriptions()
        .next()
        .map(|(i, t, d)| (i.clone(), t.clone(), d.cloned()))
        .unwrap();
    let made = collected(|out| link.init.unsubscribe(&subscribe_id, link.now, out));
    let call = link.call(made);
    assert!(link.events.iter().any(|e| matches!(
        e,
        ResourceEvent::Unsubscribed { call: c, result: Ok(PeStatus::Ok), .. } if *c == call
    )));
    assert_eq!(link.resp.subscriptions().count(), 0);
    assert_eq!(link.init.subscriptions().count(), 0);
    assert!(matches!(
        link.served.last(),
        Some(ResponderEvent::Unsubscribed {
            by: PeEndedBy::Initiator,
            ..
        })
    ));
    // Nothing is sent to an Initiator that no longer subscribes.
    let before = link.wire.len();
    let actions = collected(|out| {
        link.resp.publish(
            &mut link.store,
            &target(StandardResource::ChannelList),
            PeData::ChannelList(EntryList::default()),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    assert!(actions.is_empty());
    assert_eq!(link.wire.len(), before);
    assert!(matches!(
        collected(|out| link.init.unsubscribe(&subscribe_id, link.now, out)),
        Err(CallError::NoSubscription(_))
    ));
}

/// The Subscription Ids the transaction layer answers for are the ones the
/// Resource client holds data for, in the same order. Ids only: the Resource of
/// each is the per-table tests'.
fn assert_one_table(link: &Link) {
    let answered: Vec<_> = link
        .init
        .transactions()
        .subscriptions()
        .map(|(i, _)| i)
        .collect();
    let held: Vec<_> = link.init.subscriptions().map(|(i, ..)| i).collect();
    assert_eq!(answered, held);
}

// M2-103 §11.2, §11.5: a Subscription the Responder ends during a request, one
// the Initiator ends and a new Capabilities exchange leave the transaction layer
// and the Resource client with the same Subscription Ids.
#[test]
fn the_transaction_layer_and_the_client_hold_the_same_subscriptions() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    link.call(made);
    assert_eq!(link.init.subscriptions().count(), 1);
    assert_one_table(&link);
    // The peer ends it while a Get is in flight.
    let (_, pending) = collected(|out| {
        link.init
            .get(&get(StandardResource::ChannelList), link.now, out)
    })
    .unwrap();
    let id = link.init.subscriptions().next().unwrap().0.clone();
    let ended = collected(|out| {
        link.resp
            .end_subscription(&mut link.store, &id, link.now, out)
    });
    link.publish(ended);
    assert_one_table(&link);
    link.run(pending, Vec::new());
    assert_eq!(link.init.subscriptions().count(), 0);
    assert_one_table(&link);
    // The Initiator ends one, and asks for the Capabilities again with another held.
    let made = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    link.call(made);
    let id = link.init.subscriptions().next().unwrap().0.clone();
    let made = collected(|out| link.init.unsubscribe(&id, link.now, out));
    link.call(made);
    assert_one_table(&link);
    let made = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    link.call(made);
    let actions = collected(|out| link.init.inquire_capabilities(link.now, out));
    link.run(actions, Vec::new());
    assert_eq!(link.init.subscriptions().count(), 1);
    assert_one_table(&link);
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
        CiMessage::PropertyExchange {
            message: PeCiMessage::Chunk { chunk, .. },
            ..
        } if !to_resp => match PeHeader::try_from(chunk.header()) {
            Ok(PeHeader::Subscription(PeSubscription::End { ended_by, .. })) => Some(ended_by),
            _ => None,
        },
        _ => None,
    });
    assert_eq!(end, Some(Some(PeEndedBy::Responder)));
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

// M2-103 §11.4: the Initiator refreshes the data of a Subscription with the Header
// Data it used to get it the first time.
/// Spec: m2-103/11.4#2
#[test]
fn a_refresh_gets_with_the_header_the_first_get_used() {
    let mut link = Link::new(store(), 128);
    let blob = custom("X-Blob");
    let made = collected(|out| {
        link.init.subscribe(
            &get(blob.clone()).encoded(PeEncoding::Mcoded7),
            link.now,
            out,
        )
    });
    link.call(made);
    // The new data does not fit one chunk, so the Responder sends `notify`.
    let actions = collected(|out| {
        link.resp.publish(
            &mut link.store,
            &target(blob.clone()),
            blob_data("X-Blob", &blob_bytes(200)),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    link.publish(actions);
    assert_eq!(link.updates().last().unwrap().2, UpdateKind::Refreshed);
    let gets: Vec<_> = link
        .get_requests()
        .into_iter()
        .filter(|g| g.resource.as_str() == "X-Blob")
        .collect();
    assert_eq!(gets.len(), 2, "the first Get and the refresh");
    assert_eq!(gets[1], gets[0]);
    // The entry lists Mcoded7 only, so the header says it: the refresh does not
    // fall back to the default encoding.
    assert_eq!(gets[0].mutual_encoding, Some(PeEncoding::Mcoded7));
}

// M2-103 §11.2: a Subscription message for a Subscription the device does not hold
// is answered with a failure.
#[test]
fn an_update_for_an_unknown_subscription_is_answered_with_400() {
    let (mut script, _) = subscribed_script();
    script.subscription(
        9,
        update(PeUpdateCommand::Full, &SubscribeId::new("zz").unwrap()),
        b"true",
    );
    let reply = script.sent.iter().rev().find_map(|m| match m {
        CiMessage::PropertyExchange {
            message: PeCiMessage::Chunk { kind, chunk },
            ..
        } if *kind == PeMessageKind::SUBSCRIPTION_REPLY => match PeHeader::try_from(chunk.header())
        {
            Ok(PeHeader::Reply(r)) => Some(r.status),
            _ => None,
        },
        _ => None,
    });
    assert_eq!(reply, Some(PeStatus::BadRequest));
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
    let data = PeData::ChannelList(EntryList::new(vec![channel(2, "Next")]));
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
            ResponderAction::Send(CiMessage::PropertyExchange {
                message: PeCiMessage::Chunk { chunk, .. },
                ..
            }) => Some(chunk.request_id()),
            _ => None,
        })
        .unwrap();
    // The Initiator never saw the update: the reply is the test's.
    let reply = PeReply::new(PeStatus::BadRequest);
    let chunks = split_message(
        request_id,
        &PeHeader::Reply(reply),
        &[],
        MaxSysexSize::new(256).unwrap(),
    )
    .unwrap();
    let mut out = Vec::new();
    for chunk in chunks {
        let message = CiMessage::PropertyExchange {
            header: CiHeader::new(Muid::new(OURS).unwrap()),
            destination: Muid::new(PEER).unwrap(),
            message: PeCiMessage::Chunk {
                kind: PeMessageKind::SUBSCRIPTION_REPLY,
                chunk,
            },
        };
        out.extend(collected(|out| {
            link.resp
                .on_message(&mut link.store, &Decoded::Message(message), link.now, out)
        }));
    }
    assert_eq!(link.resp.subscriptions().count(), 0);
    assert!(out.iter().any(|a| matches!(
        a,
        ResponderAction::Event(ResponderEvent::Unsubscribed {
            by: PeEndedBy::Responder,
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
        start.flow_control = PeFlowControl::Off;
        let status = raw.status(PeCall::Subscribe(start));
        let want = if entry.can_subscribe() {
            PeStatus::Ok
        } else {
            PeStatus::NotAllowed
        };
        assert_eq!(status, want, "{}", entry.resource());
    }
}

/// A reply of the Initiator to a Subscription message of the Responder's.
fn reply_to_update(link: &mut Link, id: PeRequestId, status: PeStatus) -> Vec<ResponderAction> {
    let chunks = split_message(
        id,
        &PeHeader::Reply(PeReply::new(status)),
        &[],
        MaxSysexSize::new(256).unwrap(),
    )
    .unwrap();
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend(collected(|out| {
            link.resp.on_message(
                &mut link.store,
                &pe_message(PeCiMessage::Chunk {
                    kind: PeMessageKind::SUBSCRIPTION_REPLY,
                    chunk,
                }),
                link.now,
                out,
            )
        }));
    }
    out
}

// M2-103 §5.3, §11.1: a Subscription message waits for a Request ID when the
// Initiator takes one at a time, goes when the reply to the one before arrives,
// and carries the data as it is then.
/// Spec: m2-103/11#9
#[test]
fn an_update_waits_for_a_free_request_id_and_carries_the_data_as_it_is_then() {
    let (mut link, target) = subscribed_link(1, StandardResource::ChannelList, None);
    let first = collected(|out| {
        link.resp
            .publish(&mut link.store, &target, channels(1), link.now, out)
    })
    .map(|((), v)| v)
    .unwrap();
    assert_eq!(chunks_of(&first).len(), 1);
    let second = collected(|out| {
        link.resp
            .publish(&mut link.store, &target, channels(2), link.now, out)
    })
    .map(|((), v)| v)
    .unwrap();
    let third = collected(|out| {
        link.resp
            .publish(&mut link.store, &target, channels(3), link.now, out)
    })
    .map(|((), v)| v)
    .unwrap();
    assert!(second.is_empty() && third.is_empty());
    assert_eq!(link.resp.queued(Muid::new(OURS).unwrap()), 1);
    let sent = reply_to_update(&mut link, request_id(&first), PeStatus::Ok);
    let updates = updates_of(&sent);
    assert_eq!(updates.len(), 1);
    let (PeSubscription::Update { command, .. }, body) = &updates[0] else {
        panic!("not an update");
    };
    assert_eq!(*command, PeUpdateCommand::Full);
    assert_eq!(
        PeJson::try_from(body.as_slice()).unwrap(),
        channels(3).to_json().unwrap(),
        "the newest data goes, and the two before it with it"
    );
    assert_eq!(link.resp.queued(Muid::new(OURS).unwrap()), 0);
}

// M2-103 §5.3: the queue never grows past one item for a Subscription, and nothing is
// dropped.
#[test]
fn the_queue_holds_one_item_for_each_subscription() {
    let (mut link, target) = subscribed_link(1, StandardResource::ChannelList, None);
    for n in 1..=20 {
        collected(|out| {
            link.resp
                .publish(&mut link.store, &target, channels(n), link.now, out)
        })
        .map(|((), v)| v)
        .unwrap();
    }
    assert_eq!(link.resp.queued(Muid::new(OURS).unwrap()), 1);
}

// M2-103 §11.1: `partial` updates use the format of a Partial Set; two that wait
// together are one, the later value of a pointer winning.
#[test]
fn queued_partial_updates_fold_into_one() {
    let (mut link, target) = subscribed_link(1, custom("X-ProgramEdit"), Some("abcd"));
    let change = |p: &str, n: i64| PartialUpdate::new().with(pointer(p), PartialValue::Integer(n));
    let first = collected(|out| {
        link.resp.change(
            &mut link.store,
            &target,
            change("/lfoSpeed", 10),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    collected(|out| {
        link.resp.change(
            &mut link.store,
            &target,
            change("/pitchEnvelope/rates/0", 80),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    collected(|out| {
        link.resp.change(
            &mut link.store,
            &target,
            change("/pitchEnvelope/levels/0", 60),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    collected(|out| {
        link.resp.change(
            &mut link.store,
            &target,
            change("/pitchEnvelope/rates/0", 81),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    assert_eq!(link.resp.queued(Muid::new(OURS).unwrap()), 1);
    let sent = reply_to_update(&mut link, request_id(&first), PeStatus::Ok);
    let updates = updates_of(&sent);
    let (PeSubscription::Update { command, .. }, body) = &updates[0] else {
        panic!("not an update");
    };
    assert_eq!(*command, PeUpdateCommand::Partial);
    assert_eq!(
        PeJson::try_from(body.as_slice()).unwrap(),
        PeJson::try_from(
            br#"{"/pitchEnvelope/rates/0":81,"/pitchEnvelope/levels/0":60}"#.as_slice()
        )
        .unwrap()
    );
}

// M2-103 §11.1: a `partial` that cannot be one change, a pointer inside another or
// too many, is told as a `full` of the data as it is.
#[test]
fn partial_updates_that_cannot_fold_are_told_as_a_full() {
    let one = |p: &str| PartialUpdate::new().with(pointer(p), PartialValue::Integer(1));
    assert!(crate::server::merged(&one("/a"), &one("/b")).is_some());
    assert!(crate::server::merged(&one("/a"), &one("/a")).is_some());
    assert!(crate::server::merged(&one(""), &one("/a")).is_none());
    assert!(crate::server::merged(&one("/a/b"), &one("/a")).is_none());
    let (mut link, target) = subscribed_link(1, custom("X-ProgramEdit"), Some("abcd"));
    let first = collected(|out| {
        link.resp
            .change(&mut link.store, &target, one("/lfoSpeed"), link.now, out)
    })
    .map(|((), v)| v)
    .unwrap();
    for n in 0..70 {
        collected(|out| {
            link.resp.change(
                &mut link.store,
                &target,
                one(&format!("/p{n}")),
                link.now,
                out,
            )
        })
        .map(|((), v)| v)
        .unwrap();
    }
    let sent = reply_to_update(&mut link, request_id(&first), PeStatus::Ok);
    let updates = updates_of(&sent);
    let (PeSubscription::Update { command, .. }, body) = &updates[0] else {
        panic!("not an update");
    };
    // The data as it is: a `full` when it fits one chunk, a `notify` when not.
    match command {
        PeUpdateCommand::Full => {
            let held = link.store.get(&target).unwrap().to_json().unwrap();
            assert_eq!(PeJson::try_from(body.as_slice()).unwrap(), held);
        }
        other => assert_eq!(*other, PeUpdateCommand::Notify),
    }
    assert_ne!(*command, PeUpdateCommand::Partial);
}

// M2-103 §11.5: the End of a Subscription is told even when updates wait; it takes
// their place.
#[test]
fn an_end_goes_after_the_replies_and_replaces_queued_updates() {
    let (mut link, target) = subscribed_link(1, StandardResource::ChannelList, None);
    let first = collected(|out| {
        link.resp
            .publish(&mut link.store, &target, channels(1), link.now, out)
    })
    .map(|((), v)| v)
    .unwrap();
    collected(|out| {
        link.resp
            .publish(&mut link.store, &target, channels(2), link.now, out)
    })
    .map(|((), v)| v)
    .unwrap();
    let id = link.resp.subscriptions().next().unwrap().0.clone();
    let ended = collected(|out| {
        link.resp
            .end_subscription(&mut link.store, &id, link.now, out)
    });
    assert!(chunks_of(&ended).is_empty(), "no Request ID is free");
    assert_eq!(link.resp.queued(Muid::new(OURS).unwrap()), 1);
    let sent = reply_to_update(&mut link, request_id(&first), PeStatus::Ok);
    let updates = updates_of(&sent);
    assert!(matches!(
        updates.as_slice(),
        [(
            PeSubscription::End {
                ended_by: Some(PeEndedBy::Responder),
                ..
            },
            _
        )]
    ));
}

// M2-103 §12.2.1: a Timeout Wait ACK for a Subscription message adds its period to
// the time the Responder waits for the reply.
#[test]
fn a_timeout_wait_extends_the_wait_for_a_reply_to_an_update() {
    let (mut link, target) = subscribed_link(1, StandardResource::ChannelList, None);
    let sent = collected(|out| {
        link.resp
            .publish(&mut link.store, &target, channels(1), link.now, out)
    })
    .map(|((), v)| v)
    .unwrap();
    let before = link.resp.deadline().unwrap();
    let signal = PeSignal::TimeoutWait {
        request_id: request_id(&sent),
        wait: TimeoutWait::new(30).unwrap(),
        chunk: None,
    };
    collected(|out| {
        link.resp.on_message(
            &mut link.store,
            &signal_message(PeTransaction::Subscription, signal),
            link.now,
            out,
        )
    });
    assert_eq!(
        link.resp.deadline().unwrap(),
        before + Duration::from_secs(3)
    );
}

// M2-103 §11.2: a Terminate NAK of a Subscription message frees its Request ID.
#[test]
fn a_terminate_of_an_update_frees_its_request_id() {
    let (mut link, target) = subscribed_link(1, StandardResource::ChannelList, None);
    let sent = collected(|out| {
        link.resp
            .publish(&mut link.store, &target, channels(1), link.now, out)
    })
    .map(|((), v)| v)
    .unwrap();
    collected(|out| {
        link.resp
            .publish(&mut link.store, &target, channels(2), link.now, out)
    })
    .map(|((), v)| v)
    .unwrap();
    let signal = PeSignal::Terminate {
        request_id: request_id(&sent),
        by: PeTerminator::Initiator,
    };
    let after = collected(|out| {
        link.resp.on_message(
            &mut link.store,
            &signal_message(PeTransaction::Subscription, signal),
            link.now,
            out,
        )
    });
    assert_eq!(updates_of(&after).len(), 1);
}

// M2-103 §5.3, M2-101 §8.5: a peer takes at most 127 Subscription messages at
// once, each under a distinct Request ID of the 128; the update after them waits
// in the queue, and goes when a reply frees an ID.
#[test]
fn the_update_past_the_peers_count_waits_for_a_reply_and_then_goes() {
    let most = SimultaneousRequests::MAX;
    let (mut link, target) = subscribed_link(most, StandardResource::ChannelList, None);
    for _ in 1..=most {
        let made = collected(|out| {
            link.init.subscribe(
                &ResourceGet::new(target.clone()).encoded(PeEncoding::Ascii),
                link.now,
                out,
            )
        });
        link.call(made);
    }
    assert_eq!(link.resp.subscriptions().count(), usize::from(most) + 1);
    let sent = collected(|out| {
        link.resp
            .publish(&mut link.store, &target, channels(1), link.now, out)
    })
    .map(|((), v)| v)
    .unwrap();
    let mut ids: Vec<u8> = chunks_of(&sent)
        .iter()
        .map(|(_, c)| c.request_id().get())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), usize::from(most), "127 distinct Request IDs");
    assert_eq!(
        link.resp.queued(Muid::new(OURS).unwrap()),
        1,
        "the 128th waits"
    );
    let after = reply_to_update(&mut link, request_id(&sent), PeStatus::Ok);
    assert_eq!(updates_of(&after).len(), 1, "it goes when one completes");
    assert_eq!(link.resp.queued(Muid::new(OURS).unwrap()), 0);
}

// M2-103 §7.5: a `full` update of binary data carries the media type, and the
// Initiator holds the bytes.
#[test]
fn a_full_update_of_binary_data_carries_its_media_type() {
    let (mut link, target) = subscribed_link(4, custom("X-Blob"), None);
    let new = blob_bytes(40);
    let actions = collected(|out| {
        link.resp.publish(
            &mut link.store,
            &target,
            blob_data("X-Blob", &new),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    let updates = updates_of(&actions);
    let [(PeSubscription::Update { media_type, .. }, _)] = updates.as_slice() else {
        panic!("{updates:?}");
    };
    assert_eq!(*media_type, Some(octets()));
    link.publish(actions);
    let (_, held, how) = link.updates().pop().unwrap();
    assert_eq!(how, UpdateKind::Full);
    assert_eq!(held, blob_data("X-Blob", &new));
}
