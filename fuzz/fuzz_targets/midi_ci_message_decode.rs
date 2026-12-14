#![no_main]
//! Any 7-bit payload given to `Message::decode` must not panic, and a message it decodes
//! encodes to a payload that decodes to the same message.

use libfuzzer_sys::fuzz_target;
use tutti_midi_ci::message::Decoded;
use tutti_midi_ci::message::Message;
use tutti_ump::sysex7;

fuzz_target!(|bytes: &[u8]| {
    let payload: Vec<u8> = bytes.iter().map(|byte| byte & 0x7F).collect();
    let payload = sysex7::Payload::try_from(&payload[..]).unwrap();
    if let Decoded::Message(message) = Message::decode(payload) {
        let written = message.encode();
        assert_eq!(
            Message::decode(written.payload()),
            Decoded::Message(message)
        );
    }
});
