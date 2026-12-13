//! Tests.

use crate::encoding::Mutual;
use crate::header;
use crate::header::PartialUpdate;
use crate::header::PartialValue;
use crate::header::UpdateCommand;
use crate::status;
use crate::status::PE_TIMEOUT;
use crate::status::Signal;
use crate::testing::*;
use crate::*;
use std::time::Duration;
use tutti_midi_ci::Muid;
use tutti_midi_ci::SimultaneousRequests;
use tutti_midi_ci::TimeoutWait;
use tutti_midi_ci::property_exchange as ci_property_exchange;
use tutti_midi_ci::property_exchange::Party;
use tutti_midi_ci::testing::OURS;
use tutti_midi_testing::collected;

// M2-103 §12.2: a Subscription message nobody replied to is given up after the
// timeout, which frees its Request ID for what waits.
#[test]
fn a_timeout_frees_the_request_id_for_the_queue() {
    let (mut link, target) = subscribed_link(1, StandardResource::ChannelList, None);
    collected(|out| {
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
    assert!(link.resp.deadline().is_some());
    let later = link.now + PE_TIMEOUT + Duration::from_millis(1);
    let sent = collected(|out| link.resp.on_timeout(&mut link.store, later, out));
    assert_eq!(updates_of(&sent).len(), 1);
    assert_eq!(link.resp.queued(Muid::new(OURS).unwrap()), 0);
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
    let sent = reply_to_update(&mut link, request_id(&first), status::Code::Ok);
    let updates = updates_of(&sent);
    assert_eq!(updates.len(), 1);
    let (header::Subscription::Update { command, .. }, body) = &updates[0] else {
        panic!("not an update");
    };
    assert_eq!(*command, UpdateCommand::Full);
    assert_eq!(
        header::Json::try_from(body.as_slice()).unwrap(),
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
    let sent = reply_to_update(&mut link, request_id(&first), status::Code::Ok);
    let updates = updates_of(&sent);
    let (header::Subscription::Update { command, .. }, body) = &updates[0] else {
        panic!("not an update");
    };
    assert_eq!(*command, UpdateCommand::Partial);
    assert_eq!(
        header::Json::try_from(body.as_slice()).unwrap(),
        header::Json::try_from(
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
    let sent = reply_to_update(&mut link, request_id(&first), status::Code::Ok);
    let updates = updates_of(&sent);
    let (header::Subscription::Update { command, .. }, body) = &updates[0] else {
        panic!("not an update");
    };
    // The data as it is: a `full` when it fits one chunk, a `notify` when not.
    match command {
        UpdateCommand::Full => {
            let held = link.store.get(&target).unwrap().to_json().unwrap();
            assert_eq!(header::Json::try_from(body.as_slice()).unwrap(), held);
        }
        other => assert_eq!(*other, UpdateCommand::Notify),
    }
    assert_ne!(*command, UpdateCommand::Partial);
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
    let sent = reply_to_update(&mut link, request_id(&first), status::Code::Ok);
    let updates = updates_of(&sent);
    assert!(matches!(
        updates.as_slice(),
        [(
            header::Subscription::End {
                ended_by: Some(Party::Responder),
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
    let signal = Signal::TimeoutWait {
        request_id: request_id(&sent),
        wait: TimeoutWait::new(30).unwrap(),
        chunk: None,
    };
    collected(|out| {
        link.resp.on_message(
            &mut link.store,
            &signal_message(ci_property_exchange::Transaction::Subscription, signal),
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
    let signal = Signal::Terminate {
        request_id: request_id(&sent),
        by: Party::Initiator,
    };
    let after = collected(|out| {
        link.resp.on_message(
            &mut link.store,
            &signal_message(ci_property_exchange::Transaction::Subscription, signal),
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
                &ResourceGet::new(target.clone()).encoded(Mutual::Ascii),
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
    let after = reply_to_update(&mut link, request_id(&sent), status::Code::Ok);
    assert_eq!(updates_of(&after).len(), 1, "it goes when one completes");
    assert_eq!(link.resp.queued(Muid::new(OURS).unwrap()), 0);
}
