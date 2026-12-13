//! Tests of the client subscription.

use crate::encoding::PeEncoding;
use crate::header::PartialUpdate;
use crate::header::PartialValue;
use crate::header::PeEndedBy;
use crate::header::PeHeader;
use crate::header::PeJson;
use crate::header::PeUpdateCommand;
use crate::status::PeStatus;
use crate::testing::*;
use crate::*;
use tutti_midi_ci::CiMessage;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::property_exchange;
use tutti_midi_testing::collected;

// M2-103 §11.1: a `full` update of a Simple Property Resource is the value, which is
// the whole Property Data (§11.1.1).
/// Spec: m2-103/11.1.1#3
#[test]
fn a_full_update_of_a_simple_resource_is_its_value() {
    let (mut script, id) = subscribed_script();
    script.events.clear();
    script.subscription(5, update(PeUpdateCommand::Full, &id), b"true");
    assert!(matches!(
        script.events.as_slice(),
        [ResourceEvent::Updated {
            data: PeData::LocalOn(true),
            how: UpdateKind::Full,
            ..
        }]
    ));
}

// M2-103 §11.2: an Initiator that receives a `partial` or a `full` it cannot handle
// replies with success and Gets the Resource to stay in step.
/// Spec: m2-103/11.2#3
#[test]
fn an_update_that_cannot_be_applied_is_answered_and_the_resource_got_again() {
    let (mut script, id) = subscribed_script();
    script.events.clear();
    let gets = sent_gets(&script);
    let replied_with = |script: &Script| {
        script.sent.iter().rev().find_map(|m| match m {
            CiMessage::PropertyExchange(property_exchange::Message {
                message: PeCiMessage::Chunk { kind, chunk },
                ..
            }) if *kind == PeMessageKind::SUBSCRIPTION_REPLY => {
                match PeHeader::try_from(chunk.header()) {
                    Ok(PeHeader::Reply(r)) => Some(r.status),
                    _ => None,
                }
            }
            _ => None,
        })
    };
    // The pointer names no place in a boolean.
    script.subscription(
        6,
        update(PeUpdateCommand::Partial, &id),
        br#"{"/nowhere":1}"#,
    );
    assert_eq!(replied_with(&script), Some(PeStatus::Ok));
    assert_eq!(sent_gets(&script), gets + 1);
    let get_id = script.last_get_id();
    script.reply(get_id, PeStatus::Ok, None, &PeJson::Bool(true));
    assert!(matches!(
        script.events.as_slice(),
        [ResourceEvent::Updated {
            data: PeData::LocalOn(true),
            how: UpdateKind::Refreshed,
            ..
        }]
    ));
    // The same for a `full` whose data is not the Resource's, and for `notify`.
    script.events.clear();
    script.sent.clear();
    script.subscription(7, update(PeUpdateCommand::Full, &id), b"\"yes\"");
    assert_eq!(replied_with(&script), Some(PeStatus::Ok));
    assert_eq!(sent_gets(&script), 1);
    script.subscription(8, update(PeUpdateCommand::Notify, &id), b"");
    assert_eq!(sent_gets(&script), 2);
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
