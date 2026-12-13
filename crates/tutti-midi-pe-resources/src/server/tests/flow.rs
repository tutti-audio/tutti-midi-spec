//! Tests of the server flow.

use crate::testing::*;
use crate::*;
use std::time::Duration;
use tutti_midi_ci::CiMessage;
use tutti_midi_ci::Decoded;
use tutti_midi_ci::Initiator;
use tutti_midi_ci::MaxSysexSize;
use tutti_midi_ci::Muid;
use tutti_midi_ci::PE_TIMEOUT;
use tutti_midi_ci::PeCall;
use tutti_midi_ci::PeChunk;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::PeEncoding;
use tutti_midi_ci::PeFlowControl;
use tutti_midi_ci::PeHeader;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::PeRequestId;
use tutti_midi_ci::PeSet;
use tutti_midi_ci::PeSetScope;
use tutti_midi_ci::PeSignal;
use tutti_midi_ci::PeStatus;
use tutti_midi_ci::PeTerminator;
use tutti_midi_ci::PeTransaction;
use tutti_midi_ci::ResourceName;
use tutti_midi_ci::TimeoutWait;
use tutti_midi_ci::split_message;
use tutti_midi_ci::testing::OURS;
use tutti_midi_test_support::collected;

// M2-103 Table 15, §15.2: 406 is Flow Control that is not supported.
/// Spec: m2-103/15.2#3
#[test]
fn the_responder_answers_406_for_flow_control_it_does_not_do() {
    let mut raw = Raw::new();
    let mut get = pe_get("DeviceInfo");
    get.flow_control = PeFlowControl::On;
    assert_eq!(
        raw.status(PeCall::Get(get)),
        PeStatus::FlowControlUnsupported
    );
}

// M2-103 §8.7, M2-109 §2.3 Table: Set LocalOn, then Get it.
/// Spec: m2-109/2.2#1, m2-109/2.3#1
#[test]
fn set_replaces_the_data_and_get_reads_it_back() {
    let mut link = Link::new(store(), 256);
    let set = ResourceSet::full(target(StandardResource::LocalOn), PeData::LocalOn(true)).unwrap();
    let made = collected(|out| link.init.set(&set, link.now, out));
    let call = link.call(made);
    assert_eq!(link.set_result(call), Ok(PeStatus::Ok));
    assert!(matches!(
        link.served.last(),
        Some(ResponderEvent::Changed {
            how: PeSetScope::Whole,
            ..
        })
    ));
    let made = collected(|out| {
        link.init
            .get(&get(StandardResource::LocalOn), link.now, out)
    });
    let call = link.call(made);
    assert_eq!(link.got(call), Ok(PeData::LocalOn(true)));
}

fn acks_and_naks(actions: &[ResponderAction]) -> Vec<PeSignal> {
    actions
        .iter()
        .filter_map(|a| match a {
            ResponderAction::Send(CiMessage::Ack { ack, .. }) => {
                PeSignal::from_ack(ack).map(|(_, s)| s)
            }
            ResponderAction::Send(CiMessage::Nak { nak, .. }) => {
                PeSignal::from_nak(nak).map(|(_, s)| s)
            }
            _ => None,
        })
        .collect()
}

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

