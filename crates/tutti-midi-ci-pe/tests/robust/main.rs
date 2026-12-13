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

use proptest::prelude::*;
use tutti_midi_ci_pe::{PeInitiator, PeSettings};
use tutti_midi_ci_pe::{ResourceResponder, ResourceStore, ResponderSettings};
use tutti_midi_testing::{ci_payload, device_identity_one_byte_manufacturer, fixed_seed, payload};

const CASES: u32 = 40;
const STEPS: usize = 100;
const OWN: u32 = 0x0100_0001;
const PEER: u32 = 0x0100_0002;

fn muid(raw: u32) -> [u8; 4] {
    Muid::new(raw).unwrap().to_le7()
}

fn reassembly() -> PeReassemblyLimits {
    PeReassemblyLimits {
        streams: StreamLimit::new(4).unwrap(),
        bytes: BufferLimit::new(1 << 16).unwrap(),
    }
}

fn run_machines(steps: &[(u64, Vec<u8>, bool)]) {
    let t0 = Instant::now();
    let mut device = CiDevice::builder(
        device_identity_one_byte_manufacturer(),
        MaxSysexSize::new(512).unwrap(),
    )
    .categories(CiCategories::PROFILE_CONFIGURATION | CiCategories::PROPERTY_EXCHANGE)
    .start(|| 0x0200_0001, t0, &mut Vec::new());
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
    let mut now = t0;
    for (advance, bytes, timeout) in steps {
        now += Duration::from_millis(*advance);
        let decoded = CiMessage::decode(payload(bytes));
        let _ = collected(|out| device.on_message(&decoded, now, out));
        let _ = collected(|out| profiles.on_message(&decoded, now, out));
        let _ = collected(|out| exchange.on_message(&decoded, now, out));
        let _ = collected(|out| responder.on_message(&mut store, &decoded, now, out));
        if *timeout {
            let _ = collected(|out| device.on_timeout(now, out));
            let _ = collected(|out| profiles.on_timeout(now, out));
            let _ = collected(|out| exchange.on_timeout(now, out));
            let _ = collected(|out| responder.on_timeout(&mut store, now, out));
        }
    }
}

proptest! {
    #![proptest_config(fixed_seed(0xC1, CASES))]

    #[test]
    fn the_state_machines_never_panic_on_any_message(
        steps in prop::collection::vec(
            (0u64..400, ci_payload(muid(PEER), muid(OWN)), prop::bool::weighted(0.25)),
            STEPS,
        ),
    ) {
        run_machines(&steps);
    }
}

proptest! {
    #![proptest_config(fixed_seed(0x00_0E, 4000))]

    #[test]
    fn the_property_exchange_parsers_never_panic_on_any_bytes(
        bytes in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let _ = PeJson::try_from(bytes.as_slice());
        for encoding in [PeEncoding::Ascii, PeEncoding::Mcoded7, PeEncoding::ZlibMcoded7] {
            let _ = tutti_midi_ci_pe::encoding::decode_body(
                encoding,
                &bytes,
                BodyLimit::new(1 << 12).unwrap(),
            );
        }
    }
}

#[test]
fn deep_json_nesting_is_refused_not_recursed_into_without_bound() {
    let deep = vec![b'['; 100_000];
    assert!(PeJson::try_from(deep.as_slice()).is_err());
}
