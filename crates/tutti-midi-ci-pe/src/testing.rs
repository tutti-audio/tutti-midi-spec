//! The rigs the unit tests of the crate share: a scripted peer, an Initiator linked to a
//! Responder, and the data they carry.

use crate::cache;
use crate::chunk::BufferLimit;
use crate::chunk::FlowControl;
use crate::chunk::ReassemblyLimits;
use crate::chunk::Simultaneous;
use crate::chunk::split_message;
use crate::encoding::BodyLimit;
use crate::encoding::Mutual;
use crate::exchange;
use crate::header;
use crate::header::JsonPointer;
use crate::header::MediaType;
use crate::header::ResourceId;
use crate::header::ResourceName;
use crate::header::SubscribeId;
use crate::resource::state::StateDevice;
use crate::status;
use crate::status::Signal;
use crate::*;
use std::collections::VecDeque;
use tutti_midi_ci::Decoded;
use tutti_midi_ci::MaxSysexSize;
use tutti_midi_ci::Muid;
use tutti_midi_ci::SimultaneousRequests;
use tutti_midi_ci::header::Header;
use tutti_midi_ci::property_exchange::Capabilities;
use tutti_midi_ci::property_exchange::Chunk;
use tutti_midi_ci::property_exchange::MessageKind;
use tutti_midi_ci::property_exchange::RequestId;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_testing::collected;
use tutti_midi1::U7;
use tutti_ump::Instant;
use tutti_ump::channel_voice::Bank;

mod test_fixtures;
mod test_link;
mod test_probes;
mod test_script;

pub(crate) use test_fixtures::*;
pub(crate) use test_link::*;
pub(crate) use test_probes::*;
pub(crate) use test_script::*;

/// The kind and the chunk of a message that is one of the six chunked Property Exchange rows.
pub(crate) fn chunk_of(message: &tutti_midi_ci::message::Message) -> Option<(MessageKind, &Chunk)> {
    match message {
        tutti_midi_ci::message::Message::PropertyExchange(
            tutti_midi_ci::property_exchange::Message::Chunked(row),
        ) => Some((row.kind(), row.chunk())),
        _ => None,
    }
}

/// [`chunk_of`] for the message a Responder sends, `None` for any other action.
pub(crate) fn sent_chunk(action: &ResponderAction) -> Option<(MessageKind, &Chunk)> {
    match action {
        ResponderAction::Send(message) => chunk_of(message),
        _ => None,
    }
}