/// A link whose ChannelList is long enough for several chunks.
fn long_channel_link() -> Link {
    let mut link = Link::new(store(), 128);
    let many: Vec<PeChannelEntry> = (1..=12)
        .map(|n| channel(n, &format!("Channel number {n}")))
        .collect();
    collected(|out| {
        link.resp.publish(
            &mut link.store,
            &crate::testing::target(StandardResource::ChannelList),
            PeData::ChannelList(EntryList::new(many)),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    link
}

// M2-103 §15.2: under Flow Control the Responder sends a chunk, waits for the ACK that
// asks for the next, and the last chunk needs its ACK too.
/// Spec: m2-103/15.2#1, m2-101/8.8#1
#[test]
fn a_flow_controlled_reply_goes_a_chunk_for_each_ack() {
    let mut link = long_channel_link();
    let mark = link.wire.len();
    let made = collected(|out| {
        link.init.get(
            &get(StandardResource::ChannelList).flow_controlled(),
            link.now,
            out,
        )
    });
    let call = link.call(made);
    let Ok(PeData::ChannelList(list)) = link.got(call) else {
        panic!("{:?}", link.events);
    };
    assert_eq!(list.as_slice().len(), 12);
    // After the inquiry the wire alternates: a chunk, its ACK, a chunk, its ACK.
    let flow: Vec<bool> = link.wire[mark + 1..]
        .iter()
        .map(|(to_resp, _)| *to_resp)
        .collect();
    assert!(flow.len() >= 6, "several chunks: {flow:?}");
    for (at, to_resp) in flow.iter().enumerate() {
        assert_eq!(*to_resp, at % 2 == 1, "{flow:?}");
    }
    assert_eq!(flow.last(), Some(&true), "the last chunk is ACKed");
}

/// The first chunk of a flow-controlled Get of the long ChannelList, and the link.
fn started_stream() -> (Link, PeChunk) {
    let mut link = long_channel_link();
    let sent = inquire(
        &mut link,
        PeMessageKind::GET_INQUIRY,
        9,
        flow_get("ChannelList"),
        &[],
    );
    let chunks = chunks_of(&sent);
    assert_eq!(chunks.len(), 1, "one chunk until it is ACKed");
    (link, chunks[0].1.clone())
}

// M2-103 §15.4: a NAK that asks for the last chunk again gets it again, to three times;
// a fourth ends the transaction (§15.5).
/// Spec: m2-103/15.4#1
#[test]
fn a_resend_nak_gets_the_last_chunk_again() {
    let (mut link, first) = started_stream();
    let resend = || {
        signal_message(
            PeTransaction::Get,
            PeSignal::Resend {
                request_id: PeRequestId::new(9).unwrap(),
                last_good: None,
            },
        )
    };
    for _ in 0..3 {
        let again = collected(|out| {
            link.resp
                .on_message(&mut link.store, &resend(), link.now, out)
        });
        let chunks = chunks_of(&again);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].1, first);
    }
    let end = collected(|out| {
        link.resp
            .on_message(&mut link.store, &resend(), link.now, out)
    });
    assert!(chunks_of(&end).is_empty());
    assert!(matches!(
        acks_and_naks(&end).as_slice(),
        [PeSignal::Terminate {
            by: PeTerminator::Responder,
            ..
        }]
    ));
    assert!(link.resp.deadline().is_none());
}

// M2-103 §15.5: a chunk with no ACK in 3 seconds is sent again; after three repeats the
// Responder fails with a Terminate NAK.
/// Spec: m2-103/15.5#2, m2-103/15.5#3
#[test]
fn a_chunk_with_no_ack_is_sent_again_three_times_and_then_terminated() {
    let (mut link, first) = started_stream();
    let mut now = link.now;
    for _ in 0..3 {
        now += PE_TIMEOUT + Duration::from_millis(1);
        let again = collected(|out| link.resp.on_timeout(&mut link.store, now, out));
        let chunks = chunks_of(&again);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].1, first);
    }
    now += PE_TIMEOUT + Duration::from_millis(1);
    let end = collected(|out| link.resp.on_timeout(&mut link.store, now, out));
    assert!(matches!(
        acks_and_naks(&end).as_slice(),
        [PeSignal::Terminate {
            by: PeTerminator::Responder,
            ..
        }]
    ));
    assert!(link.resp.deadline().is_none());
}

