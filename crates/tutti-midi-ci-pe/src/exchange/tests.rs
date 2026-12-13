//! The Property Exchange Initiator against a scripted peer built from the pure
//! pieces: `split_message` for what the peer sends and a `Reassembler` for what
//! it receives. Each test names the property of the spec it holds.

use crate::testing::chunk_of;

use std::time::Duration;
use tutti_midi_ci::Action;
use tutti_midi_ci::property_exchange as ci_property_exchange;
use tutti_midi_ci::{management, property_exchange};
use tutti_midi_testing::collected;

use web_time::Instant;

use tutti_midi_ci::StatusCode;
use tutti_midi_ci::StatusDetails;
use tutti_midi_ci::property_exchange::Party;
use tutti_midi1::U7;

use super::*;
use crate::chunk::SplitError;
use crate::chunk::{BufferLimit, Reassembler, Simultaneous, split_message};
use crate::header::{CacheTime, Extra, ResourceName};
use tutti_midi_ci::ChunkPosition;
use tutti_midi_ci::MaxSysexSize;
use tutti_midi_ci::testing::{OTHER, OURS, PEER};
use tutti_midi_ci::{
    AckStatus, Decoded, Muid, NakStatus, StatusMessage, TimeoutWait, header::Header,
    message as ci_message,
};

const SECOND: Duration = Duration::from_secs(1);
const MAX: u32 = 128;

fn id(n: u8) -> RequestId {
    RequestId::new(n).unwrap()
}

fn name(text: &str) -> ResourceName {
    ResourceName::new(text).unwrap()
}

fn settings() -> Settings {
    Settings {
        capabilities: Capabilities::new(SimultaneousRequests::new(4).unwrap()),
        peer_max_sysex: MaxSysexSize::new(MAX).unwrap(),
        reassembly: ReassemblyLimits {
            streams: Simultaneous::new(8).unwrap(),
            bytes: BufferLimit::new(1 << 20).unwrap(),
        },
        body_limit: BodyLimit::new(1 << 16).unwrap(),
    }
}

fn from_peer(message: impl FnOnce(Header, Muid) -> property_exchange::Message) -> Decoded {
    Decoded::Message(ci_message::Message::PropertyExchange(message(
        Header::new(Muid::new(PEER).unwrap()),
        Muid::new(OURS).unwrap(),
    )))
}

fn caps_reply(requests: u8) -> Decoded {
    caps_reply_from_peer(Capabilities::new(
        SimultaneousRequests::new(requests).unwrap(),
    ))
}

fn caps_reply_from_peer(capabilities: Capabilities) -> Decoded {
    from_peer(|header, destination| {
        property_exchange::Message::CapabilitiesReply(property_exchange::CapabilitiesReply {
            header,
            destination,
            capabilities,
        })
    })
}

fn chunk_from_peer(kind: MessageKind, chunk: Chunk) -> Decoded {
    from_peer(|header, destination| {
        property_exchange::Chunked::new(kind, header, destination, chunk).into()
    })
}

fn notify_from_peer(chunk: Chunk) -> Decoded {
    from_peer(|header, destination| {
        property_exchange::Message::Notify(property_exchange::Notify {
            header,
            destination,
            chunk,
        })
    })
}

/// A peer that takes `requests` at once, ready for requests at the returned time.
fn ready(requests: u8) -> (Initiator, Instant) {
    let now = Instant::now();
    let mut initiator = Initiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        settings(),
        now,
        &mut Vec::new(),
    );
    collected(|out| initiator.on_message(&caps_reply(requests), now, out));
    (initiator, now)
}

fn sent(actions: &[Action<Event>]) -> Vec<&ci_message::Message> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Send(message) => Some(message),
            _ => None,
        })
        .collect()
}

/// The chunks sent, in order, with the kind of message each is in.
fn chunks(actions: &[Action<Event>]) -> Vec<(MessageKind, Chunk)> {
    sent(actions)
        .into_iter()
        .filter_map(|m| match chunk_of(m) {
            Some((kind, chunk)) => Some((kind, chunk.clone())),
            _ => None,
        })
        .collect()
}

