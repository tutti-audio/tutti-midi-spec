//! No byte string panics a decoder or a state machine. A fixed-seed generator draws the
//! payloads: some are arbitrary bytes, and most carry a valid preamble addressed from the
//! peer to the machine, so the bytes reach the body decoders and the transitions behind them.

use tutti_midi_ci::{BodyLimit, CiMessage, Decoded, Muid, PeEncoding, PeJson};
use tutti_midi_test_support::{Rng, ci_payload, payload};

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

#[test]
fn decoding_any_bytes_never_panics_and_a_decoded_message_encodes_to_seven_bit_bytes() {
    let mut rng = Rng::new(0x7E_0D);
    for _ in 0..ROUNDS {
        let bytes = drawn(&mut rng);
        if let Decoded::Message(message) = CiMessage::decode(payload(&bytes)) {
            assert!(message.encode().iter().all(|&b| b < 0x80));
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
            let _ = tutti_midi_ci::decode_body(encoding, &bytes, BodyLimit::new(1 << 12).unwrap());
        }
    }
    // Deep nesting is refused, not recursed into without bound.
    let deep = vec![b'['; 100_000];
    assert!(PeJson::try_from(deep.as_slice()).is_err());
}