// M2-103 §15.1: an ACK asks for the chunk after the one it names; an ACK of an
// earlier chunk is a repeat and sends nothing.
#[test]
fn an_ack_sends_the_next_chunk_and_a_repeat_sends_nothing() {
    let (mut link, _) = started_stream();
    let ack = |n: u16| {
        signal_message(
            PeTransaction::Get,
            PeSignal::SendNext {
                request_id: PeRequestId::new(9).unwrap(),
                chunk: tutti_midi_ci::ChunkNo::new(n).unwrap(),
            },
        )
    };
    let second = collected(|out| {
        link.resp
            .on_message(&mut link.store, &ack(1), link.now, out)
    });
    let chunks = chunks_of(&second);
    assert_eq!(chunks.len(), 1);
    assert_eq!(
        chunks[0].1.position(),
        tutti_midi_ci::ChunkPosition::Number(tutti_midi_ci::ChunkNo::new(2).unwrap())
    );
    assert!(
        chunks_of(&collected(|out| link.resp.on_message(
            &mut link.store,
            &ack(1),
            link.now,
            out
        )))
        .is_empty()
    );
}

// M2-103 §15.3: a Set under Flow Control is ACKed a chunk at a time except the
// last, which the reply to the Set acknowledges.
#[test]
fn a_set_under_flow_control_is_acked_a_chunk_at_a_time() {
    let mut link = Link::new(store(), 192);
    let bytes = blob_bytes(400);
    let target = crate::testing::target(custom("X-BigBlob"));
    let set = ResourceSet::full(target.clone(), blob_data("X-BigBlob", &bytes))
        .unwrap()
        .encoded(PeEncoding::Mcoded7);
    let mark = link.wire.len();
    let made = collected(|out| link.init.set(&set, link.now, out));
    let call = link.call(made);
    assert_eq!(link.set_result(call), Ok(PeStatus::Ok));
    assert_eq!(
        link.store.get(&target),
        Some(&blob_data("X-BigBlob", &bytes))
    );
    let from_resp = link.wire[mark..]
        .iter()
        .filter(|(destination, _)| !*destination)
        .count();
    let to_resp = link.wire[mark..]
        .iter()
        .filter(|(destination, _)| *destination)
        .count();
    // One ACK for each chunk but the last, and the reply.
    assert_eq!(
        to_resp, from_resp,
        "chunks sent: {to_resp}, answers {from_resp}"
    );
    assert!(to_resp >= 4);
}

// M2-103 §15.3, Table 15: a Set that does not use Flow Control on a Resource with
// `fcOnSet` is 407, and one that does on a Resource without it is 406.
/// Spec: m2-103/15.3#2, m2-103/15.3#3, m2-101/8.10#1, m2-103/7.4#5
#[test]
fn a_set_answers_407_without_flow_control_and_406_with_it_unasked() {
    let mut raw = Raw::new();
    let body = blob_bytes(20);
    let set = |name: &str, flow: PeFlowControl| {
        let mut set = PeSet::new(ResourceName::new(name).unwrap(), body.clone());
        set.media_type = Some(octets());
        set.encoding = PeEncoding::Mcoded7;
        set.flow_control = flow;
        PeCall::Set(set)
    };
    assert_eq!(
        raw.status(set("X-BigBlob", PeFlowControl::Off)),
        PeStatus::FlowControlRequired
    );
    assert_eq!(
        raw.status(set("X-Blob", PeFlowControl::On)),
        PeStatus::FlowControlUnsupported
    );
    assert_eq!(raw.status(set("X-Blob", PeFlowControl::Off)), PeStatus::Ok);
    assert_eq!(
        raw.status(set("X-BigBlob", PeFlowControl::On)),
        PeStatus::Ok
    );
}

