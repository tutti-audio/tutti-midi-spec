//! The rigs the unit tests of the crate share: a scripted peer, an Initiator linked to a
//! Responder, and the data they carry.

use crate::PeCall;
use crate::PeEvent;
use crate::PeGet;
use crate::PeInitiator;
use crate::PeSettings;
use crate::cache::PeCacheScope;
use crate::chunk::BufferLimit;
use crate::chunk::PeFlowControl;
use crate::chunk::PeReassemblyLimits;
use crate::chunk::StreamLimit;
use crate::chunk::split_message;
use crate::encoding::BodyLimit;
use crate::encoding::PeEncoding;
use crate::header::JsonPointer;
use crate::header::MediaType;
use crate::header::PeHeader;
use crate::header::PeJson;
use crate::header::PeReply;
use crate::header::PeSubscription;
use crate::header::PeUpdateCommand;
use crate::header::ResourceId;
use crate::header::ResourceName;
use crate::header::SubscribeId;
use crate::resource::state::StateDevice;
use crate::status::PeSignal;
use crate::status::PeStatus;
use crate::*;
use std::collections::VecDeque;
use tutti_midi_ci::CiHeader;
use tutti_midi_ci::CiMessage;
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
