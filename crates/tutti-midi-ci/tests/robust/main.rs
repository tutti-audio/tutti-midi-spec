//! No byte string panics a decoder or a state machine. A fixed-seed generator draws the
//! payloads: some are arbitrary bytes, and most carry a valid preamble addressed from the
//! peer to the machine, so the bytes reach the body decoders and the transitions behind them.

use tutti_midi_ci::{CiMessage, Decoded, Muid};
use tutti_midi_testing::{Rng, ci_payload, payload};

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
