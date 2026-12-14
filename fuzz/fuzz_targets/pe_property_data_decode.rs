#![no_main]
//! Any bytes given to `decode_body` in each encoding, under a body limit, must not panic or
//! return a body past the limit, and a body it returns encodes to a wire that decodes to it.

use libfuzzer_sys::fuzz_target;
use tutti_midi_ci_pe::encoding::BodyLimit;
use tutti_midi_ci_pe::encoding::Mutual;
use tutti_midi_ci_pe::encoding::decode_body;
use tutti_midi_ci_pe::encoding::encode_body;

const LIMIT: usize = 1 << 16;

fuzz_target!(|wire: &[u8]| {
    let limit = BodyLimit::new(LIMIT).unwrap();
    for encoding in [Mutual::Ascii, Mutual::Mcoded7, Mutual::ZlibMcoded7] {
        if let Ok(body) = decode_body(encoding, wire, limit) {
            assert!(body.len() <= LIMIT);
            let written = encode_body(encoding, &body).unwrap();
            assert_eq!(decode_body(encoding, &written, limit), Ok(body));
        }
    }
});
