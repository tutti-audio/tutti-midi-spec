//! No byte string panics a decoder or a state machine. A fixed-seed generator draws the
//! payloads: some are arbitrary bytes, and most carry a valid preamble addressed from the
//! peer to the machine, so the bytes reach the body decoders and the transitions behind them.

use std::time::Duration;
use tutti_midi_ci_pe::responder;
use tutti_midi_ci_pe::store;
use tutti_midi_testing::collected;
use tutti_ump::Instant;

use tutti_midi_ci::Muid;
use tutti_midi_ci::device::Device;
use tutti_midi_ci::discovery::Categories;
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::profile_configuration::initiator as ci_profile_initiator;
use tutti_midi_ci::property_exchange::Capabilities;
use tutti_midi_ci::property_exchange::SimultaneousRequests;

use tutti_midi_ci_pe::encoding::BodyLimit;
use tutti_midi_ci_pe::encoding::Mutual;
use tutti_midi_ci_pe::header;

use tutti_midi_ci_pe::chunk::BufferLimit;
use tutti_midi_ci_pe::chunk::MessageLimit;
use tutti_midi_ci_pe::chunk::ReassemblyLimits;

use proptest::prelude::*;
use tutti_midi_ci_pe::transaction;
use tutti_midi_testing::{ci_payload, device_identity_one_byte_manufacturer, fixed_seed, payload};

const CASES: u32 = 40;
const STEPS: usize = 100;
const OWN: u32 = 0x0100_0001;
const PEER: u32 = 0x0100_0002;

fn muid(raw: u32) -> [u8; 4] {
    Muid::new(raw).unwrap().to_le_bytes()
}

fn reassembly() -> ReassemblyLimits {
    ReassemblyLimits {
        streams: MessageLimit::new(4).unwrap(),
        bytes: BufferLimit::new(1 << 16).unwrap(),
    }
}

fn device_info() -> tutti_midi_ci_pe::resource::device_info::Info {
    let text = |text: &str| tutti_midi_ci_pe::property::Text::try_from(text).expect("not empty");
    tutti_midi_ci_pe::resource::device_info::Info::new(
        device_identity_one_byte_manufacturer(),
        text("Acme"),
        text("Organs"),
        text("One"),
        text("1.0"),
    )
}

fn run_machines(steps: &[(u64, Vec<u8>, bool)]) {
    let t0 = Instant::from_micros(0);
    let mut device = Device::builder(
        device_identity_one_byte_manufacturer(),
        ReceivableMaximumSysExMessageSize::new(512).unwrap(),
        tutti_midi_ci::testing::MAX_PEERS,
    )
    .categories(Categories::PROFILE_CONFIGURATION | Categories::PROPERTY_EXCHANGE)
    .unwrap()
    .start(|| 0x0200_0001, t0, &mut Vec::new());
    let own = Muid::new(OWN).unwrap();
    let peer = Muid::new(PEER).unwrap();
    let mut profiles = ci_profile_initiator::Initiator::new(
        own,
        peer,
        tutti_midi_ci::testing::REPLY_TIMEOUT,
        t0,
        &mut Vec::new(),
    );
    let settings = transaction::Settings {
        capabilities: Capabilities::new(SimultaneousRequests::new(2).unwrap()),
        receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize::new(512).unwrap(),
        reassembly: reassembly(),
        body_limit: BodyLimit::new(1 << 12).unwrap(),
    };
    let mut exchange = transaction::Initiator::new(own, peer, settings, t0, &mut Vec::new());
    let mut responder = responder::Responder::new(
        own,
        responder::Settings {
            capabilities: Capabilities::new(SimultaneousRequests::new(2).unwrap()),
            reassembly: reassembly(),
            body_limit: BodyLimit::new(1 << 12).unwrap(),
            max_subscriptions: 256,
        },
    );
    let mut store = store::Store::new(device_info());
    let mut now = t0;
    for (advance, bytes, timeout) in steps {
        now += Duration::from_millis(*advance);
        let decoded = ci_message::Message::decode(payload(bytes));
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
        let _ = header::Json::try_from(bytes.as_slice());
        for encoding in [Mutual::Ascii, Mutual::Mcoded7, Mutual::ZlibMcoded7] {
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
    assert!(header::Json::try_from(deep.as_slice()).is_err());
}