// M2-103 §12.2.1: a Responder that cannot answer in time sends an ACK that asks the
// Initiator to wait, and answers when it can.
/// Spec: m2-103/12.2.1#1, m2-103/12.2#1
#[test]
fn a_busy_resource_is_answered_with_a_timeout_wait_and_then_the_reply() {
    let mut link = Link::new(store(), 256);
    let device = crate::testing::target(StandardResource::DeviceInfo);
    link.resp
        .mark_busy(device.clone(), TimeoutWait::new(20).unwrap());
    let start = link.now;
    let made = collected(|out| {
        link.init
            .get(&get(StandardResource::DeviceInfo), link.now, out)
    });
    let call = link.call(made);
    assert!(
        !link
            .events
            .iter()
            .any(|e| matches!(e, ResourceEvent::Got { call: c, .. } if *c == call)),
        "no reply yet"
    );
    assert!(
        link.served
            .iter()
            .any(|e| matches!(e, ResponderEvent::Deferred { .. }))
    );
    // The Initiator's wait is the 3 seconds and the 2 the ACK asked for.
    assert_eq!(
        link.init.deadline(),
        Some(start + PE_TIMEOUT + Duration::from_secs(2))
    );
    let sent = collected(|out| link.resp.ready(&mut link.store, &device, link.now, out));
    link.publish(sent);
    assert_eq!(link.got(call), Ok(PeData::DeviceInfo(device_info())));
}

// M2-103 §12.2.1: while the Resource stays busy the Responder asks for more time
// before the Initiator's wait is over.
#[test]
fn a_responder_asks_again_while_the_resource_stays_busy() {
    let mut link = Link::new(store(), 256);
    let device = crate::testing::target(StandardResource::DeviceInfo);
    link.resp.mark_busy(device, TimeoutWait::new(20).unwrap());
    let made = collected(|out| {
        link.init
            .get(&get(StandardResource::DeviceInfo), link.now, out)
    });
    link.call(made);
    let again = collected(|out| {
        link.resp
            .on_timeout(&mut link.store, link.now + Duration::from_secs(2), out)
    });
    assert!(matches!(
        acks_and_naks(&again).as_slice(),
        [PeSignal::TimeoutWait { wait, .. }] if wait.get() == 20
    ));
    // A Resource that is not busy is answered at once.
    let other = collected(|out| {
        link.init
            .get(&get(StandardResource::LocalOn), link.now, out)
    });
    let call = link.call(other);
    assert!(link.got(call).is_ok());
}

// M2-103 §12.2.1: a Set for a busy Resource waits too, and is made when it is ready.
#[test]
fn a_set_for_a_busy_resource_is_held_until_it_is_ready() {
    let mut link = Link::new(store(), 256);
    let local_on = crate::testing::target(StandardResource::LocalOn);
    link.resp
        .mark_busy(local_on.clone(), TimeoutWait::new(10).unwrap());
    let set = ResourceSet::full(local_on.clone(), PeData::LocalOn(true)).unwrap();
    let made = collected(|out| link.init.set(&set, link.now, out));
    let call = link.call(made);
    assert_eq!(link.store.get(&local_on), Some(&PeData::LocalOn(false)));
    let sent = collected(|out| link.resp.ready(&mut link.store, &local_on, link.now, out));
    link.publish(sent);
    assert_eq!(link.set_result(call), Ok(PeStatus::Ok));
    assert_eq!(link.store.get(&local_on), Some(&PeData::LocalOn(true)));
}

fn terminate_message(transaction: PeTransaction, id: u8) -> Decoded {
    signal_message(
        transaction,
        PeSignal::Terminate {
            request_id: PeRequestId::new(id).unwrap(),
            by: PeTerminator::Initiator,
        },
    )
}

/// The chunks of a Set of X-Blob, of three or more chunks, from the Initiator.
fn blob_set_chunks() -> Vec<PeChunk> {
    let mut request = tutti_midi_ci::PeRequest::new(ResourceName::new("X-Blob").unwrap());
    request.mutual_encoding = Some(PeEncoding::Mcoded7);
    request.media_type = Some(octets());
    let body = tutti_midi_ci::mcoded7::encode_vec(&blob_bytes(400));
    let chunks = split_message(
        PeRequestId::new(5).unwrap(),
        &PeHeader::Request(request),
        &body,
        MaxSysexSize::new(192).unwrap(),
    )
    .unwrap();
    assert!(chunks.len() >= 3);
    chunks
}

