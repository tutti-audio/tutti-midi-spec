#![no_main]
//! Any bytes fed to a `tutti_midi1::wire::Parser` must not panic, and every message it yields,
//! on a Group, is one the codec writes and reads back unchanged.

use libfuzzer_sys::fuzz_target;
use tutti_midi1::wire::Parser;

use tutti_ump::{Message, MidiGroup, Ump};

fuzz_target!(|input: (u8, &[u8])| {
    let (group, bytes) = input;
    let group = MidiGroup::masked(group);
    let mut parser = Parser::new();
    for message in parser.push_all(bytes) {
        let message = Message::from_midi1(group, message);
        assert_eq!(Ump::from(message).decode(), Ok(message));
    }
    parser.end_of_message();
});
