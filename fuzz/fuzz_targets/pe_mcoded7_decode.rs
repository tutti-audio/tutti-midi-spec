#![no_main]
//! Any bytes given to `mcoded7::decode_vec` must not panic, and what they decode to encodes
//! to a wire that decodes to the same bytes.

use libfuzzer_sys::fuzz_target;
use tutti_midi_ci_pe::encoding::mcoded7;

fuzz_target!(|wire: &[u8]| {
    if let Ok(data) = mcoded7::decode_vec(wire) {
        assert_eq!(mcoded7::decode_vec(&mcoded7::encode_vec(&data)), Ok(data));
    }
});
