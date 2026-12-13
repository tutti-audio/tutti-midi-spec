//! Tests of the resource simple.

use crate::testing::*;
use crate::*;
use tutti_ump::MidiChannel;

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
