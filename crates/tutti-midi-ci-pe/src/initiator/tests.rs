//! The Property Exchange Initiator against a scripted peer built from the pure
//! pieces: `split_message` for what the peer sends and a `PeReassembler` for what
//! it receives. Each test names the property of the spec it holds.

use std::time::Duration;
use tutti_midi_ci::Action;
use tutti_midi_ci::{management, property_exchange};
use tutti_midi_testing::collected;

use web_time::Instant;

use tutti_midi_ci::StatusCode;
use tutti_midi_ci::{PeTerminator, StatusDetails};
use tutti_midi1::U7;

use super::*;
use crate::chunk::SplitError;
use crate::chunk::{BufferLimit, PeReassembler, StreamLimit, split_message};
use crate::header::{PeCacheTime, PeExtra, ResourceName};
use tutti_midi_ci::MaxSysexSize;
use tutti_midi_ci::testing::{OTHER, OURS, PEER};
use tutti_midi_ci::{
    AckStatus, CiHeader, CiMessage, Decoded, Muid, NakStatus, StatusMessage, TimeoutWait,
};
use tutti_midi_ci::{ChunkPosition, ChunkTotal};

const SECOND: Duration = Duration::from_secs(1);
const MAX: u32 = 128;

fn id(n: u8) -> PeRequestId {
    PeRequestId::new(n).unwrap()
}

fn name(text: &str) -> ResourceName {
    ResourceName::new(text).unwrap()
}

fn settings() -> PeSettings {
    PeSettings {
        capabilities: PeCapabilities::new(SimultaneousRequests::new(4).unwrap()),
        peer_max_sysex: MaxSysexSize::new(MAX).unwrap(),
        reassembly: PeReassemblyLimits {
            streams: StreamLimit::new(8).unwrap(),
            bytes: BufferLimit::new(1 << 20).unwrap(),
        },
        body_limit: BodyLimit::new(1 << 16).unwrap(),
    }
}

fn from_peer(message: PeCiMessage) -> Decoded {
    Decoded::Message(CiMessage::PropertyExchange(property_exchange::Message {
        header: CiHeader::new(Muid::new(PEER).unwrap()),
        destination: Muid::new(OURS).unwrap(),
        message,
    }))
}

fn caps_reply(requests: u8) -> Decoded {
    from_peer(PeCiMessage::CapabilitiesReply(PeCapabilities::new(
        SimultaneousRequests::new(requests).unwrap(),
    )))
}

fn chunk_from_peer(kind: PeMessageKind, chunk: PeChunk) -> Decoded {
    from_peer(PeCiMessage::Chunk { kind, chunk })
}

/// A peer that takes `requests` at once, ready for requests at the returned time.
fn ready(requests: u8) -> (PeInitiator, Instant) {
    let now = Instant::now();
    let mut initiator = PeInitiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        settings(),
        now,
        &mut Vec::new(),
    );
    collected(|out| initiator.on_message(&caps_reply(requests), now, out));
    (initiator, now)
}

fn sent(actions: &[Action<PeEvent>]) -> Vec<&CiMessage> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Send(message) => Some(message),
            _ => None,
        })
        .collect()
}

/// The chunks sent, in order, with the kind of message each is in.
fn chunks(actions: &[Action<PeEvent>]) -> Vec<(PeMessageKind, PeChunk)> {
    sent(actions)
        .into_iter()
        .filter_map(|m| match m {
            CiMessage::PropertyExchange(property_exchange::Message {
                message: PeCiMessage::Chunk { kind, chunk },
                ..
            }) => Some((*kind, chunk.clone())),
            _ => None,
        })
        .collect()
}

fn finished(actions: &[Action<PeEvent>]) -> Vec<(PeRequestId, PeOutcome)> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Event(PeEvent::Finished {
                request_id,
                outcome,
            }) => Some((*request_id, outcome.clone())),
            _ => None,
        })
        .collect()
}

fn one_finished(actions: &[Action<PeEvent>]) -> (PeRequestId, PeOutcome) {
    let mut all = finished(actions);
    assert_eq!(all.len(), 1, "{actions:?}");
    all.remove(0)
}

fn naks(actions: &[Action<PeEvent>]) -> Vec<&StatusMessage<NakStatus>> {
    sent(actions)
        .into_iter()
        .filter_map(|m| match m {
            CiMessage::Management(management::Message::Nak(management::Nak { nak, .. })) => {
                Some(nak)
            }
            _ => None,
        })
        .collect()
}

fn acks(actions: &[Action<PeEvent>]) -> Vec<&StatusMessage<AckStatus>> {
    sent(actions)
        .into_iter()
        .filter_map(|m| match m {
            CiMessage::Management(management::Message::Ack(management::Ack { ack, .. })) => {
                Some(ack)
            }
            _ => None,
        })
        .collect()
}

fn raw(details: &StatusDetails) -> [u8; 5] {
    details.get().map(U7::get)
}

fn signal_message(transaction: PeTransaction, signal: PeSignal) -> Decoded {
    let header = CiHeader::new(Muid::new(PEER).unwrap());
    let destination = Muid::new(OURS).unwrap();
    Decoded::Message(match signal.answer(transaction) {
        PeAnswer::Ack(ack) => CiMessage::Management(management::Message::Ack(management::Ack {
            header,
            destination,
            ack,
        })),
        PeAnswer::Nak(nak) => CiMessage::Management(management::Message::Nak(management::Nak {
            header,
            destination,
            nak,
        })),
    })
}

/// The chunks of a reply of the peer's.
fn reply_chunks(
    request: PeRequestId,
    reply: PeReply,
    wire_body: &[u8],
) -> Vec<(PeMessageKind, PeChunk)> {
    split_message(
        request,
        &PeHeader::Reply(reply),
        wire_body,
        MaxSysexSize::new(MAX).unwrap(),
    )
    .unwrap()
    .into_iter()
    .map(|c| (PeMessageKind::GET_REPLY, c))
    .collect()
}

fn with_kind(
    chunks: Vec<(PeMessageKind, PeChunk)>,
    kind: PeMessageKind,
) -> Vec<(PeMessageKind, PeChunk)> {
    chunks.into_iter().map(|(_, c)| (kind, c)).collect()
}

fn ok(status: PeStatus) -> PeReply {
    PeReply::new(status)
}

/// Delivers a whole reply at `now` and returns the actions of its last chunk.
fn deliver(
    initiator: &mut PeInitiator,
    chunks: Vec<(PeMessageKind, PeChunk)>,
    now: Instant,
) -> Vec<Action<PeEvent>> {
    let mut last = Vec::new();
    for (kind, chunk) in chunks {
        last = collected(|out| initiator.on_message(&chunk_from_peer(kind, chunk), now, out));
    }
    last
}

fn get(resource: &str) -> PeCall {
    PeCall::Get(PeGet::new(name(resource)))
}

fn success(outcome: PeOutcome) -> PeResponse {
    match outcome {
        PeOutcome::Success(response) => response,
        other => panic!("not a success: {other:?}"),
    }
}

/// The peer's side of a message the Initiator sent: its chunks reassembled.
fn received(sent_chunks: Vec<(PeMessageKind, PeChunk)>) -> PeReceived {
    let mut inbox = PeReassembler::new(settings().reassembly);
    let now = Instant::now();
    let mut done = None;
    for (kind, chunk) in sent_chunks {
        if let Ok(PeStep::Complete { message, .. }) = inbox.push(
            Muid::new(OURS).unwrap(),
            kind,
            chunk,
            PeFlowControl::Off,
            now,
        ) {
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
