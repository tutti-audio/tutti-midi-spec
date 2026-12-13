#![no_main]
//! Any bytes fed to a `tutti_ump::byte_stream::Parser` must not panic, and every message it yields is one the codec
//! writes and reads back unchanged.

use tutti_ump::byte_stream;
use libfuzzer_sys::fuzz_target;

use tutti_ump::{MidiGroup, Ump};

fuzz_target!(|input: (u8, &[u8])| {
    let (group, bytes) = input;
    let mut parser = byte_stream::Parser::new(MidiGroup::masked(group));
    for message in parser.push_all(bytes) {
        assert_eq!(Ump::from(message).decode(), Ok(message));
    }
    parser.end_of_message();
});
