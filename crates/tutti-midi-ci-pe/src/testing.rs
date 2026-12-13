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
use crate::header::UpdateCommand;
use crate::resource::state::StateDevice;
use crate::status;
use crate::status::Signal;
use crate::*;
use std::collections::VecDeque;
use tutti_midi_ci::Decoded;
use tutti_midi_ci::MaxSysexSize;
use tutti_midi_ci::Muid;
use tutti_midi_ci::PeCapabilities;
use tutti_midi_ci::PeChunk;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::PeRequestId;
use tutti_midi_ci::PeTransaction;
use tutti_midi_ci::SimultaneousRequests;
use tutti_midi_ci::header::Header;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_testing::collected;
use tutti_midi1::U7;
use tutti_ump::channel_voice::Bank;
use web_time::Instant;

mod test_fixtures;
mod test_link;
mod test_probes;
mod test_script;

pub(crate) use test_fixtures::*;
pub(crate) use test_link::*;
pub(crate) use test_probes::*;
pub(crate) use test_script::*;
