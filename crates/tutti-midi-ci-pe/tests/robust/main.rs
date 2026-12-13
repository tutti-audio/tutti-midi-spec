//! No byte string panics a decoder or a state machine. A fixed-seed generator draws the
//! payloads: some are arbitrary bytes, and most carry a valid preamble addressed from the
//! peer to the machine, so the bytes reach the body decoders and the transitions behind them.

use std::time::{Duration, Instant};
use tutti_midi_testing::collected;

use tutti_midi_ci::{
    CiCategories, CiDevice, CiMessage, MaxSysexSize, Muid, PeCapabilities, ProfileInitiator,
    SimultaneousRequests,
};

use tutti_midi_ci_pe::encoding::{BodyLimit, PeEncoding};
use tutti_midi_ci_pe::header::PeJson;

use tutti_midi_ci_pe::chunk::{BufferLimit, PeReassemblyLimits, StreamLimit};

use tutti_midi_ci_pe::{PeInitiator, PeSettings};
use tutti_midi_ci_pe::{ResourceResponder, ResourceStore, ResponderSettings};
use tutti_midi_testing::{Rng, ci_payload, device_identity_one_byte_manufacturer, payload};

const ROUNDS: usize = 4000;
const OWN: u32 = 0x0100_0001;
const PEER: u32 = 0x0100_0002;

fn muid(raw: u32) -> [u8; 4] {
    Muid::new(raw).unwrap().to_le7()
}

/// A payload from the peer to the machine.
fn drawn(rng: &mut Rng) -> Vec<u8> {
    ci_payload(rng, muid(PEER), muid(OWN))
}

fn reassembly() -> PeReassemblyLimits {
    PeReassemblyLimits {
        streams: StreamLimit::new(4).unwrap(),
        bytes: BufferLimit::new(1 << 16).unwrap(),
    }
}

#[test]
fn the_state_machines_never_panic_on_any_message() {
    let t0 = Instant::now();
    let mut device = CiDevice::new(
        device_identity_one_byte_manufacturer(),
        CiCategories::PROFILE_CONFIGURATION | CiCategories::PROPERTY_EXCHANGE,
        MaxSysexSize::new(512).unwrap(),
        || 0x0200_0001,
        t0,
        &mut Vec::new(),
    );
    let own = Muid::new(OWN).unwrap();
    let peer = Muid::new(PEER).unwrap();
    let mut profiles = ProfileInitiator::new(own, peer, t0, &mut Vec::new());
    let settings = PeSettings {
        capabilities: PeCapabilities::new(SimultaneousRequests::new(2).unwrap()),
        peer_max_sysex: MaxSysexSize::new(512).unwrap(),
        reassembly: reassembly(),
        body_limit: BodyLimit::new(1 << 12).unwrap(),
    };
    let mut exchange = PeInitiator::new(own, peer, settings, t0, &mut Vec::new());
    let mut responder = ResourceResponder::new(
        own,
        ResponderSettings {
            capabilities: PeCapabilities::new(SimultaneousRequests::new(2).unwrap()),
            reassembly: reassembly(),
            body_limit: BodyLimit::new(1 << 12).unwrap(),
        },
    );
    let mut store = ResourceStore::new();
    let mut rng = Rng::new(0xC1);
    let mut now = t0;
    for _ in 0..ROUNDS {
        now += Duration::from_millis(rng.below(400));
        let decoded = CiMessage::decode(payload(&drawn(&mut rng)));
        let _ = collected(|out| device.on_message(&decoded, now, out));
        let _ = collected(|out| profiles.on_message(&decoded, now, out));
        let _ = collected(|out| exchange.on_message(&decoded, now, out));
        let _ = collected(|out| responder.on_message(&mut store, &decoded, now, out));
        if rng.below(4) == 0 {
            let _ = collected(|out| device.on_timeout(now, out));
            let _ = collected(|out| profiles.on_timeout(now, out));
            let _ = collected(|out| exchange.on_timeout(now, out));
            let _ = collected(|out| responder.on_timeout(&mut store, now, out));
        }
    }
}

#[test]
fn the_property_exchange_parsers_never_panic_on_any_bytes() {
    let mut rng = Rng::new(0x00_0E);
    for _ in 0..ROUNDS {
        let len = rng.below(96) as usize;
        let seven_bit = rng.below(2) == 0;
        let bytes = rng.bytes(len, seven_bit);
        let _ = PeJson::try_from(bytes.as_slice());
        for encoding in [
            PeEncoding::Ascii,
            PeEncoding::Mcoded7,
            PeEncoding::ZlibMcoded7,
        ] {
            let _ = tutti_midi_ci_pe::encoding::decode_body(
                encoding,
                &bytes,
                BodyLimit::new(1 << 12).unwrap(),
            );
        }
    }
    // Deep nesting is refused, not recursed into without bound.
    let deep = vec![b'['; 100_000];
    assert!(PeJson::try_from(deep.as_slice()).is_err());
}
