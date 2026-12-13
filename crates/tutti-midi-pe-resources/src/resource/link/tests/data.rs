//! Tests of the resource link.

use crate::cache::PeCacheScope;
use crate::resource::state::StateDevice;
use crate::testing::*;
use crate::*;
use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::time::Duration;
use tutti_midi_ci::BodyLimit;
use tutti_midi_ci::BufferLimit;
use tutti_midi_ci::CiHeader;
use tutti_midi_ci::CiMessage;
use tutti_midi_ci::Decoded;
use tutti_midi_ci::Initiator;
use tutti_midi_ci::JsonPointer;
use tutti_midi_ci::MaxSysexSize;
use tutti_midi_ci::MediaType;
use tutti_midi_ci::Muid;
use tutti_midi_ci::PE_TIMEOUT;
use tutti_midi_ci::PartialError;
use tutti_midi_ci::PartialUpdate;
use tutti_midi_ci::PartialValue;
use tutti_midi_ci::PeAction;
use tutti_midi_ci::PeAnswer;
use tutti_midi_ci::PeCall;
use tutti_midi_ci::PeCapabilities;
use tutti_midi_ci::PeChunk;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::PeEncoding;
use tutti_midi_ci::PeEndedBy;
use tutti_midi_ci::PeExtra;
use tutti_midi_ci::PeExtraError;
use tutti_midi_ci::PeFlowControl;
use tutti_midi_ci::PeGet;
use tutti_midi_ci::PeHeader;
use tutti_midi_ci::PeInitiator;
use tutti_midi_ci::PeJson;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::PeObject;
use tutti_midi_ci::PeOutcome;
use tutti_midi_ci::PePage;
use tutti_midi_ci::PeReassemblyLimits;
use tutti_midi_ci::PeReply;
use tutti_midi_ci::PeRequestId;
use tutti_midi_ci::PeSet;
use tutti_midi_ci::PeSetScope;
use tutti_midi_ci::PeSettings;
use tutti_midi_ci::PeSignal;
use tutti_midi_ci::PeStatus;
use tutti_midi_ci::PeSubscription;
use tutti_midi_ci::PeTerminator;
use tutti_midi_ci::PeTextError;
use tutti_midi_ci::PeTransaction;
use tutti_midi_ci::PeUpdateCommand;
use tutti_midi_ci::PropertyNameError;
use tutti_midi_ci::ResourceId;
use tutti_midi_ci::ResourceName;
use tutti_midi_ci::SimultaneousRequests;
use tutti_midi_ci::StreamLimit;
use tutti_midi_ci::SubscribeId;
use tutti_midi_ci::TimeoutWait;
use tutti_midi_ci::UnlistedTextError;
use tutti_midi_ci::split_message;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_test_support::collected;
use tutti_ump::Bank;
use tutti_ump::ControlValue;
use tutti_ump::ControllerNumber;
use tutti_ump::Field;
use tutti_ump::ManufacturerBytesError;
use tutti_ump::ManufacturerId;
use tutti_ump::MidiChannel;
use tutti_ump::Nrpn;
use tutti_ump::RegisteredPerNoteController;
use tutti_ump::Rpn;
use tutti_ump::U7;
use tutti_units::Losses;
use tutti_units::OutOfRange;
use web_time::Instant;

// M2-103 §14.2.1: `canPaginate` and `columns` are List Resource properties.
/// Spec: m2-103/14.2.1#1
#[test]
fn only_a_list_resource_paginates_and_has_columns() {
    let schema = r#"{"title":"Song","type":"object"}"#;
    let entry = || custom_entry("X-Song", schema);
    assert!(matches!(
        entry().can_paginate(true).build(),
        Err(EntryError::NotAList(_))
    ));
    let columns = vec![PeColumn {
        source: ColumnSource::Property(tutti_midi_ci::PropertyName::new("title").unwrap()),
        title: Some("Title".to_owned()),
    }];
    assert!(matches!(
        entry().columns(columns.clone()).build(),
        Err(EntryError::NotAList(_))
    ));
    let list = || custom_entry("X-SongList", schema);
    assert!(list().can_paginate(true).build().is_ok());
    assert!(list().columns(columns).build().is_ok());
}
