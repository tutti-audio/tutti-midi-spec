//! Tests of the server flow.

use crate::resource::Defined;
use crate::resource::list::EntryList;
use crate::responder::Action;
use crate::responder::Event;
use tutti_midi_ci::property_exchange;

use crate::chunk::FlowControl;
use crate::chunk::split_message;
use crate::encoding::Mutual;
use crate::header;
use crate::header::ResourceName;
use crate::resource::channels;
use crate::status;
use crate::status::Signal;
use crate::status::TIMEOUT;
use crate::testing::*;
use crate::transaction;
use crate::*;
use std::time::Duration;
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::management;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::message::Decoded;
use tutti_midi_ci::property_exchange as ci_property_exchange;
use tutti_midi_ci::property_exchange::Chunk;
use tutti_midi_ci::property_exchange::MessageKind;
use tutti_midi_ci::property_exchange::RequestId;
use tutti_midi_ci::property_exchange::Role;
use tutti_midi_ci::timeout;
use tutti_midi_testing::collected;

// M2-103 Table 15, §15.2: 406 is Flow Control that is not supported.
/// Spec: m2-103/15.2#3
#[test]
fn the_responder_answers_406_for_flow_control_it_does_not_do() {
    let mut raw = Raw::new();
    let mut get = pe_get("DeviceInfo");
    get.flow_control = FlowControl::On;
    assert_eq!(
        raw.status(transaction::Inquiry::Get(get)),
        status::Code::FlowControlNotSupported
    );
}

fn acks_and_naks(actions: &[Action]) -> Vec<Signal> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Send(ci_message::Message::Management(management::Message::Ack(
                management::Ack { ack, .. },
            ))) => Signal::from_ack(ack).map(|(_, s)| s),
            Action::Send(ci_message::Message::Management(management::Message::Nak(
                management::Nak { nak, .. },
            ))) => Signal::from_nak(nak).map(|(_, s)| s),
            _ => None,
        })
        .collect()
}

