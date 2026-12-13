#![no_main]
//! Any words cut by `split_stream` must not panic, and the packets are the input's words in
//! order: each is as long as its message type says and together they are a prefix of the input,
//! the rest of which is the remainder: the words of a packet the input ends inside, fewer than
//! the packet has.

use libfuzzer_sys::fuzz_target;
use tutti_ump::{Ump, split_stream};

fuzz_target!(|data: &[u8]| {
    let words: Vec<u32> = data
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let mut seen = 0;
    let mut packets = split_stream(&words);
    for packet in packets.by_ref() {
        let len = Ump::words(&packet).len();
        assert!((1..=4).contains(&len));
        assert_eq!(packet.words(), &words[seen..seen + len]);
        seen += len;
    }
    assert_eq!(packets.remainder(), &words[seen..]);
    if let Some(first) = packets.remainder().first() {
        let size = Ump::masked([*first, 0, 0, 0]).words().len();
        assert!(packets.remainder().len() < size);
    }
});
