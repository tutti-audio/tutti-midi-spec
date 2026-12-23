//! No byte string panics a decoder. A fixed-seed strategy draws the payloads: some are
//! arbitrary bytes, and most carry a valid preamble addressed from the peer to the machine,
//! so the bytes reach the body decoders.

use proptest::prelude::*;
use tutti_midi_ci::Muid;
use tutti_midi_ci::message::{self, Decoded};
use tutti_midi_testing::{ci_payload, fixed_seed, payload};

const OWN: u32 = 0x0100_0001;
const PEER: u32 = 0x0100_0002;

fn muid(raw: u32) -> [u8; 4] {
    Muid::new(raw).unwrap().to_le_bytes()
}

proptest! {
    #![proptest_config(fixed_seed(0x7E_0D, 4000))]

    #[test]
    fn decoding_any_bytes_never_panics_and_a_decoded_message_encodes_to_seven_bit_bytes(
        bytes in ci_payload(muid(PEER), muid(OWN)),
    ) {
        if let Decoded::Message(message) = message::Message::decode(payload(&bytes)) {
            prop_assert!(message.encode().as_bytes().iter().all(|&b| b < 0x80));
        }
    }
}