/// A link whose ChannelList is long enough for several chunks.
fn long_channel_link() -> Link {
    let mut link = Link::new(store(), 128);
    let many: Vec<channels::Entry> = (1..=12)
        .map(|n| channel(n, &format!("Channel number {n}")))
        .collect();
    collected(|out| {
        link.responder.full(
            &mut link.store,
            &crate::testing::target(Defined::ChannelList),
            property::Data::ChannelList(EntryList::new(many)),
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
/// Spec: m2-103/15.2#1, m2-101/8.8#1, m2-103/15#2
#[test]
fn a_flow_controlled_reply_goes_a_chunk_for_each_ack() {
    let mut link = long_channel_link();
    let mark = link.wire.len();
    let made = collected(|out| {
        link.init.get(
            &get(Defined::ChannelList).with_flow_control(FlowControl::On),
            link.now,
            out,
        )
    });
    let call = link.inquiry(made);
    let Ok(property::Data::ChannelList(list)) = link.got(call) else {
        panic!("{:?}", link.events);
    };
    assert_eq!(list.as_slice().len(), 12);
    // After the inquiry the wire alternates: a chunk, its ACK, a chunk, its ACK.
    let flow: Vec<bool> = link.wire[mark + 1..]
        .iter()
        .map(|(to_responder, _)| *to_responder)
        .collect();
    assert!(flow.len() >= 6, "several chunks: {flow:?}");
    for (at, to_responder) in flow.iter().enumerate() {
        assert_eq!(*to_responder, at % 2 == 1, "{flow:?}");
    }
    assert_eq!(flow.last(), Some(&true), "the last chunk is ACKed");
}

/// The first chunk of a flow-controlled Get of the long ChannelList, and the link.
fn started_stream() -> (Link, Chunk) {
    let mut link = long_channel_link();
    let sent = inquire(
        &mut link,
        MessageKind::GET_INQUIRY,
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
#[test]
fn a_resend_nak_gets_the_last_chunk_again() {
    let (mut link, first) = started_stream();
    let resend = || {
        signal_message(
            ci_property_exchange::Transaction::Get,
            Signal::ResendMostRecentChunk {
                request_id: RequestId::new(9).unwrap(),
                last_good: None,
            },
        )
    };
    for _ in 0..3 {
        let again = collected(|out| {
            link.responder
                .on_message(&mut link.store, &resend(), link.now, out)
        });
        let chunks = chunks_of(&again);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].1, first);
    }
    let end = collected(|out| {
        link.responder
            .on_message(&mut link.store, &resend(), link.now, out)
    });
    assert!(chunks_of(&end).is_empty());
    assert!(matches!(
        acks_and_naks(&end).as_slice(),
        [Signal::Terminate {
            ended_by: Role::Responder,
            ..
        }]
    ));
    assert!(link.responder.deadline().is_none());
}

// M2-103 §15.5: a chunk with no ACK in 3 seconds is sent again; after three repeats the
// Responder fails with a Terminate NAK.
/// Spec: m2-103/15.5#2, m2-103/15.5#3, m2-103/15.5#1
#[test]
fn a_chunk_with_no_ack_is_sent_again_three_times_and_then_terminated() {
    let (mut link, first) = started_stream();
    let mut now = link.now;
    for _ in 0..3 {
        now += TIMEOUT + Duration::from_millis(1);
        let again = collected(|out| link.responder.on_timeout(&mut link.store, now, out));
        let chunks = chunks_of(&again);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].1, first);
    }
    now += TIMEOUT + Duration::from_millis(1);
    let end = collected(|out| link.responder.on_timeout(&mut link.store, now, out));
    assert!(matches!(
        acks_and_naks(&end).as_slice(),
        [Signal::Terminate {
            ended_by: Role::Responder,
            ..
        }]
    ));
    assert!(link.responder.deadline().is_none());
}

// M2-103 §15.1: an ACK asks for the chunk after the one it names; an ACK of an
// earlier chunk is a repeat and sends nothing.
#[test]
fn an_ack_sends_the_next_chunk_and_a_repeat_sends_nothing() {
    let (mut link, _) = started_stream();
    let ack = |n: u16| {
        signal_message(
            ci_property_exchange::Transaction::Get,
            Signal::SendNextChunks {
                request_id: RequestId::new(9).unwrap(),
                chunk: tutti_midi_ci::property_exchange::ChunkNumber::new(n).unwrap(),
            },
        )
    };
    let second = collected(|out| {
        link.responder
            .on_message(&mut link.store, &ack(1), link.now, out)
    });
    let chunks = chunks_of(&second);
    assert_eq!(chunks.len(), 1);
    assert_eq!(
        chunks[0].1.number_of_this_chunk(),
        tutti_midi_ci::property_exchange::NumberOfThisChunk::Number(
            tutti_midi_ci::property_exchange::ChunkNumber::new(2).unwrap()
        )
    );
    assert!(
        chunks_of(&collected(|out| link.responder.on_message(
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
    let set = inquiry::Set::full(target.clone(), blob_data("X-BigBlob", &bytes))
        .unwrap()
        .with_mutual_encoding(Mutual::Mcoded7);
    let mark = link.wire.len();
    let made = collected(|out| link.init.set(&set, link.now, out));
    let call = link.inquiry(made);
    assert_eq!(link.set_result(call), Ok(status::Code::Ok));
    assert_eq!(
        link.store.get(&target),
        Some(&blob_data("X-BigBlob", &bytes))
    );
    let from_responder = link.wire[mark..]
        .iter()
        .filter(|(destination, _)| !*destination)
        .count();
    let to_responder = link.wire[mark..]
        .iter()
        .filter(|(destination, _)| *destination)
        .count();
    // One ACK for each chunk but the last, and the reply.
    assert_eq!(
        to_responder, from_responder,
        "chunks sent: {to_responder}, answers {from_responder}"
    );
    assert!(to_responder >= 4);
}

// M2-103 §15.3, Table 15: a Set that does not use Flow Control on a Resource with
// `fcOnSet` is 407, and one that does on a Resource without it is 406.
/// Spec: m2-103/15.3#2, m2-103/15.3#3, m2-101/8.10#1, m2-103/7.4#5
#[test]
fn a_set_answers_407_without_flow_control_and_406_with_it_unasked() {
    let mut raw = Raw::new();
    let body = blob_bytes(20);
    let set = |name: &str, flow: FlowControl| {
        let mut set = transaction::Set::new(ResourceName::new(name).unwrap(), body.clone());
        set.media_type = Some(octets());
        set.mutual_encoding = Mutual::Mcoded7;
        set.flow_control = flow;
        transaction::Inquiry::Set(set)
    };
    assert_eq!(
        raw.status(set("X-BigBlob", FlowControl::Off)),
        status::Code::FlowControlRequired
    );
    assert_eq!(
        raw.status(set("X-Blob", FlowControl::On)),
        status::Code::FlowControlNotSupported
    );
    assert_eq!(
        raw.status(set("X-Blob", FlowControl::Off)),
        status::Code::Ok
    );
    assert_eq!(
        raw.status(set("X-BigBlob", FlowControl::On)),
        status::Code::Ok
    );
}

// M2-103 §12.2.1: a Responder that cannot answer in time sends an ACK that asks the
// Initiator to wait, and answers when it can.
/// Spec: m2-103/12.2.1#1, m2-103/12.2#1, m2-103/12.2.2#1
#[test]
fn a_busy_resource_is_answered_with_a_timeout_wait_and_then_the_reply() {
    let mut link = Link::new(store(), 256);
    let device = crate::testing::target(Defined::DeviceInfo);
    link.responder
        .begin_timeout_wait(device.clone(), timeout::Wait::new(20).unwrap());
    let start = link.now;
    let made = collected(|out| link.init.get(&get(Defined::DeviceInfo), link.now, out));
    let call = link.inquiry(made);
    assert!(
        !link
            .events
            .iter()
            .any(|e| matches!(e, initiator::Event::Get { inquiry: c, .. } if *c == call)),
        "no reply yet"
    );
    assert!(
        link.answered
            .iter()
            .any(|e| matches!(e, Event::TimeoutWait { .. }))
    );
    // The Initiator's wait is the 3 seconds and the 2 the ACK asked for.
    assert_eq!(
        link.init.deadline(),
        Some(start + TIMEOUT + Duration::from_secs(2))
    );
    let sent = collected(|out| {
        link.responder
            .end_timeout_wait(&mut link.store, &device, link.now, out)
    });
    link.publish(sent);
    assert_eq!(
        link.got(call),
        Ok(property::Data::DeviceInfo(device_info()))
    );
}

// M2-103 §12.2.1: while the Resource stays busy the Responder asks for more time
// before the Initiator's wait is over.
#[test]
fn a_responder_asks_again_while_the_resource_stays_busy() {
    let mut link = Link::new(store(), 256);
    let device = crate::testing::target(Defined::DeviceInfo);
    link.responder
        .begin_timeout_wait(device, timeout::Wait::new(20).unwrap());
    let made = collected(|out| link.init.get(&get(Defined::DeviceInfo), link.now, out));
    link.inquiry(made);
    let again = collected(|out| {
        link.responder
            .on_timeout(&mut link.store, link.now + Duration::from_secs(2), out)
    });
    assert!(matches!(
        acks_and_naks(&again).as_slice(),
        [Signal::TimeoutWait { wait, .. }] if wait.get() == 20
    ));
    // A Resource that is not busy is answered at once.
    let other = collected(|out| link.init.get(&get(Defined::LocalOn), link.now, out));
    let call = link.inquiry(other);
    assert!(link.got(call).is_ok());
}

// M2-103 §12.2.1: a Set for a busy Resource waits too, and is made when it is ready.
#[test]
fn a_set_for_a_busy_resource_waits_until_it_is_ready() {
    let mut link = Link::new(store(), 256);
    let local_on = crate::testing::target(Defined::LocalOn);
    link.responder
        .begin_timeout_wait(local_on.clone(), timeout::Wait::new(10).unwrap());
    let set = inquiry::Set::full(local_on.clone(), property::Data::LocalOn(true)).unwrap();
    let made = collected(|out| link.init.set(&set, link.now, out));
    let call = link.inquiry(made);
    assert_eq!(
        link.store.get(&local_on),
        Some(&property::Data::LocalOn(false))
    );
    let sent = collected(|out| {
        link.responder
            .end_timeout_wait(&mut link.store, &local_on, link.now, out)
    });
    link.publish(sent);
    assert_eq!(link.set_result(call), Ok(status::Code::Ok));
    assert_eq!(
        link.store.get(&local_on),
        Some(&property::Data::LocalOn(true))
    );
}

fn terminate_message(transaction: ci_property_exchange::Transaction, id: u8) -> Decoded {
    signal_message(
        transaction,
        Signal::Terminate {
            request_id: RequestId::new(id).unwrap(),
            ended_by: Role::Initiator,
        },
    )
}

/// The chunks of a Set of X-Blob, of three or more chunks, from the Initiator.
fn blob_set_chunks() -> Vec<Chunk> {
    let mut request = crate::header::Request::new(ResourceName::new("X-Blob").unwrap());
    request.mutual_encoding = Some(Mutual::Mcoded7);
    request.media_type = Some(octets());
    let body = crate::encoding::mcoded7::encode_vec(&blob_bytes(400));
    let chunks = split_message(
        RequestId::new(5).unwrap(),
        &header::Data::Request(request),
        &body,
        ReceivableMaximumSysExMessageSize::new(192).unwrap(),
    )
    .unwrap();
    assert!(chunks.len() >= 3);
    chunks
}

fn send_set_chunks(link: &mut Link, chunks: &[Chunk]) -> Vec<Action> {
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend(collected(|out| {
            link.responder.on_message(
                &mut link.store,
                &pe_message(|header, destination| {
                    property_exchange::Message::from_kind(
                        MessageKind::SET_INQUIRY,
                        header,
                        destination,
                        chunk.clone(),
                    )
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
        link.responder.on_message(
            &mut link.store,
            &terminate_message(ci_property_exchange::Transaction::Set, 5),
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
            ci_property_exchange::Transaction::Get,
            Signal::SendNextChunks {
                request_id: RequestId::new(9).unwrap(),
                chunk: tutti_midi_ci::property_exchange::ChunkNumber::new(n).unwrap(),
            },
        )
    };
    // Without a NAK the ACK of chunk 1 draws chunk 2.
    let (mut link, _) = started_stream();
    assert_eq!(
        chunks_of(&collected(|out| link.responder.on_message(
            &mut link.store,
            &next(1),
            link.now,
            out
        )))
        .len(),
        1
    );
    for signal in [
        Signal::Terminate {
            request_id: RequestId::new(9).unwrap(),
            ended_by: Role::Initiator,
        },
        Signal::TimeoutHasOccurred {
            request_id: RequestId::new(9).unwrap(),
        },
    ] {
        let (mut link, _) = started_stream();
        let answer = collected(|out| {
            link.responder.on_message(
                &mut link.store,
                &signal_message(ci_property_exchange::Transaction::Get, signal),
                link.now,
                out,
            )
        });
        assert!(answer.is_empty(), "{signal:?} was answered: {answer:?}");
        assert!(
            link.responder.deadline().is_none(),
            "{signal:?}: still timed"
        );
        let after = collected(|out| {
            link.responder
                .on_message(&mut link.store, &next(1), link.now, out)
        });
        assert!(chunks_of(&after).is_empty(), "{signal:?}");
    }
}

// M2-103 §15.2: with no flowControl, the Responder sends every chunk without waiting for an ACK.
/// Spec: m2-103/15.2#2
#[test]
fn a_reply_without_flow_control_goes_whole_with_no_ack() {
    let mut link = long_channel_link();
    let header = header::Data::Request(header::Request::new(
        ResourceName::new("ChannelList").unwrap(),
    ));
    let sent = inquire(&mut link, MessageKind::GET_INQUIRY, 9, header, &[]);
    let chunks = chunks_of(&sent);
    assert!(chunks.len() > 2, "several chunks in one call: {chunks:?}");
    let last = &chunks[chunks.len() - 1].1;
    assert_eq!(
        last.number_of_chunks().map(|n| usize::from(n.get())),
        Some(chunks.len())
    );
    assert_eq!(acks_and_naks(&sent), []);
}
