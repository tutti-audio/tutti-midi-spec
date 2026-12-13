#![no_main]
//! Any bytes fed to the byte-stream `Parser` must not panic, and every Channel Voice or System
//! message it yields is read back from the bytes `to_bytes` writes for it.

use libfuzzer_sys::fuzz_target;
use tutti_midi1::Message;
use tutti_midi1::data_format::{Parser, parse_exact};

fuzz_target!(|bytes: &[u8]| {
    let mut parser = Parser::new();
    for message in parser.push_all(bytes) {
        match message {
            Message::ChannelVoice(channel, voice) => {
                let written = voice.to_bytes(channel);
                assert_eq!(parse_exact(written.as_slice()), Some(message));
            }
            Message::System(system) => {
                let written = system.to_bytes();
                assert_eq!(parse_exact(written.as_slice()), Some(message));
            }
            Message::SysEx(_) => {}
        }
    }
    parser.end_of_message();
});
