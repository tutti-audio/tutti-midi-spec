#![no_main]
//! Any bytes fed to a `byte_stream::Reader` must not panic, and every message it yields,
//! on a Group, is one the codec writes and reads back unchanged.

use libfuzzer_sys::fuzz_target;
use tutti_ump::byte_stream::Reader;
use tutti_ump::{MidiGroup, Ump};

fuzz_target!(|input: (u8, &[u8])| {
    let (group, bytes) = input;
    let group = MidiGroup::masked(group);
    let mut parser = Reader::new(group);
    let mut messages = Vec::new();
    parser.push_all(bytes, &mut messages);
    for message in messages {
        assert_eq!(Ump::from(message).decode(), Ok(message));
    }
    parser.end_of_message();
});
