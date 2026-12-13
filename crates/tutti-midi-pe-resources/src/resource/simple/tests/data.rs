//! Tests of the resource simple.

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

// M2-108 §2.2: ChannelMode is 1 to 4: Omni On Poly, Omni On Mono, Omni Off Poly,
// Omni Off Mono.
#[test]
fn channel_mode_is_the_number_of_the_mode() {
    for (n, mode) in [
        (1, PeMidiMode::OmniOnPoly),
        (2, PeMidiMode::OmniOnMono),
        (3, PeMidiMode::OmniOffPoly),
        (4, PeMidiMode::OmniOffMono),
    ] {
        let PeData::ChannelMode(got) = round_trips(StandardResource::ChannelMode, &n.to_string())
        else {
            panic!("not ChannelMode");
        };
        assert_eq!(got, mode);
    }
    assert!(decode(StandardResource::ChannelMode, "0").is_err());
    assert!(decode(StandardResource::ChannelMode, "5").is_err());
}

// M2-108 §3.2 and §4.2: the Basic Channels are written 1 to 16, which the 0-based
// MidiChannel holds.
#[test]
fn a_basic_channel_is_written_1_to_16() {
    let PeData::BasicChannelRx(rx) = round_trips(StandardResource::BasicChannelRx, "1") else {
        panic!("not BasicChannelRx");
    };
    assert_eq!(rx, MidiChannel::new(0).unwrap());
    let PeData::BasicChannelTx(tx) = round_trips(StandardResource::BasicChannelTx, "16") else {
        panic!("not BasicChannelTx");
    };
    assert_eq!(tx, MidiChannel::new(15).unwrap());
    for resource in [
        StandardResource::BasicChannelRx,
        StandardResource::BasicChannelTx,
    ] {
        for bad in ["0", "17", "-1", "1.5", "true"] {
            assert!(decode(resource, bad).is_err(), "{bad}");
        }
    }
}

// M2-109 §2.2, M2-112 §2: the Property Data is a boolean.
#[test]
fn local_on_and_external_sync_are_booleans() {
    assert_eq!(
        round_trips(StandardResource::LocalOn, "false"),
        PeData::LocalOn(false)
    );
    assert_eq!(
        round_trips(StandardResource::ExternalSync, "true"),
        PeData::ExternalSync(true)
    );
    assert!(decode(StandardResource::LocalOn, "1").is_err());
    assert!(decode(StandardResource::ExternalSync, r#""true""#).is_err());
}