fn send_set_chunks(link: &mut Link, chunks: &[PeChunk]) -> Vec<ResponderAction> {
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend(collected(|out| {
            link.resp.on_message(
                &mut link.store,
                &pe_message(PeCiMessage::Chunk {
                    kind: PeMessageKind::SET_INQUIRY,
                    chunk: chunk.clone(),
                }),
                link.now,
                out,
            )
        }));
    }
    out
}

// M2-103 §12.1.2: on a Terminate NAK of a Set, the side that expects the chunks, the
// Responder, stops expecting the rest of the Request Id, and no reply follows: the
// Set is never made.
/// Spec: m2-103/12.1.2#3, m2-103/12.1.2#4
#[test]
fn a_terminate_nak_of_a_set_stops_the_responder_expecting_chunks() {
    let target = crate::testing::target(custom("X-Blob"));
    let chunks = blob_set_chunks();
    let before = store().get(&target).cloned();
    // All the chunks make the Set.
    let mut whole = Link::new(store(), 192);
    send_set_chunks(&mut whole, &chunks);
    assert_ne!(whole.store.get(&target).cloned(), before);
    // The NAK after the first one leaves the data as it was, and nothing is sent.
    let mut link = Link::new(store(), 192);
    send_set_chunks(&mut link, &chunks[..1]);
    let answer = collected(|out| {
        link.resp.on_message(
            &mut link.store,
            &terminate_message(PeTransaction::Set, 5),
            link.now,
            out,
        )
    });
    assert!(answer.is_empty(), "a reply to the NAK: {answer:?}");
    let rest = send_set_chunks(&mut link, &chunks[1..]);
    assert!(
        chunks_of(&rest).is_empty(),
        "a reply to a Set that was terminated"
    );
    assert_eq!(link.store.get(&target).cloned(), before);
}

// M2-103 §12.1.2, §12.2.3: on the Initiator's Terminate NAK of a Get, or its NAK that
// a timeout has occurred, the Responder stops sending chunks of that Request Id, and
// answers the NAK with nothing: the Transaction is concluded.
/// Spec: m2-103/12.1.2#2, m2-103/12.1.2#4, m2-103/12.2.3#2
#[test]
fn a_nak_that_ends_a_get_stops_the_chunks_and_gets_no_reply() {
    let next = |n: u16| {
        signal_message(
            PeTransaction::Get,
            PeSignal::SendNext {
                request_id: PeRequestId::new(9).unwrap(),
                chunk: tutti_midi_ci::ChunkNo::new(n).unwrap(),
            },
        )
    };
    // Without a NAK the ACK of chunk 1 draws chunk 2.
    let (mut link, _) = started_stream();
    assert_eq!(
        chunks_of(&collected(|out| link.resp.on_message(
            &mut link.store,
            &next(1),
            link.now,
            out
        )))
        .len(),
        1
    );
    for signal in [
        PeSignal::Terminate {
            request_id: PeRequestId::new(9).unwrap(),
            by: PeTerminator::Initiator,
        },
        PeSignal::TimedOut {
            request_id: PeRequestId::new(9).unwrap(),
        },
    ] {
        let (mut link, _) = started_stream();
        let answer = collected(|out| {
            link.resp.on_message(
                &mut link.store,
                &signal_message(PeTransaction::Get, signal),
                link.now,
                out,
            )
        });
        assert!(answer.is_empty(), "{signal:?} was answered: {answer:?}");
        assert!(link.resp.deadline().is_none(), "{signal:?}: still timed");
        let after = collected(|out| {
            link.resp
                .on_message(&mut link.store, &next(1), link.now, out)
        });
        assert!(chunks_of(&after).is_empty(), "{signal:?}");
    }
}