fn finished(actions: &[Action<Event>]) -> Vec<(RequestId, Result<Response, TransactionError>)> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Event(Event::Finished {
                request_id,
                result: outcome,
            }) => Some((*request_id, outcome.clone())),
            _ => None,
        })
        .collect()
}

fn one_finished(actions: &[Action<Event>]) -> (RequestId, Result<Response, TransactionError>) {
    let mut all = finished(actions);
    assert_eq!(all.len(), 1, "{actions:?}");
    all.remove(0)
}

fn naks(actions: &[Action<Event>]) -> Vec<&StatusMessage<NakStatus>> {
    sent(actions)
        .into_iter()
        .filter_map(|m| match m {
            ci_message::Message::Management(management::Message::Nak(management::Nak {
                nak,
                ..
            })) => Some(nak),
            _ => None,
        })
        .collect()
}

fn acks(actions: &[Action<Event>]) -> Vec<&StatusMessage<AckStatus>> {
    sent(actions)
        .into_iter()
        .filter_map(|m| match m {
            ci_message::Message::Management(management::Message::Ack(management::Ack {
                ack,
                ..
            })) => Some(ack),
            _ => None,
        })
        .collect()
}

fn raw(details: &StatusDetails) -> [u8; 5] {
    details.get().map(U7::get)
}

fn signal_message(transaction: ci_property_exchange::Transaction, signal: Signal) -> Decoded {
    let header = Header::new(Muid::new(PEER).unwrap());
    let destination = Muid::new(OURS).unwrap();
    Decoded::Message(signal.message(transaction, header, destination))
}

/// The chunks of a reply of the peer's.
fn reply_chunks(
    request: RequestId,
    reply: header::Reply,
    wire_body: &[u8],
) -> Vec<(MessageKind, Chunk)> {
    split_message(
        request,
        &header::Data::Reply(reply),
        wire_body,
        MaxSysexSize::new(MAX).unwrap(),
    )
    .unwrap()
    .into_iter()
    .map(|c| (MessageKind::GET_REPLY, c))
    .collect()
}

fn with_kind(chunks: Vec<(MessageKind, Chunk)>, kind: MessageKind) -> Vec<(MessageKind, Chunk)> {
    chunks.into_iter().map(|(_, c)| (kind, c)).collect()
}

fn ok(status: status::Code) -> header::Reply {
    header::Reply::new(status)
}

/// Delivers a whole reply at `now` and returns the actions of its last chunk.
fn deliver(
    initiator: &mut Initiator,
    chunks: Vec<(MessageKind, Chunk)>,
    now: Instant,
) -> Vec<Action<Event>> {
    let mut last = Vec::new();
    for (kind, chunk) in chunks {
        last = collected(|out| initiator.on_message(&chunk_from_peer(kind, chunk), now, out));
    }
    last
}

fn get(resource: &str) -> Call {
    Call::Get(Get::new(name(resource)))
}

fn success(outcome: Result<Response, TransactionError>) -> Response {
    match outcome {
        Ok(response) => response,
        other => panic!("not a success: {other:?}"),
    }
}

/// The peer's side of a message the Initiator sent: its chunks reassembled.
fn received(sent_chunks: Vec<(MessageKind, Chunk)>) -> chunk::Received {
    let mut inbox = Reassembler::new(settings().reassembly);
    let now = Instant::now();
    let mut done = None;
    for (kind, chunk) in sent_chunks {
        if let Ok(chunk::Step::Complete { message, .. }) =
            inbox.push(Muid::new(OURS).unwrap(), kind, chunk, FlowControl::Off, now)
        {
            done = Some(*message);
        }
    }
    done.expect("a whole message")
}

mod capabilities;
mod get;
mod notify;
mod request_ids;
mod set;
mod subscriptions;
mod timeouts;
